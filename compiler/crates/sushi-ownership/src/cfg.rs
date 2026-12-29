//! CFG construction and ownership/borrow data-flow analysis.
//!
//! The analysis lowers each function or method body into a control-flow graph of
//! ownership events (initialize, move, read, borrow, end borrow, drop, undefine)
//! and runs branch- and loop-sensitive forward data-flow to a fixpoint. Leaf
//! places of a structure are tracked independently so partial moves,
//! reinitialization and partial drops are precise.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_hir::interface::ReceiverKind;
use sushi_hir::{ModuleInterface, Type};
use sushi_syntax::NodeId;
use sushi_syntax::ast::{
    self, Argument, Block, ClosureBody, Expression, ExpressionKind, Pattern, PatternKind, Place,
    PlaceKind, RepeatClause, Statement, StatementKind,
};
use sushi_types::{ResolvedCall, TypedProgram};

const INIT: u8 = 1;
const UNINIT: u8 = 2;
const MOVED: u8 = 4;
const DROPPED: u8 = 8;

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
struct LocalId(u32);

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct PlaceKey {
    local: LocalId,
    path: Vec<String>,
}

#[derive(Clone, Debug)]
struct LocalInfo {
    name: String,
    ty: Type,
    copy: bool,
    view: bool,
    mutable: bool,
    movable: bool,
    span: sushi_source::Span,
    leaves: Vec<Vec<String>>,
    borrow_origin: Option<LocalId>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum PlaceMode {
    Read,
    Move,
}

#[derive(Clone, Debug)]
enum Event {
    Declare {
        local: LocalId,
        initialize: bool,
    },
    Undefine {
        local: LocalId,
    },
    Read {
        place: PlaceKey,
        span: sushi_source::Span,
    },
    Move {
        place: PlaceKey,
        copy: bool,
        indexed: bool,
        span: sushi_source::Span,
    },
    Reinitialize {
        place: PlaceKey,
        check_mutable: bool,
        span: sushi_source::Span,
    },
    Drop {
        place: PlaceKey,
        span: sushi_source::Span,
    },
    Borrow {
        id: u32,
        place: PlaceKey,
        mutable: bool,
        span: sushi_source::Span,
    },
    EndBorrow {
        id: u32,
    },
}

#[derive(Clone, Debug)]
enum Term {
    Goto(usize),
    Branch {
        then_block: usize,
        else_block: usize,
    },
    Switch(Vec<usize>),
    Return,
}

#[derive(Clone, Debug, Default)]
struct CfgBlock {
    events: Vec<Event>,
    term: Option<Term>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct FlowState {
    leaves: BTreeMap<PlaceKey, u8>,
    borrows: BTreeMap<u32, BorrowInfo>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BorrowInfo {
    place: PlaceKey,
    mutable: bool,
    span: sushi_source::Span,
}

struct LoopCtx {
    break_block: usize,
    continue_block: usize,
    scope_depth: usize,
}

#[derive(Clone, Debug)]
struct PlaceRef {
    key: PlaceKey,
    indexed: bool,
}

/// Runs the CFG ownership and borrow analysis for all functions and methods.
pub(crate) fn analyze(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> DiagnosticBag {
    let mut analyzer = Analyzer::new(interface, catalog, typed);
    for declaration in &module.declarations {
        match &declaration.kind {
            ast::DeclarationKind::Function(function) => {
                if let Some(info) = interface.functions.get(&function.name.name) {
                    if !info.generics.is_empty() {
                        // Generic templates are checked per concrete instance
                        // through `check_ownership_instance`.
                        continue;
                    }
                    analyzer.analyze_function(
                        Some(function.name.span),
                        &info.parameters,
                        info.result.clone(),
                        &function.body,
                    );
                }
            }
            ast::DeclarationKind::Implementation(implementation) => {
                let Some(info) = interface
                    .implementations
                    .iter()
                    .find(|candidate| candidate.span == declaration.span)
                else {
                    continue;
                };
                for method in &implementation.methods {
                    let Some(method_info) = info
                        .methods
                        .iter()
                        .find(|candidate| candidate.name == method.name.name)
                    else {
                        continue;
                    };
                    analyzer.analyze_method(
                        info.target.clone(),
                        method_info.receiver,
                        &method_info.parameters,
                        method.id,
                        method_info.result.clone(),
                        &method.body,
                    );
                }
            }
            _ => {}
        }
    }
    analyzer.finish_diagnostics()
}

struct Analyzer<'a> {
    interface: &'a ModuleInterface,
    catalog: BTreeMap<String, ModuleInterface>,
    prelude: ModuleInterface,
    typed: &'a TypedProgram,
    locals: BTreeMap<LocalId, LocalInfo>,
    next_local: u32,
    next_borrow: u32,
    blocks: Vec<CfgBlock>,
    current: usize,
    scopes: Vec<Vec<LocalId>>,
    names: Vec<BTreeMap<String, LocalId>>,
    view_borrows: BTreeMap<LocalId, Vec<u32>>,
    /// Active non-moving `inspect` borrows and the scope depth that owns them.
    /// They are ended on early exits such as `give back`/`stop repeating`.
    scope_borrows: Vec<(usize, u32)>,
    loops: Vec<LoopCtx>,
    current_result: Type,
    diagnostics: BTreeMap<(String, u32, u32, String), Diagnostic>,
}

impl<'a> Analyzer<'a> {
    fn new(
        interface: &'a ModuleInterface,
        catalog: &BTreeMap<String, ModuleInterface>,
        typed: &'a TypedProgram,
    ) -> Self {
        let mut combined = catalog.clone();
        for (name, standard) in sushi_hir::standard_modules() {
            combined.entry(name).or_insert(standard);
        }
        Self {
            interface,
            catalog: combined,
            prelude: sushi_hir::prelude_interface(),
            typed,
            locals: BTreeMap::new(),
            next_local: 0,
            next_borrow: 0,
            blocks: vec![CfgBlock::default()],
            current: 0,
            scopes: Vec::new(),
            names: Vec::new(),
            view_borrows: BTreeMap::new(),
            scope_borrows: Vec::new(),
            loops: Vec::new(),
            current_result: Type::Nothing,
            diagnostics: BTreeMap::new(),
        }
    }

    fn finish_diagnostics(mut self) -> DiagnosticBag {
        let diagnostics: Vec<Diagnostic> = std::mem::take(&mut self.diagnostics)
            .into_values()
            .collect();
        let mut bag = DiagnosticBag::new();
        for diagnostic in diagnostics {
            bag.push(diagnostic);
        }
        bag
    }

    fn error(
        &mut self,
        code: sushi_diagnostics::DiagnosticCode,
        message: String,
        span: sushi_source::Span,
        label: &str,
    ) {
        let key = (
            code.as_str().to_owned(),
            span.start(),
            span.end(),
            message.clone(),
        );
        self.diagnostics.entry(key).or_insert_with(|| {
            Diagnostic::error(code, message, Label::new(span, label.to_owned()))
        });
    }

    fn borrow_error(
        &mut self,
        message: String,
        span: sushi_source::Span,
        earlier: sushi_source::Span,
    ) {
        let key = (
            codes::BORROW_CONFLICT.as_str().to_owned(),
            span.start(),
            span.end(),
            message.clone(),
        );
        self.diagnostics.entry(key).or_insert_with(|| {
            Diagnostic::error(
                codes::BORROW_CONFLICT,
                message,
                Label::new(span, "conflicting borrow or use"),
            )
            .with_secondary(Label::new(earlier, "earlier borrow is still live here"))
        });
    }

    fn new_block(&mut self) -> usize {
        let id = self.blocks.len();
        self.blocks.push(CfgBlock::default());
        id
    }

    fn select(&mut self, block: usize) {
        self.current = block;
    }

    fn emit(&mut self, event: Event) {
        self.blocks[self.current].events.push(event);
    }

    fn terminate(&mut self, term: Term) {
        let current = self.current;
        if self.blocks[current].term.is_none() {
            self.blocks[current].term = Some(term);
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
        self.names.push(BTreeMap::new());
    }

    fn pop_scope_drop(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for local in scope.into_iter().rev() {
                self.emit_drop_local(local);
                self.emit(Event::Undefine { local });
            }
        }
        self.names.pop();
    }

    fn pop_scope_drop_early(&mut self, keep_depth: usize) {
        let borrows: Vec<u32> = self
            .scope_borrows
            .iter()
            .filter(|(depth, _)| *depth >= keep_depth)
            .map(|(_, id)| *id)
            .collect();
        for id in borrows.into_iter().rev() {
            self.emit(Event::EndBorrow { id });
        }
        let locals: Vec<LocalId> = self
            .scopes
            .iter()
            .skip(keep_depth)
            .rev()
            .flat_map(|scope| scope.iter().rev().copied())
            .collect();
        for local in locals {
            self.emit_drop_local(local);
        }
    }

    fn emit_drop_local(&mut self, local: LocalId) {
        if let Some(borrows) = self.view_borrows.get(&local).cloned() {
            for borrow in borrows {
                self.emit(Event::EndBorrow { id: borrow });
            }
        }
        if let Some(info) = self.locals.get(&local).cloned() {
            if info.view || info.copy {
                return;
            }
            let place = PlaceKey {
                local,
                path: Vec::new(),
            };
            let span = info.span;
            self.emit(Event::Drop { place, span });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn declare_local(
        &mut self,
        name: &str,
        ty: Type,
        mutable: bool,
        movable: bool,
        view: bool,
        _decl: Option<NodeId>,
        span: sushi_source::Span,
        initialize: bool,
    ) -> LocalId {
        let id = LocalId(self.next_local);
        self.next_local += 1;
        let copy = self.is_copy(&ty);
        let leaves = if view {
            Vec::new()
        } else {
            self.leaf_paths(&ty)
        };
        self.locals.insert(
            id,
            LocalInfo {
                name: name.to_owned(),
                ty,
                copy,
                view,
                mutable,
                movable,
                span,
                leaves,
                borrow_origin: None,
            },
        );
        if let Some(names) = self.names.last_mut() {
            names.insert(name.to_owned(), id);
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(id);
        }
        let _ = span;
        self.emit(Event::Declare {
            local: id,
            initialize,
        });
        id
    }

    fn lookup_name(&self, name: &str) -> Option<LocalId> {
        for names in self.names.iter().rev() {
            if let Some(local) = names.get(name) {
                return Some(*local);
            }
        }
        None
    }

    fn strip_views(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(inner) | Type::Changing(inner) => self.strip_views(inner),
            other => other.clone(),
        }
    }

    fn find_structure(&self, canonical: &str) -> Option<sushi_hir::StructureInfo> {
        if let Some(found) = self
            .interface
            .structures
            .values()
            .find(|structure| structure.canonical == canonical)
        {
            return Some(found.clone());
        }
        if let Some(found) = self.prelude.structures.get(canonical) {
            return Some(found.clone());
        }
        for module in self.catalog.values() {
            if let Some(found) = module
                .structures
                .values()
                .find(|structure| structure.canonical == canonical)
            {
                return Some(found.clone());
            }
        }
        None
    }

    fn leaf_paths(&self, ty: &Type) -> Vec<Vec<String>> {
        let ty = self.strip_views(ty);
        match &ty {
            Type::Named { name, arguments } => {
                if let Some(structure) = self.find_structure(name) {
                    let substitutions: Vec<(String, Type)> = structure
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    let mut paths = Vec::new();
                    for field in &structure.fields {
                        let field_ty = field.ty.substitute(&substitutions);
                        let nested = self.leaf_paths(&field_ty);
                        for mut path in nested {
                            path.insert(0, field.name.clone());
                            paths.push(path);
                        }
                    }
                    if paths.is_empty() {
                        paths.push(Vec::new());
                    }
                    paths
                } else {
                    vec![Vec::new()]
                }
            }
            _ => vec![Vec::new()],
        }
    }

    fn is_copy(&self, ty: &Type) -> bool {
        match ty {
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Nothing
            | Type::RawPointer(_)
            | Type::Handle(_)
            | Type::Error => true,
            Type::Array(inner, _)
            | Type::Option(inner)
            | Type::Borrowed(inner)
            | Type::Changing(inner) => self.is_copy(inner),
            Type::Result(a, b) => self.is_copy(a) && self.is_copy(b),
            Type::Named { name, arguments } => {
                if self.interface.implementations.iter().any(|implementation| {
                    implementation.contract == "Cleanup" && implementation.target == *ty
                }) {
                    return false;
                }
                let Some(structure) = self.find_structure(name) else {
                    return false;
                };
                let substitutions: Vec<(String, Type)> = structure
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(arguments.iter().cloned())
                    .collect();
                structure
                    .fields
                    .iter()
                    .all(|field| self.is_copy(&field.ty.substitute(&substitutions)))
            }
            _ => false,
        }
    }

    fn find_function(&self, canonical: &str) -> Option<sushi_hir::FunctionInfo> {
        if let Some(found) = self
            .interface
            .functions
            .values()
            .find(|function| function.canonical == canonical)
        {
            return Some(found.clone());
        }
        for module in self.catalog.values() {
            if let Some(found) = module
                .functions
                .values()
                .find(|function| function.canonical == canonical)
            {
                return Some(found.clone());
            }
        }
        None
    }

    fn analyze_function(
        &mut self,
        _name_span: Option<sushi_source::Span>,
        parameters: &[sushi_hir::ValueInfo],
        result: Type,
        body: &Block,
    ) {
        self.current_result = result;
        self.blocks = vec![CfgBlock::default()];
        self.current = 0;
        self.scopes.clear();
        self.names.clear();
        self.locals.clear();
        self.view_borrows.clear();
        self.scope_borrows.clear();
        self.loops.clear();
        self.push_scope();
        for parameter in parameters {
            let view = matches!(parameter.ty, Type::Borrowed(_) | Type::Changing(_));
            let mutable = !matches!(parameter.ty, Type::Borrowed(_));
            let movable = !view;
            self.declare_local(
                &parameter.name,
                self.strip_views(&parameter.ty),
                mutable,
                movable,
                view,
                None,
                parameter.span,
                true,
            );
        }
        let falls = self.lower_block(body);
        if falls {
            self.pop_scope_drop();
            self.terminate(Term::Return);
        }
        self.dataflow();
    }

    fn analyze_method(
        &mut self,
        target: Type,
        receiver: ReceiverKind,
        parameters: &[sushi_hir::ValueInfo],
        method_id: NodeId,
        result: Type,
        body: &Block,
    ) {
        self.current_result = result;
        self.blocks = vec![CfgBlock::default()];
        self.current = 0;
        self.scopes.clear();
        self.names.clear();
        self.locals.clear();
        self.view_borrows.clear();
        self.scope_borrows.clear();
        self.loops.clear();
        self.push_scope();
        let view = receiver != ReceiverKind::Owning;
        let mutable = receiver != ReceiverKind::Borrowed;
        self.declare_local(
            "this",
            target,
            mutable,
            !view,
            view,
            Some(method_id),
            body.span,
            true,
        );
        for parameter in parameters {
            let view = matches!(parameter.ty, Type::Borrowed(_) | Type::Changing(_));
            let mutable = !matches!(parameter.ty, Type::Borrowed(_));
            self.declare_local(
                &parameter.name,
                self.strip_views(&parameter.ty),
                mutable,
                !view,
                view,
                None,
                parameter.span,
                true,
            );
        }
        let falls = self.lower_block(body);
        if falls {
            self.pop_scope_drop();
            self.terminate(Term::Return);
        }
        self.dataflow();
    }

    fn lower_block(&mut self, block: &Block) -> bool {
        self.push_scope();
        let mut falls = true;
        for statement in &block.statements {
            if !falls {
                break;
            }
            falls = self.lower_statement(statement);
        }
        if falls {
            self.pop_scope_drop();
        } else {
            self.scopes.pop();
            self.names.pop();
        }
        falls
    }

    fn lower_block_inline_scope(&mut self, block: &Block) -> bool {
        self.push_scope();
        let mut falls = true;
        for statement in &block.statements {
            if !falls {
                break;
            }
            falls = self.lower_statement(statement);
        }
        if falls {
            self.pop_scope_drop();
        } else {
            self.scopes.pop();
            self.names.pop();
        }
        falls
    }

    fn lower_statement(&mut self, statement: &Statement) -> bool {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                let ty = self
                    .typed
                    .binding_types
                    .get(&remember.name.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        self.typed
                            .type_of(remember.value.id)
                            .cloned()
                            .unwrap_or(Type::Error)
                    });
                if type_contains_borrow(&ty) && !matches!(ty, Type::Changing(_)) {
                    let place = self.resolve_place_expr(&remember.value);
                    if let Some(place) = place {
                        let id = self.new_borrow();
                        let span = remember.value.span;
                        self.emit(Event::Borrow {
                            id,
                            place: place.key.clone(),
                            mutable: false,
                            span,
                        });
                        let origin = place.key.local;
                        let local = self.declare_local(
                            &remember.name.name,
                            ty,
                            false,
                            false,
                            true,
                            Some(remember.name.id),
                            remember.name.span,
                            true,
                        );
                        if let Some(info) = self.locals.get_mut(&local) {
                            info.borrow_origin = Some(origin);
                        }
                        self.view_borrows.insert(local, vec![id]);
                    } else {
                        let kept = self.visit_borrow_result(&remember.value);
                        let local = self.declare_local(
                            &remember.name.name,
                            self.strip_views(&ty),
                            false,
                            false,
                            true,
                            Some(remember.name.id),
                            remember.name.span,
                            true,
                        );
                        if !kept.is_empty() {
                            self.view_borrows.insert(local, kept);
                        }
                    }
                } else if matches!(ty, Type::Changing(_)) {
                    let place = self.resolve_place_expr(&remember.value);
                    if let Some(place) = place {
                        let id = self.new_borrow();
                        let span = remember.value.span;
                        self.emit(Event::Borrow {
                            id,
                            place: place.key.clone(),
                            mutable: true,
                            span,
                        });
                        let origin = place.key.local;
                        let local = self.declare_local(
                            &remember.name.name,
                            ty,
                            true,
                            false,
                            true,
                            Some(remember.name.id),
                            remember.name.span,
                            true,
                        );
                        if let Some(info) = self.locals.get_mut(&local) {
                            info.borrow_origin = Some(origin);
                        }
                        self.view_borrows.insert(local, vec![id]);
                    } else {
                        let kept = self.visit_borrow_result(&remember.value);
                        let local = self.declare_local(
                            &remember.name.name,
                            self.strip_views(&ty),
                            true,
                            false,
                            true,
                            Some(remember.name.id),
                            remember.name.span,
                            true,
                        );
                        if !kept.is_empty() {
                            self.view_borrows.insert(local, kept);
                        }
                    }
                } else {
                    self.visit_expr(&remember.value, PlaceMode::Move, false);
                    self.declare_local(
                        &remember.name.name,
                        ty,
                        true,
                        true,
                        false,
                        Some(remember.name.id),
                        remember.name.span,
                        true,
                    );
                }
                true
            }
            StatementKind::Set(set) => {
                self.visit_expr(&set.value, PlaceMode::Move, false);
                if let Some(place) = self.resolve_place(&set.target) {
                    let span = set.target.span;
                    let is_view = self
                        .locals
                        .get(&place.key.local)
                        .is_some_and(|info| info.view);
                    if is_view {
                        self.check_place_mutable(&place.key, span);
                    } else {
                        self.emit(Event::Drop {
                            place: place.key.clone(),
                            span,
                        });
                        self.emit(Event::Reinitialize {
                            place: place.key.clone(),
                            check_mutable: true,
                            span,
                        });
                    }
                }
                true
            }
            StatementKind::Show(expression) => {
                let borrow = self.visit_expr_borrow(expression, false);
                if let Some(id) = borrow {
                    self.emit(Event::EndBorrow { id });
                }
                true
            }
            StatementKind::GiveBack(expression) => {
                let returns_borrow = type_contains_borrow(&self.current_result);
                if let Some(expression) = expression {
                    if returns_borrow {
                        let source = self.borrow_source_local(expression);
                        if source.is_none_or(|local| !self.borrow_escape_valid(local)) {
                            self.error(
                                codes::INVALID_BORROW_ESCAPE,
                                "returned reference does not live long enough (it must borrow from a borrowed parameter or view)"
                                    .to_owned(),
                                expression.span,
                                "returned borrow outlives its source",
                            );
                        }
                        self.visit_expr(expression, PlaceMode::Read, false);
                    } else {
                        self.visit_expr(expression, PlaceMode::Move, false);
                    }
                }
                self.pop_scope_drop_early(0);
                self.terminate(Term::Return);
                false
            }
            StatementKind::When(when) => {
                let join = self.new_block();
                for branch in &when.branches {
                    self.visit_expr(&branch.condition, PlaceMode::Read, false);
                    let then_block = self.new_block();
                    let next_block = self.new_block();
                    self.terminate(Term::Branch {
                        then_block,
                        else_block: next_block,
                    });
                    self.select(then_block);
                    if self.lower_block_inline_scope(&branch.block) {
                        self.terminate(Term::Goto(join));
                    }
                    self.select(next_block);
                }
                let falls = if let Some(otherwise) = &when.otherwise {
                    let falls = self.lower_block_inline_scope(otherwise);
                    if falls {
                        self.terminate(Term::Goto(join));
                    }
                    falls
                } else {
                    self.terminate(Term::Goto(join));
                    true
                };
                self.select(join);
                falls
            }
            StatementKind::Repeat(repeat) => match &repeat.clause {
                RepeatClause::While { condition } => {
                    let condition_block = self.new_block();
                    let body_block = self.new_block();
                    let exit_block = self.new_block();
                    self.terminate(Term::Goto(condition_block));
                    self.select(condition_block);
                    self.visit_expr(condition, PlaceMode::Read, false);
                    self.terminate(Term::Branch {
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.select(body_block);
                    let depth = self.scopes.len();
                    self.loops.push(LoopCtx {
                        break_block: exit_block,
                        continue_block: condition_block,
                        scope_depth: depth,
                    });
                    self.push_scope();
                    let falls = self.lower_statements_no_scope(&repeat.body);
                    self.pop_scope_drop();
                    self.loops.pop();
                    if falls {
                        self.terminate(Term::Goto(condition_block));
                    }
                    self.select(exit_block);
                    true
                }
                RepeatClause::Range { variable, from, to } => {
                    self.visit_expr(from, PlaceMode::Read, false);
                    self.visit_expr(to, PlaceMode::Read, false);
                    let condition_block = self.new_block();
                    let body_block = self.new_block();
                    let increment_block = self.new_block();
                    let exit_block = self.new_block();
                    self.terminate(Term::Goto(condition_block));
                    self.select(condition_block);
                    self.terminate(Term::Branch {
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.select(body_block);
                    let depth = self.scopes.len();
                    self.loops.push(LoopCtx {
                        break_block: exit_block,
                        continue_block: increment_block,
                        scope_depth: depth,
                    });
                    self.push_scope();
                    let ty = Type::WholeNumber;
                    self.declare_local(
                        &variable.name,
                        ty,
                        false,
                        false,
                        false,
                        Some(variable.id),
                        variable.span,
                        true,
                    );
                    let falls = self.lower_statements_no_scope(&repeat.body);
                    self.pop_scope_drop();
                    self.loops.pop();
                    if falls {
                        self.terminate(Term::Goto(increment_block));
                    }
                    self.select(increment_block);
                    self.terminate(Term::Goto(condition_block));
                    self.select(exit_block);
                    true
                }
                RepeatClause::ForEach {
                    changing,
                    variable,
                    moving,
                    collection,
                } => {
                    let mut borrow_id = None;
                    if *moving {
                        self.visit_expr(collection, PlaceMode::Move, false);
                    } else if let Some(place) = self.resolve_place_expr(collection) {
                        let id = self.new_borrow();
                        let span = collection.span;
                        self.emit(Event::Borrow {
                            id,
                            place: place.key.clone(),
                            mutable: *changing,
                            span,
                        });
                        borrow_id = Some(id);
                    } else {
                        self.visit_expr(collection, PlaceMode::Read, false);
                    }
                    let collection_ty = self
                        .typed
                        .type_of(collection.id)
                        .cloned()
                        .unwrap_or(Type::Error);
                    let element = match self.strip_views(&collection_ty) {
                        Type::List(inner) | Type::Array(inner, _) => *inner,
                        _ => Type::Error,
                    };
                    let variable_ty = self
                        .typed
                        .binding_types
                        .get(&variable.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if *changing {
                                Type::Changing(Box::new(element.clone()))
                            } else if *moving || self.is_copy(&element) {
                                element.clone()
                            } else {
                                Type::Borrowed(Box::new(element.clone()))
                            }
                        });
                    let condition_block = self.new_block();
                    let body_block = self.new_block();
                    let exit_block = self.new_block();
                    self.terminate(Term::Goto(condition_block));
                    self.select(condition_block);
                    self.terminate(Term::Branch {
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.select(body_block);
                    let depth = self.scopes.len();
                    self.loops.push(LoopCtx {
                        break_block: exit_block,
                        continue_block: condition_block,
                        scope_depth: depth,
                    });
                    self.push_scope();
                    let view = matches!(variable_ty, Type::Borrowed(_) | Type::Changing(_));
                    let collection_root = self
                        .resolve_place_expr(collection)
                        .map(|place| place.key.local);
                    let variable_local = self.declare_local(
                        &variable.name,
                        self.strip_views(&variable_ty),
                        *changing,
                        !view,
                        view,
                        Some(variable.id),
                        variable.span,
                        true,
                    );
                    if view {
                        if let Some(info) = self.locals.get_mut(&variable_local) {
                            info.borrow_origin = collection_root;
                        }
                    }
                    let falls = self.lower_statements_no_scope(&repeat.body);
                    self.pop_scope_drop();
                    self.loops.pop();
                    if falls {
                        self.terminate(Term::Goto(condition_block));
                    }
                    self.select(exit_block);
                    if let Some(id) = borrow_id {
                        self.emit(Event::EndBorrow { id });
                    }
                    true
                }
                RepeatClause::ForEachMap {
                    key,
                    changing_value,
                    value,
                    moving,
                    collection,
                } => {
                    let mut borrow_id = None;
                    if *moving {
                        self.visit_expr(collection, PlaceMode::Move, false);
                    } else if let Some(place) = self.resolve_place_expr(collection) {
                        let id = self.new_borrow();
                        let span = collection.span;
                        self.emit(Event::Borrow {
                            id,
                            place: place.key.clone(),
                            mutable: *changing_value,
                            span,
                        });
                        borrow_id = Some(id);
                    } else {
                        self.visit_expr(collection, PlaceMode::Read, false);
                    }
                    let collection_ty = self
                        .typed
                        .type_of(collection.id)
                        .cloned()
                        .unwrap_or(Type::Error);
                    let (key_element, value_element) = match self.strip_views(&collection_ty) {
                        Type::Map(key_ty, value_ty) => (*key_ty, *value_ty),
                        _ => (Type::Error, Type::Error),
                    };
                    let key_ty = self
                        .typed
                        .binding_types
                        .get(&key.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if *moving || self.is_copy(&key_element) {
                                key_element.clone()
                            } else {
                                Type::Borrowed(Box::new(key_element.clone()))
                            }
                        });
                    let value_ty = self
                        .typed
                        .binding_types
                        .get(&value.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if *changing_value {
                                Type::Changing(Box::new(value_element.clone()))
                            } else if *moving || self.is_copy(&value_element) {
                                value_element.clone()
                            } else {
                                Type::Borrowed(Box::new(value_element.clone()))
                            }
                        });
                    let condition_block = self.new_block();
                    let body_block = self.new_block();
                    let exit_block = self.new_block();
                    self.terminate(Term::Goto(condition_block));
                    self.select(condition_block);
                    self.terminate(Term::Branch {
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.select(body_block);
                    let depth = self.scopes.len();
                    self.loops.push(LoopCtx {
                        break_block: exit_block,
                        continue_block: condition_block,
                        scope_depth: depth,
                    });
                    self.push_scope();
                    let collection_root = self
                        .resolve_place_expr(collection)
                        .map(|place| place.key.local);
                    let key_view = matches!(key_ty, Type::Borrowed(_) | Type::Changing(_));
                    let key_local = self.declare_local(
                        &key.name,
                        self.strip_views(&key_ty),
                        false,
                        !key_view,
                        key_view,
                        Some(key.id),
                        key.span,
                        true,
                    );
                    if key_view {
                        if let Some(info) = self.locals.get_mut(&key_local) {
                            info.borrow_origin = collection_root;
                        }
                    }
                    let value_view = matches!(value_ty, Type::Borrowed(_) | Type::Changing(_));
                    let value_local = self.declare_local(
                        &value.name,
                        self.strip_views(&value_ty),
                        *changing_value,
                        !value_view,
                        value_view,
                        Some(value.id),
                        value.span,
                        true,
                    );
                    if value_view {
                        if let Some(info) = self.locals.get_mut(&value_local) {
                            info.borrow_origin = collection_root;
                        }
                    }
                    let falls = self.lower_statements_no_scope(&repeat.body);
                    self.pop_scope_drop();
                    self.loops.pop();
                    if falls {
                        self.terminate(Term::Goto(condition_block));
                    }
                    self.select(exit_block);
                    if let Some(id) = borrow_id {
                        self.emit(Event::EndBorrow { id });
                    }
                    true
                }
            },
            StatementKind::Inspect(inspect) => {
                let borrow_id = if inspect.moving {
                    self.visit_expr(&inspect.value, PlaceMode::Move, false);
                    None
                } else {
                    let id = self.visit_expr_borrow(&inspect.value, false);
                    if let Some(id) = id {
                        self.scope_borrows.push((self.scopes.len(), id));
                    }
                    id
                };
                let dispatch = self.current;
                let join = self.new_block();
                let mut targets = Vec::new();
                let scrutinee_ty = self
                    .typed
                    .type_of(inspect.value.id)
                    .cloned()
                    .unwrap_or(Type::Error);
                for case in &inspect.cases {
                    let case_block = self.new_block();
                    targets.push(case_block);
                    self.select(case_block);
                    self.push_scope();
                    self.bind_pattern(&case.pattern, &scrutinee_ty, inspect.moving);
                    if let Some(guard) = &case.guard {
                        self.visit_expr(guard, PlaceMode::Read, false);
                    }
                    let falls = self.lower_statements_no_scope(&case.block);
                    if falls {
                        self.terminate(Term::Goto(join));
                    }
                    self.scopes.pop();
                    self.names.pop();
                }
                if let Some(otherwise) = &inspect.otherwise {
                    let otherwise_block = self.new_block();
                    targets.push(otherwise_block);
                    self.select(otherwise_block);
                    let falls = self.lower_block_inline_scope(otherwise);
                    if falls {
                        self.terminate(Term::Goto(join));
                    }
                }
                if self.blocks[dispatch].term.is_none() {
                    let mut all_targets = targets.clone();
                    if inspect.otherwise.is_none() {
                        all_targets.push(join);
                    }
                    if all_targets.is_empty() {
                        all_targets.push(join);
                    }
                    self.blocks[dispatch].term = Some(Term::Switch(all_targets));
                }
                self.select(join);
                if let Some(id) = borrow_id {
                    self.emit(Event::EndBorrow { id });
                    if let Some(position) = self
                        .scope_borrows
                        .iter()
                        .rposition(|(_, candidate)| *candidate == id)
                    {
                        self.scope_borrows.remove(position);
                    }
                }
                true
            }
            StatementKind::Attempt(attempt) => {
                self.visit_expr(&attempt.value, PlaceMode::Move, false);
                let success_ty = self
                    .typed
                    .type_of(attempt.value.id)
                    .cloned()
                    .map(|ty| match self.strip_views(&ty) {
                        Type::Result(success, _) => *success,
                        _ => Type::Error,
                    })
                    .unwrap_or(Type::Error);
                let success_local = attempt.binding.as_ref().map(|binding| {
                    let ty = self
                        .typed
                        .binding_types
                        .get(&binding.id)
                        .cloned()
                        .unwrap_or(success_ty.clone());
                    self.declare_local(
                        &binding.name,
                        ty,
                        false,
                        true,
                        false,
                        Some(binding.id),
                        binding.span,
                        false,
                    )
                });
                let success_block = self.new_block();
                let failure_block = self.new_block();
                let join = self.new_block();
                self.terminate(Term::Branch {
                    then_block: success_block,
                    else_block: failure_block,
                });
                self.select(success_block);
                if let Some(local) = success_local {
                    let span = attempt
                        .binding
                        .as_ref()
                        .map_or(attempt.value.span, |b| b.span);
                    self.emit(Event::Reinitialize {
                        place: PlaceKey {
                            local,
                            path: Vec::new(),
                        },
                        check_mutable: false,
                        span,
                    });
                }
                self.terminate(Term::Goto(join));
                self.select(failure_block);
                self.push_scope();
                let failure_ty = self
                    .typed
                    .type_of(attempt.value.id)
                    .cloned()
                    .map(|ty| match self.strip_views(&ty) {
                        Type::Result(_, failure) => *failure,
                        _ => Type::Error,
                    })
                    .unwrap_or(Type::Error);
                let handler_ty = self
                    .typed
                    .binding_types
                    .get(&attempt.handler.id)
                    .cloned()
                    .unwrap_or(failure_ty);
                self.declare_local(
                    &attempt.handler.name,
                    handler_ty,
                    true,
                    true,
                    false,
                    Some(attempt.handler.id),
                    attempt.handler.span,
                    true,
                );
                let handler_falls = self.lower_statements_no_scope(&attempt.otherwise);
                self.pop_scope_drop();
                if handler_falls {
                    self.terminate(Term::Goto(join));
                }
                self.select(join);
                true
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                self.lower_block_inline_scope(block)
            }
            StatementKind::StopRepeating | StatementKind::ContinueRepeating => {
                if let Some(context) = self.loops.last() {
                    let keep = context.scope_depth;
                    let target = if matches!(statement.kind, StatementKind::StopRepeating) {
                        context.break_block
                    } else {
                        context.continue_block
                    };
                    self.pop_scope_drop_early(keep);
                    self.terminate(Term::Goto(target));
                }
                false
            }
            StatementKind::Store(store) => {
                self.visit_expr(&store.value, PlaceMode::Move, false);
                self.visit_expr(&store.pointer, PlaceMode::Read, false);
                true
            }
            StatementKind::Expression(expression) => {
                self.visit_expr(expression, PlaceMode::Read, false);
                true
            }
        }
    }

    /// Lowers statements of a loop/attempt body whose scope was already pushed by the caller.
    fn lower_statements_no_scope(&mut self, block: &Block) -> bool {
        let mut falls = true;
        for statement in &block.statements {
            if !falls {
                break;
            }
            falls = self.lower_statement(statement);
        }
        falls
    }

    fn bind_pattern(&mut self, pattern: &Pattern, scrutinee_ty: &Type, moving: bool) {
        match &pattern.kind {
            PatternKind::Box(inner) | PatternKind::Some(inner) => {
                let inner_ty = match self.strip_views(scrutinee_ty) {
                    Type::Boxed(ty) | Type::Option(ty) => *ty,
                    _ => Type::Error,
                };
                self.bind_pattern(inner, &inner_ty, moving);
            }
            PatternKind::Success(inner) | PatternKind::Failure(inner) => {
                let inner_ty = match self.strip_views(scrutinee_ty) {
                    Type::Result(success, failure) => {
                        if matches!(pattern.kind, PatternKind::Success(_)) {
                            *success
                        } else {
                            *failure
                        }
                    }
                    _ => Type::Error,
                };
                self.bind_pattern(inner, &inner_ty, moving);
            }
            PatternKind::Constructor { name, arguments } => {
                let case_name = name
                    .segments
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or("");
                let choice = match self.strip_views(scrutinee_ty) {
                    Type::Named {
                        name: canonical,
                        arguments: type_args,
                    } => self.find_choice(&canonical).map(|choice| {
                        let substitutions: Vec<(String, Type)> = choice
                            .generics
                            .iter()
                            .map(|generic| generic.name.clone())
                            .zip(type_args.iter().cloned())
                            .collect();
                        (choice, substitutions)
                    }),
                    _ => None,
                };
                if let Some((choice, substitutions)) = choice {
                    if let Some(case) = choice.case(case_name) {
                        for (index, argument) in arguments.iter().enumerate() {
                            let field_ty = case
                                .fields
                                .get(index)
                                .map(|field| field.ty.substitute(&substitutions))
                                .unwrap_or(Type::Error);
                            self.bind_pattern(argument, &field_ty, moving);
                        }
                    }
                }
            }
            PatternKind::Identifier(identifier) => {
                let ty = self
                    .typed
                    .binding_types
                    .get(&identifier.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        let base = self.strip_views(scrutinee_ty);
                        if moving || self.is_copy(&base) {
                            base
                        } else {
                            Type::Borrowed(Box::new(base))
                        }
                    });
                let view = matches!(ty, Type::Borrowed(_) | Type::Changing(_));
                self.declare_local(
                    &identifier.name,
                    self.strip_views(&ty),
                    false,
                    moving && !view,
                    view,
                    Some(identifier.id),
                    identifier.span,
                    true,
                );
            }
            _ => {}
        }
    }

    fn find_choice(&self, canonical: &str) -> Option<sushi_hir::ChoiceInfo> {
        if let Some(found) = self
            .interface
            .choices
            .values()
            .find(|choice| choice.canonical == canonical)
        {
            return Some(found.clone());
        }
        for module in self.catalog.values() {
            if let Some(found) = module
                .choices
                .values()
                .find(|choice| choice.canonical == canonical)
            {
                return Some(found.clone());
            }
        }
        None
    }

    fn new_borrow(&mut self) -> u32 {
        let id = self.next_borrow;
        self.next_borrow += 1;
        id
    }

    fn resolve_place(&mut self, place: &Place) -> Option<PlaceRef> {
        match &place.kind {
            PlaceKind::Identifier(identifier) => {
                let local = self.lookup_name(&identifier.name)?;
                Some(PlaceRef {
                    key: PlaceKey {
                        local,
                        path: Vec::new(),
                    },
                    indexed: false,
                })
            }
            PlaceKind::This => {
                let local = self.lookup_name("this")?;
                Some(PlaceRef {
                    key: PlaceKey {
                        local,
                        path: Vec::new(),
                    },
                    indexed: false,
                })
            }
            PlaceKind::Field { base, field } => {
                let mut info = self.resolve_place(base)?;
                info.key.path.push(field.name.clone());
                Some(info)
            }
            PlaceKind::Index { base, index } => {
                self.visit_expr(index, PlaceMode::Read, false);
                let mut info = self.resolve_place(base)?;
                info.indexed = true;
                Some(info)
            }
            PlaceKind::Missing => None,
        }
    }

    fn resolve_place_expr(&mut self, expression: &Expression) -> Option<PlaceRef> {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => {
                let local = self.lookup_name(&identifier.name)?;
                Some(PlaceRef {
                    key: PlaceKey {
                        local,
                        path: Vec::new(),
                    },
                    indexed: false,
                })
            }
            ExpressionKind::This => {
                let local = self.lookup_name("this")?;
                Some(PlaceRef {
                    key: PlaceKey {
                        local,
                        path: Vec::new(),
                    },
                    indexed: false,
                })
            }
            ExpressionKind::Field { receiver, field } => {
                let mut info = self.resolve_place_expr(receiver)?;
                info.key.path.push(field.name.clone());
                Some(info)
            }
            ExpressionKind::Index { receiver, index } => {
                self.visit_expr(index, PlaceMode::Read, false);
                let mut info = self.resolve_place_expr(receiver)?;
                info.indexed = true;
                Some(info)
            }
            ExpressionKind::Parenthesized(inner) => self.resolve_place_expr(inner),
            _ => None,
        }
    }

    fn check_place_mutable(&mut self, place: &PlaceKey, span: sushi_source::Span) {
        if let Some(info) = self.locals.get(&place.local).cloned() {
            if info.view && matches!(info.ty, Type::Borrowed(_)) {
                self.error(
                    codes::MUTATE_IMMUTABLE,
                    format!("cannot mutate through immutable view `{}`", info.name),
                    span,
                    "immutable view",
                );
            } else if !info.mutable && !info.view {
                self.error(
                    codes::MUTATE_IMMUTABLE,
                    format!("place `{}` is immutable", info.name),
                    span,
                    "immutable place",
                );
            }
        }
    }

    fn visit_expr_borrow(&mut self, expression: &Expression, mutable: bool) -> Option<u32> {
        if let Some(place) = self.resolve_place_expr(expression) {
            if mutable {
                self.check_place_mutable(&place.key, expression.span);
            }
            let id = self.new_borrow();
            let span = expression.span;
            self.emit(Event::Borrow {
                id,
                place: place.key,
                mutable,
                span,
            });
            return Some(id);
        }
        self.visit_expr(expression, PlaceMode::Read, false);
        None
    }

    fn visit_expr(&mut self, expression: &Expression, mode: PlaceMode, _persistent: bool) {
        if let Some(place) = self.resolve_place_expr(expression) {
            let ty = self
                .typed
                .type_of(expression.id)
                .cloned()
                .unwrap_or(Type::Error);
            match mode {
                PlaceMode::Read => {
                    self.emit(Event::Read {
                        place: place.key,
                        span: expression.span,
                    });
                }
                PlaceMode::Move => {
                    let copy = self.is_copy(&ty);
                    self.emit(Event::Move {
                        place: place.key,
                        copy,
                        indexed: place.indexed,
                        span: expression.span,
                    });
                }
            }
            return;
        }
        match &expression.kind {
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::NullPointer { .. } => {}
            ExpressionKind::Parenthesized(inner) => self.visit_expr(inner, mode, _persistent),
            ExpressionKind::Unary { operand, .. } => {
                self.visit_expr(operand, PlaceMode::Read, false);
            }
            ExpressionKind::Binary { left, right, .. } => {
                self.visit_expr(left, PlaceMode::Read, false);
                self.visit_expr(right, PlaceMode::Read, false);
            }
            ExpressionKind::Convert { value, .. } | ExpressionKind::Load { value, .. } => {
                self.visit_expr(value, PlaceMode::Read, false);
            }
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.visit_expr(&entry.element, PlaceMode::Move, false);
                    if let Some(value) = &entry.value {
                        self.visit_expr(value, PlaceMode::Move, false);
                    }
                }
            }
            ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner) => {
                self.visit_expr(inner, PlaceMode::Move, false);
            }
            ExpressionKind::AddressOf(place) => {
                if let Some(place) = self.resolve_place(place) {
                    let id = self.new_borrow();
                    let span = place_span(expression);
                    self.emit(Event::Borrow {
                        id,
                        place: place.key.clone(),
                        mutable: false,
                        span,
                    });
                    self.emit(Event::EndBorrow { id });
                }
            }
            ExpressionKind::Closure(closure) => self.visit_closure(closure),
            ExpressionKind::Call { callee, arguments } => {
                let tokens = self.visit_call(expression, callee, arguments);
                for id in tokens.into_iter().rev() {
                    self.emit(Event::EndBorrow { id });
                }
            }
            ExpressionKind::Field { receiver, .. } | ExpressionKind::Index { receiver, .. } => {
                self.visit_expr(receiver, PlaceMode::Read, false);
                if let ExpressionKind::Index { index, .. } = &expression.kind {
                    self.visit_expr(index, PlaceMode::Read, false);
                }
            }
            ExpressionKind::Identifier(_) | ExpressionKind::This => {}
        }
    }

