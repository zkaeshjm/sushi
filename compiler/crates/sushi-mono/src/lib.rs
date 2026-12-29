#![forbid(unsafe_code)]
//! Deterministic generic monomorphization for Sushi.
//!
//! This crate is the dedicated phase between type checking and SIR lowering.
//! It discovers every concrete generic function instance reachable from
//! ordinary (non-generic) code, validates that each instantiation is concrete,
//! well-typed and satisfies its contract bounds, detects non-converging
//! instantiation chains, and assigns collision-free deterministic symbols.
//! Generic structures and choices remain parameterised layouts and are
//! validated wherever a concrete `Type::Named` instantiation appears.
//!
//! The lowering phase consumes the resulting [`MonoProgram`] directly: it
//! never discovers demands and never emits an unresolved type parameter.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_hir::Type;
use sushi_hir::interface::{
    ChoiceInfo, FunctionInfo, GenericParamInfo, ModuleInterface, StructureInfo,
};
use sushi_source::Span;
use sushi_syntax::ast::{
    self, Block, ClosureBody, Expression, ExpressionKind, Pattern, PatternKind, Place, PlaceKind,
    RepeatClause, Statement, StatementKind,
};
use sushi_types::{
    CaptureOwnership, ClosureEnvironmentDescriptor, ClosureId, ClosureInstanceId, ResolvedCall,
    TypedProgram, implemented_contract, is_copy_type,
};

/// Maximum nesting depth of distinct generic instantiation demands before the
/// chain is rejected as expanding recursion.
pub const MAX_INSTANCE_DEPTH: usize = 64;
/// Maximum number of distinct concrete instances in one module.
pub const MAX_INSTANCES: usize = 4096;

/// One concrete generic function instance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionInstance {
    /// Canonical name of the generic function declaration.
    pub canonical: String,
    /// Deterministic, collision-free SIR/LLVM symbol for this instance.
    pub symbol: String,
    /// Concrete type arguments in declaration order.
    pub arguments: Vec<Type>,
    /// Substitution environment (`generic name -> concrete type`).
    pub substitutions: Vec<(String, Type)>,
    /// Source span of the generic declaration.
    pub declaration_span: Span,
}

/// Result of monomorphization: the complete, deterministic set of concrete
/// function instances demanded by the module.
#[derive(Clone, Debug, Default)]
pub struct MonoProgram {
    instances: Vec<FunctionInstance>,
    symbols: BTreeMap<String, usize>,
    closure_environments: BTreeMap<ClosureInstanceId, ClosureEnvironmentDescriptor>,
}

impl MonoProgram {
    /// Concrete function instances in deterministic symbol order.
    #[must_use]
    pub fn instances(&self) -> &[FunctionInstance] {
        &self.instances
    }

    /// Looks up the symbol of a concrete instance. Returns `None` when no
    /// instance was demanded for that canonical function and type arguments.
    #[must_use]
    pub fn symbol_for(&self, canonical: &str, arguments: &[Type]) -> Option<&str> {
        let symbol = monomorphized_symbol(canonical, arguments);
        self.symbols
            .get(&symbol)
            .map(|index| self.instances[*index].symbol.as_str())
    }

    /// Returns whether no generic instances are required.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// Number of concrete instances.
    #[must_use]
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// Returns the typed environment descriptor for a closure in a concrete
    /// enclosing function instance.
    #[must_use]
    pub fn closure_environment(
        &self,
        enclosing_symbol: &str,
        closure_id: ClosureId,
    ) -> Option<&ClosureEnvironmentDescriptor> {
        self.closure_environments.get(&ClosureInstanceId {
            enclosing_symbol: enclosing_symbol.to_owned(),
            closure_id,
        })
    }

    /// Iterates all concrete closure environment descriptors in deterministic
    /// instance/closure order.
    pub fn iter_closure_environments(
        &self,
    ) -> impl Iterator<Item = (&ClosureInstanceId, &ClosureEnvironmentDescriptor)> {
        self.closure_environments.iter()
    }

    /// Returns all concrete closure environment descriptors keyed by concrete
    /// enclosing symbol and source closure identity.
    #[must_use]
    pub fn closure_environments(
        &self,
    ) -> &BTreeMap<ClosureInstanceId, ClosureEnvironmentDescriptor> {
        &self.closure_environments
    }

    /// Validates all concrete closure environments have fully resolved field types.
    #[must_use]
    pub fn validate_concrete_closure_environments(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for (instance_id, descriptor) in &self.closure_environments {
            if descriptor.closure_id != instance_id.closure_id {
                errors.push(format!(
                    "closure descriptor {:?} does not match enclosing symbol `{}` key {:?}",
                    descriptor.closure_id, instance_id.enclosing_symbol, instance_id.closure_id
                ));
            }
            for field in &descriptor.fields {
                if field.ty.contains_unresolved() {
                    errors.push(format!(
                        "closure {:?} in `{}` has unresolved capture type `{}`",
                        instance_id.closure_id, instance_id.enclosing_symbol, field.ty
                    ));
                }
            }
        }
        errors
    }
}

/// Deterministic, injective, LLVM-identifier-safe symbol for a monomorphized
/// generic function instance.
///
/// The encoding is structural: function canonical names and every type
/// constructor/argument are length- and tag-prefixed in hexadecimal, so two
/// distinct `(canonical, arguments)` pairs can never produce the same string.
/// All emitted characters are ASCII alphanumerics or `_`.
#[must_use]
pub fn monomorphized_symbol(canonical: &str, arguments: &[Type]) -> String {
    let mut out = String::from("__sushi_mono__");
    encode_text(&mut out, canonical);
    out.push('_');
    let _ = write!(out, "{}_", arguments.len());
    for argument in arguments {
        encode_type(&mut out, argument);
    }
    out
}

