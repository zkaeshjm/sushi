#![forbid(unsafe_code)]
//! Type checking, generic instantiation, contract resolution and exhaustiveness
//! checking for Sushi.
//!
//! The checker operates on the parsed AST and a [`ModuleInterface`] produced by
//! `sushi-hir`. Resolved information is returned in side tables keyed by
//! [`NodeId`] so later phases never need to mutate the AST.

mod checker;

use std::collections::{BTreeMap, BTreeSet};

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, Type};
use sushi_syntax::ast::{Module, NodeId};

/// Stable identity of a local variable or parameter captured by a closure.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct VariableId(pub NodeId);

impl VariableId {
    /// Returns the underlying AST node identity.
    #[must_use]
    pub const fn node_id(self) -> NodeId {
        self.0
    }
}

/// Stable identity of one closure expression within a parsed module.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ClosureId(pub NodeId);

impl ClosureId {
    /// Returns the underlying AST expression node identity.
    #[must_use]
    pub const fn node_id(self) -> NodeId {
        self.0
    }
}

/// Identity of a closure inside a concrete monomorphized enclosing function.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ClosureInstanceId {
    /// Deterministic enclosing function symbol.
    pub enclosing_symbol: String,
    /// Source closure expression identity.
    pub closure_id: ClosureId,
}

/// Capture mechanism supported in M19.2.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CaptureMode {
    /// Copy Copy values or move non-Copy values into the environment.
    ByValue,
}

/// Ownership of one typed environment field.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CaptureOwnership {
    /// The field is a bitwise copy and the original binding remains initialized.
    Copy,
    /// The field owns a moved value and the original binding becomes moved.
    Owned,
}

/// Typed metadata for one captured variable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureCapture {
    /// Stable identity of the source binding.
    pub variable: VariableId,
    /// Source variable name.
    pub name: String,
    /// Resolved capture type before or after generic substitution.
    pub ty: Type,
    /// Source location of the capture use.
    pub span: sushi_source::Span,
    /// Supported capture mechanism.
    pub mode: CaptureMode,
    /// Copy or owned environment field behavior.
    pub ownership: CaptureOwnership,
    /// Deterministic field index.
    pub field_index: usize,
}

/// Typed one-field representation of a closure environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnvironmentField {
    /// Captured variable represented by this field.
    pub variable: VariableId,
    /// Field name used only for stable diagnostics and descriptor identity.
    pub name: String,
    /// Concrete or template capture type.
    pub ty: Type,
    /// Whether this field copies or owns its value.
    pub ownership: CaptureOwnership,
    /// Zero-based field index.
    pub field_index: usize,
}

/// Typed closure environment descriptor shared with later lowering stages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureEnvironmentDescriptor {
    /// Source closure expression identity.
    pub closure_id: ClosureId,
    /// Environment fields in deterministic capture order.
    pub fields: Vec<EnvironmentField>,
    /// Generic parameter substitutions associated with this template or instance.
    pub substitutions: Vec<(String, Type)>,
}

impl ClosureEnvironmentDescriptor {
    /// Returns whether this closure has no captured values.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Returns whether at least one field is an owned move capture.
    #[must_use]
    pub fn contains_owned_values(&self) -> bool {
        self.fields
            .iter()
            .any(|field| field.ownership == CaptureOwnership::Owned)
    }
}

/// Source-level callable representation for one closure expression.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureTypeInfo {
    /// Closure expression identity.
    pub closure_id: ClosureId,
    /// Existing structural function signature.
    pub signature: Type,
    /// Typed environment descriptor.
    pub environment: ClosureEnvironmentDescriptor,
}