    fn visit_call(
        &mut self,
        expression: &Expression,
        callee: &Expression,
        arguments: &[Argument],
    ) -> Vec<u32> {
        let call = self.typed.calls.get(&expression.id).cloned();
        let mut temp_borrows = Vec::new();
        match call {
            Some(ResolvedCall::Function {
                canonical,
                type_arguments,
            }) => {
                let info = self.find_function(&canonical);
                let parameter_types: Vec<Type> = info
                    .as_ref()
                    .map(|info| {
                        let substitutions: Vec<(String, Type)> = info
                            .generics
                            .iter()
                            .map(|generic| generic.name.clone())
                            .zip(type_arguments.iter().cloned())
                            .collect();
                        info.parameters
                            .iter()
                            .map(|parameter| parameter.ty.substitute(&substitutions))
                            .collect()
                    })
                    .unwrap_or_default();
                for (index, argument) in arguments.iter().enumerate() {
                    let ty = parameter_types.get(index);
                    self.visit_argument(&argument.value, ty, &mut temp_borrows);
                }
            }
            Some(ResolvedCall::Method { name, receiver }) => {
                if let ExpressionKind::Field {
                    receiver: receiver_expr,
                    ..
                } = &callee.kind
                {
                    let receiver_mode = self.method_receiver_mode(&receiver, &name);
                    match receiver_mode {
                        ReceiverKind::Borrowed => {
                            if let Some(id) = self.visit_expr_borrow(receiver_expr, false) {
                                temp_borrows.push(id);
                            }
                        }
                        ReceiverKind::Changing => {
                            if let Some(id) = self.visit_expr_borrow(receiver_expr, true) {
                                temp_borrows.push(id);
                            }
                        }
                        ReceiverKind::Owning => {
                            self.visit_expr(receiver_expr, PlaceMode::Move, false);
                        }
                    }
                    let param_types = self.method_parameter_types(&receiver, &name);
                    for (index, argument) in arguments.iter().enumerate() {
                        self.visit_argument(
                            &argument.value,
                            param_types.get(index),
                            &mut temp_borrows,
                        );
                    }
                }
            }
            Some(ResolvedCall::Builtin { name }) => match name.as_str() {
                "clone" => {
                    if let Some(argument) = arguments.first() {
                        if let Some(id) = self.visit_expr_borrow(&argument.value, false) {
                            temp_borrows.push(id);
                        }
                    }
                }
                _ => {
                    for argument in arguments {
                        self.visit_expr(&argument.value, PlaceMode::Move, false);
                    }
                }
            },
            Some(ResolvedCall::FunctionValue) => {
                self.visit_expr(callee, PlaceMode::Read, false);
                let parameter_types = match self.typed.type_of(callee.id) {
                    Some(Type::Function { parameters, .. }) => parameters.clone(),
                    _ => Vec::new(),
                };
                for (index, argument) in arguments.iter().enumerate() {
                    self.visit_argument(
                        &argument.value,
                        parameter_types.get(index),
                        &mut temp_borrows,
                    );
                }
            }
            Some(ResolvedCall::Structure { .. }) | Some(ResolvedCall::ChoiceCase { .. }) | None => {
                for argument in arguments {
                    self.visit_expr(&argument.value, PlaceMode::Move, false);
                }
            }
        }
        temp_borrows
    }

