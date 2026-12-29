#![forbid(unsafe_code)]
//! Concrete closure environment generation for Milestone 19.3.
//!
//! This crate consumes verified typed capture metadata, monomorphized concrete
//! descriptors and ownership capture facts. It produces deterministic,
//! concrete environment representations with canonical layouts and explicit
//! initialization plans. It intentionally does not emit SIR closure operations,
//! allocate runtime environments, lower closure ABI values or generate drop
//! glue; those remain later milestones.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fmt::Write as _;

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_hir::Type;
use sushi_hir::interface::ModuleInterface;
use sushi_ir::{DataLayout, EnumLayout};
use sushi_mono::MonoProgram;
use sushi_ownership::{ClosureCaptureFact, OwnershipOutput};
use sushi_source::{FileId, Span};
use sushi_syntax::ast::{
    self, Block, ClosureBody, ClosureExpression, Expression, ExpressionKind, Place, PlaceKind,
    RepeatClause, StatementKind,
};
use sushi_types::{
    CaptureOwnership, ClosureEnvironmentDescriptor, ClosureId, ClosureInstanceId, TypedProgram,
    VariableId, is_copy_type,
};

/// Deterministic identity of one concrete closure environment.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EnvironmentId(pub String);

impl EnvironmentId {
    /// Returns the stable encoded identity string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvironmentId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Generic instantiation identity of a concrete enclosing symbol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericInstanceIdentity {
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
    /// Zero-based deterministic field index.
    pub field_index: usize,
    /// Source binding represented by this field.
    pub variable: VariableId,
    /// Source capture name, retained for diagnostics and stable mapping.
    pub name: String,
    /// Concrete capture type.
    pub ty: Type,
    /// Copy or owned-move behavior.
    pub ownership: CaptureOwnership,
    /// Source location of the capture use.
    pub span: Span,
    /// Byte offset within the environment.
    pub offset: u64,
    /// Field size in bytes.
    pub size: u64,
    /// Field alignment in bytes.
    pub align: u64,
    /// Whether construction must initialize this field.
    pub requires_initialization: bool,
}

/// Canonical target-aware layout of one concrete environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnvironmentLayout {
    /// Canonical data-layout target name.
    pub target: String,
    /// Total environment size in bytes.
    pub size: u64,
    /// Environment alignment in bytes.
    pub align: u64,
}

/// Storage policy metadata. Escape analysis is deferred to later milestones.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum StoragePolicy {
    /// Empty environments need no allocated storage.
    NoStorage,
    /// Stack environment storage.
    Stack,
    /// Heap environment storage.
    Heap,
    /// Storage decision is deferred until escape analysis is implemented.
    Deferred,
}

/// One initialization operation from a construction source into a field.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InitializationOperation {
    /// Copy a Copy capture; the source remains initialized.
    Copy,
    /// Move an owned capture; the source becomes moved.
    Move,
}

/// Ownership/initialization state tracked by an initialization plan.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum OwnershipState {
    /// Not yet initialized.
    Uninitialized,
    /// Initialized and usable.
    Initialized,
    /// Moved out and unavailable.
    Moved,
}

/// Source identity of one initialization step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InitializationSource {
    /// Capture read from a source binding in the construction scope.
    Binding {
        /// Source binding identity.
        variable: VariableId,
        /// Source binding name.
        name: String,
        /// Capture use span.
        span: Span,
    },
    /// Capture read from a matching field of an enclosing closure environment.
    EnclosingField {
        /// Enclosing environment identity.
        environment_id: EnvironmentId,
        /// Enclosing closure identity.
        closure_id: ClosureId,
        /// Field index within the enclosing environment.
        field_index: usize,
    },
}

/// One deterministic initialization step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InitializationStep {
    /// Zero-based step order; fields are initialized in capture order.
    pub order: usize,
    /// Destination environment field index.
    pub field_index: usize,
    /// Destination field name.
    pub field_name: String,
    /// Destination concrete field type.
    pub field_type: Type,
    /// Copy or move operation.
    pub operation: InitializationOperation,
    /// Source identity.
    pub source: InitializationSource,
    /// Source state before the operation.
    pub source_state_before: OwnershipState,
    /// Source state after the operation.
    pub source_state_after: OwnershipState,
    /// Destination field state before the operation.
    pub field_state_before: OwnershipState,
    /// Destination field state after the operation.
    pub field_state_after: OwnershipState,
    /// Source location of the capture use.
    pub span: Span,
}

/// Policy for safe handling of partially initialized environments.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PartialInitializationPolicy {
    /// Fields are initialized in order; if construction stops early, exactly the
    /// completed prefix is initialized and later fields must not be treated as
    /// initialized by cleanup.
    PrefixOnly,
}

impl PartialInitializationPolicy {
    /// Returns whether only the contiguous initialized prefix is valid after an
    /// interrupted initialization.
    #[must_use]
    pub const fn is_prefix_only(self) -> bool {
        matches!(self, Self::PrefixOnly)
    }
}

/// Deterministic initialization plan for one environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InitializationPlan {
    /// Environment being initialized.
    pub environment_id: EnvironmentId,
    /// Ordered initialization steps.
    pub steps: Vec<InitializationStep>,
    /// Field states before construction.
    pub initial_field_states: Vec<OwnershipState>,
    /// Field states after a complete construction.
    pub final_field_states: Vec<OwnershipState>,
    /// Partial-initialization safety policy.
    pub partial_policy: PartialInitializationPolicy,
}

impl InitializationPlan {
    /// Returns the field indices that are initialized after the given number of
    /// completed steps. An interrupted plan never treats later fields as
    /// initialized.
    #[must_use]
    pub fn initialized_fields_after(&self, completed_steps: usize) -> Vec<usize> {
        let count = completed_steps.min(self.steps.len());
        (0..count)
            .filter_map(|index| self.steps.get(index).map(|step| step.field_index))
            .collect()
    }

    /// Returns the tracked field states after the given number of completed
    /// steps. Fields outside the completed prefix remain uninitialized.
    #[must_use]
    pub fn field_states_after(&self, completed_steps: usize) -> Vec<OwnershipState> {
        let count = completed_steps.min(self.steps.len());
        let mut states = self.initial_field_states.clone();
        for step in self.steps.iter().take(count) {
            if let Some(state) = states.get_mut(step.field_index) {
                *state = step.field_state_after;
            }
        }
        states
    }
}

/// Complete concrete representation of one closure environment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureEnvironment {
    /// Stable concrete environment identity.
    pub environment_id: EnvironmentId,
    /// Source closure expression identity.
    pub closure_id: ClosureId,
    /// Concrete enclosing function/method/constant symbol.
    pub enclosing_symbol: String,
    /// Generic instantiation identity when this environment is in a concrete
    /// monomorphized instance.
    pub generic_instance: Option<GenericInstanceIdentity>,
    /// Ordered concrete fields.
    pub fields: Vec<ClosureEnvironmentField>,
    /// Canonical layout metadata.
    pub layout: EnvironmentLayout,
    /// Storage policy; non-empty environments currently use `Deferred`.
    pub storage_policy: StoragePolicy,
    /// Immediate enclosing closure, when this closure is lexically nested.
    pub parent_closure: Option<ClosureId>,
    /// Concrete environment of the immediate enclosing closure.
    pub parent_environment: Option<EnvironmentId>,
    /// Directly nested child closure environments.
    pub nested_environments: Vec<EnvironmentId>,
    /// Deterministic initialization plan.
    pub initialization: InitializationPlan,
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

/// Complete deterministic closure environment program for one module.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ClosureEnvironmentProgram {
    /// Generated environments keyed by deterministic environment identity.
    pub environments: BTreeMap<EnvironmentId, ClosureEnvironment>,
    /// Mapping from concrete enclosing symbol + source closure to environment.
    pub instances: BTreeMap<ClosureInstanceId, EnvironmentId>,
}