fn encode_text(out: &mut String, text: &str) {
    let bytes = text.as_bytes();
    let _ = write!(out, "{}x", bytes.len());
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
}

fn encode_type(out: &mut String, ty: &Type) {
    match ty {
        Type::Error => out.push('E'),
        Type::WholeNumber => out.push('w'),
        Type::NaturalNumber => out.push('n'),
        Type::SmallWholeNumber => out.push('s'),
        Type::Byte => out.push('b'),
        Type::Decimal => out.push('d'),
        Type::Truth => out.push('t'),
        Type::Text => out.push('x'),
        Type::Nothing => out.push('v'),
        Type::List(inner) => {
            out.push('l');
            encode_type(out, inner);
        }
        Type::Map(key, value) => {
            out.push('m');
            encode_type(out, key);
            encode_type(out, value);
        }
        Type::Array(inner, length) => {
            out.push('a');
            let _ = write!(out, "{length}_");
            encode_type(out, inner);
        }
        Type::Boxed(inner) => {
            out.push('o');
            encode_type(out, inner);
        }
        Type::Option(inner) => {
            out.push('q');
            encode_type(out, inner);
        }
        Type::Result(success, failure) => {
            out.push('r');
            encode_type(out, success);
            encode_type(out, failure);
        }
        Type::Function { parameters, result } => {
            out.push('f');
            let _ = write!(out, "{}_", parameters.len());
            for parameter in parameters {
                encode_type(out, parameter);
            }
            encode_type(out, result);
        }
        Type::Shared(inner) => {
            out.push('h');
            encode_type(out, inner);
        }
        Type::Borrowed(inner) => {
            out.push('B');
            encode_type(out, inner);
        }
        Type::Changing(inner) => {
            out.push('C');
            encode_type(out, inner);
        }
        Type::RawPointer(inner) => {
            out.push('p');
            encode_type(out, inner);
        }
        Type::SelfType => out.push('S'),
        Type::Arena(inner) => {
            out.push('A');
            encode_type(out, inner);
        }
        Type::Handle(inner) => {
            out.push('H');
            encode_type(out, inner);
        }
        Type::Lock(inner) => {
            out.push('L');
            encode_type(out, inner);
        }
        Type::ChannelSender(inner) => {
            out.push('X');
            encode_type(out, inner);
        }
        Type::ChannelReceiver(inner) => {
            out.push('Y');
            encode_type(out, inner);
        }
        Type::ChannelPair(inner) => {
            out.push('Z');
            encode_type(out, inner);
        }
        Type::ThreadHandle(inner) => {
            out.push('T');
            encode_type(out, inner);
        }
        Type::Named { name, arguments } => {
            out.push('N');
            encode_text(out, name);
            let _ = write!(out, "{}_", arguments.len());
            for argument in arguments {
                encode_type(out, argument);
            }
        }
        Type::Parameter(name) => {
            out.push('P');
            encode_text(out, name);
            out.push('_');
        }
        Type::Variable(id) => {
            out.push('V');
            let _ = write!(out, "{id}_");
        }
    }
}