    fn visit_borrow_result(&mut self, expression: &Expression) -> Vec<u32> {
        match &expression.kind {
            ExpressionKind::Call { callee, arguments } => {
                self.visit_call(expression, callee, arguments)
            }
            ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Parenthesized(inner) => self.visit_borrow_result(inner),
            _ => {
                self.visit_expr(expression, PlaceMode::Read, false);
                Vec::new()
            }
        }
    }

    fn visit_argument(
        &mut self,
        expression: &Expression,
        parameter_ty: Option<&Type>,
        temp_borrows: &mut Vec<u32>,
    ) {
        match parameter_ty {
            Some(Type::Borrowed(_)) => {
                if let Some(id) = self.visit_expr_borrow(expression, false) {
                    temp_borrows.push(id);
                }
            }
            Some(Type::Changing(_)) => {
                if let Some(id) = self.visit_expr_borrow(expression, true) {
                    temp_borrows.push(id);
                }
            }
            _ => self.visit_expr(expression, PlaceMode::Move, false),
        }
    }

    fn method_receiver_mode(&self, receiver: &Type, method: &str) -> ReceiverKind {
        if matches!(
            method,
            "push"
                | "pop"
                | "insert_at"
                | "remove_at"
                | "clear"
                | "insert"
                | "remove"
                | "receive"
                | "send"
                | "send_all"
                | "read_to_end"
                | "accept"
        ) {
            return ReceiverKind::Changing;
        }
        let base = self.strip_views(receiver);
        for implementation in &self.interface.implementations {
            if self.strip_views(&implementation.target) == base {
                if let Some(info) = implementation
                    .methods
                    .iter()
                    .find(|candidate| candidate.name == method)
                {
                    return info.receiver;
                }
            }
        }
        ReceiverKind::Borrowed
    }

