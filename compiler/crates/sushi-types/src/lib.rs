#![forbid(unsafe_code)]
//! Type checking, generic instantiation, contract resolution and exhaustiveness
//! checking for Sushi.
//!
//! The checker operates on the parsed AST and a [`ModuleInterface`] produced by
//! `sushi-hir`. Resolved information is returned in side tables keyed by
//! [`NodeId`] so later phases never need to mutate the AST.

mod checker;

use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, Type};
use sushi_syntax::ast::{Module, NodeId};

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