/// Discovers and validates all concrete generic function instances.
///
/// Returns `Err` with structured diagnostics when an instantiation is not
/// concrete, has the wrong arity, violates a contract bound, refers to a
/// missing/imported declaration that cannot be monomorphized natively, or
/// expands without converging.
pub fn monomorphize(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> Result<MonoProgram, DiagnosticBag> {
    let mut monomorphizer = Monomorphizer {
        module,
        interface,
        catalog,
        typed,
        pending: Vec::new(),
        pending_by_symbol: BTreeMap::new(),
        diagnostics: DiagnosticBag::new(),
        seen_diagnostics: BTreeSet::new(),
        aborted: false,
    };
    monomorphizer.scan_roots();
    monomorphizer.process_pending();
    if monomorphizer.diagnostics.iter().next().is_some() {
        let mut all = monomorphizer.diagnostics.into_vec();
        all.sort_by_key(|diagnostic| {
            (
                diagnostic.primary.span.file().raw(),
                diagnostic.primary.span.start(),
                diagnostic.code.as_str(),
                diagnostic.message.clone(),
            )
        });
        let mut bag = DiagnosticBag::new();
        for diagnostic in all {
            bag.push(diagnostic);
        }
        return Err(bag);
    }
    let mut instances: Vec<FunctionInstance> = monomorphizer
        .pending
        .into_iter()
        .map(|pending| FunctionInstance {
            canonical: pending.canonical,
            symbol: pending.symbol,
            arguments: pending.arguments,
            substitutions: pending.substitutions,
            declaration_span: pending.declaration_span,
        })
        .collect();
    instances.sort_by(|left, right| left.symbol.cmp(&right.symbol));
    let symbols = instances
        .iter()
        .enumerate()
        .map(|(index, instance)| (instance.symbol.clone(), index))
        .collect();
    let closure_environments =
        build_closure_environments(module, interface, catalog, &instances, typed);
    Ok(MonoProgram {
        instances,
        symbols,
        closure_environments,
    })
}

fn build_closure_environments(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    instances: &[FunctionInstance],
    typed: &TypedProgram,
) -> BTreeMap<ClosureInstanceId, ClosureEnvironmentDescriptor> {
    let mut out = BTreeMap::new();

    let mut insert_for_symbol =
        |symbol: String, closure_ids: &[ClosureId], substitutions: &[(String, Type)]| {
            for closure_id in closure_ids {
                let Some(source) = typed.closure_environments.get(closure_id) else {
                    continue;
                };
                let concrete = concretize_descriptor(source, substitutions, interface, catalog);
                out.insert(
                    ClosureInstanceId {
                        enclosing_symbol: symbol.clone(),
                        closure_id: *closure_id,
                    },
                    concrete,
                );
            }
        };

    for declaration in &module.declarations {
        match &declaration.kind {
            ast::DeclarationKind::Function(function) => {
                let Some(info) = interface
                    .functions
                    .values()
                    .find(|candidate| candidate.name == function.name.name)
                else {
                    continue;
                };
                let canonical = info.canonical.clone();
                let mut closure_ids = Vec::new();
                collect_closure_ids_block(&function.body, &mut closure_ids);
                if info.generics.is_empty() {
                    insert_for_symbol(canonical.clone(), &closure_ids, &[]);
                }
                for instance in instances
                    .iter()
                    .filter(|instance| instance.canonical == canonical)
                {
                    insert_for_symbol(
                        instance.symbol.clone(),
                        &closure_ids,
                        &instance.substitutions,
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
                    let symbol = implementation_method_symbol(
                        &info.contract,
                        &info.target,
                        &method.name.name,
                    );
                    let mut closure_ids = Vec::new();
                    collect_closure_ids_block(&method.body, &mut closure_ids);
                    insert_for_symbol(symbol, &closure_ids, &[]);
                }
            }
            ast::DeclarationKind::Constant(constant) => {
                let Some(info) = interface.constants.get(&constant.name.name) else {
                    continue;
                };
                let mut closure_ids = Vec::new();
                collect_closure_ids_expr(&constant.value, &mut closure_ids);
                insert_for_symbol(info.canonical.clone(), &closure_ids, &[]);
            }
            _ => {}
        }
    }
    out
}

fn concretize_descriptor(
    source: &ClosureEnvironmentDescriptor,
    substitutions: &[(String, Type)],
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
) -> ClosureEnvironmentDescriptor {
    let mut concrete = source.clone();
    concrete.substitutions = substitutions.to_vec();
    for field in &mut concrete.fields {
        field.ty = field.ty.substitute(substitutions);
        field.ownership = if is_copy_type(interface, catalog, &field.ty) {
            CaptureOwnership::Copy
        } else {
            CaptureOwnership::Owned
        };
    }
    concrete
}

/// Deterministic symbol for one implementation method. Shared with lowering so
/// closure environments inside methods use the same enclosing symbol.
#[must_use]
pub fn implementation_method_symbol(contract: &str, target: &Type, method: &str) -> String {
    format!("__impl__{contract}__{target}__{method}")
}

fn collect_closure_ids_block(block: &ast::Block, out: &mut Vec<ClosureId>) {
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Remember(remember) => collect_closure_ids_expr(&remember.value, out),
            StatementKind::Set(set) => {
                collect_closure_ids_place(&set.target, out);
                collect_closure_ids_expr(&set.value, out);
            }
            StatementKind::Show(expression)
            | StatementKind::GiveBack(Some(expression))
            | StatementKind::Expression(expression) => collect_closure_ids_expr(expression, out),
            StatementKind::When(when) => {
                for branch in &when.branches {
                    collect_closure_ids_expr(&branch.condition, out);
                    collect_closure_ids_block(&branch.block, out);
                }
                if let Some(otherwise) = &when.otherwise {
                    collect_closure_ids_block(otherwise, out);
                }
            }
            StatementKind::Repeat(repeat) => {
                match &repeat.clause {
                    RepeatClause::While { condition } => collect_closure_ids_expr(condition, out),
                    RepeatClause::Range { from, to, .. } => {
                        collect_closure_ids_expr(from, out);
                        collect_closure_ids_expr(to, out);
                    }
                    RepeatClause::ForEach { collection, .. }
                    | RepeatClause::ForEachMap { collection, .. } => {
                        collect_closure_ids_expr(collection, out)
                    }
                }
                collect_closure_ids_block(&repeat.body, out);
            }
            StatementKind::Inspect(inspect) => {
                collect_closure_ids_expr(&inspect.value, out);
                for inspect_case in &inspect.cases {
                    if let Some(guard) = &inspect_case.guard {
                        collect_closure_ids_expr(guard, out);
                    }
                    collect_closure_ids_block(&inspect_case.block, out);
                }
                if let Some(block) = &inspect.otherwise {
                    collect_closure_ids_block(block, out);
                }
            }
            StatementKind::Attempt(attempt) => {
                collect_closure_ids_expr(&attempt.value, out);
                collect_closure_ids_block(&attempt.otherwise, out);
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                collect_closure_ids_block(block, out)
            }
            StatementKind::Store(store) => {
                collect_closure_ids_expr(&store.value, out);
                collect_closure_ids_expr(&store.pointer, out);
            }
            StatementKind::GiveBack(None)
            | StatementKind::StopRepeating
            | StatementKind::ContinueRepeating => {}
        }
    }
}

fn collect_closure_ids_place(place: &Place, out: &mut Vec<ClosureId>) {
    match &place.kind {
        PlaceKind::Field { base, .. } => collect_closure_ids_place(base, out),
        PlaceKind::Index { base, index } => {
            collect_closure_ids_place(base, out);
            collect_closure_ids_expr(index, out);
        }
        PlaceKind::Missing | PlaceKind::This | PlaceKind::Identifier(_) => {}
    }
}