    fn method_parameter_types(&self, receiver: &Type, method: &str) -> Vec<Type> {
        let base = self.strip_views(receiver);
        if let Type::List(element) = &base {
            return match method {
                "push" => vec![(**element).clone()],
                "insert_at" => vec![Type::WholeNumber, (**element).clone()],
                "remove_at" | "get" => vec![Type::WholeNumber],
                _ => Vec::new(),
            };
        }
        if let Type::Map(key, value) = &base {
            return match method {
                "insert" => vec![(**key).clone(), (**value).clone()],
                "get" | "contains" | "remove" => vec![Type::Borrowed(key.clone())],
                _ => Vec::new(),
            };
        }
        for implementation in &self.interface.implementations {
            if self.strip_views(&implementation.target) == base {
                if let Some(info) = implementation
                    .methods
                    .iter()
                    .find(|candidate| candidate.name == method)
                {
                    return info
                        .parameters
                        .iter()
                        .map(|parameter| parameter.ty.clone())
                        .collect();
                }
            }
        }
        Vec::new()
    }

    fn visit_closure(&mut self, closure: &ast::ClosureExpression) {
        let captures = self.closure_capture_names(closure);
        self.push_scope();
        for (name, span) in &captures {
            let Some(local) = self.lookup_name(name) else {
                continue;
            };
            let Some(info) = self.locals.get(&local).cloned() else {
                continue;
            };
            if info.view {
                self.error(
                    codes::INVALID_BORROW_ESCAPE,
                    format!("closure cannot capture borrowed view `{name}` by value"),
                    *span,
                    "borrowed view cannot escape into a closure",
                );
                continue;
            }
            let copy = info.copy;
            self.emit(Event::Move {
                place: PlaceKey {
                    local,
                    path: Vec::new(),
                },
                copy,
                indexed: false,
                span: *span,
            });
            // Declaration of a new capture binding inside the closure environment shadows the
            // outer local so the body does not touch the moved outer place.
            // `declare_local` inserts into the current scope/name map.
            self.declare_local(name, info.ty.clone(), false, true, false, None, *span, true);
        }
        for parameter in &closure.parameters {
            let ty = self
                .typed
                .binding_types
                .get(&parameter.name.id)
                .cloned()
                .unwrap_or(Type::Error);
            let view = matches!(ty, Type::Borrowed(_) | Type::Changing(_));
            let mutable = matches!(ty, Type::Changing(_));
            self.declare_local(
                &parameter.name.name,
                self.strip_views(&ty),
                mutable,
                !view,
                view,
                Some(parameter.name.id),
                parameter.span,
                true,
            );
        }
        match &closure.body {
            ClosureBody::Expression(expression) => {
                self.visit_expr(expression, PlaceMode::Read, false);
            }
            ClosureBody::Block(block) => {
                // Block closure bodies are validated by the AST ownership pass. Here we only
                // account for captured bindings so outer use-after-move diagnostics are precise.
                let _ = block;
            }
        }
        self.pop_scope_drop();
    }

