//! Typed closure metadata and SIR value-type helpers.
//!
//! These structures are deliberately owned by `sushi-ir`: the lowering stage
//! copies the validated M19.3 environment program into a `Module` so that SIR
//! verification is self-contained and malformed SIR can be rejected directly.

use std::fmt;

use sushi_hir::Type;
use sushi_source::Span;
use sushi_types::{CaptureOwnership, ClosureId, VariableId};

use crate::ValueId;

/// Structural function signature used by function values, function pointers
/// and concrete closure values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionSignature {
    /// Source parameter types in declaration order.
    pub parameters: Vec<Type>,
    /// Source result type.
    pub result: Type,
}

impl FunctionSignature {
    /// Extracts a signature from a source `function from (...) to R` type.
    #[must_use]
    pub fn from_function_type(ty: &Type) -> Option<Self> {
        let Type::Function { parameters, result } = ty else {
            return None;
        };
        Some(Self {
            parameters: parameters.clone(),
            result: (**result).clone(),
        })
    }

    /// Builds the source structural function type for this signature.
    #[must_use]
    pub fn as_function_type(&self) -> Type {
        Type::Function {
            parameters: self.parameters.clone(),
            result: Box::new(self.result.clone()),
        }
    }
}

/// SIR-level value type. Ordinary source types stay inside `Value`, while
/// callable values, function pointers, concrete closures and environment
/// values are explicitly distinguished.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SirType {
    /// Ordinary source-typed SSA value.
    Value(Type),
    /// Structural callable value (`Type::Function` at source level).
    FunctionValue(FunctionSignature),
    /// A concrete named-function pointer.
    FunctionPointer(FunctionSignature),
    /// A concrete closure value carrying a definition and structural signature.
    Closure {
        /// Deterministic closure definition identity.
        definition: String,
        /// Structural callable signature.
        signature: FunctionSignature,
    },
    /// A concrete closure environment value.
    Environment(String),
    /// A stack slot pointer holding a concrete closure value.
    ClosurePointer(String),
}

impl SirType {
    /// Converts a source-level type into a SIR value type.
    #[must_use]
    pub fn from_source_type(ty: &Type) -> Self {
        if let Some(signature) = FunctionSignature::from_function_type(ty) {
            Self::FunctionValue(signature)
        } else {
            Self::Value(ty.clone())
        }
    }

    /// Returns the ordinary source type when this value is not closure-specific.
    #[must_use]
    pub fn source_type(&self) -> Option<Type> {
        match self {
            Self::Value(ty) => Some(ty.clone()),
            Self::FunctionValue(signature) => Some(signature.as_function_type()),
            Self::FunctionPointer(_)
            | Self::Closure { .. }
            | Self::Environment(_)
            | Self::ClosurePointer(_) => None,
        }
    }

    /// Returns whether this is a structural callable value or function pointer.
    #[must_use]
    pub const fn is_callable(&self) -> bool {
        matches!(self, Self::FunctionValue(_) | Self::FunctionPointer(_))
    }

    /// Returns whether this value is a concrete closure.
    #[must_use]
    pub const fn is_closure(&self) -> bool {
        matches!(self, Self::Closure { .. })
    }

    /// Returns whether this value is a closure environment.
    #[must_use]
    pub const fn is_environment(&self) -> bool {
        matches!(self, Self::Environment(_))
    }
}

impl fmt::Display for SirType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(ty) => write!(formatter, "{ty}"),
            Self::FunctionValue(signature) => write!(formatter, "function value {}", signature),
            Self::FunctionPointer(signature) => {
                write!(formatter, "function pointer {}", signature)
            }
            Self::Closure {
                definition,
                signature,
            } => write!(formatter, "closure {definition} {signature}"),
            Self::Environment(id) => write!(formatter, "environment {id}"),
            Self::ClosurePointer(definition) => {
                write!(formatter, "closure slot for {definition}")
            }
        }
    }
}

impl fmt::Display for FunctionSignature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("from (")?;
        for (index, parameter) in self.parameters.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            write!(formatter, "{parameter}")?;
        }
        write!(formatter, ") to {}", self.result)
    }
}

/// Generic instantiation identity copied from closure environment generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureGenericInstance {
    /// Canonical source declaration name.
    pub canonical: String,
    /// Concrete monomorphized enclosing symbol.
    pub symbol: String,
    /// Concrete type arguments in declaration order.
    pub arguments: Vec<Type>,
    /// Generic parameter substitutions.
    pub substitutions: Vec<(String, Type)>,
}

/// One ordered concrete field of a closure environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureEnvironmentField {
    /// Zero-based field index.
    pub field_index: usize,
    /// Source binding represented by this field.
    pub variable: VariableId,
    /// Source capture name.
    pub name: String,
    /// Concrete capture type.
    pub ty: Type,
    /// Copy or owned-move capture class.
    pub ownership: CaptureOwnership,
    /// Capture use location.
    pub span: Span,
    /// Byte offset in the environment.
    pub offset: u64,
    /// Field size in bytes.
    pub size: u64,
    /// Field alignment in bytes.
    pub align: u64,
    /// Whether construction must initialize this field.
    pub requires_initialization: bool,
}

/// Canonical target-aware layout of an environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureEnvironmentLayout {
    /// Canonical data-layout target.
    pub target: String,
    /// Total environment size in bytes.
    pub size: u64,
    /// Environment alignment in bytes.
    pub align: u64,
}

/// Storage policy copied from environment generation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ClosureStoragePolicy {
    /// Empty environments need no allocated storage.
    NoStorage,
    /// Stack environment storage.
    Stack,
    /// Heap environment storage.
    Heap,
    /// Storage decision deferred until escape analysis.
    Deferred,
}