impl ClosureEnvironmentProgram {
    /// Number of generated environments.
    #[must_use]
    pub fn len(&self) -> usize {
        self.environments.len()
    }

    /// Returns whether no closures require environments.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.environments.is_empty()
    }

    /// Looks up an environment by identity.
    #[must_use]
    pub fn environment(&self, id: &EnvironmentId) -> Option<&ClosureEnvironment> {
        self.environments.get(id)
    }

    /// Looks up an environment for a concrete closure instance.
    #[must_use]
    pub fn environment_for_instance(
        &self,
        instance: &ClosureInstanceId,
    ) -> Option<&ClosureEnvironment> {
        let id = self.instances.get(instance)?;
        self.environments.get(id)
    }

    /// Looks up an environment by concrete enclosing symbol and source closure.
    #[must_use]
    pub fn environment_for_closure(
        &self,
        enclosing_symbol: &str,
        closure_id: ClosureId,
    ) -> Option<&ClosureEnvironment> {
        let key = ClosureInstanceId {
            enclosing_symbol: enclosing_symbol.to_owned(),
            closure_id,
        };
        self.environment_for_instance(&key)
    }

    /// Iterates all environments in deterministic identity order.
    pub fn iter(&self) -> impl Iterator<Item = (&EnvironmentId, &ClosureEnvironment)> {
        self.environments.iter()
    }
}

/// Structured ownership capture facts for every concrete closure instance.
#[derive(Clone, Debug, Default)]
pub struct ClosureOwnershipFacts {
    entries: BTreeMap<ClosureInstanceId, Vec<ClosureCaptureFact>>,
}

impl ClosureOwnershipFacts {
    /// Collects capture facts from module-level ownership output plus concrete
    /// per-instance ownership outputs.
    #[must_use]
    pub fn from_outputs(
        mono: &MonoProgram,
        module_output: &OwnershipOutput,
        instance_outputs: &BTreeMap<String, OwnershipOutput>,
    ) -> Self {
        let mut entries = BTreeMap::new();
        for instance in mono.closure_environments().keys() {
            let source = instance_outputs
                .get(&instance.enclosing_symbol)
                .unwrap_or(module_output);
            let facts = source
                .closure_captures
                .get(&instance.closure_id)
                .cloned()
                .unwrap_or_default();
            entries.insert(instance.clone(), facts);
        }
        Self { entries }
    }

    /// Returns the capture facts for one concrete closure instance.
    #[must_use]
    pub fn get(&self, instance: &ClosureInstanceId) -> Option<&[ClosureCaptureFact]> {
        self.entries.get(instance).map(Vec::as_slice)
    }

    /// Returns the number of closure instances represented by these facts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether no closure facts were recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Failures from closure environment generation, separating source diagnostics
/// from internal compiler invariant violations.
#[derive(Clone, Debug, Default)]
pub struct ClosureEnvironmentErrors {
    /// Source-facing diagnostics (for example unresolved capture types).
    pub diagnostics: DiagnosticBag,
    /// Internal compiler invariant violations.
    pub internal_errors: Vec<String>,
}

impl ClosureEnvironmentErrors {
    /// Returns whether no errors were recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty() && self.internal_errors.is_empty()
    }

    /// Returns whether source diagnostics were recorded.
    #[must_use]
    pub fn has_source_diagnostics(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    /// Returns whether internal invariant violations were recorded.
    #[must_use]
    pub fn has_internal_errors(&self) -> bool {
        !self.internal_errors.is_empty()
    }
}

impl fmt::Display for ClosureEnvironmentErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for diagnostic in self.diagnostics.iter() {
            writeln!(
                formatter,
                "{}: {}",
                diagnostic.code.as_str(),
                diagnostic.message
            )?;
        }
        for error in &self.internal_errors {
            writeln!(formatter, "internal closure environment invariant: {error}")?;
        }
        Ok(())
    }
}

/// Generates concrete closure environments and deterministic initialization
/// plans for all monomorphized closure instances in a module.
pub fn generate_closure_environments(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
    mono: &MonoProgram,
    ownership: &ClosureOwnershipFacts,
) -> Result<ClosureEnvironmentProgram, ClosureEnvironmentErrors> {
    let instances: BTreeMap<String, GenericInstanceIdentity> = mono
        .instances()
        .iter()
        .map(|instance| {
            (
                instance.symbol.clone(),
                GenericInstanceIdentity {
                    canonical: instance.canonical.clone(),
                    symbol: instance.symbol.clone(),
                    arguments: instance.arguments.clone(),
                    substitutions: instance.substitutions.clone(),
                },
            )
        })
        .collect();
    generate_from_descriptors(
        module,
        interface,
        catalog,
        typed,
        mono.closure_environments(),
        &instances,
        ownership,
    )
}