/// A resolved name recorded for an identifier, field, or call path node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolvedName {
    /// Local binding or parameter.
    Local {
        /// Binding name.
        name: String,
        /// Binding type (including top-level view types where applicable).
        ty: Type,
        /// Whether the binding may be assigned through.
        mutable: bool,
    },
    /// Module-level constant.
    Constant {
        /// Canonical name.
        canonical: String,
        /// Constant type.
        ty: Type,
    },
    /// Module or imported function.
    Function {
        /// Canonical name.
        canonical: String,
    },
    /// Structure type.
    Structure {
        /// Canonical name.
        canonical: String,
    },
    /// Choice type.
    Choice {
        /// Canonical name.
        canonical: String,
    },
    /// Choice case constructor.
    ChoiceCase {
        /// Canonical choice name.
        choice: String,
        /// Case name.
        case: String,
    },
    /// Structure/choice field.
    Field {
        /// Field name.
        name: String,
    },
    /// Module import alias.
    Module {
        /// Canonical module name.
        module: String,
    },
    /// Contract name.
    Contract {
        /// Canonical name.
        canonical: String,
    },
    /// Compiler-known/prelude function or method.
    Builtin {
        /// Builtin name.
        name: String,
    },
}

/// A resolved call target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolvedCall {
    /// Free function or external.
    Function {
        /// Canonical name.
        canonical: String,
        /// Resolved type arguments in declaration order.
        type_arguments: Vec<Type>,
    },
    /// Method call through a contract implementation or built-in.
    Method {
        /// Method name.
        name: String,
        /// Receiver type after removing borrows and auto-derefs.
        receiver: Type,
    },
    /// Structure constructor.
    Structure {
        /// Canonical name.
        canonical: String,
        /// Resolved type arguments.
        type_arguments: Vec<Type>,
    },
    /// Choice case constructor.
    ChoiceCase {
        /// Canonical choice name.
        choice: String,
        /// Case name.
        case: String,
        /// Resolved type arguments.
        type_arguments: Vec<Type>,
    },
    /// Calling a function-typed value or closure.
    FunctionValue,
    /// Built-in expression constructor or helper.
    Builtin {
        /// Builtin name.
        name: String,
    },
}

/// Output of semantic checking for one module.
#[derive(Clone, Debug)]
pub struct TypedProgram {
    /// Inferred type for every expression node.
    pub expression_types: BTreeMap<NodeId, Type>,
    /// Type for every place node.
    pub place_types: BTreeMap<NodeId, Type>,
    /// Type for every pattern node.
    pub pattern_types: BTreeMap<NodeId, Type>,
    /// Type for every local/parameter/pattern binding declaration.
    pub binding_types: BTreeMap<NodeId, Type>,
    /// Resolved names for identifiers and paths.
    pub resolutions: BTreeMap<NodeId, ResolvedName>,
    /// Resolved calls keyed by call expression node.
    pub calls: BTreeMap<NodeId, ResolvedCall>,
    /// Semantic diagnostics in deterministic order.
    pub diagnostics: DiagnosticBag,
    /// Typed capture metadata keyed by closure expression.
    pub closure_captures: BTreeMap<ClosureId, Vec<ClosureCapture>>,
    /// Closure expression-to-function-type/environment metadata.
    pub closure_types: BTreeMap<ClosureId, ClosureTypeInfo>,
    /// Typed environment descriptors keyed by closure expression.
    pub closure_environments: BTreeMap<ClosureId, ClosureEnvironmentDescriptor>,
}

