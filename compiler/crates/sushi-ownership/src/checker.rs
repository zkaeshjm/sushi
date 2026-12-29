//! Ownership, definite-initialization, borrow, region and Sendable analysis.

use std::collections::{BTreeMap, BTreeSet};

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_hir::Type;
use sushi_hir::interface::{ModuleInterface, ReceiverKind};
use sushi_syntax::ast::{
    self, Block, ClosureBody, ClosureExpression, Expression, ExpressionKind, NodeId, Pattern,
    PatternKind, Place, PlaceKind, RepeatClause, Statement, StatementKind,
};

use crate::{ClosureCaptureFact, OwnershipOutput};
use sushi_types::{
    CaptureOwnership, ClosureId, ResolvedCall, TypedProgram, VariableId, is_copy_type,
};

#[derive(Clone, Debug)]
struct OwnLocal {
    ty: Type,
    initialized: bool,
    moved_ever: bool,
    mutable: bool,
    movable: bool,
    region_depth: u32,
    imm_borrows: u32,
    mut_borrow: bool,
    temp_imm: u32,
    temp_mut: bool,
    moved_fields: BTreeSet<String>,
}

impl OwnLocal {
    fn has_imm(&self) -> bool {
        self.imm_borrows > 0 || self.temp_imm > 0
    }
    fn has_mut(&self) -> bool {
        self.mut_borrow || self.temp_mut
    }
    fn borrowed(&self) -> bool {
        self.has_imm() || self.has_mut()
    }
}

#[derive(Clone, Debug, Default)]
struct Scope {
    locals: BTreeMap<String, OwnLocal>,
}

#[derive(Clone, Debug)]
struct PlaceInfo {
    root: String,
    fields: Vec<String>,
    indexed: bool,
    span: sushi_source::Span,
}

struct Checker<'a> {
    interface: &'a ModuleInterface,
    catalog: BTreeMap<String, ModuleInterface>,
    prelude: ModuleInterface,
    typed: &'a TypedProgram,
    diagnostics: DiagnosticBag,
    closure_captures: BTreeMap<ClosureId, Vec<ClosureCaptureFact>>,
    scopes: Vec<Scope>,
    loop_depth: u32,
    region_depth: u32,
}