fn collect_closure_ids_expr(expression: &Expression, out: &mut Vec<ClosureId>) {
    match &expression.kind {
        ExpressionKind::Closure(closure) => {
            out.push(ClosureId(expression.id));
            match &closure.body {
                ClosureBody::Expression(inner) => collect_closure_ids_expr(inner, out),
                ClosureBody::Block(block) => collect_closure_ids_block(block, out),
            }
        }
        ExpressionKind::Parenthesized(inner)
        | ExpressionKind::Some(inner)
        | ExpressionKind::Success(inner)
        | ExpressionKind::Failure(inner)
        | ExpressionKind::Boxed(inner)
        | ExpressionKind::Unboxed(inner)
        | ExpressionKind::Load { value: inner, .. }
        | ExpressionKind::Convert { value: inner, .. } => collect_closure_ids_expr(inner, out),
        ExpressionKind::Collection(entries) => {
            for entry in entries {
                collect_closure_ids_expr(&entry.element, out);
                if let Some(value) = &entry.value {
                    collect_closure_ids_expr(value, out);
                }
            }
        }
        ExpressionKind::Call { callee, arguments } => {
            collect_closure_ids_expr(callee, out);
            for argument in arguments {
                collect_closure_ids_expr(&argument.value, out);
            }
        }
        ExpressionKind::AddressOf(place) => collect_closure_ids_place(place, out),
        ExpressionKind::Field { receiver, .. } => collect_closure_ids_expr(receiver, out),
        ExpressionKind::Index { receiver, index } => {
            collect_closure_ids_expr(receiver, out);
            collect_closure_ids_expr(index, out);
        }
        ExpressionKind::Unary { operand, .. } => collect_closure_ids_expr(operand, out),
        ExpressionKind::Binary { left, right, .. } => {
            collect_closure_ids_expr(left, out);
            collect_closure_ids_expr(right, out);
        }
        ExpressionKind::Missing
        | ExpressionKind::Literal(_)
        | ExpressionKind::This
        | ExpressionKind::Identifier(_)
        | ExpressionKind::NullPointer { .. } => {}
    }
}

#[derive(Clone)]
struct Pending {
    canonical: String,
    symbol: String,
    arguments: Vec<Type>,
    substitutions: Vec<(String, Type)>,
    declaration_span: Span,
    depth: usize,
    chain: Vec<String>,
}

struct Monomorphizer<'a> {
    module: &'a ast::Module,
    interface: &'a ModuleInterface,
    catalog: &'a BTreeMap<String, ModuleInterface>,
    typed: &'a TypedProgram,
    pending: Vec<Pending>,
    pending_by_symbol: BTreeMap<String, usize>,
    diagnostics: DiagnosticBag,
    seen_diagnostics: BTreeSet<(String, u32, u32, String)>,
    aborted: bool,
}

impl<'a> Monomorphizer<'a> {
    fn push_diagnostic(
        &mut self,
        code: sushi_diagnostics::DiagnosticCode,
        message: String,
        span: Span,
        label: &str,
    ) {
        let key = (
            code.as_str().to_owned(),
            span.start(),
            span.end(),
            message.clone(),
        );
        if self.seen_diagnostics.insert(key) {
            self.diagnostics.push(Diagnostic::error(
                code,
                message,
                Label::new(span, label.to_owned()),
            ));
        }
    }

    fn scan_roots(&mut self) {
        let module = self.module;
        for declaration in &module.declarations {
            if self.aborted {
                break;
            }
            match &declaration.kind {
                ast::DeclarationKind::Function(function) => {
                    let generic = self
                        .interface
                        .functions
                        .get(&function.name.name)
                        .is_some_and(|info| !info.generics.is_empty());
                    if generic {
                        // Generic declarations are templates. They are walked
                        // once per concrete instance with concrete
                        // substitutions; a template that is never demanded is
                        // never lowered.
                        continue;
                    }
                    self.scan_block(&function.body, &[], 0, &[]);
                }
                ast::DeclarationKind::Implementation(implementation) => {
                    for method in &implementation.methods {
                        if self.aborted {
                            break;
                        }
                        self.scan_block(&method.body, &[], 0, &[]);
                    }
                }
                ast::DeclarationKind::Constant(constant) => {
                    self.scan_expression(&constant.value, &[], 0, &[]);
                }
                _ => {}
            }
        }
    }

    fn process_pending(&mut self) {
        let mut processed = 0usize;
        while !self.aborted && processed < self.pending.len() {
            let pending = self.pending[processed].clone();
            processed += 1;
            let Some(declaration) = self.local_function(&pending.canonical) else {
                self.push_diagnostic(
                    codes::INVALID_INSTANTIATION,
                    format!(
                        "cannot monomorphize imported or missing generic function `{}`",
                        pending.canonical
                    ),
                    pending.declaration_span,
                    "no local generic body is available for native lowering",
                );
                continue;
            };
            self.scan_block(
                &declaration.body,
                &pending.substitutions,
                pending.depth,
                &pending.chain,
            );
        }
    }