/// Returns whether `ty` implements the named contract, considering user
/// implementations visible through `interface` and its imports plus the
/// compiler-known built-in contract instances.
#[must_use]
pub fn implemented_contract(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    ty: &Type,
    contract: &str,
) -> bool {
    let base = strip_all(ty);
    let matches = |implementation: &sushi_hir::ImplementationInfo| {
        implementation.contract == contract && strip_all(&implementation.target) == base
    };
    if interface.implementations.iter().any(&matches) {
        return true;
    }
    for import in interface.imports.values() {
        if let Some(module) = catalog.get(&import.module) {
            if module.implementations.iter().any(&matches) {
                return true;
            }
        }
    }
    match (contract, &base) {
        (
            "Cloneable",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Text
            | Type::Nothing
            | Type::RawPointer(_)
            | Type::Handle(_),
        ) => true,
        (
            "Cloneable",
            Type::List(inner) | Type::Boxed(inner) | Type::Option(inner) | Type::Array(inner, _),
        ) => implemented_contract(interface, catalog, inner, "Cloneable"),
        ("Cloneable", Type::Map(k, v) | Type::Result(k, v)) => {
            implemented_contract(interface, catalog, k, "Cloneable")
                && implemented_contract(interface, catalog, v, "Cloneable")
        }
        ("Cloneable", Type::Shared(_) | Type::Lock(_) | Type::ChannelSender(_)) => true,
        ("Cloneable", Type::Named { name, .. }) => name == "Problem",
        (
            "Equal",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Text
            | Type::Nothing
            | Type::Handle(_),
        ) => true,
        ("Equal", Type::Option(inner)) => implemented_contract(interface, catalog, inner, "Equal"),
        ("Equal", Type::Result(a, b)) => {
            implemented_contract(interface, catalog, a, "Equal")
                && implemented_contract(interface, catalog, b, "Equal")
        }
        ("Equal", Type::Named { name, .. }) => name == "Problem",
        (
            "Ordered",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Text,
        ) => true,
        (
            "Addable" | "Subtractable" | "Multipliable" | "Dividable" | "Remainderable",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal,
        ) => true,
        (
            "Negatable",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal,
        ) => true,
        (
            "BitwiseNot",
            Type::WholeNumber | Type::NaturalNumber | Type::SmallWholeNumber | Type::Byte,
        ) => true,
        (
            "Displayable",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Text
            | Type::Nothing
            | Type::Handle(_),
        ) => true,
        (
            "Displayable",
            Type::Option(inner)
            | Type::List(inner)
            | Type::Array(inner, _)
            | Type::Boxed(inner)
            | Type::Shared(inner),
        ) => implemented_contract(interface, catalog, inner, "Displayable"),
        ("Displayable", Type::Result(a, b)) => {
            implemented_contract(interface, catalog, a, "Displayable")
                && implemented_contract(interface, catalog, b, "Displayable")
        }
        ("Displayable", Type::Named { name, .. }) => name == "Problem",
        (
            "Hashable",
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Truth
            | Type::Text
            | Type::Handle(_),
        ) => true,
        ("Cleanup", _) => false,
        _ => false,
    }
}

fn strip_all(ty: &Type) -> Type {
    match ty {
        Type::Borrowed(inner)
        | Type::Changing(inner)
        | Type::Boxed(inner)
        | Type::Shared(inner) => strip_all(inner),
        other => other.clone(),
    }
}

/// Canonical structural Copy classification used by type checking, ownership
/// analysis and closure environment generation.
///
/// A type is Copy when it is a primitive pointer-like value, a structural
/// aggregate whose fields/cases are all Copy, and no `Cleanup` implementation
/// applies to it. The classification is computed from the current module
/// interface plus its visible imports and the prelude. Recursive nominal
/// types are conservatively rejected as non-Copy instead of recursing forever.
#[must_use]
pub fn is_copy_type(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    ty: &Type,
) -> bool {
    let prelude = sushi_hir::prelude_interface();
    let mut visiting = Vec::new();
    is_copy_type_inner(interface, catalog, &prelude, ty, &mut visiting)
}

fn is_copy_type_inner(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    prelude: &ModuleInterface,
    ty: &Type,
    visiting: &mut Vec<Type>,
) -> bool {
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
        Type::Array(inner, _) | Type::Option(inner) => {
            is_copy_type_inner(interface, catalog, prelude, inner, visiting)
        }
        Type::Result(success, failure) => {
            is_copy_type_inner(interface, catalog, prelude, success, visiting)
                && is_copy_type_inner(interface, catalog, prelude, failure, visiting)
        }
        Type::Borrowed(inner) | Type::Changing(inner) => {
            is_copy_type_inner(interface, catalog, prelude, inner, visiting)
        }
        Type::Named { name, arguments } => {
            if visiting.contains(ty) {
                return false;
            }
            visiting.push(ty.clone());
            let has_cleanup = has_cleanup_implementation(interface, catalog, ty);
            let result = if has_cleanup {
                false
            } else if let Some(structure) =
                find_structure_interface(interface, catalog, prelude, name)
            {
                let substitutions: Vec<(String, Type)> = structure
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(arguments.iter().cloned())
                    .collect();
                structure.fields.iter().all(|field| {
                    is_copy_type_inner(
                        interface,
                        catalog,
                        prelude,
                        &field.ty.substitute(&substitutions),
                        visiting,
                    )
                })
            } else if let Some(choice) = find_choice_interface(interface, catalog, prelude, name) {
                let substitutions: Vec<(String, Type)> = choice
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(arguments.iter().cloned())
                    .collect();
                choice.cases.iter().all(|case| {
                    case.fields.iter().all(|field| {
                        is_copy_type_inner(
                            interface,
                            catalog,
                            prelude,
                            &field.ty.substitute(&substitutions),
                            visiting,
                        )
                    })
                })
            } else {
                false
            };
            if let Some(position) = visiting.iter().position(|candidate| candidate == ty) {
                visiting.remove(position);
            }
            result
        }
        _ => false,
    }
}