#[allow(clippy::too_many_arguments)]
fn generate_from_descriptors(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
    descriptors: &BTreeMap<ClosureInstanceId, ClosureEnvironmentDescriptor>,
    generic_instances: &BTreeMap<String, GenericInstanceIdentity>,
    ownership: &ClosureOwnershipFacts,
) -> Result<ClosureEnvironmentProgram, ClosureEnvironmentErrors> {
    let source_info = collect_source_closure_info(module);
    let data_layout = DataLayout::x86_64_sysv();
    let structs = interface_structs(interface);
    let struct_generics = interface_struct_generics(interface);
    let enums = interface_enums(interface);

    let mut diagnostics = DiagnosticBag::new();
    let mut internal_errors = Vec::new();
    let mut environment_ids = BTreeMap::new();

    // First pass: validate descriptor identity and reject unresolved concrete
    // capture types with source diagnostics before attempting layout.
    for (instance_id, descriptor) in descriptors {
        if descriptor.closure_id != instance_id.closure_id {
            internal_errors.push(format!(
                "closure descriptor {:?} does not match enclosing symbol `{}` key {:?}",
                descriptor.closure_id, instance_id.enclosing_symbol, instance_id.closure_id
            ));
            continue;
        }
        let facts = ownership.get(instance_id);
        for (expected_index, field) in descriptor.fields.iter().enumerate() {
            if field.field_index != expected_index {
                internal_errors.push(format!(
                    "closure {:?} in `{}` has field index {} at position {expected_index}",
                    instance_id.closure_id, instance_id.enclosing_symbol, field.field_index
                ));
            }
            let span = capture_span(
                facts,
                typed,
                instance_id.closure_id,
                field.field_index,
                field.variable,
                &field.name,
                source_info.spans.get(&instance_id.closure_id).copied(),
            );
            if field.ty.contains_unresolved() {
                diagnostics.push(
                    Diagnostic::error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        format!(
                            "closure capture `{}` in `{}` has unresolved concrete type `{}`",
                            field.name, instance_id.enclosing_symbol, field.ty
                        ),
                        Label::new(span, "unresolved closure capture type"),
                    )
                    .with_note(
                        "closure environment fields must be fully concrete after monomorphization",
                    ),
                );
            } else if contains_view(&field.ty) {
                diagnostics.push(Diagnostic::error(
                    codes::INVALID_BORROW_ESCAPE,
                    format!(
                        "closure capture `{}` in `{}` cannot store a borrowed view in its environment",
                        field.name, instance_id.enclosing_symbol
                    ),
                    Label::new(span, "borrowed view cannot be stored in a closure environment"),
                ));
            }
        }
    }
    if !diagnostics.is_empty() {
        return Err(ClosureEnvironmentErrors {
            diagnostics,
            internal_errors,
        });
    }

    // Deterministic identities include the concrete enclosing symbol, closure
    // node identity and ordered concrete field types.
    for (instance_id, descriptor) in descriptors {
        if descriptor.closure_id != instance_id.closure_id {
            continue;
        }
        let field_types: Vec<Type> = descriptor
            .fields
            .iter()
            .map(|field| field.ty.clone())
            .collect();
        environment_ids.insert(
            instance_id.clone(),
            environment_id(
                &instance_id.enclosing_symbol,
                instance_id.closure_id,
                &field_types,
            ),
        );
    }

    let mut environments: BTreeMap<EnvironmentId, ClosureEnvironment> = BTreeMap::new();
    let mut instance_index: BTreeMap<ClosureInstanceId, EnvironmentId> = BTreeMap::new();

    for (instance_id, descriptor) in descriptors {
        if descriptor.closure_id != instance_id.closure_id {
            continue;
        }
        let Some(env_id) = environment_ids.get(instance_id).cloned() else {
            continue;
        };
        let facts = ownership.get(instance_id);
        if facts.is_none() {
            internal_errors.push(format!(
                "missing ownership capture facts for closure {:?} in `{}`",
                instance_id.closure_id, instance_id.enclosing_symbol
            ));
        }
        if let Some(facts) = facts {
            if facts.len() != descriptor.fields.len() {
                internal_errors.push(format!(
                    "closure {:?} in `{}` has {} ownership captures but {} descriptor fields",
                    instance_id.closure_id,
                    instance_id.enclosing_symbol,
                    facts.len(),
                    descriptor.fields.len()
                ));
            }
        }
        let mut fields = Vec::with_capacity(descriptor.fields.len());
        let mut layout_ok = true;
        for (expected_index, field) in descriptor.fields.iter().enumerate() {
            let fact = find_capture_fact(facts, field.field_index, field.variable)
                .or_else(|| facts.and_then(|facts| facts.get(expected_index)));
            if let Some(fact) = fact {
                if fact.closure_id != instance_id.closure_id
                    || fact.field_index != field.field_index
                    || fact.variable != field.variable
                    || fact.name != field.name
                {
                    internal_errors.push(format!(
                        "ownership capture fact for closure {:?} field {} does not match descriptor",
                        instance_id.closure_id, field.field_index
                    ));
                }
                if fact.ty != field.ty {
                    internal_errors.push(format!(
                        "ownership capture type `{}` does not match descriptor type `{}` for closure {:?} field {}",
                        fact.ty, field.ty, instance_id.closure_id, field.field_index
                    ));
                }
                if fact.ownership != field.ownership {
                    internal_errors.push(format!(
                        "ownership capture class {:?} does not match descriptor class {:?} for closure {:?} field {}",
                        fact.ownership, field.ownership, instance_id.closure_id, field.field_index
                    ));
                }
            }
            let ownership_class = fact.map(|fact| fact.ownership).unwrap_or(field.ownership);
            let expected_ownership = if is_copy_type(interface, catalog, &field.ty) {
                CaptureOwnership::Copy
            } else {
                CaptureOwnership::Owned
            };
            if ownership_class != expected_ownership {
                internal_errors.push(format!(
                    "closure {:?} field `{}` has ownership {:?}, canonical structural classification is {:?}",
                    instance_id.closure_id, field.name, ownership_class, expected_ownership
                ));
            }
            let span = capture_span(
                facts,
                typed,
                instance_id.closure_id,
                field.field_index,
                field.variable,
                &field.name,
                source_info.spans.get(&instance_id.closure_id).copied(),
            );
            if let Err(reason) =
                data_layout.type_size_align(&field.ty, &structs, &struct_generics, &enums, 0)
            {
                layout_ok = false;
                diagnostics.push(
                    Diagnostic::error(
                        codes::UNSUPPORTED_CLOSURE_ENVIRONMENT,
                        format!(
                            "closure capture `{}` in `{}` has no concrete native environment layout: {reason}",
                            field.name, instance_id.enclosing_symbol
                        ),
                        Label::new(span, "capture type has no environment layout"),
                    )
                    .with_note("unsupported capture types cannot be stored in a closure environment in M19.3"),
                );
            }
            fields.push(ClosureEnvironmentField {
                field_index: field.field_index,
                variable: field.variable,
                name: field.name.clone(),
                ty: field.ty.clone(),
                ownership: ownership_class,
                span,
                offset: 0,
                size: 0,
                align: 1,
                requires_initialization: true,
            });
        }
        if !layout_ok {
            continue;
        }
        let field_types: Vec<Type> = fields.iter().map(|field| field.ty.clone()).collect();
        let offsets = match data_layout.struct_field_offsets(
            &field_types,
            &structs,
            &struct_generics,
            &enums,
            0,
        ) {
            Ok(offsets) => offsets,
            Err(reason) => {
                internal_errors.push(format!(
                    "closure {:?} in `{}` field offsets failed after validation: {reason}",
                    instance_id.closure_id, instance_id.enclosing_symbol
                ));
                continue;
            }
        };
        let (size, align) = match data_layout.struct_size_align(
            &field_types,
            &structs,
            &struct_generics,
            &enums,
            0,
        ) {
            Ok(layout) => layout,
            Err(reason) => {
                internal_errors.push(format!(
                    "closure {:?} in `{}` size/alignment failed after validation: {reason}",
                    instance_id.closure_id, instance_id.enclosing_symbol
                ));
                continue;
            }
        };
        for (field, (offset, field_size, field_align)) in fields.iter_mut().zip(offsets) {
            field.offset = offset;
            field.size = field_size;
            field.align = field_align;
        }
        let storage_policy = if fields.is_empty() {
            StoragePolicy::NoStorage
        } else {
            StoragePolicy::Deferred
        };
        let environment = ClosureEnvironment {
            environment_id: env_id.clone(),
            closure_id: instance_id.closure_id,
            enclosing_symbol: instance_id.enclosing_symbol.clone(),
            generic_instance: generic_instances
                .get(&instance_id.enclosing_symbol)
                .cloned(),
            fields,
            layout: EnvironmentLayout {
                target: data_layout.target.clone(),
                size,
                align,
            },
            storage_policy,
            parent_closure: None,
            parent_environment: None,
            nested_environments: Vec::new(),
            initialization: InitializationPlan {
                environment_id: env_id.clone(),
                steps: Vec::new(),
                initial_field_states: Vec::new(),
                final_field_states: Vec::new(),
                partial_policy: PartialInitializationPolicy::PrefixOnly,
            },
        };
        if environments.insert(env_id.clone(), environment).is_some() {
            internal_errors.push(format!(
                "duplicate generated environment identity `{env_id}`"
            ));
        }
        if instance_index
            .insert(instance_id.clone(), env_id.clone())
            .is_some()
        {
            internal_errors.push(format!(
                "duplicate closure instance key {:?} in `{}`",
                instance_id.closure_id, instance_id.enclosing_symbol
            ));
        }
    }

    if !diagnostics.is_empty() || !internal_errors.is_empty() {
        return Err(ClosureEnvironmentErrors {
            diagnostics,
            internal_errors,
        });
    }

    // Link lexical parent/child closure environments within each concrete
    // enclosing symbol.
    for (instance_id, env_id) in &environment_ids {
        let Some(parent_closure) = source_info
            .parents
            .get(&instance_id.closure_id)
            .copied()
            .flatten()
        else {
            if !source_info.spans.contains_key(&instance_id.closure_id) {
                internal_errors.push(format!(
                    "closure {:?} in `{}` is missing from the module AST",
                    instance_id.closure_id, instance_id.enclosing_symbol
                ));
            }
            continue;
        };
        let parent_key = ClosureInstanceId {
            enclosing_symbol: instance_id.enclosing_symbol.clone(),
            closure_id: parent_closure,
        };
        let Some(parent_env_id) = environment_ids.get(&parent_key).cloned() else {
            internal_errors.push(format!(
                "nested closure {:?} in `{}` has parent {:?} without a generated environment",
                instance_id.closure_id, instance_id.enclosing_symbol, parent_closure
            ));
            continue;
        };
        if let Some(environment) = environments.get_mut(env_id) {
            environment.parent_closure = Some(parent_closure);
            environment.parent_environment = Some(parent_env_id);
        }
    }

    let closure_ids: BTreeMap<EnvironmentId, ClosureId> = environments
        .values()
        .map(|environment| (environment.environment_id.clone(), environment.closure_id))
        .collect();
    let child_links: Vec<(EnvironmentId, EnvironmentId)> = environments
        .values()
        .filter_map(|environment| {
            environment
                .parent_environment
                .as_ref()
                .map(|parent| (parent.clone(), environment.environment_id.clone()))
        })
        .collect();
    for (parent_id, child_id) in child_links {
        if let Some(parent) = environments.get_mut(&parent_id) {
            parent.nested_environments.push(child_id);
        } else {
            internal_errors.push(format!(
                "nested environment parent `{parent_id}` was not generated"
            ));
        }
    }
    for environment in environments.values_mut() {
        environment.nested_environments.sort_by_key(|id| {
            closure_ids
                .get(id)
                .map_or(u32::MAX, |closure| closure.0.raw())
        });
    }

    // Generate deterministic initialization plans after all parent links are
    // known. Nested captures read matching enclosing environment fields rather
    // than the original outer binding.
    let environment_order: Vec<EnvironmentId> = environments.keys().cloned().collect();
    for env_id in environment_order {
        let Some(environment) = environments.get(&env_id).cloned() else {
            continue;
        };
        let mut steps = Vec::with_capacity(environment.fields.len());
        let mut initial_states = Vec::with_capacity(environment.fields.len());
        let mut final_states = Vec::with_capacity(environment.fields.len());
        for (order, field) in environment.fields.iter().enumerate() {
            let source = resolve_initialization_source(
                &environment,
                field,
                &environments,
                &mut internal_errors,
            );
            let operation = match field.ownership {
                CaptureOwnership::Copy => InitializationOperation::Copy,
                CaptureOwnership::Owned => InitializationOperation::Move,
            };
            let (source_state_after, source_before) = match operation {
                InitializationOperation::Copy => {
                    (OwnershipState::Initialized, OwnershipState::Initialized)
                }
                InitializationOperation::Move => {
                    (OwnershipState::Moved, OwnershipState::Initialized)
                }
            };
            steps.push(InitializationStep {
                order,
                field_index: field.field_index,
                field_name: field.name.clone(),
                field_type: field.ty.clone(),
                operation,
                source,
                source_state_before: source_before,
                source_state_after,
                field_state_before: OwnershipState::Uninitialized,
                field_state_after: OwnershipState::Initialized,
                span: field.span,
            });
            initial_states.push(OwnershipState::Uninitialized);
            final_states.push(OwnershipState::Initialized);
        }
        if let Some(environment) = environments.get_mut(&env_id) {
            environment.initialization = InitializationPlan {
                environment_id: env_id.clone(),
                steps,
                initial_field_states: initial_states,
                final_field_states: final_states,
                partial_policy: PartialInitializationPolicy::PrefixOnly,
            };
        }
    }

    let program = ClosureEnvironmentProgram {
        environments,
        instances: instance_index,
    };
    let validation_errors = validate_closure_environments(&program);
    internal_errors.extend(validation_errors);
    if !internal_errors.is_empty() {
        return Err(ClosureEnvironmentErrors {
            diagnostics,
            internal_errors,
        });
    }
    Ok(program)
}