    fn closure_capture_names(
        &self,
        closure: &ast::ClosureExpression,
    ) -> Vec<(String, sushi_source::Span)> {
        let mut bound = BTreeSet::new();
        for parameter in &closure.parameters {
            bound.insert(parameter.name.name.clone());
        }
        collect_bound_body(closure, &mut bound);
        let mut ordered = Vec::new();
        let mut seen = BTreeSet::new();
        match &closure.body {
            ClosureBody::Expression(expression) => {
                collect_refs_expr(expression, &bound, &mut seen, &mut ordered)
            }
            ClosureBody::Block(block) => collect_refs_block(block, &bound, &mut seen, &mut ordered),
        }
        ordered
    }

    fn dataflow(&mut self) {
        let count = self.blocks.len();
        let mut successors = vec![Vec::new(); count];
        for (index, block) in self.blocks.iter().enumerate() {
            match &block.term {
                Some(Term::Goto(target)) => successors[index].push(*target),
                Some(Term::Branch {
                    then_block,
                    else_block,
                }) => {
                    successors[index].push(*then_block);
                    successors[index].push(*else_block);
                }
                Some(Term::Switch(targets)) => successors[index].extend(targets.iter().copied()),
                Some(Term::Return) | None => {}
            }
        }
        let mut entry = vec![None::<FlowState>; count];
        let mut output = vec![None::<FlowState>; count];
        entry[0] = Some(FlowState::default());
        let mut queue = VecDeque::new();
        queue.push_back(0_usize);
        let mut steps = 0_usize;
        while let Some(block) = queue.pop_front() {
            steps += 1;
            if steps > 50_000 {
                break;
            }
            let Some(input) = entry[block].clone() else {
                continue;
            };
            let out = self.transfer(block, input);
            let changed = output[block].as_ref() != Some(&out);
            output[block] = Some(out.clone());
            if changed {
                for target in &successors[block] {
                    let merged = match &entry[*target] {
                        Some(existing) => merge_states(existing, &out),
                        None => out.clone(),
                    };
                    if entry[*target].as_ref() != Some(&merged) {
                        entry[*target] = Some(merged);
                        if !queue.contains(target) {
                            queue.push_back(*target);
                        }
                    }
                }
            }
        }
    }

