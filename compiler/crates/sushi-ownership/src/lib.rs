#![forbid(unsafe_code)]
//! Definite initialization, move checking, borrow checking, region escape and
//! Sendable/Shareable boundary analysis for Sushi.

mod cfg;
mod checker;

use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, Type};
use sushi_source::Span;
use sushi_syntax::ast::Module;
use sushi_types::{
    CaptureOwnership, ClosureId, ResolvedCall, ResolvedName, TypedProgram, VariableId, is_copy_type,
};

/// Ownership fact recorded at one closure capture use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureCaptureFact {
    /// Source closure expression identity.
    pub closure_id: ClosureId,
    /// Captured source binding identity.
    pub variable: VariableId,
    /// Source binding name.
    pub name: String,
    /// Concrete capture type in the analyzed instance.
    pub ty: Type,
    /// Source location of the capture use.
    pub span: Span,
    /// Resulting copy or owned-move classification.
    pub ownership: CaptureOwnership,
    /// Deterministic field index in the closure environment.
    pub field_index: usize,
}

/// Result of ownership and borrow analysis.
#[derive(Clone, Debug)]
pub struct OwnershipOutput {
    /// Ownership, borrow, region and concurrency diagnostics.
    pub diagnostics: DiagnosticBag,
    /// Structured capture facts keyed by source closure identity.
    pub closure_captures: BTreeMap<ClosureId, Vec<ClosureCaptureFact>>,
}

/// Checks ownership, moves, borrows, scratch regions and thread boundaries.
#[must_use]
pub fn check_ownership(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> OwnershipOutput {
    run(module, interface, catalog, typed)
}

/// Checks ownership of one concrete generic function instance after
/// substituting its type arguments throughout the signature and typed side
/// tables. This ensures generic bodies are checked with concrete ownership
/// semantics rather than with unresolved type parameters.
#[must_use]
pub fn check_ownership_instance(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
    canonical: &str,
    substitutions: &[(String, Type)],
) -> OwnershipOutput {
    let Some(declaration) = module.declarations.iter().find(|declaration| {
        matches!(&declaration.kind, sushi_syntax::ast::DeclarationKind::Function(function)
            if interface
                .functions
                .get(&function.name.name)
                .is_some_and(|info| info.canonical == canonical))
    }) else {
        return OwnershipOutput {
            diagnostics: DiagnosticBag::new(),
            closure_captures: BTreeMap::new(),
        };
    };
    let synthetic = Module {
        id: module.id,
        span: module.span,
        declarations: vec![declaration.clone()],
    };
    let mut local_interface = interface.clone();
    if let Some((_, info)) = local_interface
        .functions
        .iter_mut()
        .find(|(_, info)| info.canonical == canonical)
    {
        info.generics.clear();
        for parameter in &mut info.parameters {
            parameter.ty = parameter.ty.substitute(substitutions);
        }
        info.result = info.result.substitute(substitutions);
    }
    let instance_typed = substitute_typed(typed, substitutions, interface, catalog);
    run(&synthetic, &local_interface, catalog, &instance_typed)
}

fn substitute_typed(
    typed: &TypedProgram,
    substitutions: &[(String, Type)],
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
) -> TypedProgram {
    let substitute = |ty: &Type| ty.substitute(substitutions);
    let mut result = typed.clone();
    for ty in result.expression_types.values_mut() {
        *ty = substitute(ty);
    }
    for ty in result.place_types.values_mut() {
        *ty = substitute(ty);
    }
    for ty in result.pattern_types.values_mut() {
        *ty = substitute(ty);
    }
    for ty in result.binding_types.values_mut() {
        *ty = substitute(ty);
    }
    for name in result.resolutions.values_mut() {
        match name {
            ResolvedName::Local { ty, .. } | ResolvedName::Constant { ty, .. } => {
                *ty = substitute(ty);
            }
            _ => {}
        }
    }
    for call in result.calls.values_mut() {
        match call {
            ResolvedCall::Function { type_arguments, .. }
            | ResolvedCall::Structure { type_arguments, .. }
            | ResolvedCall::ChoiceCase { type_arguments, .. } => {
                for argument in type_arguments {
                    *argument = substitute(argument);
                }
            }
            ResolvedCall::Method { receiver, .. } => {
                *receiver = substitute(receiver);
            }
            ResolvedCall::FunctionValue | ResolvedCall::Builtin { .. } => {}
        }
    }
    for captures in result.closure_captures.values_mut() {
        for capture in captures {
            capture.ty = substitute(&capture.ty);
            capture.ownership = concrete_capture_ownership(interface, catalog, &capture.ty);
        }
    }
    for environment in result.closure_environments.values_mut() {
        for field in &mut environment.fields {
            field.ty = substitute(&field.ty);
            field.ownership = concrete_capture_ownership(interface, catalog, &field.ty);
        }
        for (_, ty) in &mut environment.substitutions {
            *ty = substitute(ty);
        }
    }
    let environments = result.closure_environments.clone();
    for (closure_id, info) in &mut result.closure_types {
        info.signature = substitute(&info.signature);
        if let Some(environment) = environments.get(closure_id) {
            info.environment = environment.clone();
        } else if let Some(environment) = result.closure_environments.get(closure_id) {
            info.environment = environment.clone();
        }
    }
    result
}

fn concrete_capture_ownership(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    ty: &Type,
) -> CaptureOwnership {
    if is_copy_type(interface, catalog, ty) {
        CaptureOwnership::Copy
    } else {
        CaptureOwnership::Owned
    }
}

fn run(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> OwnershipOutput {
    let mut diagnostics = DiagnosticBag::new();
    let mut seen = std::collections::BTreeSet::new();
    for diagnostic in cfg::analyze(module, interface, catalog, typed).iter() {
        let key = (
            diagnostic.code.as_str(),
            diagnostic.primary.span.start(),
            diagnostic.primary.span.end(),
            diagnostic.message.clone(),
        );
        if seen.insert(key) {
            diagnostics.push(diagnostic.clone());
        }
    }
    let checked = checker::check(module, interface, catalog, typed);
    for diagnostic in checked.diagnostics.iter() {
        let key = (
            diagnostic.code.as_str(),
            diagnostic.primary.span.start(),
            diagnostic.primary.span.end(),
            diagnostic.message.clone(),
        );
        if seen.insert(key) {
            diagnostics.push(diagnostic.clone());
        }
    }
    let mut all = diagnostics.into_vec();
    all.sort_by_key(|diagnostic| {
        (
            diagnostic.primary.span.file().raw(),
            diagnostic.primary.span.start(),
        )
    });
    let mut bag = DiagnosticBag::new();
    for diagnostic in all {
        bag.push(diagnostic);
    }
    OwnershipOutput {
        diagnostics: bag,
        closure_captures: checked.closure_captures,
    }
}