fn resolve_initialization_source(
    environment: &ClosureEnvironment,
    field: &ClosureEnvironmentField,
    environments: &BTreeMap<EnvironmentId, ClosureEnvironment>,
    internal_errors: &mut Vec<String>,
) -> InitializationSource {
    let mut current = environment.parent_environment.clone();
    let mut seen = BTreeSet::new();
    while let Some(parent_id) = current {
        if !seen.insert(parent_id.clone()) {
            internal_errors.push(format!(
                "closure environment `{}` has a cyclic parent chain",
                environment.environment_id
            ));
            break;
        }
        let Some(parent) = environments.get(&parent_id) else {
            internal_errors.push(format!(
                "closure environment `{}` references missing parent `{parent_id}`",
                environment.environment_id
            ));
            break;
        };
        if let Some(parent_field) = parent.field_for_variable(field.variable) {
            return InitializationSource::EnclosingField {
                environment_id: parent.environment_id.clone(),
                closure_id: parent.closure_id,
                field_index: parent_field.field_index,
            };
        }
        current = parent.parent_environment.clone();
    }
    InitializationSource::Binding {
        variable: field.variable,
        name: field.name.clone(),
        span: field.span,
    }
}

/// Validates structural invariants of a generated closure environment program.
///
/// Returns deterministic error strings. Source-level diagnostics belong to
/// [`generate_closure_environments`]; this validator catches malformed
/// generated representations and internal invariant violations.
#[must_use]
pub fn validate_closure_environments(program: &ClosureEnvironmentProgram) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen_instances = BTreeMap::new();

    for (id, environment) in &program.environments {
        if environment.environment_id != *id {
            errors.push(format!(
                "environment map key `{id}` does not match embedded identity `{}`",
                environment.environment_id
            ));
        }
        let field_types: Vec<Type> = environment
            .fields
            .iter()
            .map(|field| field.ty.clone())
            .collect();
        let expected_id = environment_id(
            &environment.enclosing_symbol,
            environment.closure_id,
            &field_types,
        );
        if *id != expected_id {
            errors.push(format!(
                "environment `{id}` does not match its canonical structural identity `{expected_id}`"
            ));
        }
        if environment.enclosing_symbol.is_empty() {
            errors.push(format!("environment `{id}` has an empty enclosing symbol"));
        }
        if let Some(instance) = &environment.generic_instance {
            if instance.symbol != environment.enclosing_symbol {
                errors.push(format!(
                    "environment `{id}` generic instance symbol `{}` does not match enclosing symbol `{}`",
                    instance.symbol, environment.enclosing_symbol
                ));
            }
            if instance.arguments.iter().any(Type::contains_unresolved)
                || instance
                    .substitutions
                    .iter()
                    .any(|(_, ty)| ty.contains_unresolved())
            {
                errors.push(format!(
                    "environment `{id}` has unresolved generic instance types"
                ));
            }
        }
        validate_fields(environment, id, &mut errors);
        validate_layout(environment, id, &mut errors);
        validate_storage_policy(environment, id, &mut errors);
        validate_links(environment, program, id, &mut errors);
        validate_initialization_plan(environment, program, id, &mut errors);
    }

    for (instance, id) in &program.instances {
        if let Some(previous) = seen_instances.insert(instance.clone(), id.clone()) {
            errors.push(format!(
                "closure instance {:?} in `{}` maps to both `{previous}` and `{id}`",
                instance.closure_id, instance.enclosing_symbol
            ));
        }
        let Some(environment) = program.environments.get(id) else {
            errors.push(format!(
                "closure instance {:?} in `{}` references missing environment `{id}`",
                instance.closure_id, instance.enclosing_symbol
            ));
            continue;
        };
        if environment.closure_id != instance.closure_id
            || environment.enclosing_symbol != instance.enclosing_symbol
        {
            errors.push(format!(
                "closure instance {:?} in `{}` points to mismatched environment `{id}`",
                instance.closure_id, instance.enclosing_symbol
            ));
        }
    }
    for environment in program.environments.values() {
        let key = ClosureInstanceId {
            enclosing_symbol: environment.enclosing_symbol.clone(),
            closure_id: environment.closure_id,
        };
        match program.instances.get(&key) {
            Some(id) if *id == environment.environment_id => {}
            Some(id) => errors.push(format!(
                "environment `{}` instance index points to `{id}`",
                environment.environment_id
            )),
            None => errors.push(format!(
                "environment `{}` has no concrete instance index entry",
                environment.environment_id
            )),
        }
    }
    errors
}