    fn transfer(&mut self, block: usize, mut state: FlowState) -> FlowState {
        let events = self.blocks[block].events.clone();
        for event in events {
            self.apply_event(&mut state, event);
        }
        state
    }

    fn apply_event(&mut self, state: &mut FlowState, event: Event) {
        match event {
            Event::Declare { local, initialize } => {
                if let Some(info) = self.locals.get(&local).cloned() {
                    let bit = if initialize { INIT } else { UNINIT };
                    for path in &info.leaves {
                        state.leaves.insert(
                            PlaceKey {
                                local,
                                path: path.clone(),
                            },
                            bit,
                        );
                    }
                }
            }
            Event::Undefine { local } => {
                state.leaves.retain(|key, _| key.local != local);
                state
                    .borrows
                    .retain(|_, borrow| borrow.place.local != local);
            }
            Event::Read { place, span } => {
                self.apply_read(state, &place, span);
            }
            Event::Move {
                place,
                copy,
                indexed,
                span,
            } => {
                if copy {
                    self.apply_read(state, &place, span);
                    return;
                }
                if indexed {
                    self.error(
                        codes::INVALID_MOVE,
                        "cannot move a non-Copy value out of an indexed element".to_owned(),
                        span,
                        "use `clone` or a moving loop",
                    );
                    return;
                }
                let Some(local) = self.locals.get(&place.local).cloned() else {
                    return;
                };
                if local.view || !local.movable {
                    self.error(
                        codes::MOVE_OUT_OF_BORROW,
                        format!(
                            "cannot move out of borrowed or immutable place `{}`",
                            local.name
                        ),
                        span,
                        "value is not movable",
                    );
                    return;
                }
                let leaves = self.affected_leaves(place.local, &local, &place.path);
                if leaves.is_empty() {
                    return;
                }
                if let Some(borrow) = self.overlapping_borrow(state, &place) {
                    let earlier = borrow.span;
                    self.borrow_error(
                        format!("cannot move `{}` while it is borrowed", local.name),
                        span,
                        earlier,
                    );
                }
                let mut all_init = true;
                let mut saw_moved = false;
                let mut saw_dropped = false;
                for leaf in &leaves {
                    let current = state.leaves.get(leaf).copied().unwrap_or(INIT);
                    if current == INIT {
                        continue;
                    }
                    all_init = false;
                    saw_moved |= current & MOVED != 0;
                    saw_dropped |= current & DROPPED != 0;
                }
                if !all_init {
                    let code = if saw_moved {
                        codes::USE_AFTER_MOVE
                    } else if saw_dropped {
                        codes::USE_AFTER_DESTRUCTION
                    } else {
                        codes::USE_OF_UNINITIALIZED
                    };
                    self.error(
                        code,
                        format!(
                            "cannot move from `{}`: the value may have been moved, dropped or left uninitialized",
                            local.name
                        ),
                        span,
                        "value is not initialized on every path",
                    );
                }
                for leaf in leaves {
                    state.leaves.insert(leaf, MOVED);
                }
            }
            Event::Reinitialize {
                place,
                check_mutable,
                span,
            } => {
                if check_mutable {
                    self.check_place_mutable(&place, span);
                }
                let Some(local) = self.locals.get(&place.local).cloned() else {
                    return;
                };
                let leaves = self.affected_leaves(place.local, &local, &place.path);
                for leaf in leaves {
                    state.leaves.insert(leaf, INIT);
                }
            }
            Event::Drop { place, span } => {
                let Some(local) = self.locals.get(&place.local).cloned() else {
                    return;
                };
                if local.view || local.copy {
                    return;
                }
                if let Some(borrow) = self.overlapping_borrow(state, &place) {
                    let earlier = borrow.span;
                    self.borrow_error(
                        format!("cannot drop `{}` while it is borrowed", local.name),
                        span,
                        earlier,
                    );
                }
                let leaves = self.affected_leaves(place.local, &local, &place.path);
                for leaf in leaves {
                    let current = state.leaves.get(&leaf).copied().unwrap_or(UNINIT);
                    if current & INIT != 0 {
                        state.leaves.insert(leaf, DROPPED);
                    }
                }
            }
            Event::Borrow {
                id,
                place,
                mutable,
                span,
            } => {
                let Some(local) = self.locals.get(&place.local).cloned() else {
                    return;
                };
                if mutable {
                    self.check_place_mutable(&place, span);
                }
                if local.view {
                    // Reborrowing through a view does not borrow the outer owner again.
                    return;
                }
                let leaves = self.affected_leaves(place.local, &local, &place.path);
                let mut all_init = true;
                let mut saw_moved = false;
                let mut saw_dropped = false;
                for leaf in &leaves {
                    let current = state.leaves.get(leaf).copied().unwrap_or(INIT);
                    if current != INIT {
                        all_init = false;
                        saw_moved |= current & MOVED != 0;
                        saw_dropped |= current & DROPPED != 0;
                    }
                }
                if !all_init {
                    let code = if saw_moved {
                        codes::USE_AFTER_MOVE
                    } else if saw_dropped {
                        codes::USE_AFTER_DESTRUCTION
                    } else {
                        codes::USE_OF_UNINITIALIZED
                    };
                    self.error(
                        code,
                        format!(
                            "cannot borrow `{}` because it is not initialized on every path",
                            local.name
                        ),
                        span,
                        "value is unavailable",
                    );
                    return;
                }
                for borrow in state.borrows.values() {
                    if overlaps(&borrow.place, &place) && (mutable || borrow.mutable) {
                        let earlier = borrow.span;
                        self.borrow_error(
                            format!(
                                "cannot {}borrow `{}` while a conflicting borrow is live",
                                if mutable { "mutably " } else { "" },
                                local.name
                            ),
                            span,
                            earlier,
                        );
                        break;
                    }
                }
                state.borrows.insert(
                    id,
                    BorrowInfo {
                        place,
                        mutable,
                        span,
                    },
                );
            }
            Event::EndBorrow { id } => {
                state.borrows.remove(&id);
            }
        }
    }