/// Explicit PIR capture initialization operation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ClosureCaptureOperation {
    /// Copy a Copy capture; the source remains initialized.
    Copy,
    /// Move an owned capture; the source becomes moved.
    Move,
}

/// Ownership/initialization state used by closure metadata plans.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ClosureOwnershipState {
    /// Not yet initialized.
    Uninitialized,
    /// Initialized and usable.
    Initialized,
    /// Moved out and unavailable.
    Moved,
}

/// Source identity of one environment initialization step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClosureInitializationSource {
    /// Source binding in the current construction scope.
    Binding {
        /// Source binding identity.
        variable: VariableId,
        /// Source binding name.
        name: String,
        /// Capture use location.
        span: Span,
    },
    /// Matching field of an enclosing closure environment.
    EnclosingField {
        /// Enclosing environment identity.
        environment_id: String,
        /// Enclosing closure identity.
        closure_id: ClosureId,
        /// Field index in the enclosing environment.
        field_index: usize,
    },
}

/// One deterministic environment initialization step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureInitializationStep {
    /// Zero-based step order.
    pub order: usize,
    /// Destination field index.
    pub field_index: usize,
    /// Destination field name.
    pub field_name: String,
    /// Destination concrete field type.
    pub field_type: Type,
    /// Copy or move operation.
    pub operation: ClosureCaptureOperation,
    /// Source identity.
    pub source: ClosureInitializationSource,
    /// Source state before the operation.
    pub source_state_before: ClosureOwnershipState,
    /// Source state after the operation.
    pub source_state_after: ClosureOwnershipState,
    /// Destination field state before the operation.
    pub field_state_before: ClosureOwnershipState,
    /// Destination field state after the operation.
    pub field_state_after: ClosureOwnershipState,
    /// Source location of the capture use.
    pub span: Span,
}

/// Deterministic initialization plan for an environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureInitializationPlan {
    /// Environment being initialized.
    pub environment_id: String,
    /// Ordered initialization steps.
    pub steps: Vec<ClosureInitializationStep>,
    /// Field states before construction.
    pub initial_field_states: Vec<ClosureOwnershipState>,
    /// Field states after complete construction.
    pub final_field_states: Vec<ClosureOwnershipState>,
    /// Whether cleanup only considers the initialized prefix.
    pub prefix_only: bool,
}

/// Complete concrete closure environment metadata stored in SIR.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureEnvironment {
    /// Stable concrete environment identity.
    pub environment_id: String,
    /// Source closure expression identity.
    pub closure_id: ClosureId,
    /// Concrete enclosing symbol.
    pub enclosing_symbol: String,
    /// Optional concrete generic instantiation identity.
    pub generic_instance: Option<ClosureGenericInstance>,
    /// Ordered concrete fields.
    pub fields: Vec<ClosureEnvironmentField>,
    /// Canonical layout.
    pub layout: ClosureEnvironmentLayout,
    /// Storage policy.
    pub storage_policy: ClosureStoragePolicy,
    /// Immediate enclosing closure.
    pub parent_closure: Option<ClosureId>,
    /// Concrete environment of the immediate enclosing closure.
    pub parent_environment: Option<String>,
    /// Directly nested child environments.
    pub nested_environments: Vec<String>,
    /// Deterministic initialization plan.
    pub initialization: ClosureInitializationPlan,
}

impl ClosureEnvironment {
    /// Returns the field representing a captured source binding.
    #[must_use]
    pub fn field_for_variable(&self, variable: VariableId) -> Option<&ClosureEnvironmentField> {
        self.fields.iter().find(|field| field.variable == variable)
    }

    /// Returns the destination field index for a captured source binding.
    #[must_use]
    pub fn field_index_for_variable(&self, variable: VariableId) -> Option<usize> {
        self.field_for_variable(variable)
            .map(|field| field.field_index)
    }

    /// Returns whether the environment has no fields.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

/// Concrete closure definition stored in SIR.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureDefinition {
    /// Deterministic closure definition identity.
    pub definition_id: String,
    /// Environment identity associated with this closure.
    pub environment_id: String,
    /// Associated concrete environment.
    pub source_closure_id: ClosureId,
    /// Concrete enclosing function/method symbol.
    pub enclosing_symbol: String,
    /// Structural callable signature.
    pub signature: FunctionSignature,
    /// Generated closure body function symbol.
    pub body_symbol: String,
    /// Optional generic instantiation identity.
    pub generic_instance: Option<ClosureGenericInstance>,
}

/// Metadata attached to a generated closure body function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureFunctionMetadata {
    /// Closure definition implemented by this function body.
    pub definition_id: String,
    /// Environment identity passed by the hidden first parameter.
    pub environment_id: String,
    /// Hidden environment parameter SSA value.
    pub environment_parameter: ValueId,
}

/// Source of a value stored into an environment field by SIR.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClosureCaptureSource {
    /// A concrete SSA value in the current function.
    Value(ValueId),
    /// A field read from an enclosing environment value.
    EnclosingField {
        /// Enclosing environment SSA value.
        environment: ValueId,
        /// Source field index.
        field_index: u32,
    },
}

/// Deterministic debug/display helper for one metadata field.
impl fmt::Display for ClosureEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "environment {} for closure {:?} in {} ({} field(s), size {}, align {}, {:?})",
            self.environment_id,
            self.closure_id,
            self.enclosing_symbol,
            self.fields.len(),
            self.layout.size,
            self.layout.align,
            self.storage_policy
        )
    }
}