fn validate_fields(environment: &ClosureEnvironment, id: &EnvironmentId, errors: &mut Vec<String>) {
    let mut variables = BTreeSet::new();
    for (expected_index, field) in environment.fields.iter().enumerate() {
        if field.field_index != expected_index {
            errors.push(format!(
                "environment `{id}` field at position {expected_index} has index {}",
                field.field_index
            ));
        }
        if !variables.insert(field.variable) {
            errors.push(format!(
                "environment `{id}` captures variable {:?} more than once",
                field.variable
            ));
        }
        if !field.requires_initialization {
            errors.push(format!(
                "environment `{id}` field {} must require initialization",
                field.field_index
            ));
        }
        if field.ty.contains_unresolved() {
            errors.push(format!(
                "environment `{id}` field {} has unresolved type `{}`",
                field.field_index, field.ty
            ));
        }
        if contains_view(&field.ty) {
            errors.push(format!(
                "environment `{id}` field {} has borrowed/changing type `{}`",
                field.field_index, field.ty
            ));
        }
        if field.align == 0 || !field.align.is_power_of_two() {
            errors.push(format!(
                "environment `{id}` field {} has invalid alignment {}",
                field.field_index, field.align
            ));
        } else if field.offset % field.align != 0 {
            errors.push(format!(
                "environment `{id}` field {} offset {} is not aligned to {}",
                field.field_index, field.offset, field.align
            ));
        }
    }
    let mut previous_end = 0u64;
    for field in &environment.fields {
        let Some(field_end) = field.offset.checked_add(field.size) else {
            errors.push(format!(
                "environment `{id}` field {} extent overflows the address space",
                field.field_index
            ));
            continue;
        };
        if field.size > 0 && field.offset < previous_end {
            errors.push(format!(
                "environment `{id}` field {} overlaps a preceding field",
                field.field_index
            ));
        }
        if field.size > 0 {
            previous_end = previous_end.max(field_end);
        }
    }
}

fn validate_layout(environment: &ClosureEnvironment, id: &EnvironmentId, errors: &mut Vec<String>) {
    if environment.layout.target.is_empty() {
        errors.push(format!(
            "environment `{id}` has an empty data-layout target"
        ));
    }
    if environment.layout.align == 0 || !environment.layout.align.is_power_of_two() {
        errors.push(format!(
            "environment `{id}` has invalid layout alignment {}",
            environment.layout.align
        ));
        return;
    }
    if environment.layout.size % environment.layout.align != 0 {
        errors.push(format!(
            "environment `{id}` layout size {} is not aligned to {}",
            environment.layout.size, environment.layout.align
        ));
    }
    let mut required_end = 0u64;
    let mut required_align = 1u64;
    for field in &environment.fields {
        if field.align == 0 || !field.align.is_power_of_two() {
            continue;
        }
        required_align = required_align.max(field.align);
        required_end = required_end.max(field.offset.saturating_add(field.size));
        if field.offset % field.align != 0 {
            errors.push(format!(
                "environment `{id}` field {} offset {} does not satisfy field alignment {}",
                field.field_index, field.offset, field.align
            ));
        }
    }
    if environment.layout.align < required_align {
        errors.push(format!(
            "environment `{id}` layout alignment {} is smaller than field alignment {required_align}",
            environment.layout.align
        ));
    }
    if environment.layout.size < required_end {
        errors.push(format!(
            "environment `{id}` layout size {} is smaller than required field extent {required_end}",
            environment.layout.size
        ));
    }
    if environment.fields.is_empty()
        && (environment.layout.size != 0 || environment.layout.align != 1)
    {
        errors.push(format!(
            "empty environment `{id}` must have canonical size 0 and alignment 1, found size {} alignment {}",
            environment.layout.size, environment.layout.align
        ));
    }
}

fn validate_storage_policy(
    environment: &ClosureEnvironment,
    id: &EnvironmentId,
    errors: &mut Vec<String>,
) {
    if environment.fields.is_empty() {
        if environment.storage_policy != StoragePolicy::NoStorage {
            errors.push(format!(
                "empty environment `{id}` must use NoStorage, found {:?}",
                environment.storage_policy
            ));
        }
    } else if environment.storage_policy == StoragePolicy::NoStorage {
        errors.push(format!("non-empty environment `{id}` cannot use NoStorage"));
    }
}

fn validate_links(
    environment: &ClosureEnvironment,
    program: &ClosureEnvironmentProgram,
    id: &EnvironmentId,
    errors: &mut Vec<String>,
) {
    match (&environment.parent_closure, &environment.parent_environment) {
        (None, None) => {}
        (Some(parent_closure), Some(parent_id)) => {
            if parent_id == id {
                errors.push(format!("environment `{id}` cannot be its own parent"));
            }
            match program.environments.get(parent_id) {
                Some(parent) => {
                    if parent.closure_id != *parent_closure {
                        errors.push(format!(
                            "environment `{id}` parent closure {:?} does not match parent environment `{parent_id}` closure {:?}",
                            parent_closure, parent.closure_id
                        ));
                    }
                    if parent.enclosing_symbol != environment.enclosing_symbol {
                        errors.push(format!(
                            "environment `{id}` parent environment `{parent_id}` belongs to a different enclosing symbol"
                        ));
                    }
                    if !parent.nested_environments.iter().any(|child| child == id) {
                        errors.push(format!(
                            "environment `{id}` is missing from parent `{parent_id}` nested_environments"
                        ));
                    }
                }
                None => errors.push(format!(
                    "environment `{id}` references missing parent environment `{parent_id}`"
                )),
            }
        }
        (Some(_), None) => {
            errors.push(format!(
                "environment `{id}` has a parent closure without a parent environment"
            ));
        }
        (None, Some(_)) => {
            errors.push(format!(
                "environment `{id}` has a parent environment without a parent closure"
            ));
        }
    }
    let mut seen_children = BTreeSet::new();
    for child_id in &environment.nested_environments {
        if !seen_children.insert(child_id.clone()) {
            errors.push(format!(
                "environment `{id}` lists child `{child_id}` more than once"
            ));
            continue;
        }
        if child_id == id {
            errors.push(format!("environment `{id}` cannot be its own child"));
            continue;
        }
        match program.environments.get(child_id) {
            Some(child) => {
                if child.parent_environment.as_ref() != Some(id) {
                    errors.push(format!(
                        "environment `{id}` lists child `{child_id}` whose parent is not `{id}`"
                    ));
                }
            }
            None => errors.push(format!(
                "environment `{id}` lists missing child environment `{child_id}`"
            )),
        }
    }
    for child_id in program.environments.keys() {
        if let Some(child) = program.environments.get(child_id)
            && child.parent_environment.as_ref() == Some(id)
            && !seen_children.contains(child_id)
        {
            errors.push(format!(
                "environment `{id}` does not list child `{child_id}`"
            ));
        }
    }
    let mut cursor = environment.parent_environment.clone();
    let mut seen = BTreeSet::new();
    seen.insert(id.clone());
    while let Some(parent_id) = cursor {
        if !seen.insert(parent_id.clone()) {
            errors.push(format!("environment `{id}` has a cyclic parent chain"));
            break;
        }
        cursor = program
            .environments
            .get(&parent_id)
            .and_then(|parent| parent.parent_environment.clone());
    }
}