    fn apply_read(&mut self, state: &mut FlowState, place: &PlaceKey, span: sushi_source::Span) {
        let Some(local) = self.locals.get(&place.local).cloned() else {
            return;
        };
        if local.view {
            return;
        }
        let leaves = self.affected_leaves(place.local, &local, &place.path);
        let mut all_init = true;
        let mut saw_moved = false;
        let mut saw_dropped = false;
        for leaf in &leaves {
            let current = state.leaves.get(leaf).copied().unwrap_or(INIT);
            if current != INIT {
                all_init = false;
                saw_moved |= current & MOVED != 0;
                saw_dropped |= current & DROPPED != 0;
            }
        }
        if !all_init {
            let code = if saw_moved {
                codes::USE_AFTER_MOVE
            } else if saw_dropped {
                codes::USE_AFTER_DESTRUCTION
            } else {
                codes::USE_OF_UNINITIALIZED
            };
            self.error(
                code,
                format!(
                    "place `{}` is not fully initialized here (moved, dropped, or conditionally initialized)",
                    local.name
                ),
                span,
                "use of unavailable value",
            );
        }
        if let Some(borrow) = overlapping_mutable_borrow(state, place) {
            let earlier = borrow.span;
            self.borrow_error(
                format!(
                    "cannot read `{}` while it is exclusively borrowed",
                    local.name
                ),
                span,
                earlier,
            );
        }
    }

    fn overlapping_borrow(&self, state: &FlowState, place: &PlaceKey) -> Option<BorrowInfo> {
        state
            .borrows
            .values()
            .find(|borrow| overlaps(&borrow.place, place))
            .cloned()
    }

    fn borrow_escape_valid(&self, local: LocalId) -> bool {
        let mut current = local;
        for _ in 0..32 {
            let Some(info) = self.locals.get(&current) else {
                return false;
            };
            if !info.view {
                return false;
            }
            match info.borrow_origin {
                Some(origin) => current = origin,
                None => return true,
            }
        }
        false
    }

    fn borrow_source_local(&mut self, expression: &Expression) -> Option<LocalId> {
        if let Some(place) = self.resolve_place_expr(expression) {
            return Some(place.key.local);
        }
        match &expression.kind {
            ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Parenthesized(inner) => self.borrow_source_local(inner),
            ExpressionKind::Field { receiver, .. } | ExpressionKind::Index { receiver, .. } => {
                self.borrow_source_local(receiver)
            }
            ExpressionKind::Call { callee, arguments } => {
                let call = self.typed.calls.get(&expression.id).cloned()?;
                match call {
                    ResolvedCall::Method { name, receiver } => {
                        if let ExpressionKind::Field {
                            receiver: receiver_expr,
                            ..
                        } = &callee.kind
                        {
                            if matches!(
                                self.method_receiver_mode(&receiver, &name),
                                ReceiverKind::Borrowed | ReceiverKind::Changing
                            ) {
                                return self.borrow_source_local(receiver_expr);
                            }
                            let parameter_types = self.method_parameter_types(&receiver, &name);
                            for (argument, parameter) in arguments.iter().zip(parameter_types) {
                                if type_contains_borrow(&parameter) {
                                    if let Some(local) = self.borrow_source_local(&argument.value) {
                                        return Some(local);
                                    }
                                }
                            }
                        }
                        None
                    }
                    ResolvedCall::Function {
                        canonical,
                        type_arguments,
                    } => {
                        let info = self.find_function(&canonical)?;
                        let substitutions: Vec<(String, Type)> = info
                            .generics
                            .iter()
                            .map(|generic| generic.name.clone())
                            .zip(type_arguments)
                            .collect();
                        for (argument, parameter) in arguments.iter().zip(&info.parameters) {
                            if type_contains_borrow(&parameter.ty.substitute(&substitutions)) {
                                if let Some(local) = self.borrow_source_local(&argument.value) {
                                    return Some(local);
                                }
                            }
                        }
                        None
                    }
                    ResolvedCall::FunctionValue => {
                        let Type::Function { parameters, .. } =
                            self.typed.type_of(callee.id)?.clone()
                        else {
                            return None;
                        };
                        for (argument, parameter) in arguments.iter().zip(parameters) {
                            if type_contains_borrow(&parameter) {
                                if let Some(local) = self.borrow_source_local(&argument.value) {
                                    return Some(local);
                                }
                            }
                        }
                        None
                    }
                    ResolvedCall::Builtin { .. }
                    | ResolvedCall::Structure { .. }
                    | ResolvedCall::ChoiceCase { .. } => None,
                }
            }
            _ => None,
        }
    }

    fn affected_leaves(
        &self,
        local_id: LocalId,
        local: &LocalInfo,
        path: &[String],
    ) -> Vec<PlaceKey> {
        local
            .leaves
            .iter()
            .filter(|leaf| leaf.len() >= path.len() && leaf.iter().zip(path).all(|(a, b)| a == b))
            .map(|leaf| PlaceKey {
                local: local_id,
                path: leaf.clone(),
            })
            .collect()
    }
}

fn overlaps(left: &PlaceKey, right: &PlaceKey) -> bool {
    if left.local != right.local {
        return false;
    }
    let common = left.path.len().min(right.path.len());
    left.path[..common] == right.path[..common]
}

fn overlapping_mutable_borrow<'a>(
    state: &'a FlowState,
    place: &PlaceKey,
) -> Option<&'a BorrowInfo> {
    state
        .borrows
        .values()
        .find(|borrow| borrow.mutable && overlaps(&borrow.place, place))
}

fn merge_states(left: &FlowState, right: &FlowState) -> FlowState {
    let mut leaves = BTreeMap::new();
    for (key, value) in &left.leaves {
        if let Some(other) = right.leaves.get(key) {
            leaves.insert(key.clone(), value | other);
        } else {
            leaves.insert(key.clone(), *value);
        }
    }
    for (key, value) in &right.leaves {
        if !left.leaves.contains_key(key) {
            leaves.insert(key.clone(), *value);
        }
    }
    let mut borrows = left.borrows.clone();
    for (id, borrow) in &right.borrows {
        borrows.entry(*id).or_insert_with(|| borrow.clone());
    }
    FlowState { leaves, borrows }
}

fn place_span(expression: &Expression) -> sushi_source::Span {
    expression.span
}

fn collect_pattern_bindings(pattern: &Pattern, bound: &mut BTreeSet<String>) {
    match &pattern.kind {
        PatternKind::Box(inner)
        | PatternKind::Some(inner)
        | PatternKind::Success(inner)
        | PatternKind::Failure(inner) => collect_pattern_bindings(inner, bound),
        PatternKind::Constructor { arguments, .. } => {
            for argument in arguments {
                collect_pattern_bindings(argument, bound);
            }
        }
        PatternKind::Identifier(identifier) => {
            bound.insert(identifier.name.clone());
        }
        _ => {}
    }
}

fn collect_bound_body(closure: &ast::ClosureExpression, bound: &mut BTreeSet<String>) {
    match &closure.body {
        ClosureBody::Expression(expression) => collect_bound_expr_public(expression, bound),
        ClosureBody::Block(block) => collect_bound_block_public(block, bound),
    }
}

fn collect_bound_expr_public(expression: &Expression, bound: &mut BTreeSet<String>) {
    match &expression.kind {
        ExpressionKind::Closure(closure) => {
            for parameter in &closure.parameters {
                bound.insert(parameter.name.name.clone());
            }
            collect_bound_body(closure, bound);
        }
        ExpressionKind::Parenthesized(inner)
        | ExpressionKind::Some(inner)
        | ExpressionKind::Success(inner)
        | ExpressionKind::Failure(inner)
        | ExpressionKind::Boxed(inner)
        | ExpressionKind::Unboxed(inner) => collect_bound_expr_public(inner, bound),
        ExpressionKind::Collection(entries) => {
            for entry in entries {
                collect_bound_expr_public(&entry.element, bound);
                if let Some(value) = &entry.value {
                    collect_bound_expr_public(value, bound);
                }
            }
        }
        ExpressionKind::Call { arguments, .. } => {
            for argument in arguments {
                collect_bound_expr_public(&argument.value, bound);
            }
        }
        ExpressionKind::Field { receiver, .. } | ExpressionKind::Index { receiver, .. } => {
            collect_bound_expr_public(receiver, bound);
            if let ExpressionKind::Index { index, .. } = &expression.kind {
                collect_bound_expr_public(index, bound);
            }
        }
        ExpressionKind::Unary { operand, .. } => collect_bound_expr_public(operand, bound),
        ExpressionKind::Binary { left, right, .. } => {
            collect_bound_expr_public(left, bound);
            collect_bound_expr_public(right, bound);
        }
        ExpressionKind::Load { value, .. } => collect_bound_expr_public(value, bound),
        ExpressionKind::Convert { value, .. } => collect_bound_expr_public(value, bound),
        _ => {}
    }
}