    fn local_function(&self, canonical: &str) -> Option<&'a ast::FunctionDeclaration> {
        let module = self.module;
        for declaration in &module.declarations {
            if let ast::DeclarationKind::Function(function) = &declaration.kind {
                if self
                    .interface
                    .functions
                    .get(&function.name.name)
                    .is_some_and(|info| info.canonical == canonical)
                {
                    return Some(function);
                }
            }
        }
        None
    }

    fn find_function(&self, canonical: &str) -> Option<FunctionInfo> {
        if let Some(info) = self
            .interface
            .functions
            .values()
            .find(|function| function.canonical == canonical)
        {
            return Some(info.clone());
        }
        for module in self.catalog.values() {
            if let Some(info) = module
                .functions
                .values()
                .find(|function| function.canonical == canonical)
            {
                return Some(info.clone());
            }
        }
        None
    }

    fn find_structure(&self, canonical: &str) -> Option<StructureInfo> {
        if let Some(info) = self
            .interface
            .structures
            .values()
            .find(|structure| structure.canonical == canonical)
        {
            return Some(info.clone());
        }
        for module in self.catalog.values() {
            if let Some(info) = module
                .structures
                .values()
                .find(|structure| structure.canonical == canonical)
            {
                return Some(info.clone());
            }
        }
        None
    }

    fn find_choice(&self, canonical: &str) -> Option<ChoiceInfo> {
        if let Some(info) = self
            .interface
            .choices
            .values()
            .find(|choice| choice.canonical == canonical)
        {
            return Some(info.clone());
        }
        for module in self.catalog.values() {
            if let Some(info) = module
                .choices
                .values()
                .find(|choice| choice.canonical == canonical)
            {
                return Some(info.clone());
            }
        }
        None
    }

    fn resolve_bound_contract(&self, bound: &str) -> Option<String> {
        let prelude = sushi_hir::prelude_interface();
        if prelude.contracts.contains_key(bound) {
            return Some(bound.to_owned());
        }
        let last = bound.rsplit('.').next().unwrap_or(bound);
        if !bound.contains('.') && prelude.contracts.contains_key(last) {
            return Some(last.to_owned());
        }
        for contract in self.interface.contracts.values() {
            if contract.canonical == bound || contract.name == bound {
                return Some(contract.canonical.clone());
            }
        }
        if let Some((alias, rest)) = bound.split_once('.') {
            if let Some(import) = self.interface.imports.get(alias) {
                if let Some(module) = self.catalog.get(&import.module) {
                    for contract in module.contracts.values() {
                        if contract.name == rest || contract.canonical == rest {
                            return Some(contract.canonical.clone());
                        }
                    }
                }
            }
        }
        for module in self.catalog.values() {
            for contract in module.contracts.values() {
                if contract.canonical == bound || contract.name == bound {
                    return Some(contract.canonical.clone());
                }
            }
        }
        if prelude.contracts.contains_key(last) {
            return Some(last.to_owned());
        }
        None
    }

    fn check_bounds(
        &mut self,
        generics: &[GenericParamInfo],
        arguments: &[Type],
        span: Span,
        context: &str,
    ) -> bool {
        let mut all_ok = true;
        for (generic, argument) in generics.iter().zip(arguments.iter()) {
            for bound in &generic.bounds {
                let Some(canonical) = self.resolve_bound_contract(bound) else {
                    all_ok = false;
                    self.push_diagnostic(
                        codes::INVALID_INSTANTIATION,
                        format!("cannot resolve contract bound `{bound}` for `{context}`"),
                        span,
                        "unknown contract bound",
                    );
                    continue;
                };
                if !implemented_contract(self.interface, self.catalog, argument, &canonical) {
                    all_ok = false;
                    self.push_diagnostic(
                        codes::BOUND_NOT_SATISFIED,
                        format!(
                            "type `{argument}` does not implement bound `{bound}` for `{context}`"
                        ),
                        span,
                        "bound not satisfied",
                    );
                }
            }
        }
        all_ok
    }

    fn validate_type(&mut self, ty: &Type, span: Span, context: &str) -> bool {
        match ty {
            Type::Parameter(name) => {
                self.push_diagnostic(
                    codes::UNRESOLVED_TYPE_VARIABLE,
                    format!(
                        "unresolved type parameter `{name}` in concrete {context}: `{ty}` is not concrete"
                    ),
                    span,
                    "add a concrete type argument",
                );
                false
            }
            Type::SelfType => {
                self.push_diagnostic(
                    codes::UNRESOLVED_TYPE_VARIABLE,
                    format!("unresolved `Self` type in concrete {context}"),
                    span,
                    "add a concrete type argument",
                );
                false
            }
            Type::Variable(id) => {
                self.push_diagnostic(
                    codes::UNRESOLVED_TYPE_VARIABLE,
                    format!(
                        "cannot infer type argument `#{id}` in concrete {context}: `{ty}` is not resolved"
                    ),
                    span,
                    "add a type annotation or argument context",
                );
                false
            }
            Type::Error => {
                self.push_diagnostic(
                    codes::INVALID_INSTANTIATION,
                    format!("invalid type in concrete {context}"),
                    span,
                    "invalid instantiation",
                );
                false
            }
            Type::List(inner)
            | Type::Boxed(inner)
            | Type::Option(inner)
            | Type::Shared(inner)
            | Type::Borrowed(inner)
            | Type::Changing(inner)
            | Type::RawPointer(inner)
            | Type::Arena(inner)
            | Type::Handle(inner)
            | Type::Lock(inner)
            | Type::ChannelSender(inner)
            | Type::ChannelReceiver(inner)
            | Type::ChannelPair(inner)
            | Type::ThreadHandle(inner) => self.validate_type(inner, span, context),
            Type::Array(inner, _) => self.validate_type(inner, span, context),
            Type::Map(key, value) | Type::Result(key, value) => {
                let key_ok = self.validate_type(key, span, context);
                let value_ok = self.validate_type(value, span, context);
                key_ok && value_ok
            }
            Type::Function { parameters, result } => {
                let mut ok = true;
                for parameter in parameters {
                    ok &= self.validate_type(parameter, span, context);
                }
                ok &= self.validate_type(result, span, context);
                ok
            }
            Type::Named { name, arguments } => {
                let mut ok = true;
                for argument in arguments {
                    ok &= self.validate_type(argument, span, context);
                }
                if let Some(structure) = self.find_structure(name) {
                    let generics: Vec<GenericParamInfo> = structure.generics.clone();
                    if generics.len() != arguments.len() {
                        self.push_diagnostic(
                            codes::INVALID_INSTANTIATION,
                            format!(
                                "structure `{}` expects {} type argument(s), found {} in {context}",
                                structure.name,
                                generics.len(),
                                arguments.len()
                            ),
                            span,
                            "invalid instantiation",
                        );
                        return false;
                    }
                    ok &= self.check_bounds(&generics, arguments, span, context);
                } else if let Some(choice) = self.find_choice(name) {
                    let generics: Vec<GenericParamInfo> = choice.generics.clone();
                    if generics.len() != arguments.len() {
                        self.push_diagnostic(
                            codes::INVALID_INSTANTIATION,
                            format!(
                                "choice `{}` expects {} type argument(s), found {} in {context}",
                                choice.name,
                                generics.len(),
                                arguments.len()
                            ),
                            span,
                            "invalid instantiation",
                        );
                        return false;
                    }
                    ok &= self.check_bounds(&generics, arguments, span, context);
                }
                ok
            }
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Text
            | Type::Nothing => true,
        }
    }

    fn format_instance(canonical: &str, arguments: &[Type]) -> String {
        let rendered: Vec<String> = arguments
            .iter()
            .map(|ty| {
                let mut text = ty.to_string();
                if text.chars().count() > 96 {
                    text = text.chars().take(93).collect::<String>();
                    text.push_str("...");
                }
                text
            })
            .collect();
        format!("`{canonical}<{}>`", rendered.join(", "))
    }

    fn format_chain(chain: &[String]) -> String {
        if chain.len() <= 10 {
            return chain.join(" -> ");
        }
        let head = chain[..3].join(" -> ");
        let tail = chain[chain.len() - 4..].join(" -> ");
        format!("{head} -> ... ({} more) ... -> {tail}", chain.len() - 7)
    }

    fn demand_function(
        &mut self,
        info: &FunctionInfo,
        arguments: Vec<Type>,
        call_span: Span,
        depth: usize,
        chain: &[String],
    ) {
        if self.aborted {
            return;
        }
        let symbol = monomorphized_symbol(&info.canonical, &arguments);
        if self.pending_by_symbol.contains_key(&symbol) {
            // Already discovered/cached. Ordinary generic recursion that does
            // not grow the type arguments converges here.
            return;
        }
        if depth + 1 > MAX_INSTANCE_DEPTH {
            let mut full_chain = chain.to_vec();
            full_chain.push(Self::format_instance(&info.canonical, &arguments));
            let summary = Self::format_chain(&full_chain);
            self.push_diagnostic(
                codes::EXPANDING_INSTANTIATION,
                format!(
                    "expanding generic instantiation: exceeded nesting limit {MAX_INSTANCE_DEPTH} while instantiating {}; instantiation chain: {summary}",
                    Self::format_instance(&info.canonical, &arguments)
                ),
                call_span,
                "generic instantiation expands without converging",
            );
            self.aborted = true;
            return;
        }
        if self.pending.len() >= MAX_INSTANCES {
            self.push_diagnostic(
                codes::EXPANDING_INSTANTIATION,
                format!(
                    "expanding generic instantiation: more than {MAX_INSTANCES} distinct concrete instances were demanded (at {}); the generic recursion does not converge",
                    Self::format_instance(&info.canonical, &arguments)
                ),
                call_span,
                "too many generic instances",
            );
            self.aborted = true;
            return;
        }
        if self.local_function(&info.canonical).is_none() {
            self.push_diagnostic(
                codes::INVALID_INSTANTIATION,
                format!(
                    "cannot monomorphize imported or missing generic function `{}`",
                    info.canonical
                ),
                call_span,
                "no local generic body is available for native lowering",
            );
            return;
        }
        let substitutions: Vec<(String, Type)> = info
            .generics
            .iter()
            .map(|generic| generic.name.clone())
            .zip(arguments.iter().cloned())
            .collect();
        // Validate the concrete signature as well as the type arguments so a
        // malformed declaration cannot leak an unresolved type into SIR.
        let mut signature_ok = self.validate_type(
            &info.result.substitute(&substitutions),
            info.span,
            &format!("signature of `{}`", info.canonical),
        );
        for parameter in &info.parameters {
            signature_ok &= self.validate_type(
                &parameter.ty.substitute(&substitutions),
                info.span,
                &format!("signature of `{}`", info.canonical),
            );
        }
        if !signature_ok {
            return;
        }
        let mut new_chain = chain.to_vec();
        new_chain.push(Self::format_instance(&info.canonical, &arguments));
        let index = self.pending.len();
        self.pending_by_symbol.insert(symbol.clone(), index);
        self.pending.push(Pending {
            canonical: info.canonical.clone(),
            symbol,
            arguments,
            substitutions,
            declaration_span: info.span,
            depth: depth + 1,
            chain: new_chain,
        });
    }

    fn check_call(
        &mut self,
        expression: &Expression,
        substitutions: &[(String, Type)],
        depth: usize,
        chain: &[String],
    ) {
        let Some(call) = self.typed.calls.get(&expression.id).cloned() else {
            return;
        };
        match call {
            ResolvedCall::Function {
                canonical,
                type_arguments,
            } => {
                let Some(info) = self.find_function(&canonical) else {
                    self.push_diagnostic(
                        codes::INVALID_INSTANTIATION,
                        format!("call to unknown function `{canonical}` during monomorphization"),
                        expression.span,
                        "invalid instantiation",
                    );
                    return;
                };
                if info.generics.is_empty() {
                    return;
                }
                if type_arguments.len() != info.generics.len() {
                    self.push_diagnostic(
                        codes::INVALID_INSTANTIATION,
                        format!(
                            "generic function `{}` expects {} type argument(s), found {}",
                            info.name,
                            info.generics.len(),
                            type_arguments.len()
                        ),
                        expression.span,
                        "wrong number of type arguments",
                    );
                    return;
                }
                let arguments: Vec<Type> = type_arguments
                    .iter()
                    .map(|ty| ty.substitute(substitutions))
                    .collect();
                let mut ok = true;
                for argument in &arguments {
                    ok &= self.validate_type(
                        argument,
                        expression.span,
                        &format!("instantiation of `{}`", info.canonical),
                    );
                }
                if !ok {
                    return;
                }
                if !self.check_bounds(
                    &info.generics,
                    &arguments,
                    expression.span,
                    &format!("instantiation of `{}`", info.canonical),
                ) {
                    return;
                }
                self.demand_function(&info, arguments, expression.span, depth, chain);
            }
            ResolvedCall::Structure {
                canonical,
                type_arguments,
            } => {
                let arguments: Vec<Type> = type_arguments
                    .iter()
                    .map(|ty| ty.substitute(substitutions))
                    .collect();
                self.validate_named_instantiation(
                    expression.span,
                    &canonical,
                    &arguments,
                    "structure construction",
                );
            }
            ResolvedCall::ChoiceCase {
                choice,
                type_arguments,
                ..
            } => {
                let arguments: Vec<Type> = type_arguments
                    .iter()
                    .map(|ty| ty.substitute(substitutions))
                    .collect();
                self.validate_named_instantiation(
                    expression.span,
                    &choice,
                    &arguments,
                    "choice construction",
                );
            }
            ResolvedCall::Method { receiver, .. } => {
                let receiver = receiver.substitute(substitutions);
                self.validate_type(&receiver, expression.span, "method receiver type");
            }
            ResolvedCall::FunctionValue | ResolvedCall::Builtin { .. } => {}
        }
    }

    fn validate_named_instantiation(
        &mut self,
        span: Span,
        canonical: &str,
        arguments: &[Type],
        context: &str,
    ) {
        let generics = if let Some(structure) = self.find_structure(canonical) {
            Some((structure.name.clone(), structure.generics.clone()))
        } else {
            self.find_choice(canonical)
                .map(|choice| (choice.name.clone(), choice.generics.clone()))
        };
        let Some((name, generics)) = generics else {
            return;
        };
        if generics.is_empty() {
            return;
        }
        if generics.len() != arguments.len() {
            self.push_diagnostic(
                codes::INVALID_INSTANTIATION,
                format!(
                    "{context} `{name}` expects {} type argument(s), found {}",
                    generics.len(),
                    arguments.len()
                ),
                span,
                "wrong number of type arguments",
            );
            return;
        }
        for argument in arguments {
            self.validate_type(argument, span, context);
        }
        self.check_bounds(&generics, arguments, span, context);
    }

    fn validate_type_at_node(
        &mut self,
        node_id: sushi_syntax::NodeId,
        span: Span,
        substitutions: &[(String, Type)],
        context: &str,
    ) {
        if let Some(ty) = self.typed.type_of(node_id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, span, context);
        }
        if let Some(ty) = self.typed.binding_types.get(&node_id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, span, context);
        }
    }

    fn scan_block(
        &mut self,
        block: &'a Block,
        substitutions: &[(String, Type)],
        depth: usize,
        chain: &[String],
    ) {
        for statement in &block.statements {
            if self.aborted {
                break;
            }
            self.scan_statement(statement, substitutions, depth, chain);
        }
    }

    fn scan_statement(
        &mut self,
        statement: &'a Statement,
        substitutions: &[(String, Type)],
        depth: usize,
        chain: &[String],
    ) {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                self.validate_type_at_node(
                    remember.name.id,
                    remember.name.span,
                    substitutions,
                    "local binding type",
                );
                if let Some(ty) = remember.ty.as_ref() {
                    let _ = ty;
                }
                self.scan_expression(&remember.value, substitutions, depth, chain);
            }
            StatementKind::Set(set) => {
                self.scan_place(&set.target, substitutions, depth, chain);
                self.scan_expression(&set.value, substitutions, depth, chain);
            }
            StatementKind::Show(expression) => {
                self.scan_expression(expression, substitutions, depth, chain);
            }
            StatementKind::GiveBack(Some(expression)) => {
                self.scan_expression(expression, substitutions, depth, chain);
            }
            StatementKind::GiveBack(None)
            | StatementKind::StopRepeating
            | StatementKind::ContinueRepeating => {}
            StatementKind::When(when) => {
                for branch in &when.branches {
                    if self.aborted {
                        break;
                    }
                    self.scan_expression(&branch.condition, substitutions, depth, chain);
                    self.scan_block(&branch.block, substitutions, depth, chain);
                }
                if let Some(otherwise) = &when.otherwise {
                    self.scan_block(otherwise, substitutions, depth, chain);
                }
            }
            StatementKind::Repeat(repeat) => match &repeat.clause {
                RepeatClause::Range { variable, from, to } => {
                    self.validate_type_at_node(
                        variable.id,
                        variable.span,
                        substitutions,
                        "loop variable type",
                    );
                    self.scan_expression(from, substitutions, depth, chain);
                    self.scan_expression(to, substitutions, depth, chain);
                    self.scan_block(&repeat.body, substitutions, depth, chain);
                }
                RepeatClause::ForEach {
                    variable,
                    collection,
                    ..
                } => {
                    self.validate_type_at_node(
                        variable.id,
                        variable.span,
                        substitutions,
                        "loop variable type",
                    );
                    self.scan_expression(collection, substitutions, depth, chain);
                    self.scan_block(&repeat.body, substitutions, depth, chain);
                }
                RepeatClause::ForEachMap {
                    key,
                    value,
                    collection,
                    ..
                } => {
                    self.validate_type_at_node(key.id, key.span, substitutions, "loop key type");
                    self.validate_type_at_node(
                        value.id,
                        value.span,
                        substitutions,
                        "loop value type",
                    );
                    self.scan_expression(collection, substitutions, depth, chain);
                    self.scan_block(&repeat.body, substitutions, depth, chain);
                }
                RepeatClause::While { condition } => {
                    self.scan_expression(condition, substitutions, depth, chain);
                    self.scan_block(&repeat.body, substitutions, depth, chain);
                }
            },
            StatementKind::Inspect(inspect) => {
                self.scan_expression(&inspect.value, substitutions, depth, chain);
                for case in &inspect.cases {
                    if self.aborted {
                        break;
                    }
                    self.scan_pattern(&case.pattern, substitutions);
                    if let Some(guard) = &case.guard {
                        self.scan_expression(guard, substitutions, depth, chain);
                    }
                    self.scan_block(&case.block, substitutions, depth, chain);
                }
                if let Some(otherwise) = &inspect.otherwise {
                    self.scan_block(otherwise, substitutions, depth, chain);
                }
            }
            StatementKind::Attempt(attempt) => {
                self.scan_expression(&attempt.value, substitutions, depth, chain);
                if let Some(binding) = &attempt.binding {
                    self.validate_type_at_node(
                        binding.id,
                        binding.span,
                        substitutions,
                        "attempt binding type",
                    );
                }
                self.validate_type_at_node(
                    attempt.handler.id,
                    attempt.handler.span,
                    substitutions,
                    "attempt handler type",
                );
                self.scan_block(&attempt.otherwise, substitutions, depth, chain);
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                self.scan_block(block, substitutions, depth, chain);
            }
            StatementKind::Store(store) => {
                self.scan_expression(&store.value, substitutions, depth, chain);
                self.scan_expression(&store.pointer, substitutions, depth, chain);
            }
            StatementKind::Expression(expression) => {
                self.scan_expression(expression, substitutions, depth, chain);
            }
        }
    }

    fn scan_place(
        &mut self,
        place: &'a Place,
        substitutions: &[(String, Type)],
        depth: usize,
        chain: &[String],
    ) {
        if let Some(ty) = self.typed.place_types.get(&place.id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, place.span, "place type");
        }
        match &place.kind {
            PlaceKind::Field { base, .. } => self.scan_place(base, substitutions, depth, chain),
            PlaceKind::Index { base, index } => {
                self.scan_place(base, substitutions, depth, chain);
                self.scan_expression(index, substitutions, depth, chain);
            }
            PlaceKind::Missing | PlaceKind::This | PlaceKind::Identifier(_) => {}
        }
    }

    fn scan_pattern(&mut self, pattern: &'a Pattern, substitutions: &[(String, Type)]) {
        if let Some(ty) = self.typed.pattern_types.get(&pattern.id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, pattern.span, "pattern type");
        }
        if let Some(ty) = self.typed.binding_types.get(&pattern.id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, pattern.span, "pattern binding type");
        }
        match &pattern.kind {
            PatternKind::Box(inner)
            | PatternKind::Some(inner)
            | PatternKind::Success(inner)
            | PatternKind::Failure(inner) => self.scan_pattern(inner, substitutions),
            PatternKind::Constructor { arguments, .. } => {
                for argument in arguments {
                    self.scan_pattern(argument, substitutions);
                }
            }
            PatternKind::Identifier(identifier) => {
                if let Some(ty) = self.typed.binding_types.get(&identifier.id).cloned() {
                    let ty = ty.substitute(substitutions);
                    self.validate_type(&ty, identifier.span, "pattern binding type");
                }
            }
            PatternKind::Missing | PatternKind::None | PatternKind::Literal(_) => {}
        }
    }

    fn scan_expression(
        &mut self,
        expression: &'a Expression,
        substitutions: &[(String, Type)],
        depth: usize,
        chain: &[String],
    ) {
        if self.aborted {
            return;
        }
        if let Some(ty) = self.typed.expression_types.get(&expression.id).cloned() {
            let ty = ty.substitute(substitutions);
            self.validate_type(&ty, expression.span, "expression type");
        }
        self.check_call(expression, substitutions, depth, chain);
        match &expression.kind {
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::This
            | ExpressionKind::Identifier(_)
            | ExpressionKind::NullPointer { .. } => {}
            ExpressionKind::Parenthesized(inner)
            | ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner)
            | ExpressionKind::Unary { operand: inner, .. }
            | ExpressionKind::Convert { value: inner, .. }
            | ExpressionKind::Load { value: inner, .. } => {
                self.scan_expression(inner, substitutions, depth, chain);
            }
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.scan_expression(&entry.element, substitutions, depth, chain);
                    if let Some(value) = &entry.value {
                        self.scan_expression(value, substitutions, depth, chain);
                    }
                }
            }
            ExpressionKind::Closure(closure) => {
                for parameter in &closure.parameters {
                    self.validate_type_at_node(
                        parameter.id,
                        parameter.span,
                        substitutions,
                        "closure parameter type",
                    );
                }
                match &closure.body {
                    ClosureBody::Expression(inner) => {
                        self.scan_expression(inner, substitutions, depth, chain);
                    }
                    ClosureBody::Block(block) => {
                        self.scan_block(block, substitutions, depth, chain);
                    }
                }
            }
            ExpressionKind::AddressOf(place) => {
                self.scan_place(place, substitutions, depth, chain);
            }
            ExpressionKind::Call { callee, arguments } => {
                self.scan_expression(callee, substitutions, depth, chain);
                for argument in arguments {
                    self.scan_expression(&argument.value, substitutions, depth, chain);
                }
            }
            ExpressionKind::Field { receiver, .. } => {
                self.scan_expression(receiver, substitutions, depth, chain);
            }
            ExpressionKind::Index { receiver, index } => {
                self.scan_expression(receiver, substitutions, depth, chain);
                self.scan_expression(index, substitutions, depth, chain);
            }
            ExpressionKind::Binary { left, right, .. } => {
                self.scan_expression(left, substitutions, depth, chain);
                self.scan_expression(right, substitutions, depth, chain);
            }
        }
    }
}