fn validate_initialization_plan(
    environment: &ClosureEnvironment,
    program: &ClosureEnvironmentProgram,
    id: &EnvironmentId,
    errors: &mut Vec<String>,
) {
    let plan = &environment.initialization;
    if plan.environment_id != *id {
        errors.push(format!(
            "initialization plan `{}` does not match environment `{id}`",
            plan.environment_id
        ));
    }
    if !plan.partial_policy.is_prefix_only() {
        errors.push(format!(
            "environment `{id}` initialization plan has an invalid partial-initialization policy"
        ));
    }
    if plan.initial_field_states.len() != environment.fields.len()
        || plan.final_field_states.len() != environment.fields.len()
    {
        errors.push(format!(
            "environment `{id}` initialization state vectors do not match field count"
        ));
    }
    for (index, state) in plan.initial_field_states.iter().enumerate() {
        if *state != OwnershipState::Uninitialized {
            errors.push(format!(
                "environment `{id}` field {index} must start uninitialized"
            ));
        }
    }
    for (index, state) in plan.final_field_states.iter().enumerate() {
        if *state != OwnershipState::Initialized {
            errors.push(format!(
                "environment `{id}` field {index} must end initialized after a complete plan"
            ));
        }
    }
    if plan.steps.len() != environment.fields.len() {
        errors.push(format!(
            "environment `{id}` initialization plan has {} steps for {} fields",
            plan.steps.len(),
            environment.fields.len()
        ));
    }
    let mut seen_fields = BTreeSet::new();
    let mut states: Vec<OwnershipState> =
        vec![OwnershipState::Uninitialized; environment.fields.len()];
    let mut source_states: BTreeMap<String, OwnershipState> = BTreeMap::new();
    for (expected_order, step) in plan.steps.iter().enumerate() {
        if step.order != expected_order {
            errors.push(format!(
                "environment `{id}` initialization step at position {expected_order} has order {}",
                step.order
            ));
        }
        if step.field_index != expected_order {
            errors.push(format!(
                "environment `{id}` initialization step at position {expected_order} initializes field {} out of capture order",
                step.field_index
            ));
        }
        if !seen_fields.insert(step.field_index) {
            errors.push(format!(
                "environment `{id}` initialization plan initializes field {} more than once",
                step.field_index
            ));
            continue;
        }
        let Some(field) = environment.fields.get(step.field_index) else {
            errors.push(format!(
                "environment `{id}` initialization step references missing field {}",
                step.field_index
            ));
            continue;
        };
        if step.field_name != field.name {
            errors.push(format!(
                "environment `{id}` initialization step for field {} has name `{}` instead of `{}`",
                step.field_index, step.field_name, field.name
            ));
        }
        if step.field_type != field.ty {
            errors.push(format!(
                "environment `{id}` initialization step for field {} has type `{}` instead of `{}`",
                step.field_index, step.field_type, field.ty
            ));
        }
        let expected_operation = match field.ownership {
            CaptureOwnership::Copy => InitializationOperation::Copy,
            CaptureOwnership::Owned => InitializationOperation::Move,
        };
        if step.operation != expected_operation {
            errors.push(format!(
                "environment `{id}` initialization step for field {} uses {:?} but ownership requires {:?}",
                step.field_index, step.operation, expected_operation
            ));
        }
        if step.field_state_before != OwnershipState::Uninitialized
            || step.field_state_after != OwnershipState::Initialized
        {
            errors.push(format!(
                "environment `{id}` initialization step for field {} must transition Uninitialized -> Initialized",
                step.field_index
            ));
        }
        if state_at(&states, step.field_index) != Some(OwnershipState::Uninitialized) {
            errors.push(format!(
                "environment `{id}` initialization step for field {} does not start from Uninitialized state",
                step.field_index
            ));
        }
        let source_key = initialization_source_key(&step.source);
        let current_source_state = source_states
            .get(&source_key)
            .copied()
            .unwrap_or(OwnershipState::Initialized);
        if step.source_state_before != current_source_state {
            errors.push(format!(
                "environment `{id}` initialization step for field {} expects source state {:?} but tracked source state is {:?}",
                step.field_index, step.source_state_before, current_source_state
            ));
        }
        match step.operation {
            InitializationOperation::Copy => {
                if step.source_state_before != OwnershipState::Initialized
                    || step.source_state_after != OwnershipState::Initialized
                {
                    errors.push(format!(
                        "environment `{id}` copy initialization step for field {} must keep source Initialized",
                        step.field_index
                    ));
                }
            }
            InitializationOperation::Move => {
                if step.source_state_before != OwnershipState::Initialized
                    || step.source_state_after != OwnershipState::Moved
                {
                    errors.push(format!(
                        "environment `{id}` move initialization step for field {} must transition source Initialized -> Moved",
                        step.field_index
                    ));
                }
            }
        }
        source_states.insert(source_key, step.source_state_after);
        validate_initialization_source(environment, program, step, field, id, errors);
        if let Some(state) = states.get_mut(step.field_index) {
            *state = step.field_state_after;
        }
    }
    for index in 0..environment.fields.len() {
        if !seen_fields.contains(&index) {
            errors.push(format!(
                "environment `{id}` initialization plan is missing field {index}"
            ));
        }
    }
    for (index, state) in states.iter().enumerate() {
        if Some(*state) != plan.final_field_states.get(index).copied() {
            errors.push(format!(
                "environment `{id}` initialization state for field {index} does not match final state"
            ));
        }
    }
}

fn initialization_source_key(source: &InitializationSource) -> String {
    match source {
        InitializationSource::Binding { variable, .. } => {
            format!("binding:{:?}", variable.0)
        }
        InitializationSource::EnclosingField {
            environment_id,
            field_index,
            ..
        } => format!("environment:{environment_id}:field:{field_index}"),
    }
}

fn validate_initialization_source(
    environment: &ClosureEnvironment,
    program: &ClosureEnvironmentProgram,
    step: &InitializationStep,
    field: &ClosureEnvironmentField,
    id: &EnvironmentId,
    errors: &mut Vec<String>,
) {
    match &step.source {
        InitializationSource::Binding { variable, name, .. } => {
            if *variable != field.variable {
                errors.push(format!(
                    "environment `{id}` initialization binding source for field {} does not match destination variable",
                    step.field_index
                ));
            }
            if *name != field.name {
                errors.push(format!(
                    "environment `{id}` initialization binding source for field {} has name `{name}` instead of `{}`",
                    step.field_index, field.name
                ));
            }
        }
        InitializationSource::EnclosingField {
            environment_id,
            closure_id,
            field_index,
        } => {
            let Some(parent) = program.environments.get(environment_id) else {
                errors.push(format!(
                    "environment `{id}` initialization step for field {} references missing source environment `{environment_id}`",
                    step.field_index
                ));
                return;
            };
            if parent.closure_id != *closure_id {
                errors.push(format!(
                    "environment `{id}` initialization source closure {:?} does not match source environment `{environment_id}` closure {:?}",
                    closure_id, parent.closure_id
                ));
            }
            let Some(parent_field) = parent.fields.get(*field_index) else {
                errors.push(format!(
                    "environment `{id}` initialization source field index {field_index} does not exist in `{environment_id}`"
                ));
                return;
            };
            if parent_field.ty != step.field_type {
                errors.push(format!(
                    "environment `{id}` initialization source field `{field_index}` has type `{}` but destination field has type `{}`",
                    parent_field.ty, step.field_type
                ));
            }
            if parent_field.variable != field.variable {
                errors.push(format!(
                    "environment `{id}` initialization source field `{field_index}` in `{environment_id}` does not represent destination variable"
                ));
            }
            if parent_field.name != field.name {
                errors.push(format!(
                    "environment `{id}` initialization source field `{field_index}` in `{environment_id}` has name `{}` instead of `{}`",
                    parent_field.name, field.name
                ));
            }
            let mut cursor = environment.parent_environment.clone();
            let mut reaches = false;
            let mut seen = BTreeSet::new();
            while let Some(parent_id) = cursor {
                if !seen.insert(parent_id.clone()) {
                    break;
                }
                if parent_id == *environment_id {
                    reaches = true;
                    break;
                }
                cursor = program
                    .environments
                    .get(&parent_id)
                    .and_then(|candidate| candidate.parent_environment.clone());
            }
            if !reaches {
                errors.push(format!(
                    "environment `{id}` initialization source `{environment_id}` is not an enclosing environment"
                ));
            }
        }
    }
}