fn collect_bound_block_public(block: &Block, bound: &mut BTreeSet<String>) {
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                bound.insert(remember.name.name.clone());
                collect_bound_expr_public(&remember.value, bound);
            }
            StatementKind::Set(set) => collect_bound_expr_public(&set.value, bound),
            StatementKind::Show(expression) | StatementKind::Expression(expression) => {
                collect_bound_expr_public(expression, bound);
            }
            StatementKind::GiveBack(Some(expression)) => {
                collect_bound_expr_public(expression, bound);
            }
            StatementKind::When(when) => {
                for branch in &when.branches {
                    collect_bound_expr_public(&branch.condition, bound);
                    collect_bound_block_public(&branch.block, bound);
                }
                if let Some(otherwise) = &when.otherwise {
                    collect_bound_block_public(otherwise, bound);
                }
            }
            StatementKind::Repeat(repeat) => {
                match &repeat.clause {
                    RepeatClause::Range { variable, from, to } => {
                        bound.insert(variable.name.clone());
                        collect_bound_expr_public(from, bound);
                        collect_bound_expr_public(to, bound);
                    }
                    RepeatClause::ForEach {
                        variable,
                        collection,
                        ..
                    } => {
                        bound.insert(variable.name.clone());
                        collect_bound_expr_public(collection, bound);
                    }
                    RepeatClause::ForEachMap {
                        key,
                        value,
                        collection,
                        ..
                    } => {
                        bound.insert(key.name.clone());
                        bound.insert(value.name.clone());
                        collect_bound_expr_public(collection, bound);
                    }
                    RepeatClause::While { condition } => {
                        collect_bound_expr_public(condition, bound);
                    }
                }
                collect_bound_block_public(&repeat.body, bound);
            }
            StatementKind::Inspect(inspect) => {
                collect_bound_expr_public(&inspect.value, bound);
                for case in &inspect.cases {
                    collect_pattern_bindings(&case.pattern, bound);
                    if let Some(guard) = &case.guard {
                        collect_bound_expr_public(guard, bound);
                    }
                    collect_bound_block_public(&case.block, bound);
                }
                if let Some(otherwise) = &inspect.otherwise {
                    collect_bound_block_public(otherwise, bound);
                }
            }
            StatementKind::Attempt(attempt) => {
                collect_bound_expr_public(&attempt.value, bound);
                if let Some(binding) = &attempt.binding {
                    bound.insert(binding.name.clone());
                }
                bound.insert(attempt.handler.name.clone());
                collect_bound_block_public(&attempt.otherwise, bound);
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                collect_bound_block_public(block, bound);
            }
            StatementKind::Store(store) => {
                collect_bound_expr_public(&store.value, bound);
                collect_bound_expr_public(&store.pointer, bound);
            }
            _ => {}
        }
    }
}

fn note_ref(
    name: &str,
    span: sushi_source::Span,
    bound: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<(String, sushi_source::Span)>,
) {
    if !bound.contains(name) && seen.insert(name.to_owned()) {
        out.push((name.to_owned(), span));
    }
}

fn collect_refs_place(
    place: &Place,
    bound: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<(String, sushi_source::Span)>,
) {
    match &place.kind {
        PlaceKind::Identifier(identifier) => {
            note_ref(&identifier.name, identifier.span, bound, seen, out)
        }
        PlaceKind::This => note_ref("this", place.span, bound, seen, out),
        PlaceKind::Field { base, .. } => collect_refs_place(base, bound, seen, out),
        PlaceKind::Index { base, index } => {
            collect_refs_place(base, bound, seen, out);
            collect_refs_expr(index, bound, seen, out);
        }
        PlaceKind::Missing => {}
    }
}

fn collect_refs_expr(
    expression: &Expression,
    bound: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<(String, sushi_source::Span)>,
) {
    match &expression.kind {
        ExpressionKind::Identifier(identifier) => {
            note_ref(&identifier.name, identifier.span, bound, seen, out)
        }
        ExpressionKind::This => note_ref("this", expression.span, bound, seen, out),
        ExpressionKind::Parenthesized(inner)
        | ExpressionKind::Some(inner)
        | ExpressionKind::Success(inner)
        | ExpressionKind::Failure(inner)
        | ExpressionKind::Boxed(inner)
        | ExpressionKind::Unboxed(inner) => collect_refs_expr(inner, bound, seen, out),
        ExpressionKind::Collection(entries) => {
            for entry in entries {
                collect_refs_expr(&entry.element, bound, seen, out);
                if let Some(value) = &entry.value {
                    collect_refs_expr(value, bound, seen, out);
                }
            }
        }
        ExpressionKind::AddressOf(place) => collect_refs_place(place, bound, seen, out),
        ExpressionKind::Load { value, .. } | ExpressionKind::Convert { value, .. } => {
            collect_refs_expr(value, bound, seen, out);
        }
        ExpressionKind::Call { arguments, .. } => {
            for argument in arguments {
                collect_refs_expr(&argument.value, bound, seen, out);
            }
        }
        ExpressionKind::Field { receiver, .. } => match &receiver.kind {
            ExpressionKind::Identifier(identifier) => {
                note_ref(&identifier.name, identifier.span, bound, seen, out);
            }
            _ => collect_refs_expr(receiver, bound, seen, out),
        },
        ExpressionKind::Index { receiver, index } => {
            collect_refs_expr(receiver, bound, seen, out);
            collect_refs_expr(index, bound, seen, out);
        }
        ExpressionKind::Unary { operand, .. } => collect_refs_expr(operand, bound, seen, out),
        ExpressionKind::Binary { left, right, .. } => {
            collect_refs_expr(left, bound, seen, out);
            collect_refs_expr(right, bound, seen, out);
        }
        ExpressionKind::Closure(closure) => {
            let mut inner_bound = bound.clone();
            for parameter in &closure.parameters {
                inner_bound.insert(parameter.name.name.clone());
            }
            collect_bound_body(closure, &mut inner_bound);
            match &closure.body {
                ClosureBody::Expression(inner) => collect_refs_expr(inner, &inner_bound, seen, out),
                ClosureBody::Block(block) => collect_refs_block(block, &inner_bound, seen, out),
            }
        }
        _ => {}
    }
}

fn collect_refs_block(
    block: &Block,
    bound: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<(String, sushi_source::Span)>,
) {
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                collect_refs_expr(&remember.value, bound, seen, out)
            }
            StatementKind::Set(set) => {
                collect_refs_place(&set.target, bound, seen, out);
                collect_refs_expr(&set.value, bound, seen, out);
            }
            StatementKind::Show(expression) | StatementKind::Expression(expression) => {
                collect_refs_expr(expression, bound, seen, out);
            }
            StatementKind::GiveBack(Some(expression)) => {
                collect_refs_expr(expression, bound, seen, out)
            }
            StatementKind::When(when) => {
                for branch in &when.branches {
                    collect_refs_expr(&branch.condition, bound, seen, out);
                    collect_refs_block(&branch.block, bound, seen, out);
                }
                if let Some(otherwise) = &when.otherwise {
                    collect_refs_block(otherwise, bound, seen, out);
                }
            }
            StatementKind::Repeat(repeat) => {
                match &repeat.clause {
                    RepeatClause::Range { from, to, .. } => {
                        collect_refs_expr(from, bound, seen, out);
                        collect_refs_expr(to, bound, seen, out);
                    }
                    RepeatClause::ForEach { collection, .. } => {
                        collect_refs_expr(collection, bound, seen, out);
                    }
                    RepeatClause::ForEachMap { collection, .. } => {
                        collect_refs_expr(collection, bound, seen, out);
                    }
                    RepeatClause::While { condition } => {
                        collect_refs_expr(condition, bound, seen, out)
                    }
                }
                collect_refs_block(&repeat.body, bound, seen, out);
            }
            StatementKind::Inspect(inspect) => {
                collect_refs_expr(&inspect.value, bound, seen, out);
                for case in &inspect.cases {
                    if let Some(guard) = &case.guard {
                        collect_refs_expr(guard, bound, seen, out);
                    }
                    collect_refs_block(&case.block, bound, seen, out);
                }
                if let Some(otherwise) = &inspect.otherwise {
                    collect_refs_block(otherwise, bound, seen, out);
                }
            }
            StatementKind::Attempt(attempt) => {
                collect_refs_expr(&attempt.value, bound, seen, out);
                collect_refs_block(&attempt.otherwise, bound, seen, out);
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                collect_refs_block(block, bound, seen, out);
            }
            StatementKind::Store(store) => {
                collect_refs_expr(&store.value, bound, seen, out);
                collect_refs_expr(&store.pointer, bound, seen, out);
            }
            _ => {}
        }
    }
}

fn type_contains_borrow(ty: &Type) -> bool {
    match ty {
        Type::Borrowed(_) | Type::Changing(_) => true,
        Type::List(inner)
        | Type::Boxed(inner)
        | Type::Option(inner)
        | Type::Array(inner, _)
        | Type::Shared(inner)
        | Type::RawPointer(inner)
        | Type::Arena(inner)
        | Type::Handle(inner)
        | Type::Lock(inner)
        | Type::ChannelSender(inner)
        | Type::ChannelReceiver(inner)
        | Type::ChannelPair(inner)
        | Type::ThreadHandle(inner) => type_contains_borrow(inner),
        Type::Map(key, value) | Type::Result(key, value) => {
            type_contains_borrow(key) || type_contains_borrow(value)
        }
        Type::Function { parameters, result } => {
            parameters.iter().any(type_contains_borrow) || type_contains_borrow(result)
        }
        Type::Named { arguments, .. } => arguments.iter().any(type_contains_borrow),
        _ => false,
    }
}