fn has_cleanup_implementation(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    ty: &Type,
) -> bool {
    let base = strip_all(ty);
    let matches = |implementation: &sushi_hir::ImplementationInfo| {
        implementation.contract == "Cleanup" && strip_all(&implementation.target) == base
    };
    if interface.implementations.iter().any(&matches) {
        return true;
    }
    interface.imports.values().any(|import| {
        catalog
            .get(&import.module)
            .is_some_and(|module| module.implementations.iter().any(&matches))
    })
}

fn find_structure_interface(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    prelude: &ModuleInterface,
    canonical: &str,
) -> Option<sushi_hir::interface::StructureInfo> {
    if let Some(found) = interface
        .structures
        .values()
        .find(|structure| structure.canonical == canonical)
    {
        return Some(found.clone());
    }
    if let Some(found) = prelude
        .structures
        .values()
        .find(|structure| structure.canonical == canonical)
    {
        return Some(found.clone());
    }
    for module in catalog.values() {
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

fn find_choice_interface(
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    prelude: &ModuleInterface,
    canonical: &str,
) -> Option<sushi_hir::interface::ChoiceInfo> {
    if let Some(found) = interface
        .choices
        .values()
        .find(|choice| choice.canonical == canonical)
    {
        return Some(found.clone());
    }
    if let Some(found) = prelude
        .choices
        .values()
        .find(|choice| choice.canonical == canonical)
    {
        return Some(found.clone());
    }
    for module in catalog.values() {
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

impl TypedProgram {
    /// Returns the inferred type of an expression, place or pattern node.
    #[must_use]
    pub fn type_of(&self, id: NodeId) -> Option<&Type> {
        self.expression_types
            .get(&id)
            .or_else(|| self.place_types.get(&id))
            .or_else(|| self.pattern_types.get(&id))
    }

    /// Validates closure metadata invariants that do not require concrete generic substitution.
    #[must_use]
    pub fn validate_closure_metadata(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for (closure_id, descriptor) in &self.closure_environments {
            if descriptor.closure_id != *closure_id {
                errors.push(format!(
                    "closure environment identity mismatch for closure {:?}",
                    closure_id
                ));
            }
            let mut seen_variables = BTreeSet::new();
            for (expected_index, field) in descriptor.fields.iter().enumerate() {
                if field.field_index != expected_index {
                    errors.push(format!(
                        "closure {:?} has invalid field index {} (expected {})",
                        closure_id, field.field_index, expected_index
                    ));
                }
                if !seen_variables.insert(field.variable) {
                    errors.push(format!(
                        "closure {:?} has duplicate capture variable {:?}",
                        closure_id, field.variable
                    ));
                }
                if field.ty.has_variable() {
                    errors.push(format!(
                        "closure {:?} capture `{}` has an unresolved inference variable",
                        closure_id, field.name
                    ));
                }
            }
            if let Some(captures) = self.closure_captures.get(closure_id) {
                if captures.len() != descriptor.fields.len() {
                    errors.push(format!(
                        "closure {:?} has inconsistent capture and environment field counts",
                        closure_id
                    ));
                }
                for capture in captures {
                    if capture.field_index >= descriptor.fields.len()
                        || descriptor.fields[capture.field_index].variable != capture.variable
                    {
                        errors.push(format!(
                            "closure {:?} has inconsistent capture field {}",
                            closure_id, capture.field_index
                        ));
                    }
                }
            } else if !descriptor.fields.is_empty() {
                errors.push(format!(
                    "closure {:?} environment has fields but no capture metadata",
                    closure_id
                ));
            }
        }
        errors
    }
}

/// Type-checks one parsed module against its interface and loaded module catalog.
#[must_use]
pub fn check_module(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
) -> TypedProgram {
    checker::check(module, interface, catalog)
}