fn state_at(states: &[OwnershipState], index: usize) -> Option<OwnershipState> {
    states.get(index).copied()
}

/// Deterministic, collision-free environment identity derived from the concrete
/// enclosing symbol, closure node identity and ordered concrete field types.
#[must_use]
pub fn environment_id(
    enclosing_symbol: &str,
    closure_id: ClosureId,
    field_types: &[Type],
) -> EnvironmentId {
    let mut out = String::from("__sushi_env__");
    encode_text(&mut out, enclosing_symbol);
    let _ = write!(out, "_{:x}_{}", closure_id.0.raw(), field_types.len());
    for ty in field_types {
        out.push('_');
        encode_type(&mut out, ty);
    }
    EnvironmentId(out)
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
            out.push('P');
            encode_type(out, inner);
        }
        Type::ChannelReceiver(inner) => {
            out.push('R');
            encode_type(out, inner);
        }
        Type::ChannelPair(inner) => {
            out.push('K');
            encode_type(out, inner);
        }
        Type::ThreadHandle(inner) => {
            out.push('T');
            encode_type(out, inner);
        }
        Type::Named { name, arguments } => {
            out.push('N');
            encode_text(out, name);
            let _ = write!(out, "_{}_", arguments.len());
            for argument in arguments {
                encode_type(out, argument);
            }
        }
        Type::Parameter(name) => {
            out.push('G');
            encode_text(out, name);
        }
        Type::Variable(id) => {
            let _ = write!(out, "V{id}");
        }
    }
}

fn contains_view(ty: &Type) -> bool {
    match ty {
        Type::Borrowed(_) | Type::Changing(_) => true,
        Type::List(inner)
        | Type::Boxed(inner)
        | Type::Option(inner)
        | Type::Shared(inner)
        | Type::RawPointer(inner)
        | Type::Arena(inner)
        | Type::Handle(inner)
        | Type::Lock(inner)
        | Type::ChannelSender(inner)
        | Type::ChannelReceiver(inner)
        | Type::ChannelPair(inner)
        | Type::ThreadHandle(inner)
        | Type::Array(inner, _) => contains_view(inner),
        Type::Map(key, value) | Type::Result(key, value) => {
            contains_view(key) || contains_view(value)
        }
        Type::Function { parameters, result } => {
            parameters.iter().any(contains_view) || contains_view(result)
        }
        Type::Named { arguments, .. } => arguments.iter().any(contains_view),
        _ => false,
    }
}

fn find_capture_fact(
    facts: Option<&[ClosureCaptureFact]>,
    field_index: usize,
    variable: VariableId,
) -> Option<&ClosureCaptureFact> {
    let facts = facts?;
    facts
        .iter()
        .find(|fact| fact.field_index == field_index && fact.variable == variable)
        .or_else(|| facts.iter().find(|fact| fact.field_index == field_index))
        .or_else(|| facts.iter().find(|fact| fact.variable == variable))
}

#[allow(clippy::too_many_arguments)]
fn capture_span(
    facts: Option<&[ClosureCaptureFact]>,
    typed: &TypedProgram,
    closure_id: ClosureId,
    field_index: usize,
    variable: VariableId,
    name: &str,
    closure_span: Option<Span>,
) -> Span {
    if let Some(fact) = find_capture_fact(facts, field_index, variable) {
        return fact.span;
    }
    if let Some(captures) = typed.closure_captures.get(&closure_id)
        && let Some(capture) = captures
            .iter()
            .find(|capture| capture.field_index == field_index)
            .or_else(|| captures.iter().find(|capture| capture.variable == variable))
            .or_else(|| captures.iter().find(|capture| capture.name == name))
    {
        return capture.span;
    }
    closure_span.unwrap_or_else(|| Span::empty(FileId::from_raw(0), 0))
}

fn interface_structs(interface: &ModuleInterface) -> BTreeMap<String, Vec<Type>> {
    interface
        .structures
        .values()
        .map(|structure| {
            (
                structure.canonical.clone(),
                structure
                    .fields
                    .iter()
                    .map(|field| field.ty.clone())
                    .collect(),
            )
        })
        .collect()
}

fn interface_struct_generics(interface: &ModuleInterface) -> BTreeMap<String, Vec<String>> {
    interface
        .structures
        .values()
        .map(|structure| {
            (
                structure.canonical.clone(),
                structure
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .collect(),
            )
        })
        .collect()
}

fn interface_enums(interface: &ModuleInterface) -> BTreeMap<String, EnumLayout> {
    interface
        .choices
        .values()
        .map(|choice| {
            (
                choice.canonical.clone(),
                EnumLayout {
                    generics: choice
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .collect(),
                    variants: choice
                        .cases
                        .iter()
                        .map(|case| case.fields.iter().map(|field| field.ty.clone()).collect())
                        .collect(),
                },
            )
        })
        .collect()
}

#[derive(Default)]
struct SourceClosureInfo {
    spans: BTreeMap<ClosureId, Span>,
    parents: BTreeMap<ClosureId, Option<ClosureId>>,
}

fn collect_source_closure_info(module: &ast::Module) -> SourceClosureInfo {
    let mut spans = BTreeMap::new();
    for declaration in &module.declarations {
        match &declaration.kind {
            ast::DeclarationKind::Function(function) => {
                collect_closure_spans_block(&function.body, &mut spans);
            }
            ast::DeclarationKind::Implementation(implementation) => {
                for method in &implementation.methods {
                    collect_closure_spans_block(&method.body, &mut spans);
                }
            }
            ast::DeclarationKind::Constant(constant) => {
                collect_closure_spans_expr(&constant.value, &mut spans);
            }
            _ => {}
        }
    }
    let ids: Vec<ClosureId> = spans.keys().copied().collect();
    let mut parents = BTreeMap::new();
    for id in &ids {
        let Some(span) = spans.get(id).copied() else {
            continue;
        };
        let mut best: Option<(u32, ClosureId)> = None;
        for other in &ids {
            if other == id {
                continue;
            }
            let Some(other_span) = spans.get(other).copied() else {
                continue;
            };
            if other_span.file() != span.file() {
                continue;
            }
            let strictly_contains = other_span.start() <= span.start()
                && other_span.end() >= span.end()
                && (other_span.start() < span.start()
                    || other_span.end() > span.end()
                    || other_span.len() > span.len());
            if strictly_contains
                && best
                    .as_ref()
                    .is_none_or(|(best_len, _)| other_span.len() < *best_len)
            {
                best = Some((other_span.len(), *other));
            }
        }
        parents.insert(*id, best.map(|(_, parent)| parent));
    }
    SourceClosureInfo { spans, parents }
}