pub(crate) fn check(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> OwnershipOutput {
    let mut combined = catalog.clone();
    for (name, standard) in sushi_hir::standard_modules() {
        combined.entry(name).or_insert(standard);
    }
    let mut checker = Checker {
        interface,
        catalog: combined,
        prelude: sushi_hir::prelude_interface(),
        typed,
        diagnostics: DiagnosticBag::new(),
        closure_captures: BTreeMap::new(),
        scopes: Vec::new(),
        loop_depth: 0,
        region_depth: 0,
    };
    checker.check_module(module);
    let mut diagnostics = std::mem::take(&mut checker.diagnostics).into_vec();
    diagnostics.sort_by_key(|diagnostic| {
        (
            diagnostic.primary.span.file().raw(),
            diagnostic.primary.span.start(),
        )
    });
    let mut bag = DiagnosticBag::new();
    for diagnostic in diagnostics {
        bag.push(diagnostic);
    }
    OwnershipOutput {
        diagnostics: bag,
        closure_captures: checker.closure_captures,
    }
}

impl Checker<'_> {
    fn error(
        &mut self,
        code: sushi_diagnostics::DiagnosticCode,
        message: String,
        span: sushi_source::Span,
        label: &str,
    ) {
        self.diagnostics.push(Diagnostic::error(
            code,
            message,
            Label::new(span, label.to_owned()),
        ));
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn local(&self, name: &str) -> Option<&OwnLocal> {
        for scope in self.scopes.iter().rev() {
            if let Some(local) = scope.locals.get(name) {
                return Some(local);
            }
        }
        None
    }

    fn local_mut(&mut self, name: &str) -> Option<&mut OwnLocal> {
        for scope in self.scopes.iter_mut().rev() {
            if scope.locals.contains_key(name) {
                return scope.locals.get_mut(name);
            }
        }
        None
    }

    fn insert_local(&mut self, name: &str, local: OwnLocal) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.locals.insert(name.to_owned(), local);
        }
    }

    fn clear_temp_borrows(&mut self) {
        for scope in &mut self.scopes {
            for local in scope.locals.values_mut() {
                local.temp_imm = 0;
                local.temp_mut = false;
            }
        }
    }

    fn snapshot(&self) -> Vec<Scope> {
        self.scopes.clone()
    }

    fn merge_states(&mut self, base: &[Scope], states: &[Vec<Scope>]) {
        if states.is_empty() {
            self.scopes = base.to_vec();
            return;
        }
        let mut merged = base.to_vec();
        for (scope_index, scope) in merged.iter_mut().enumerate() {
            for (name, local) in &mut scope.locals {
                let mut all_initialized = true;
                let mut moved_ever = local.moved_ever;
                let mut moved_fields = local.moved_fields.clone();
                let mut present_all = true;
                for state in states {
                    let Some(other) = state
                        .get(scope_index)
                        .and_then(|scope| scope.locals.get(name))
                    else {
                        present_all = false;
                        continue;
                    };
                    all_initialized &= other.initialized;
                    moved_ever |= other.moved_ever;
                    moved_fields.extend(other.moved_fields.iter().cloned());
                }
                if present_all {
                    local.initialized = all_initialized;
                }
                local.moved_ever = moved_ever;
                local.moved_fields = moved_fields;
            }
        }
        self.scopes = merged;
    }

    fn check_module(&mut self, module: &ast::Module) {
        for declaration in &module.declarations {
            match &declaration.kind {
                ast::DeclarationKind::Function(function) => {
                    let info = self.interface.functions.get(&function.name.name).cloned();
                    if info.as_ref().is_some_and(|info| !info.generics.is_empty()) {
                        // Generic templates are checked per concrete instance.
                        continue;
                    }
                    self.push_scope();
                    for (index, ast_parameter) in function.parameters.iter().enumerate() {
                        let ty = info
                            .as_ref()
                            .and_then(|info| info.parameters.get(index))
                            .map(|parameter| parameter.ty.clone())
                            .unwrap_or(Type::Error);
                        let mutable = !matches!(ty, Type::Borrowed(_));
                        let movable = !matches!(ty, Type::Borrowed(_) | Type::Changing(_));
                        self.insert_local(
                            &ast_parameter.name.name,
                            OwnLocal {
                                ty,
                                initialized: true,
                                moved_ever: false,
                                mutable,
                                movable,
                                region_depth: 0,
                                imm_borrows: 0,
                                mut_borrow: false,
                                temp_imm: 0,
                                temp_mut: false,
                                moved_fields: BTreeSet::new(),
                            },
                        );
                    }
                    self.check_block(&function.body);
                    self.pop_scope();
                }
                ast::DeclarationKind::Implementation(implementation) => {
                    let info = self
                        .interface
                        .implementations
                        .iter()
                        .find(|candidate| candidate.span == declaration.span)
                        .cloned();
                    let target = info.as_ref().map(|info| info.target.clone());
                    for method in &implementation.methods {
                        let method_info = info.as_ref().and_then(|info| {
                            info.methods
                                .iter()
                                .find(|candidate| candidate.name == method.name.name)
                                .cloned()
                        });
                        self.push_scope();
                        let receiver_mode = method_info
                            .as_ref()
                            .map_or(ReceiverKind::Borrowed, |info| info.receiver);
                        if let Some(target) = &target {
                            let mutable = receiver_mode != ReceiverKind::Borrowed;
                            self.insert_local(
                                "this",
                                OwnLocal {
                                    ty: target.clone(),
                                    initialized: true,
                                    moved_ever: false,
                                    mutable,
                                    movable: receiver_mode == ReceiverKind::Owning,
                                    region_depth: 0,
                                    imm_borrows: 0,
                                    mut_borrow: false,
                                    temp_imm: 0,
                                    temp_mut: false,
                                    moved_fields: BTreeSet::new(),
                                },
                            );
                        }
                        if let Some(info) = &method_info {
                            for parameter in &info.parameters {
                                let mutable = !matches!(parameter.ty, Type::Borrowed(_));
                                let movable =
                                    !matches!(parameter.ty, Type::Borrowed(_) | Type::Changing(_));
                                self.insert_local(
                                    &parameter.name,
                                    OwnLocal {
                                        ty: parameter.ty.clone(),
                                        initialized: true,
                                        moved_ever: false,
                                        mutable,
                                        movable,
                                        region_depth: 0,
                                        imm_borrows: 0,
                                        mut_borrow: false,
                                        temp_imm: 0,
                                        temp_mut: false,
                                        moved_fields: BTreeSet::new(),
                                    },
                                );
                            }
                        }
                        self.check_block(&method.body);
                        self.pop_scope();
                    }
                }
                ast::DeclarationKind::Constant(constant) => {
                    self.read_expr(&constant.value);
                }
                _ => {}
            }
        }
    }

    fn check_block(&mut self, block: &Block) {
        self.push_scope();
        for statement in &block.statements {
            self.check_statement(statement);
        }
        self.pop_scope();
    }

    fn check_block_falls(&mut self, block: &Block) -> bool {
        self.push_scope();
        let mut falls = true;
        for statement in &block.statements {
            let statement_falls = self.check_statement(statement);
            falls = falls && statement_falls;
        }
        self.pop_scope();
        falls
    }

    fn check_statement(&mut self, statement: &Statement) -> bool {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                let declared = self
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
                if matches!(declared, Type::Borrowed(_)) {
                    self.borrow_imm_expr(&remember.value, true);
                } else if matches!(declared, Type::Changing(_)) {
                    self.borrow_mut_expr(&remember.value, true);
                } else {
                    self.move_expr(&remember.value);
                }
                let movable = !matches!(declared, Type::Borrowed(_) | Type::Changing(_));
                self.insert_local(
                    &remember.name.name,
                    OwnLocal {
                        ty: declared,
                        initialized: true,
                        moved_ever: false,
                        mutable: true,
                        movable,
                        region_depth: self.region_depth,
                        imm_borrows: 0,
                        mut_borrow: false,
                        temp_imm: 0,
                        temp_mut: false,
                        moved_fields: BTreeSet::new(),
                    },
                );
                true
            }
            StatementKind::Set(set) => {
                // Evaluate RHS first, then overwrite the target.
                self.move_expr(&set.value);
                self.check_place_target(&set.target);
                if let Some(info) = self.place_info_from_ast_place(&set.target) {
                    let value_ty = self
                        .typed
                        .type_of(set.value.id)
                        .cloned()
                        .unwrap_or(Type::Error);
                    if self.region_depth > 0 && !self.is_copy(&value_ty) {
                        let target_outer = self
                            .local(&info.root)
                            .is_some_and(|local| local.region_depth < self.region_depth);
                        if target_outer && self.expr_is_region_local(&set.value) {
                            self.error(
                                codes::REGION_ESCAPE,
                                "a scratch-region value cannot be stored into a place declared outside the region".to_owned(),
                                set.value.span,
                                "region-local value escapes",
                            );
                        }
                    }
                    if let Some(local) = self.local_mut(&info.root) {
                        local.initialized = true;
                        if info.fields.is_empty() {
                            local.moved_fields.clear();
                        } else {
                            for field in &info.fields {
                                local.moved_fields.remove(field);
                            }
                            local.moved_fields.retain(|field| {
                                !info.fields.iter().any(|outer| field.starts_with(outer))
                            });
                        }
                    }
                }
                true
            }
            StatementKind::Show(expression) => {
                self.borrow_imm_expr(expression, false);
                self.clear_temp_borrows();
                true
            }
            StatementKind::GiveBack(expression) => {
                if let Some(expression) = expression {
                    let view_place = self
                        .place_info(expression)
                        .and_then(|info| self.local(&info.root))
                        .is_some_and(|local| {
                            matches!(local.ty, Type::Borrowed(_) | Type::Changing(_))
                        });
                    if view_place {
                        self.read_expr(expression);
                    } else {
                        self.move_expr(expression);
                    }
                    if self.region_depth > 0 {
                        let ty = self
                            .typed
                            .type_of(expression.id)
                            .cloned()
                            .unwrap_or(Type::Error);
                        if !self.is_copy(&ty) && self.expr_is_region_local(expression) {
                            self.error(
                                codes::REGION_ESCAPE,
                                "a scratch-region value cannot be given back from the region"
                                    .to_owned(),
                                expression.span,
                                "region-local value escapes",
                            );
                        }
                    }
                }
                false
            }
            StatementKind::When(when) => {
                let base = self.snapshot();
                let mut falling_states = Vec::new();
                for branch in &when.branches {
                    self.scopes = base.clone();
                    self.read_expr(&branch.condition);
                    if self.check_block_falls(&branch.block) {
                        falling_states.push(self.snapshot());
                    }
                }
                if let Some(otherwise) = &when.otherwise {
                    self.scopes = base.clone();
                    if self.check_block_falls(otherwise) {
                        falling_states.push(self.snapshot());
                    }
                } else {
                    falling_states.push(base.clone());
                }
                let falls = !falling_states.is_empty();
                self.merge_states(&base, &falling_states);
                falls
            }
            StatementKind::Repeat(repeat) => {
                let base = self.snapshot();
                self.push_scope();
                match &repeat.clause {
                    RepeatClause::Range { variable, from, to } => {
                        self.read_expr(from);
                        self.read_expr(to);
                        let ty = self
                            .typed
                            .binding_types
                            .get(&variable.id)
                            .cloned()
                            .unwrap_or(Type::WholeNumber);
                        self.insert_local(
                            &variable.name,
                            OwnLocal {
                                ty,
                                initialized: true,
                                moved_ever: false,
                                mutable: false,
                                movable: false,
                                region_depth: self.region_depth,
                                imm_borrows: 0,
                                mut_borrow: false,
                                temp_imm: 0,
                                temp_mut: false,
                                moved_fields: BTreeSet::new(),
                            },
                        );
                    }
                    RepeatClause::ForEach {
                        changing,
                        variable,
                        moving,
                        collection,
                    } => {
                        if *moving {
                            self.move_expr(collection);
                        } else if *changing {
                            self.borrow_mut_expr(collection, true);
                        } else {
                            self.borrow_imm_expr(collection, true);
                        }
                        let ty = self
                            .typed
                            .binding_types
                            .get(&variable.id)
                            .cloned()
                            .unwrap_or(Type::Error);
                        let mutable = *changing;
                        let movable = *moving && !*changing;
                        self.insert_local(
                            &variable.name,
                            OwnLocal {
                                ty,
                                initialized: true,
                                moved_ever: false,
                                mutable,
                                movable,
                                region_depth: self.region_depth,
                                imm_borrows: 0,
                                mut_borrow: false,
                                temp_imm: 0,
                                temp_mut: false,
                                moved_fields: BTreeSet::new(),
                            },
                        );
                    }
                    RepeatClause::ForEachMap {
                        key,
                        changing_value,
                        value,
                        moving,
                        collection,
                    } => {
                        if *moving {
                            self.move_expr(collection);
                        } else if *changing_value {
                            self.borrow_mut_expr(collection, true);
                        } else {
                            self.borrow_imm_expr(collection, true);
                        }
                        let key_ty = self
                            .typed
                            .binding_types
                            .get(&key.id)
                            .cloned()
                            .unwrap_or(Type::Error);
                        let value_ty = self
                            .typed
                            .binding_types
                            .get(&value.id)
                            .cloned()
                            .unwrap_or(Type::Error);
                        self.insert_local(
                            &key.name,
                            OwnLocal {
                                ty: key_ty,
                                initialized: true,
                                moved_ever: false,
                                mutable: false,
                                movable: false,
                                region_depth: self.region_depth,
                                imm_borrows: 0,
                                mut_borrow: false,
                                temp_imm: 0,
                                temp_mut: false,
                                moved_fields: BTreeSet::new(),
                            },
                        );
                        self.insert_local(
                            &value.name,
                            OwnLocal {
                                ty: value_ty,
                                initialized: true,
                                moved_ever: false,
                                mutable: *changing_value,
                                movable: *moving && !*changing_value,
                                region_depth: self.region_depth,
                                imm_borrows: 0,
                                mut_borrow: false,
                                temp_imm: 0,
                                temp_mut: false,
                                moved_fields: BTreeSet::new(),
                            },
                        );
                    }
                    RepeatClause::While { condition } => {
                        self.read_expr(condition);
                    }
                }
                let body_start = self.snapshot();
                self.loop_depth += 1;
                self.check_block(&repeat.body);
                self.loop_depth -= 1;
                let body_end = self.snapshot();
                self.pop_scope();
                let outer_len = base.len();
                let mut start_outer = body_start;
                start_outer.truncate(outer_len);
                let mut end_outer = body_end;
                end_outer.truncate(outer_len);
                let merged_states = vec![start_outer, end_outer];
                let outer_base = base.clone();
                self.merge_states(&outer_base, &merged_states);
                true
            }
            StatementKind::Inspect(inspect) => {
                let base = self.snapshot();
                let borrow_root = if inspect.moving {
                    self.move_expr(&inspect.value);
                    None
                } else {
                    self.borrow_imm_expr(&inspect.value, true)
                };
                let case_base = self.snapshot();
                let mut falling_states = Vec::new();
                for case in &inspect.cases {
                    self.scopes = case_base.clone();
                    self.push_scope();
                    self.bind_pattern(&case.pattern, inspect.moving);
                    if let Some(guard) = &case.guard {
                        self.check_guard_read_only(guard, &case.pattern);
                    }
                    if self.check_block_falls(&case.block) {
                        self.pop_scope();
                        falling_states.push(self.snapshot());
                    } else {
                        self.pop_scope();
                    }
                }
                if let Some(otherwise) = &inspect.otherwise {
                    self.scopes = case_base.clone();
                    if self.check_block_falls(otherwise) {
                        falling_states.push(self.snapshot());
                    }
                } else {
                    falling_states.push(case_base.clone());
                }
                let falls = !falling_states.is_empty();
                self.merge_states(&case_base, &falling_states);
                if let Some(root) = borrow_root {
                    if let Some(local) = self.local_mut(&root) {
                        local.imm_borrows = local.imm_borrows.saturating_sub(1);
                    }
                }
                let _ = base;
                falls
            }
            StatementKind::Attempt(attempt) => {
                let base = self.snapshot();
                self.move_expr(&attempt.value);
                let success_state = self.snapshot();
                // Failure handler.
                self.scopes = base.clone();
                self.push_scope();
                let handler_ty = self
                    .typed
                    .binding_types
                    .get(&attempt.handler.id)
                    .cloned()
                    .unwrap_or(Type::Error);
                self.insert_local(
                    &attempt.handler.name,
                    OwnLocal {
                        ty: handler_ty,
                        initialized: true,
                        moved_ever: false,
                        mutable: true,
                        movable: true,
                        region_depth: self.region_depth,
                        imm_borrows: 0,
                        mut_borrow: false,
                        temp_imm: 0,
                        temp_mut: false,
                        moved_fields: BTreeSet::new(),
                    },
                );
                let handler_falls = self.check_block_falls(&attempt.otherwise);
                self.pop_scope();
                let handler_state = self.snapshot();
                if handler_falls {
                    self.merge_states(&base, &[success_state.clone(), handler_state]);
                } else {
                    self.scopes = success_state.clone();
                }
                if let Some(binding) = &attempt.binding {
                    let ty = self
                        .typed
                        .binding_types
                        .get(&binding.id)
                        .cloned()
                        .unwrap_or(Type::Error);
                    self.insert_local(
                        &binding.name,
                        OwnLocal {
                            ty: ty.clone(),
                            initialized: !handler_falls,
                            moved_ever: false,
                            mutable: false,
                            movable: !matches!(ty, Type::Borrowed(_) | Type::Changing(_)),
                            region_depth: self.region_depth,
                            imm_borrows: 0,
                            mut_borrow: false,
                            temp_imm: 0,
                            temp_mut: false,
                            moved_fields: BTreeSet::new(),
                        },
                    );
                }
                true
            }
            StatementKind::WithinScratch(block) => {
                self.region_depth += 1;
                self.check_block(block);
                self.region_depth -= 1;
                true
            }
            StatementKind::Unsafe(block) => {
                self.check_block(block);
                true
            }
            StatementKind::StopRepeating | StatementKind::ContinueRepeating => {
                if self.loop_depth == 0 {
                    self.error(
                        codes::LOOP_CONTROL_OUTSIDE_LOOP,
                        "loop control statement used outside a loop".to_owned(),
                        statement.span,
                        "not inside a loop",
                    );
                }
                false
            }
            StatementKind::Store(store) => {
                self.move_expr(&store.value);
                self.read_expr(&store.pointer);
                true
            }
            StatementKind::Expression(expression) => {
                self.move_expr(expression);
                true
            }
        }
    }

    fn check_guard_read_only(&mut self, guard: &Expression, pattern: &Pattern) {
        let mut names = BTreeSet::new();
        Self::collect_pattern_names(pattern, &mut names);
        let mut previous = Vec::new();
        for name in names {
            if let Some(local) = self.local_mut(&name) {
                previous.push((name, local.movable));
                local.movable = false;
            }
        }
        self.read_expr(guard);
        for (name, movable) in previous {
            if let Some(local) = self.local_mut(&name) {
                local.movable = movable;
            }
        }
    }

    fn collect_pattern_names(pattern: &Pattern, names: &mut BTreeSet<String>) {
        match &pattern.kind {
            PatternKind::Box(inner)
            | PatternKind::Some(inner)
            | PatternKind::Success(inner)
            | PatternKind::Failure(inner) => Self::collect_pattern_names(inner, names),
            PatternKind::Constructor { arguments, .. } => {
                for argument in arguments {
                    Self::collect_pattern_names(argument, names);
                }
            }
            PatternKind::Identifier(identifier) => {
                names.insert(identifier.name.clone());
            }
            _ => {}
        }
    }

    fn bind_pattern(&mut self, pattern: &Pattern, moving: bool) {
        match &pattern.kind {
            PatternKind::Box(inner)
            | PatternKind::Some(inner)
            | PatternKind::Success(inner)
            | PatternKind::Failure(inner) => self.bind_pattern(inner, moving),
            PatternKind::Constructor { arguments, .. } => {
                for argument in arguments {
                    self.bind_pattern(argument, moving);
                }
            }
            PatternKind::Identifier(identifier) => {
                let ty = self
                    .typed
                    .binding_types
                    .get(&identifier.id)
                    .cloned()
                    .unwrap_or(Type::Error);
                let movable = moving && !matches!(ty, Type::Borrowed(_) | Type::Changing(_));
                self.insert_local(
                    &identifier.name,
                    OwnLocal {
                        ty,
                        initialized: true,
                        moved_ever: false,
                        mutable: false,
                        movable,
                        region_depth: self.region_depth,
                        imm_borrows: 0,
                        mut_borrow: false,
                        temp_imm: 0,
                        temp_mut: false,
                        moved_fields: BTreeSet::new(),
                    },
                );
            }
            _ => {}
        }
    }

    fn check_place_target(&mut self, place: &Place) {
        let info = self.place_info_from_ast_place(place);
        // Evaluate index expressions in the target.
        self.check_ast_place_indices(place);
        if let Some(info) = info {
            let Some(local) = self.local(&info.root).cloned() else {
                return;
            };
            if !local.mutable || matches!(local.ty, Type::Borrowed(_)) {
                self.error(
                    codes::MUTATE_IMMUTABLE,
                    format!("cannot write to immutable place `{}`", info.root),
                    info.span,
                    "immutable place",
                );
                return;
            }
            if local.borrowed() {
                self.error(
                    codes::BORROW_CONFLICT,
                    format!("cannot write to `{}` while it is borrowed", info.root),
                    info.span,
                    "active borrow conflicts with assignment",
                );
            }
        }
    }

    fn place_info_from_ast_place(&self, place: &Place) -> Option<PlaceInfo> {
        match &place.kind {
            PlaceKind::This => {
                self.local("this")?;
                Some(PlaceInfo {
                    root: "this".to_owned(),
                    fields: Vec::new(),
                    indexed: false,
                    span: place.span,
                })
            }
            PlaceKind::Identifier(identifier) => {
                self.local(&identifier.name)?;
                Some(PlaceInfo {
                    root: identifier.name.clone(),
                    fields: Vec::new(),
                    indexed: false,
                    span: identifier.span,
                })
            }
            PlaceKind::Field { base, field } => {
                let mut info = self.place_info_from_ast_place(base)?;
                info.fields.push(field.name.clone());
                Some(info)
            }
            PlaceKind::Index { base, .. } => {
                let mut info = self.place_info_from_ast_place(base)?;
                info.indexed = true;
                Some(info)
            }
            PlaceKind::Missing => None,
        }
    }

    fn check_ast_place_indices(&mut self, place: &Place) {
        match &place.kind {
            PlaceKind::Index { base, index } => {
                self.check_ast_place_indices(base);
                self.read_expr(index);
            }
            PlaceKind::Field { base, .. } => self.check_ast_place_indices(base),
            _ => {}
        }
    }

    fn place_info(&self, expression: &Expression) -> Option<PlaceInfo> {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => {
                self.local(&identifier.name)?;
                Some(PlaceInfo {
                    root: identifier.name.clone(),
                    fields: Vec::new(),
                    indexed: false,
                    span: identifier.span,
                })
            }
            ExpressionKind::This => {
                self.local("this")?;
                Some(PlaceInfo {
                    root: "this".to_owned(),
                    fields: Vec::new(),
                    indexed: false,
                    span: expression.span,
                })
            }
            ExpressionKind::Field { receiver, field } => {
                let mut info = self.place_info(receiver)?;
                info.fields.push(field.name.clone());
                Some(info)
            }
            ExpressionKind::Index { receiver, .. } => {
                let mut info = self.place_info(receiver)?;
                info.indexed = true;
                Some(info)
            }
            ExpressionKind::Parenthesized(inner) => self.place_info(inner),
            _ => None,
        }
    }

    fn check_expression_indices(&mut self, expression: &Expression) {
        match &expression.kind {
            ExpressionKind::Index { receiver, index } => {
                self.check_expression_indices(receiver);
                self.read_expr(index);
            }
            ExpressionKind::Field { receiver, .. } => self.check_expression_indices(receiver),
            ExpressionKind::Parenthesized(inner) => self.check_expression_indices(inner),
            _ => {}
        }
    }

    fn read_place(&mut self, info: &PlaceInfo, access: ReadAccess) -> Option<String> {
        let local = self.local(&info.root).cloned()?;
        if !local.initialized {
            if local.moved_ever {
                self.error(
                    codes::USE_AFTER_MOVE,
                    format!("place `{}` was already moved", info.root),
                    info.span,
                    "used after move",
                );
            } else {
                self.error(
                    codes::USE_OF_UNINITIALIZED,
                    format!("place `{}` may be uninitialized here", info.root),
                    info.span,
                    "use of uninitialized place",
                );
            }
            return Some(info.root.clone());
        }
        if info.fields.is_empty() && !local.moved_fields.is_empty() {
            self.error(
                codes::USE_AFTER_MOVE,
                format!("place `{}` is partially moved", info.root),
                info.span,
                "partially moved aggregate used as a whole",
            );
            return Some(info.root.clone());
        }
        if let Some(moved) = info
            .fields
            .iter()
            .find(|field| local.moved_fields.contains(*field))
        {
            self.error(
                codes::USE_AFTER_MOVE,
                format!("field `{moved}` of `{}` was moved", info.root),
                info.span,
                "used after move",
            );
            return Some(info.root.clone());
        }
        match access {
            ReadAccess::Read => {
                if local.has_mut() {
                    self.error(
                        codes::BORROW_CONFLICT,
                        format!("place `{}` is exclusively borrowed", info.root),
                        info.span,
                        "conflicts with active changing borrow",
                    );
                }
            }
            ReadAccess::BorrowImm { persistent } => {
                if local.has_mut() {
                    self.error(
                        codes::BORROW_CONFLICT,
                        format!(
                            "cannot immutably borrow `{}` while it is exclusively borrowed",
                            info.root
                        ),
                        info.span,
                        "borrow conflict",
                    );
                } else if persistent {
                    if let Some(local) = self.local_mut(&info.root) {
                        local.imm_borrows += 1;
                    }
                } else if let Some(local) = self.local_mut(&info.root) {
                    local.temp_imm += 1;
                }
            }
            ReadAccess::BorrowMut { persistent } => {
                if !local.mutable || matches!(local.ty, Type::Borrowed(_)) {
                    self.error(
                        codes::MUTATE_IMMUTABLE,
                        format!("cannot mutably borrow immutable place `{}`", info.root),
                        info.span,
                        "immutable place",
                    );
                } else if local.borrowed() {
                    self.error(
                        codes::BORROW_CONFLICT,
                        format!(
                            "cannot mutably borrow `{}` while it is already borrowed",
                            info.root
                        ),
                        info.span,
                        "borrow conflict",
                    );
                } else if persistent {
                    if let Some(local) = self.local_mut(&info.root) {
                        local.mut_borrow = true;
                    }
                } else if let Some(local) = self.local_mut(&info.root) {
                    local.temp_mut = true;
                }
            }
        }
        Some(info.root.clone())
    }

    fn move_place(&mut self, info: &PlaceInfo, projected_ty: &Type) {
        let Some(local) = self.local(&info.root).cloned() else {
            return;
        };
        if self.is_copy(projected_ty) {
            let _ = self.read_place(info, ReadAccess::Read);
            return;
        }
        if !local.initialized {
            if local.moved_ever {
                self.error(
                    codes::USE_AFTER_MOVE,
                    format!("place `{}` was already moved", info.root),
                    info.span,
                    "used after move",
                );
            } else {
                self.error(
                    codes::USE_OF_UNINITIALIZED,
                    format!("place `{}` may be uninitialized here", info.root),
                    info.span,
                    "use of uninitialized place",
                );
            }
            return;
        }
        if info.indexed {
            self.error(
                codes::INVALID_MOVE,
                "cannot move a non-Copy value out of an indexed element".to_owned(),
                info.span,
                "use `clone` or remove/move operations",
            );
            return;
        }
        if matches!(local.ty, Type::Borrowed(_) | Type::Changing(_)) || !local.movable {
            self.error(
                codes::MOVE_OUT_OF_BORROW,
                format!(
                    "cannot move out of borrowed or immutable place `{}`",
                    info.root
                ),
                info.span,
                "value is not movable",
            );
            return;
        }
        if local.borrowed() {
            self.error(
                codes::BORROW_CONFLICT,
                format!("cannot move `{}` while it is borrowed", info.root),
                info.span,
                "borrow conflict",
            );
            return;
        }
        if !info.fields.is_empty() {
            if matches!(local.ty, Type::Boxed(_) | Type::Shared(_)) {
                self.error(
                    codes::INVALID_MOVE,
                    "cannot move a field out of a box or shared value".to_owned(),
                    info.span,
                    "open the box with `unbox` or a moving pattern first",
                );
                return;
            }
            let field = info.fields.last().cloned().unwrap_or_default();
            if let Some(local) = self.local_mut(&info.root) {
                local.moved_fields.insert(field);
            }
            return;
        }
        if let Some(local) = self.local_mut(&info.root) {
            local.initialized = false;
            local.moved_ever = true;
        }
    }

    fn read_expr(&mut self, expression: &Expression) {
        if let Some(info) = self.place_info(expression) {
            self.check_expression_indices(expression);
            let _ = self.read_place(&info, ReadAccess::Read);
            return;
        }
        match &expression.kind {
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::This
            | ExpressionKind::Identifier(_)
            | ExpressionKind::NullPointer { .. } => {}
            ExpressionKind::Parenthesized(inner) => self.read_expr(inner),
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.move_expr(&entry.element);
                    if let Some(value) = &entry.value {
                        self.move_expr(value);
                    }
                }
            }
            ExpressionKind::Closure(closure) => self.check_closure(closure, expression.id),
            ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner) => self.move_expr(inner),
            ExpressionKind::AddressOf(place) => {
                self.check_ast_place_indices(place);
                if let Some(info) = self.place_info_from_ast_place(place) {
                    if let Some(local) = self.local(&info.root).cloned() {
                        if !local.initialized {
                            self.error(
                                codes::USE_OF_UNINITIALIZED,
                                format!(
                                    "cannot take the address of uninitialized place `{}`",
                                    info.root
                                ),
                                place.span,
                                "uninitialized place",
                            );
                        }
                    }
                }
            }
            ExpressionKind::Load { value, .. } => self.read_expr(value),
            ExpressionKind::Convert { value, .. } => self.read_expr(value),
            ExpressionKind::Call { callee, arguments } => {
                self.check_call(expression, callee, arguments);
            }
            ExpressionKind::Field { receiver, .. } | ExpressionKind::Index { receiver, .. } => {
                self.read_expr(receiver);
                if let ExpressionKind::Index { index, .. } = &expression.kind {
                    self.read_expr(index);
                }
            }
            ExpressionKind::Unary { operand, .. } => self.read_expr(operand),
            ExpressionKind::Binary { left, right, .. } => {
                self.read_expr(left);
                self.read_expr(right);
            }
        }
    }

    fn move_expr(&mut self, expression: &Expression) {
        if let Some(info) = self.place_info(expression) {
            self.check_expression_indices(expression);
            let projected = self
                .typed
                .type_of(expression.id)
                .cloned()
                .unwrap_or(Type::Error);
            self.move_place(&info, &projected);
            return;
        }
        self.read_expr(expression);
    }

    fn borrow_imm_expr(&mut self, expression: &Expression, persistent: bool) -> Option<String> {
        if let Some(info) = self.place_info(expression) {
            self.check_expression_indices(expression);
            return self.read_place(&info, ReadAccess::BorrowImm { persistent });
        }
        self.read_expr(expression);
        None
    }

    fn borrow_mut_expr(&mut self, expression: &Expression, persistent: bool) -> Option<String> {
        if let Some(info) = self.place_info(expression) {
            self.check_expression_indices(expression);
            return self.read_place(&info, ReadAccess::BorrowMut { persistent });
        }
        self.read_expr(expression);
        None
    }

    fn check_call(
        &mut self,
        call_expr: &Expression,
        callee: &Expression,
        arguments: &[ast::Argument],
    ) {
        // Concurrency boundaries.
        if let Some(ResolvedCall::Function {
            canonical,
            type_arguments,
        }) = self.typed.calls.get(&call_expr.id).cloned()
        {
            if canonical == "threads.start" {
                if let Some(first) = type_arguments.first() {
                    if !self.type_is_sendable(first) {
                        self.error(
                            codes::NOT_SENDABLE,
                            format!("thread result type `{first}` is not Sendable"),
                            call_expr.span,
                            "not Sendable",
                        );
                    }
                }
                if let Some(first) = arguments.first() {
                    if let ExpressionKind::Closure(closure) = &first.value.kind {
                        let captures = self.closure_captures(closure);
                        for (name, span) in captures {
                            if let Some(local) = self.local(&name).cloned() {
                                if !self.type_is_sendable(&local.ty) {
                                    self.error(
                                        codes::NOT_SENDABLE,
                                        format!(
                                            "closure capture `{name}` of type `{}` is not Sendable",
                                            local.ty
                                        ),
                                        span,
                                        "capture is not Sendable",
                                    );
                                }
                            }
                        }
                    }
                }
            }
            if canonical == "channels.new_channel" {
                if let Some(first) = type_arguments.first() {
                    if !self.type_is_sendable(first) {
                        self.error(
                            codes::NOT_SENDABLE,
                            format!("channel message type `{first}` is not Sendable"),
                            call_expr.span,
                            "not Sendable",
                        );
                    }
                }
            }
        }
        self.clear_temp_borrows();
        let call = self.typed.calls.get(&call_expr.id).cloned();
        match call {
            Some(ResolvedCall::Function {
                canonical,
                type_arguments,
            }) => {
                let info = self.find_function(&canonical);
                if let Some(info) = info {
                    let substitutions: Vec<(String, Type)> = info
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(type_arguments.iter().cloned())
                        .collect();
                    for (index, argument) in arguments.iter().enumerate() {
                        if let Some(parameter) = info.parameters.get(index) {
                            let ty = parameter.ty.substitute(&substitutions);
                            match &ty {
                                Type::Borrowed(_) => {
                                    self.borrow_imm_expr(&argument.value, false);
                                }
                                Type::Changing(_) => {
                                    self.borrow_mut_expr(&argument.value, false);
                                }
                                _ => self.move_expr(&argument.value),
                            }
                        } else {
                            self.move_expr(&argument.value);
                        }
                    }
                } else {
                    for argument in arguments {
                        self.move_expr(&argument.value);
                    }
                }
            }
            Some(ResolvedCall::Method { name, receiver }) => {
                if let ExpressionKind::Field {
                    receiver: receiver_expr,
                    ..
                } = &callee.kind
                {
                    let context = self.method_receiver_context(&name, &receiver);
                    match context {
                        ReceiverKind::Borrowed => {
                            self.borrow_imm_expr(receiver_expr, false);
                        }
                        ReceiverKind::Changing => {
                            self.borrow_mut_expr(receiver_expr, false);
                        }
                        ReceiverKind::Owning => self.move_expr(receiver_expr),
                    }
                    let parameter_types = self.method_parameter_types(&name, &receiver);
                    for (index, argument) in arguments.iter().enumerate() {
                        if let Some(ty) = parameter_types.get(index) {
                            match ty {
                                Type::Borrowed(_) => {
                                    self.borrow_imm_expr(&argument.value, false);
                                }
                                Type::Changing(_) => {
                                    self.borrow_mut_expr(&argument.value, false);
                                }
                                _ => self.move_expr(&argument.value),
                            }
                        } else {
                            self.move_expr(&argument.value);
                        }
                    }
                }
            }
            Some(ResolvedCall::Builtin { name }) => match name.as_str() {
                "clone" => {
                    if let Some(argument) = arguments.first() {
                        self.borrow_imm_expr(&argument.value, false);
                    }
                }
                "share" | "option_or" | "result_or" => {
                    for argument in arguments {
                        self.move_expr(&argument.value);
                    }
                }
                _ => {
                    for argument in arguments {
                        self.move_expr(&argument.value);
                    }
                }
            },
            Some(ResolvedCall::FunctionValue) => {
                self.read_expr(callee);
                let parameter_types = match self.typed.type_of(callee.id) {
                    Some(Type::Function { parameters, .. }) => parameters.clone(),
                    _ => Vec::new(),
                };
                for (index, argument) in arguments.iter().enumerate() {
                    if let Some(ty) = parameter_types.get(index) {
                        match ty {
                            Type::Borrowed(_) => {
                                self.borrow_imm_expr(&argument.value, false);
                            }
                            Type::Changing(_) => {
                                self.borrow_mut_expr(&argument.value, false);
                            }
                            _ => self.move_expr(&argument.value),
                        }
                    } else {
                        self.move_expr(&argument.value);
                    }
                }
            }
            Some(ResolvedCall::Structure { .. }) | Some(ResolvedCall::ChoiceCase { .. }) | None => {
                for argument in arguments {
                    self.move_expr(&argument.value);
                }
            }
        }
        self.clear_temp_borrows();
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

    fn method_receiver_context(&self, method: &str, receiver: &Type) -> ReceiverKind {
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
        let base = self.strip_all(receiver);
        let mut implementations = self.interface.implementations.clone();
        for import in self.interface.imports.values() {
            if let Some(module) = self.catalog.get(&import.module) {
                implementations.extend(module.implementations.clone());
            }
        }
        for implementation in implementations {
            if self.strip_all(&implementation.target) == base {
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

    fn method_parameter_types(&self, method: &str, receiver: &Type) -> Vec<Type> {
        let base = self.strip_all(receiver);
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
                "get" | "contains" | "remove" => {
                    vec![Type::Borrowed(key.clone())]
                }
                _ => Vec::new(),
            };
        }
        if let Type::ChannelSender(element) = &base {
            if method == "send" {
                return vec![(**element).clone()];
            }
        }
        if let Type::Named { name, .. } = &base {
            if name == "networking.TcpStream" && method == "send_all" {
                return vec![Type::Borrowed(Box::new(Type::Text))];
            }
        }
        let mut implementations = self.interface.implementations.clone();
        for import in self.interface.imports.values() {
            if let Some(module) = self.catalog.get(&import.module) {
                implementations.extend(module.implementations.clone());
            }
        }
        for implementation in implementations {
            if self.strip_all(&implementation.target) == base {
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

    fn check_closure(&mut self, closure: &ClosureExpression, expression_id: NodeId) {
        let closure_id = ClosureId(expression_id);
        let captures = self.closure_captures(closure);
        let outer_snapshot = self.snapshot();
        let mut capture_locals = Vec::new();
        let mut facts = Vec::new();
        for (name, span) in &captures {
            let Some(local) = self.local(name).cloned() else {
                continue;
            };
            if matches!(local.ty, Type::Borrowed(_) | Type::Changing(_)) {
                self.error(
                    codes::INVALID_BORROW_ESCAPE,
                    format!("closure cannot capture borrowed view `{name}` by value"),
                    *span,
                    "borrowed value cannot be captured",
                );
            }
            let ownership = if self.is_copy(&local.ty) {
                CaptureOwnership::Copy
            } else {
                CaptureOwnership::Owned
            };
            let metadata = self
                .typed
                .closure_captures
                .get(&closure_id)
                .and_then(|captures| captures.iter().find(|capture| capture.name == *name));
            facts.push(ClosureCaptureFact {
                closure_id,
                variable: metadata
                    .map(|capture| capture.variable)
                    .unwrap_or(VariableId(expression_id)),
                name: name.clone(),
                ty: local.ty.clone(),
                span: *span,
                ownership,
                field_index: metadata
                    .map(|capture| capture.field_index)
                    .unwrap_or(facts.len()),
            });
            if ownership == CaptureOwnership::Owned {
                let info = PlaceInfo {
                    root: name.clone(),
                    fields: Vec::new(),
                    indexed: false,
                    span: *span,
                };
                let ty = local.ty.clone();
                self.move_place(&info, &ty);
            }
            capture_locals.push((name.clone(), local.ty.clone(), local.region_depth));
        }
        self.closure_captures.insert(closure_id, facts);
        let _ = outer_snapshot;
        self.push_scope();
        for (name, ty, region_depth) in capture_locals {
            self.insert_local(
                &name,
                OwnLocal {
                    ty,
                    initialized: true,
                    moved_ever: false,
                    mutable: false,
                    movable: true,
                    region_depth,
                    imm_borrows: 0,
                    mut_borrow: false,
                    temp_imm: 0,
                    temp_mut: false,
                    moved_fields: BTreeSet::new(),
                },
            );
        }
        for parameter in &closure.parameters {
            let ty = self
                .typed
                .binding_types
                .get(&parameter.name.id)
                .cloned()
                .unwrap_or(Type::Error);
            let mutable = matches!(ty, Type::Changing(_));
            let movable = !matches!(ty, Type::Borrowed(_) | Type::Changing(_));
            self.insert_local(
                &parameter.name.name,
                OwnLocal {
                    ty,
                    initialized: true,
                    moved_ever: false,
                    mutable,
                    movable,
                    region_depth: self.region_depth,
                    imm_borrows: 0,
                    mut_borrow: false,
                    temp_imm: 0,
                    temp_mut: false,
                    moved_fields: BTreeSet::new(),
                },
            );
        }
        match &closure.body {
            ClosureBody::Expression(expression) => self.move_expr(expression),
            ClosureBody::Block(block) => self.check_block(block),
        }
        self.pop_scope();
    }

    fn closure_captures(&self, closure: &ClosureExpression) -> Vec<(String, sushi_source::Span)> {
        let mut bound = BTreeSet::new();
        for parameter in &closure.parameters {
            bound.insert(parameter.name.name.clone());
        }
        match &closure.body {
            ClosureBody::Expression(expression) => self.collect_bound_expr(expression, &mut bound),
            ClosureBody::Block(block) => self.collect_bound_block(block, &mut bound),
        }
        let mut ordered = Vec::new();
        let mut seen = BTreeSet::new();
        match &closure.body {
            ClosureBody::Expression(expression) => {
                self.collect_referenced_expr(expression, &bound, &mut seen, &mut ordered)
            }
            ClosureBody::Block(block) => {
                self.collect_referenced_block(block, &bound, &mut seen, &mut ordered)
            }
        }
        ordered
            .into_iter()
            .filter(|(name, _)| self.local(name).is_some())
            .collect()
    }

    fn collect_bound_expr(&self, expression: &Expression, bound: &mut BTreeSet<String>) {
        match &expression.kind {
            ExpressionKind::Closure(closure) => {
                for parameter in &closure.parameters {
                    bound.insert(parameter.name.name.clone());
                }
                match &closure.body {
                    ClosureBody::Expression(expression) => {
                        self.collect_bound_expr(expression, bound)
                    }
                    ClosureBody::Block(block) => self.collect_bound_block(block, bound),
                }
            }
            ExpressionKind::Parenthesized(inner)
            | ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner)
            | ExpressionKind::Load { value: inner, .. }
            | ExpressionKind::Convert { value: inner, .. } => self.collect_bound_expr(inner, bound),
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.collect_bound_expr(&entry.element, bound);
                    if let Some(value) = &entry.value {
                        self.collect_bound_expr(value, bound);
                    }
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                self.collect_bound_expr(callee, bound);
                for argument in arguments {
                    self.collect_bound_expr(&argument.value, bound);
                }
            }
            ExpressionKind::AddressOf(place) => self.collect_bound_place(place, bound),
            ExpressionKind::Field { receiver, .. } => self.collect_bound_expr(receiver, bound),
            ExpressionKind::Index { receiver, index } => {
                self.collect_bound_expr(receiver, bound);
                self.collect_bound_expr(index, bound);
            }
            ExpressionKind::Unary { operand, .. } => self.collect_bound_expr(operand, bound),
            ExpressionKind::Binary { left, right, .. } => {
                self.collect_bound_expr(left, bound);
                self.collect_bound_expr(right, bound);
            }
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::This
            | ExpressionKind::Identifier(_)
            | ExpressionKind::NullPointer { .. } => {}
        }
    }

    fn collect_bound_place(&self, place: &Place, bound: &mut BTreeSet<String>) {
        match &place.kind {
            PlaceKind::Field { base, .. } => self.collect_bound_place(base, bound),
            PlaceKind::Index { base, index } => {
                self.collect_bound_place(base, bound);
                self.collect_bound_expr(index, bound);
            }
            PlaceKind::Missing | PlaceKind::This | PlaceKind::Identifier(_) => {}
        }
    }

    fn collect_bound_block(&self, block: &Block, bound: &mut BTreeSet<String>) {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Remember(remember) => {
                    bound.insert(remember.name.name.clone());
                    self.collect_bound_expr(&remember.value, bound);
                }
                StatementKind::Set(set) => {
                    self.collect_bound_place(&set.target, bound);
                    self.collect_bound_expr(&set.value, bound);
                }
                StatementKind::Show(expression) | StatementKind::Expression(expression) => {
                    self.collect_bound_expr(expression, bound);
                }
                StatementKind::GiveBack(Some(expression)) => {
                    self.collect_bound_expr(expression, bound);
                }
                StatementKind::When(when) => {
                    for branch in &when.branches {
                        self.collect_bound_expr(&branch.condition, bound);
                        self.collect_bound_block(&branch.block, bound);
                    }
                    if let Some(otherwise) = &when.otherwise {
                        self.collect_bound_block(otherwise, bound);
                    }
                }
                StatementKind::Repeat(repeat) => {
                    match &repeat.clause {
                        RepeatClause::Range { variable, from, to } => {
                            bound.insert(variable.name.clone());
                            self.collect_bound_expr(from, bound);
                            self.collect_bound_expr(to, bound);
                        }
                        RepeatClause::ForEach {
                            variable,
                            collection,
                            ..
                        } => {
                            bound.insert(variable.name.clone());
                            self.collect_bound_expr(collection, bound);
                        }
                        RepeatClause::ForEachMap {
                            key,
                            value,
                            collection,
                            ..
                        } => {
                            bound.insert(key.name.clone());
                            bound.insert(value.name.clone());
                            self.collect_bound_expr(collection, bound);
                        }
                        RepeatClause::While { condition } => {
                            self.collect_bound_expr(condition, bound)
                        }
                    }
                    self.collect_bound_block(&repeat.body, bound);
                }
                StatementKind::Inspect(inspect) => {
                    self.collect_bound_expr(&inspect.value, bound);
                    for case in &inspect.cases {
                        self.collect_bound_pattern(&case.pattern, bound);
                        if let Some(guard) = &case.guard {
                            self.collect_bound_expr(guard, bound);
                        }
                        self.collect_bound_block(&case.block, bound);
                    }
                    if let Some(otherwise) = &inspect.otherwise {
                        self.collect_bound_block(otherwise, bound);
                    }
                }
                StatementKind::Attempt(attempt) => {
                    self.collect_bound_expr(&attempt.value, bound);
                    if let Some(binding) = &attempt.binding {
                        bound.insert(binding.name.clone());
                    }
                    bound.insert(attempt.handler.name.clone());
                    self.collect_bound_block(&attempt.otherwise, bound);
                }
                StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                    self.collect_bound_block(block, bound);
                }
                StatementKind::Store(store) => {
                    self.collect_bound_expr(&store.value, bound);
                    self.collect_bound_expr(&store.pointer, bound);
                }
                _ => {}
            }
        }
    }

    fn collect_bound_pattern(&self, pattern: &Pattern, bound: &mut BTreeSet<String>) {
        match &pattern.kind {
            PatternKind::Box(inner)
            | PatternKind::Some(inner)
            | PatternKind::Success(inner)
            | PatternKind::Failure(inner) => self.collect_bound_pattern(inner, bound),
            PatternKind::Constructor { arguments, .. } => {
                for argument in arguments {
                    self.collect_bound_pattern(argument, bound);
                }
            }
            PatternKind::Identifier(identifier) => {
                bound.insert(identifier.name.clone());
            }
            _ => {}
        }
    }

    fn collect_referenced_expr(
        &self,
        expression: &Expression,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, sushi_source::Span)>,
    ) {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => {
                if !bound.contains(&identifier.name) && seen.insert(identifier.name.clone()) {
                    ordered.push((identifier.name.clone(), identifier.span));
                }
            }
            ExpressionKind::This => {
                if !bound.contains("this") && seen.insert("this".to_owned()) {
                    ordered.push(("this".to_owned(), expression.span));
                }
            }
            ExpressionKind::Parenthesized(inner)
            | ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner) => {
                self.collect_referenced_expr(inner, bound, seen, ordered)
            }
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.collect_referenced_expr(&entry.element, bound, seen, ordered);
                    if let Some(value) = &entry.value {
                        self.collect_referenced_expr(value, bound, seen, ordered);
                    }
                }
            }
            ExpressionKind::Closure(closure) => {
                let mut inner_bound = bound.clone();
                for parameter in &closure.parameters {
                    inner_bound.insert(parameter.name.name.clone());
                }
                match &closure.body {
                    ClosureBody::Expression(expression) => {
                        self.collect_referenced_expr(expression, &inner_bound, seen, ordered)
                    }
                    ClosureBody::Block(block) => {
                        self.collect_referenced_block(block, &inner_bound, seen, ordered)
                    }
                }
            }
            ExpressionKind::AddressOf(place) => {
                self.collect_referenced_place(place, bound, seen, ordered);
            }
            ExpressionKind::Load { value, .. } | ExpressionKind::Convert { value, .. } => {
                self.collect_referenced_expr(value, bound, seen, ordered);
            }
            ExpressionKind::Call { callee, arguments } => {
                self.collect_referenced_expr(callee, bound, seen, ordered);
                for argument in arguments {
                    self.collect_referenced_expr(&argument.value, bound, seen, ordered);
                }
            }
            ExpressionKind::Field { receiver, .. } => {
                if let Some((root, _)) = self.reference_path(expression) {
                    if !bound.contains(&root) && seen.insert(root.clone()) {
                        ordered.push((root, expression.span));
                    }
                } else {
                    self.collect_referenced_expr(receiver, bound, seen, ordered);
                }
            }
            ExpressionKind::Index { receiver, index } => {
                self.collect_referenced_expr(receiver, bound, seen, ordered);
                self.collect_referenced_expr(index, bound, seen, ordered);
            }
            ExpressionKind::Unary { operand, .. } => {
                self.collect_referenced_expr(operand, bound, seen, ordered)
            }
            ExpressionKind::Binary { left, right, .. } => {
                self.collect_referenced_expr(left, bound, seen, ordered);
                self.collect_referenced_expr(right, bound, seen, ordered);
            }
            _ => {}
        }
    }

    fn reference_path(&self, expression: &Expression) -> Option<(String, Vec<String>)> {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => Some((identifier.name.clone(), Vec::new())),
            ExpressionKind::Field { receiver, field } => {
                let (root, mut fields) = self.reference_path(receiver)?;
                fields.push(field.name.clone());
                Some((root, fields))
            }
            _ => None,
        }
    }

    fn collect_referenced_place(
        &self,
        place: &Place,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, sushi_source::Span)>,
    ) {
        match &place.kind {
            PlaceKind::Identifier(identifier) => {
                if !bound.contains(&identifier.name) && seen.insert(identifier.name.clone()) {
                    ordered.push((identifier.name.clone(), identifier.span));
                }
            }
            PlaceKind::This => {
                if !bound.contains("this") && seen.insert("this".to_owned()) {
                    ordered.push(("this".to_owned(), place.span));
                }
            }
            PlaceKind::Field { base, .. } => {
                self.collect_referenced_place(base, bound, seen, ordered)
            }
            PlaceKind::Index { base, index } => {
                self.collect_referenced_place(base, bound, seen, ordered);
                self.collect_referenced_expr(index, bound, seen, ordered);
            }
            PlaceKind::Missing => {}
        }
    }

    fn collect_referenced_block(
        &self,
        block: &Block,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, sushi_source::Span)>,
    ) {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Remember(remember) => {
                    self.collect_referenced_expr(&remember.value, bound, seen, ordered);
                }
                StatementKind::Set(set) => {
                    self.collect_referenced_place(&set.target, bound, seen, ordered);
                    self.collect_referenced_expr(&set.value, bound, seen, ordered);
                }
                StatementKind::Show(expression) | StatementKind::Expression(expression) => {
                    self.collect_referenced_expr(expression, bound, seen, ordered);
                }
                StatementKind::GiveBack(Some(expression)) => {
                    self.collect_referenced_expr(expression, bound, seen, ordered);
                }
                StatementKind::When(when) => {
                    for branch in &when.branches {
                        self.collect_referenced_expr(&branch.condition, bound, seen, ordered);
                        self.collect_referenced_block(&branch.block, bound, seen, ordered);
                    }
                    if let Some(otherwise) = &when.otherwise {
                        self.collect_referenced_block(otherwise, bound, seen, ordered);
                    }
                }
                StatementKind::Repeat(repeat) => {
                    match &repeat.clause {
                        RepeatClause::Range { from, to, .. } => {
                            self.collect_referenced_expr(from, bound, seen, ordered);
                            self.collect_referenced_expr(to, bound, seen, ordered);
                        }
                        RepeatClause::ForEach { collection, .. } => {
                            self.collect_referenced_expr(collection, bound, seen, ordered);
                        }
                        RepeatClause::ForEachMap { collection, .. } => {
                            self.collect_referenced_expr(collection, bound, seen, ordered);
                        }
                        RepeatClause::While { condition } => {
                            self.collect_referenced_expr(condition, bound, seen, ordered)
                        }
                    }
                    self.collect_referenced_block(&repeat.body, bound, seen, ordered);
                }
                StatementKind::Inspect(inspect) => {
                    self.collect_referenced_expr(&inspect.value, bound, seen, ordered);
                    for case in &inspect.cases {
                        if let Some(guard) = &case.guard {
                            self.collect_referenced_expr(guard, bound, seen, ordered);
                        }
                        self.collect_referenced_block(&case.block, bound, seen, ordered);
                    }
                    if let Some(otherwise) = &inspect.otherwise {
                        self.collect_referenced_block(otherwise, bound, seen, ordered);
                    }
                }
                StatementKind::Attempt(attempt) => {
                    self.collect_referenced_expr(&attempt.value, bound, seen, ordered);
                    self.collect_referenced_block(&attempt.otherwise, bound, seen, ordered);
                }
                StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                    self.collect_referenced_block(block, bound, seen, ordered);
                }
                StatementKind::Store(store) => {
                    self.collect_referenced_expr(&store.value, bound, seen, ordered);
                    self.collect_referenced_expr(&store.pointer, bound, seen, ordered);
                }
                _ => {}
            }
        }
    }

    fn expr_is_region_local(&self, expression: &Expression) -> bool {
        if let Some((root, _)) = self.reference_path(expression) {
            if let Some(local) = self.local(&root) {
                return local.region_depth == self.region_depth && !self.is_copy(&local.ty);
            }
        }
        if let Some(place) = self.place_info(expression) {
            if let Some(local) = self.local(&place.root) {
                return local.region_depth == self.region_depth && !self.is_copy(&local.ty);
            }
        }
        match &expression.kind {
            ExpressionKind::Call { .. } => {
                let ty = self
                    .typed
                    .type_of(expression.id)
                    .cloned()
                    .unwrap_or(Type::Error);
                !self.is_copy(&ty)
            }
            ExpressionKind::Collection(_)
            | ExpressionKind::Closure(_)
            | ExpressionKind::Boxed(_) => {
                let ty = self
                    .typed
                    .type_of(expression.id)
                    .cloned()
                    .unwrap_or(Type::Error);
                !self.is_copy(&ty)
            }
            ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner) => self.expr_is_region_local(inner),
            ExpressionKind::Parenthesized(inner) => self.expr_is_region_local(inner),
            _ => false,
        }
    }

    fn strip_all(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(inner)
            | Type::Changing(inner)
            | Type::Boxed(inner)
            | Type::Shared(inner) => self.strip_all(inner),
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

    fn is_copy(&self, ty: &Type) -> bool {
        is_copy_type(self.interface, &self.catalog, ty)
    }

    fn type_is_sendable(&self, ty: &Type) -> bool {
        match ty {
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Nothing
            | Type::Text
            | Type::Handle(_) => true,
            Type::List(inner)
            | Type::Boxed(inner)
            | Type::Option(inner)
            | Type::Array(inner, _) => self.type_is_sendable(inner),
            Type::Map(k, v) | Type::Result(k, v) => {
                self.type_is_sendable(k) && self.type_is_sendable(v)
            }
            Type::Lock(inner)
            | Type::ChannelSender(inner)
            | Type::ChannelReceiver(inner)
            | Type::ChannelPair(inner)
            | Type::Arena(inner) => self.type_is_sendable(inner),
            Type::Shared(inner) => self.type_is_sendable(inner),
            Type::Function { parameters, result } => {
                parameters.iter().all(|ty| self.type_is_sendable(ty))
                    && self.type_is_sendable(result)
            }
            Type::Named { name, arguments } => {
                if let Some(structure) = self.find_structure(name) {
                    let substitutions: Vec<(String, Type)> = structure
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    structure
                        .fields
                        .iter()
                        .all(|field| self.type_is_sendable(&field.ty.substitute(&substitutions)))
                } else if let Some(choice) = self.find_choice(name) {
                    let substitutions: Vec<(String, Type)> = choice
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    choice.cases.iter().all(|case| {
                        case.fields.iter().all(|field| {
                            self.type_is_sendable(&field.ty.substitute(&substitutions))
                        })
                    })
                } else {
                    name == "Problem"
                }
            }
            _ => false,
        }
    }
}

#[derive(Copy, Clone)]
enum ReadAccess {
    Read,
    BorrowImm { persistent: bool },
    BorrowMut { persistent: bool },
}