fn collect_closure_spans_expr(expression: &Expression, out: &mut BTreeMap<ClosureId, Span>) {
    match &expression.kind {
        ExpressionKind::Closure(closure) => {
            out.insert(ClosureId(expression.id), expression.span);
            collect_closure_spans_closure(closure, out);
        }
        ExpressionKind::Parenthesized(inner)
        | ExpressionKind::Some(inner)
        | ExpressionKind::Success(inner)
        | ExpressionKind::Failure(inner)
        | ExpressionKind::Boxed(inner)
        | ExpressionKind::Unboxed(inner)
        | ExpressionKind::Load { value: inner, .. }
        | ExpressionKind::Convert { value: inner, .. } => collect_closure_spans_expr(inner, out),
        ExpressionKind::Collection(entries) => {
            for entry in entries {
                collect_closure_spans_expr(&entry.element, out);
                if let Some(value) = &entry.value {
                    collect_closure_spans_expr(value, out);
                }
            }
        }
        ExpressionKind::Call { callee, arguments } => {
            collect_closure_spans_expr(callee, out);
            for argument in arguments {
                collect_closure_spans_expr(&argument.value, out);
            }
        }
        ExpressionKind::Field { receiver, .. } => collect_closure_spans_expr(receiver, out),
        ExpressionKind::Index { receiver, index } => {
            collect_closure_spans_expr(receiver, out);
            collect_closure_spans_expr(index, out);
        }
        ExpressionKind::Unary { operand, .. } => collect_closure_spans_expr(operand, out),
        ExpressionKind::Binary { left, right, .. } => {
            collect_closure_spans_expr(left, out);
            collect_closure_spans_expr(right, out);
        }
        ExpressionKind::AddressOf(place) => collect_closure_spans_place(place, out),
        ExpressionKind::Missing
        | ExpressionKind::Literal(_)
        | ExpressionKind::This
        | ExpressionKind::Identifier(_)
        | ExpressionKind::NullPointer { .. } => {}
    }
}

fn collect_closure_spans_closure(closure: &ClosureExpression, out: &mut BTreeMap<ClosureId, Span>) {
    match &closure.body {
        ClosureBody::Expression(expression) => collect_closure_spans_expr(expression, out),
        ClosureBody::Block(block) => collect_closure_spans_block(block, out),
    }
}

fn collect_closure_spans_place(place: &Place, out: &mut BTreeMap<ClosureId, Span>) {
    match &place.kind {
        PlaceKind::Field { base, .. } => collect_closure_spans_place(base, out),
        PlaceKind::Index { base, index } => {
            collect_closure_spans_place(base, out);
            collect_closure_spans_expr(index, out);
        }
        PlaceKind::Missing | PlaceKind::This | PlaceKind::Identifier(_) => {}
    }
}

fn collect_closure_spans_block(block: &Block, out: &mut BTreeMap<ClosureId, Span>) {
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                collect_closure_spans_expr(&remember.value, out);
            }
            StatementKind::Set(set) => {
                collect_closure_spans_place(&set.target, out);
                collect_closure_spans_expr(&set.value, out);
            }
            StatementKind::Show(expression)
            | StatementKind::GiveBack(Some(expression))
            | StatementKind::Expression(expression) => collect_closure_spans_expr(expression, out),
            StatementKind::When(when) => {
                for branch in &when.branches {
                    collect_closure_spans_expr(&branch.condition, out);
                    collect_closure_spans_block(&branch.block, out);
                }
                if let Some(otherwise) = &when.otherwise {
                    collect_closure_spans_block(otherwise, out);
                }
            }
            StatementKind::Repeat(repeat) => {
                match &repeat.clause {
                    RepeatClause::Range { from, to, .. } => {
                        collect_closure_spans_expr(from, out);
                        collect_closure_spans_expr(to, out);
                    }
                    RepeatClause::ForEach { collection, .. }
                    | RepeatClause::ForEachMap { collection, .. } => {
                        collect_closure_spans_expr(collection, out);
                    }
                    RepeatClause::While { condition } => {
                        collect_closure_spans_expr(condition, out);
                    }
                }
                collect_closure_spans_block(&repeat.body, out);
            }
            StatementKind::Inspect(inspect) => {
                collect_closure_spans_expr(&inspect.value, out);
                for inspect_case in &inspect.cases {
                    if let Some(guard) = &inspect_case.guard {
                        collect_closure_spans_expr(guard, out);
                    }
                    collect_closure_spans_block(&inspect_case.block, out);
                }
                if let Some(otherwise) = &inspect.otherwise {
                    collect_closure_spans_block(otherwise, out);
                }
            }
            StatementKind::Attempt(attempt) => {
                collect_closure_spans_expr(&attempt.value, out);
                collect_closure_spans_block(&attempt.otherwise, out);
            }
            StatementKind::WithinScratch(body) | StatementKind::Unsafe(body) => {
                collect_closure_spans_block(body, out)
            }
            StatementKind::Store(store) => {
                collect_closure_spans_expr(&store.value, out);
                collect_closure_spans_expr(&store.pointer, out);
            }
            StatementKind::GiveBack(None)
            | StatementKind::StopRepeating
            | StatementKind::ContinueRepeating => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sushi_diagnostics::DiagnosticBag;
    use sushi_hir::interface::ModuleInterface;
    use sushi_syntax::ast::NodeId;
    use sushi_syntax::parse;
    use sushi_types::{CaptureOwnership, ClosureEnvironmentDescriptor, EnvironmentField};

    fn empty_typed() -> TypedProgram {
        TypedProgram {
            expression_types: BTreeMap::new(),
            place_types: BTreeMap::new(),
            pattern_types: BTreeMap::new(),
            binding_types: BTreeMap::new(),
            resolutions: BTreeMap::new(),
            calls: BTreeMap::new(),
            diagnostics: DiagnosticBag::new(),
            closure_captures: BTreeMap::new(),
            closure_types: BTreeMap::new(),
            closure_environments: BTreeMap::new(),
        }
    }

    fn descriptor(closure_id: ClosureId, ty: Type) -> ClosureEnvironmentDescriptor {
        ClosureEnvironmentDescriptor {
            closure_id,
            fields: vec![EnvironmentField {
                variable: VariableId(NodeId::from_raw(2)),
                name: "value".to_owned(),
                ty,
                ownership: CaptureOwnership::Copy,
                field_index: 0,
            }],
            substitutions: Vec::new(),
        }
    }

    fn generate_one(
        instance_closure: ClosureId,
        descriptor: ClosureEnvironmentDescriptor,
    ) -> Result<ClosureEnvironmentProgram, ClosureEnvironmentErrors> {
        let parsed = parse("", FileId::from_raw(0));
        let module = parsed.module;
        let interface = ModuleInterface::new("main");
        let catalog = BTreeMap::new();
        let typed = empty_typed();
        let mut descriptors = BTreeMap::new();
        descriptors.insert(
            ClosureInstanceId {
                enclosing_symbol: "main.main".to_owned(),
                closure_id: instance_closure,
            },
            descriptor,
        );
        generate_from_descriptors(
            &module,
            &interface,
            &catalog,
            &typed,
            &descriptors,
            &BTreeMap::new(),
            &ClosureOwnershipFacts::default(),
        )
    }

    #[test]
    fn unresolved_capture_type_is_a_source_diagnostic_not_an_internal_error() {
        let closure_id = ClosureId(NodeId::from_raw(1));
        let errors = generate_one(
            closure_id,
            descriptor(closure_id, Type::Parameter("T".to_owned())),
        )
        .expect_err("unresolved capture type must be rejected");
        assert!(errors.has_source_diagnostics());
        assert!(!errors.has_internal_errors());
        let codes: Vec<&str> = errors
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect();
        assert_eq!(codes, vec![codes::UNRESOLVED_TYPE_VARIABLE.as_str()]);
        assert!(errors.to_string().contains("has unresolved concrete type"));
    }

    #[test]
    fn descriptor_identity_mismatch_is_an_internal_invariant_violation() {
        let instance_closure = ClosureId(NodeId::from_raw(1));
        let errors = generate_one(
            instance_closure,
            descriptor(ClosureId(NodeId::from_raw(9)), Type::WholeNumber),
        )
        .expect_err("mismatched descriptor identity must be rejected");
        assert!(!errors.has_source_diagnostics());
        assert!(errors.has_internal_errors());
        assert!(
            errors
                .internal_errors
                .iter()
                .any(|error| error.contains("does not match enclosing symbol")),
            "{:?}",
            errors.internal_errors
        );
    }
}
