#![forbid(unsafe_code)]
//! Typed SSA intermediate representation (SIR), builder and verifier.

use std::collections::{BTreeMap, BTreeSet};

use sushi_hir::Type;

mod box_liveness;
pub mod closure;
pub mod data_layout;
pub use closure::{
    ClosureCaptureOperation, ClosureCaptureSource, ClosureDefinition, ClosureEnvironment,
    ClosureEnvironmentField, ClosureEnvironmentLayout, ClosureFunctionMetadata,
    ClosureGenericInstance, ClosureInitializationPlan, ClosureInitializationSource,
    ClosureInitializationStep, ClosureOwnershipState, ClosureStoragePolicy, FunctionSignature,
    SirType,
};
pub use data_layout::DataLayout;

/// SSA value identifier within a function.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ValueId(pub u32);

/// Basic block identifier within a function.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct BlockId(pub u32);

/// Binary SIR operation.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BinaryOp {
    /// `+`
    Add,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
    /// `%`
    Remainder,
    /// `&`
    BitAnd,
    /// `|`
    BitOr,
    /// `^`
    BitXor,
    /// `<<`
    ShiftLeft,
    /// `>>`
    ShiftRight,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    LessThan,
    /// `>`
    GreaterThan,
    /// `<=`
    AtMost,
    /// `>=`
    AtLeast,
    /// logical and (short-circuit handled by lowering)
    And,
    /// logical or (short-circuit handled by lowering)
    Or,
    /// text concatenation
    JoinText,
}

impl BinaryOp {
    /// Returns the result type for operand types.
    #[must_use]
    pub fn result_type(self, left: &Type, right: &Type) -> Option<Type> {
        match self {
            Self::JoinText => (left == &Type::Text && right == &Type::Text).then_some(Type::Text),
            Self::And | Self::Or => {
                (left == &Type::Truth && right == &Type::Truth).then_some(Type::Truth)
            }
            Self::Equal
            | Self::NotEqual
            | Self::LessThan
            | Self::GreaterThan
            | Self::AtMost
            | Self::AtLeast => (left == right).then_some(Type::Truth),
            Self::ShiftLeft | Self::ShiftRight => {
                (left.is_integer() && right.is_integer()).then(|| left.clone())
            }
            Self::BitAnd | Self::BitOr | Self::BitXor => {
                (left == right && left.is_integer()).then(|| left.clone())
            }
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Remainder => {
                (left == right && left.is_numeric()).then(|| left.clone())
            }
        }
    }
}

/// Unary SIR operation.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum UnaryOp {
    /// logical not
    Not,
    /// numeric negation
    Negate,
    /// bitwise not
    BitwiseNot,
}

/// One SIR instruction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Instruction {
    /// Integer constant with target type.
    ConstInt { dest: ValueId, value: i64, ty: Type },
    /// Truth constant.
    ConstTruth { dest: ValueId, value: bool },
    /// Text constant.
    ConstText { dest: ValueId, value: String },
    /// Copy value.
    Copy { dest: ValueId, source: ValueId },
    /// Deep-clone a Text value without consuming the source.
    TextClone { dest: ValueId, source: ValueId },
    /// Consume and destroy one owned Text value.
    TextDrop { value: ValueId },
    /// Unary operation.
    Unary {
        dest: ValueId,
        op: UnaryOp,
        operand: ValueId,
    },
    /// Binary operation.
    Binary {
        dest: ValueId,
        op: BinaryOp,
        left: ValueId,
        right: ValueId,
    },
    /// Function call.
    Call {
        dest: Option<ValueId>,
        callee: String,
        arguments: Vec<ValueId>,
        result: Type,
    },
    /// Decimal constant stored as IEEE-754 bits.
    ConstDecimal { dest: ValueId, bits: u64 },
    /// Stack slot for a mutable local of the given type.
    Alloca { dest: ValueId, ty: Type },
    /// Load from a stack slot pointer.
    Load { dest: ValueId, pointer: ValueId },
    /// Store into a stack slot pointer.
    Store { pointer: ValueId, value: ValueId },
    /// Primitive conversion to a target type.
    Convert {
        dest: ValueId,
        value: ValueId,
        target: Type,
    },
    /// GEP field pointer from a pointer to a structure slot.
    FieldPtr {
        dest: ValueId,
        base: ValueId,
        index: u32,
        field_ty: Type,
    },
    /// Load an owned value from a place and mark the place moved.
    MoveOut { dest: ValueId, pointer: ValueId },
    /// Store an owned value into an uninitialized/moved/overwritten place.
    Reinitialize { pointer: ValueId, value: ValueId },
    /// Create an immutable or mutable borrow handle of a place.
    Borrow {
        dest: ValueId,
        pointer: ValueId,
        mutable: bool,
    },
    /// End a borrow handle created by `Borrow`.
    EndBorrow { borrow: ValueId },
    /// Explicitly drop an owned place.
    DropPlace { pointer: ValueId },
    /// Construct an algebraic variant value.
    MakeVariant {
        dest: ValueId,
        ty: Type,
        tag: u32,
        fields: Vec<ValueId>,
    },
    /// Extract the active tag of an algebraic value.
    VariantTag { dest: ValueId, value: ValueId },
    /// Extract a payload field from an algebraic value with a statically known tag.
    VariantField {
        dest: ValueId,
        value: ValueId,
        tag: u32,
        index: u32,
        field_ty: Type,
    },
    /// Allocate a box of `ty` and store `value` into it.
    AllocBox {
        dest: ValueId,
        ty: Type,
        value: ValueId,
    },
    /// Free a box allocation (the caller has already destroyed the payload).
    FreeBox { value: ValueId },
    /// Explicit drop marker for non-Text values.
    Drop { value: ValueId },
    /// Create an empty list with the concrete element type.
    ListNew { dest: ValueId, element: Type },
    /// Create an empty list with storage reserved for at least `capacity` elements.
    ListWithCapacity {
        dest: ValueId,
        capacity: ValueId,
        element: Type,
    },
    /// Number of elements in a list.
    ListLen {
        dest: ValueId,
        list: ValueId,
        element: Type,
    },
    /// Current element capacity of a list.
    ListCapacity {
        dest: ValueId,
        list: ValueId,
        element: Type,
    },
    /// Pointer to the checked element at an index.
    ListGetPtr {
        dest: ValueId,
        list: ValueId,
        index: ValueId,
        element: Type,
    },
    /// Optional borrowed view of an element at an index.
    ListGetOption {
        dest: ValueId,
        list: ValueId,
        index: ValueId,
        element: Type,
    },
    /// Append an owned element.
    ListPush {
        dest: ValueId,
        list: ValueId,
        value: ValueId,
        element: Type,
    },
    /// Remove and return the last element, if any.
    ListPop {
        dest: ValueId,
        list: ValueId,
        element: Type,
    },
    /// Remove and return the first element, if any.
    ListPopFront {
        dest: ValueId,
        list: ValueId,
        element: Type,
    },
    /// Insert an owned element at an index.
    ListInsertAt {
        dest: ValueId,
        list: ValueId,
        index: ValueId,
        value: ValueId,
        element: Type,
    },
    /// Remove and return the element at an index.
    ListRemoveAt {
        dest: ValueId,
        list: ValueId,
        index: ValueId,
        element: Type,
    },
    /// Destroy all elements and reset the length to zero.
    ListClear {
        dest: ValueId,
        list: ValueId,
        element: Type,
        drop_callback: String,
    },
    /// Destroy all elements and free the list allocation.
    ListDestroy {
        dest: ValueId,
        list: ValueId,
        element: Type,
        drop_callback: String,
    },
    /// Deep-clone a list using the element clone helper.
    ListClone {
        dest: ValueId,
        list: ValueId,
        element: Type,
        clone_callback: String,
    },
    /// Create an empty map with concrete key and value types.
    MapNew {
        dest: ValueId,
        key: Type,
        value: Type,
    },
    /// Number of entries in a map.
    MapLen {
        dest: ValueId,
        map: ValueId,
        key: Type,
        value: Type,
    },
    /// Whether a map contains a key.
    MapContains {
        dest: ValueId,
        map: ValueId,
        key_operand: ValueId,
        key: Type,
        value: Type,
        hash_callback: String,
        eq_callback: String,
    },
    /// Optional borrowed view of the value stored for a key.
    MapGetOption {
        dest: ValueId,
        map: ValueId,
        key_operand: ValueId,
        key: Type,
        value: Type,
        hash_callback: String,
        eq_callback: String,
    },
    /// Insert or replace a key/value pair, returning the previous value.
    MapInsert {
        dest: ValueId,
        map: ValueId,
        key_operand: ValueId,
        value_operand: ValueId,
        key: Type,
        value: Type,
        hash_callback: String,
        eq_callback: String,
        key_drop_callback: String,
    },
    /// Remove a key/value pair, returning the owned value if present.
    MapRemove {
        dest: ValueId,
        map: ValueId,
        key_operand: ValueId,
        key: Type,
        value: Type,
        hash_callback: String,
        eq_callback: String,
        key_drop_callback: String,
    },
    /// Remove all entries without freeing the map allocation.
    MapClear {
        dest: ValueId,
        map: ValueId,
        key: Type,
        value: Type,
        key_drop_callback: String,
        value_drop_callback: String,
    },
    /// Destroy all entries and free the map allocation.
    MapDestroy {
        dest: ValueId,
        map: ValueId,
        key: Type,
        value: Type,
        key_drop_callback: String,
        value_drop_callback: String,
    },
    /// Deep-clone a map using key/value clone helpers.
    MapClone {
        dest: ValueId,
        map: ValueId,
        key: Type,
        value: Type,
        hash_callback: String,
        eq_callback: String,
        clone_key_callback: String,
        clone_value_callback: String,
    },
    /// Current slot capacity of a map.
    MapCapacity {
        dest: ValueId,
        map: ValueId,
        key: Type,
        value: Type,
    },
    /// Slot state byte: 0 empty, 1 occupied, 2 tombstone.
    MapSlotState {
        dest: ValueId,
        map: ValueId,
        index: ValueId,
        key: Type,
        value: Type,
    },
    /// Pointer to the key stored in an occupied slot.
    MapSlotKeyPtr {
        dest: ValueId,
        map: ValueId,
        index: ValueId,
        key: Type,
        value: Type,
    },
    /// Pointer to the value stored in an occupied slot.
    MapSlotValuePtr {
        dest: ValueId,
        map: ValueId,
        index: ValueId,
        key: Type,
        value: Type,
    },
    /// Move the key out of an occupied slot.
    MapTakeSlotKey {
        dest: ValueId,
        map: ValueId,
        index: ValueId,
        key: Type,
        value: Type,
    },
    /// Move the value out of an occupied slot and tombstone the slot.
    MapTakeSlotValue {
        dest: ValueId,
        map: ValueId,
        index: ValueId,
        key: Type,
        value: Type,
    },
    /// Create an under-construction closure environment value.
    ClosureEnvironmentCreate { dest: ValueId, environment: String },
    /// Initialize one capture field of an under-construction environment.
    ClosureEnvironmentInitializeField {
        environment: ValueId,
        field_index: u32,
        operation: ClosureCaptureOperation,
        source: ClosureCaptureSource,
    },
    /// Finish environment initialization after every field is initialized.
    ClosureEnvironmentFinish { environment: ValueId },
    /// Read one initialized capture field from a finished environment.
    ClosureEnvironmentReadField {
        dest: ValueId,
        environment: ValueId,
        field_index: u32,
        field_ty: Type,
    },
    /// Move a finished environment value to a new SSA value.
    ClosureEnvironmentMove { dest: ValueId, environment: ValueId },
    /// Drop an environment value and its initialized fields.
    ClosureEnvironmentDrop { environment: ValueId },
    /// Construct a concrete closure from a finished environment.
    ClosureConstruct {
        dest: ValueId,
        definition: String,
        environment: ValueId,
    },
    /// Invoke a concrete closure value without consuming it.
    ClosureInvoke {
        dest: Option<ValueId>,
        closure: ValueId,
        arguments: Vec<ValueId>,
        result: Type,
    },
    /// Move a concrete closure value to a new SSA value.
    ClosureMove { dest: ValueId, closure: ValueId },
    /// Drop a concrete closure value and its owned environment.
    ClosureDrop { closure: ValueId },
    /// Allocate a stack slot holding a concrete closure definition.
    ClosureAlloca { dest: ValueId, definition: String },
    /// Load (read) a closure from its stack slot without consuming it.
    ClosureLoad { dest: ValueId, pointer: ValueId },
    /// Store an owned closure value into a closure slot.
    ClosureStore { pointer: ValueId, value: ValueId },
    /// Move a closure out of its stack slot.
    ClosureMoveOut { dest: ValueId, pointer: ValueId },
    /// Drop the closure stored in a stack slot.
    ClosureDropPlace { pointer: ValueId },
    /// Create a concrete function pointer to a named function symbol.
    FunctionPointer { dest: ValueId, symbol: String },
    /// Turn a function pointer into a structural callable value.
    FunctionValueFromPointer { dest: ValueId, pointer: ValueId },
    /// Erase a concrete closure into a structural callable value while moving ownership.
    FunctionValueFromClosure { dest: ValueId, closure: ValueId },
    /// Invoke a structural callable value without consuming it.
    FunctionValueInvoke {
        dest: Option<ValueId>,
        callable: ValueId,
        arguments: Vec<ValueId>,
        result: Type,
    },
    /// Drop a structural callable value.
    FunctionValueDrop { value: ValueId },
}

/// Block terminator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Terminator {
    /// Return an optional value.
    Return(Option<ValueId>),
    /// Unconditional jump.
    Jump(BlockId),
    /// Conditional branch on `truth`.
    Branch {
        condition: ValueId,
        then_block: BlockId,
        else_block: BlockId,
    },
    /// Trap abort.
    Trap { message: String },
}

/// Basic block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasicBlock {
    /// Block id.
    pub id: BlockId,
    /// Instructions.
    pub instructions: Vec<Instruction>,
    /// Terminator.
    pub terminator: Terminator,
    /// Debug label.
    pub label: String,
}

/// SIR function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Function {
    /// Symbol name.
    pub name: String,
    /// Parameters.
    pub parameters: Vec<(ValueId, Type)>,
    /// Return type.
    pub result: Type,
    /// Entry block.
    pub entry: BlockId,
    /// Blocks.
    pub blocks: Vec<BasicBlock>,
    /// Present when this function is a generated closure body.
    pub closure: Option<ClosureFunctionMetadata>,
}

/// SIR module.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Module {
    /// Functions.
    pub functions: Vec<Function>,
    /// Structure layouts by canonical name (fields may reference generic
    /// parameters declared in `struct_generics`).
    pub structs: BTreeMap<String, Vec<Type>>,
    /// Generic parameter names of each structure layout, in declaration order.
    pub struct_generics: BTreeMap<String, Vec<String>>,
    /// Algebraic choice layouts by canonical name.
    pub enums: BTreeMap<String, EnumLayout>,
    /// Concrete closure environment metadata keyed by deterministic environment id.
    pub closure_environments: BTreeMap<String, ClosureEnvironment>,
    /// Concrete closure definitions keyed by deterministic definition id.
    pub closure_definitions: BTreeMap<String, ClosureDefinition>,
}

/// Layout of one algebraic choice type.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EnumLayout {
    /// Generic parameter names in declaration order.
    pub generics: Vec<String>,
    /// Payload field types for each variant in tag order.
    pub variants: Vec<Vec<Type>>,
}

/// Returns the concrete fields of a structure layout, substituting generic
/// arguments where the layout declares generic parameters.
#[must_use]
pub fn struct_fields_for(
    structs: &BTreeMap<String, Vec<Type>>,
    struct_generics: &BTreeMap<String, Vec<String>>,
    name: &str,
    arguments: &[Type],
) -> Option<Vec<Type>> {
    let fields = structs.get(name)?;
    let generics = struct_generics.get(name).cloned().unwrap_or_default();
    if generics.is_empty() {
        return Some(fields.clone());
    }
    let substitutions: Vec<(String, Type)> = generics
        .iter()
        .cloned()
        .zip(arguments.iter().cloned())
        .collect();
    Some(
        fields
            .iter()
            .map(|field| field.substitute(&substitutions))
            .collect(),
    )
}

/// Returns the variant payload layouts for an algebraic type.
#[must_use]
pub fn variants_for_type(
    enums: &BTreeMap<String, EnumLayout>,
    ty: &Type,
) -> Option<Vec<Vec<Type>>> {
    match ty {
        Type::Option(inner) => Some(vec![vec![(**inner).clone()], Vec::new()]),
        Type::Result(success, failure) => {
            Some(vec![vec![(**success).clone()], vec![(**failure).clone()]])
        }
        Type::Named { name, arguments } => enums.get(name).map(|layout| {
            let substitutions: Vec<(String, Type)> = layout
                .generics
                .iter()
                .cloned()
                .zip(arguments.iter().cloned())
                .collect();
            layout
                .variants
                .iter()
                .map(|fields| {
                    fields
                        .iter()
                        .map(|field| field.substitute(&substitutions))
                        .collect()
                })
                .collect()
        }),
        _ => None,
    }
}

/// Verification result.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Verification {
    /// Errors.
    pub errors: Vec<String>,
}

impl Verification {
    /// Returns whether verification succeeded.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Verifies all functions.
#[must_use]
pub fn verify_module(module: &Module) -> Verification {
    let mut errors = Vec::new();
    verify_layouts(module, &mut errors);
    verify_closure_metadata(module, &mut errors);
    let mut names = BTreeSet::new();
    for function in &module.functions {
        if !names.insert(function.name.clone()) {
            errors.push(format!("duplicate function `{}`", function.name));
        }
        verify_function(function, module, &mut errors);
        verify_ownership(function, module, &mut errors);
    }
    Verification { errors }
}

fn verify_closure_metadata(module: &Module, errors: &mut Vec<String>) {
    for (id, environment) in &module.closure_environments {
        if environment.environment_id != *id {
            errors.push(format!(
                "closure environment map key `{id}` does not match embedded identity `{}`",
                environment.environment_id
            ));
        }
        if environment.enclosing_symbol.is_empty() {
            errors.push(format!(
                "closure environment `{id}` has an empty enclosing symbol"
            ));
        }
        if let Some(generic) = &environment.generic_instance {
            if generic.symbol != environment.enclosing_symbol {
                errors.push(format!(
                    "closure environment `{id}` generic instance symbol `{}` does not match enclosing symbol `{}`",
                    generic.symbol, environment.enclosing_symbol
                ));
            }
            if generic.arguments.iter().any(Type::contains_unresolved)
                || generic
                    .substitutions
                    .iter()
                    .any(|(_, ty)| ty.contains_unresolved())
            {
                errors.push(format!(
                    "closure environment `{id}` has unresolved generic instance types"
                ));
            }
        }
        if environment.layout.target.is_empty() {
            errors.push(format!(
                "closure environment `{id}` has an empty data-layout target"
            ));
        }
        if environment.layout.align == 0 || !environment.layout.align.is_power_of_two() {
            errors.push(format!(
                "closure environment `{id}` has invalid layout alignment {}",
                environment.layout.align
            ));
        } else if environment.layout.size % environment.layout.align != 0 {
            errors.push(format!(
                "closure environment `{id}` layout size {} is not aligned to {}",
                environment.layout.size, environment.layout.align
            ));
        }
        let mut variables = BTreeSet::new();
        let mut previous_end = 0u64;
        let mut required_align = 1u64;
        for (expected_index, field) in environment.fields.iter().enumerate() {
            if field.field_index != expected_index {
                errors.push(format!(
                    "closure environment `{id}` field at position {expected_index} has index {}",
                    field.field_index
                ));
            }
            if !variables.insert(field.variable) {
                errors.push(format!(
                    "closure environment `{id}` captures variable {:?} more than once",
                    field.variable
                ));
            }
            if field.ty.contains_unresolved() {
                errors.push(format!(
                    "closure environment `{id}` field {} has unresolved type `{}`",
                    field.field_index, field.ty
                ));
            }
            if contains_view(&field.ty) {
                errors.push(format!(
                    "closure environment `{id}` field {} has borrowed/changing type `{}`",
                    field.field_index, field.ty
                ));
            }
            check_named_arities(
                module,
                &field.ty,
                &format!("closure environment `{id}` field {}", field.field_index),
                errors,
            );
            if !field.requires_initialization {
                errors.push(format!(
                    "closure environment `{id}` field {} must require initialization",
                    field.field_index
                ));
            }
            if field.align == 0 || !field.align.is_power_of_two() {
                errors.push(format!(
                    "closure environment `{id}` field {} has invalid alignment {}",
                    field.field_index, field.align
                ));
            } else {
                required_align = required_align.max(field.align);
                if field.offset % field.align != 0 {
                    errors.push(format!(
                        "closure environment `{id}` field {} offset {} is not aligned to {}",
                        field.field_index, field.offset, field.align
                    ));
                }
            }
            let Some(end) = field.offset.checked_add(field.size) else {
                errors.push(format!(
                    "closure environment `{id}` field {} extent overflows",
                    field.field_index
                ));
                continue;
            };
            if field.size > 0 && field.offset < previous_end {
                errors.push(format!(
                    "closure environment `{id}` field {} overlaps a preceding field",
                    field.field_index
                ));
            }
            if field.size > 0 {
                previous_end = previous_end.max(end);
            }
        }
        if environment.layout.align < required_align {
            errors.push(format!(
                "closure environment `{id}` layout alignment {} is smaller than field alignment {required_align}",
                environment.layout.align
            ));
        }
        if environment.layout.size < previous_end {
            errors.push(format!(
                "closure environment `{id}` layout size {} is smaller than required field extent {previous_end}",
                environment.layout.size
            ));
        }
        if environment.fields.is_empty() {
            if environment.layout.size != 0 || environment.layout.align != 1 {
                errors.push(format!(
                    "empty closure environment `{id}` must have canonical size 0 and alignment 1"
                ));
            }
            if environment.storage_policy != ClosureStoragePolicy::NoStorage {
                errors.push(format!(
                    "empty closure environment `{id}` must use NoStorage"
                ));
            }
        } else if environment.storage_policy == ClosureStoragePolicy::NoStorage {
            errors.push(format!(
                "non-empty closure environment `{id}` cannot use NoStorage"
            ));
        }
        match (&environment.parent_closure, &environment.parent_environment) {
            (None, None) => {}
            (Some(parent_closure), Some(parent_id)) => {
                if parent_id == id {
                    errors.push(format!(
                        "closure environment `{id}` cannot be its own parent"
                    ));
                }
                match module.closure_environments.get(parent_id) {
                    Some(parent) => {
                        if parent.closure_id != *parent_closure {
                            errors.push(format!(
                                "closure environment `{id}` parent closure {:?} does not match parent environment `{parent_id}` closure {:?}",
                                parent_closure, parent.closure_id
                            ));
                        }
                        if parent.enclosing_symbol != environment.enclosing_symbol {
                            errors.push(format!(
                                "closure environment `{id}` parent environment `{parent_id}` belongs to a different enclosing symbol"
                            ));
                        }
                        if !parent.nested_environments.iter().any(|child| child == id) {
                            errors.push(format!(
                                "closure environment `{id}` is missing from parent `{parent_id}` nested_environments"
                            ));
                        }
                    }
                    None => errors.push(format!(
                        "closure environment `{id}` references missing parent environment `{parent_id}`"
                    )),
                }
            }
            _ => errors.push(format!(
                "closure environment `{id}` has mismatched parent closure/environment links"
            )),
        }
        let mut seen_children = BTreeSet::new();
        for child_id in &environment.nested_environments {
            if !seen_children.insert(child_id.as_str()) {
                errors.push(format!(
                    "closure environment `{id}` lists child `{child_id}` more than once"
                ));
                continue;
            }
            if child_id == id {
                errors.push(format!(
                    "closure environment `{id}` cannot be its own child"
                ));
                continue;
            }
            match module.closure_environments.get(child_id) {
                Some(child) => {
                    if child.parent_environment.as_deref() != Some(id.as_str()) {
                        errors.push(format!(
                            "closure environment `{id}` lists child `{child_id}` whose parent is not `{id}`"
                        ));
                    }
                }
                None => errors.push(format!(
                    "closure environment `{id}` lists missing child environment `{child_id}`"
                )),
            }
        }
        verify_closure_initialization_plan(module, environment, errors);
    }
    for (id, definition) in &module.closure_definitions {
        if definition.definition_id != *id {
            errors.push(format!(
                "closure definition map key `{id}` does not match embedded identity `{}`",
                definition.definition_id
            ));
        }
        let Some(environment) = module.closure_environments.get(&definition.environment_id) else {
            errors.push(format!(
                "closure definition `{id}` references missing environment `{}`",
                definition.environment_id
            ));
            continue;
        };
        if definition.source_closure_id != environment.closure_id
            || definition.enclosing_symbol != environment.enclosing_symbol
        {
            errors.push(format!(
                "closure definition `{id}` does not match its environment's closure identity or enclosing symbol"
            ));
        }
        if definition
            .signature
            .parameters
            .iter()
            .any(Type::contains_unresolved)
            || definition.signature.result.contains_unresolved()
        {
            errors.push(format!(
                "closure definition `{id}` has unresolved generic signature types"
            ));
        }
        for parameter in &definition.signature.parameters {
            check_named_arities(
                module,
                parameter,
                &format!("closure definition `{id}` parameter"),
                errors,
            );
        }
        check_named_arities(
            module,
            &definition.signature.result,
            &format!("closure definition `{id}` result"),
            errors,
        );
        if definition.body_symbol.is_empty() {
            errors.push(format!(
                "closure definition `{id}` has an empty body symbol"
            ));
        }
    }
    for function in &module.functions {
        if let Some(metadata) = &function.closure {
            let Some(definition) = module.closure_definitions.get(&metadata.definition_id) else {
                errors.push(format!(
                    "closure body function `{}` references missing definition `{}`",
                    function.name, metadata.definition_id
                ));
                continue;
            };
            if definition.body_symbol != function.name {
                errors.push(format!(
                    "closure body function `{}` does not match definition `{}` body symbol `{}`",
                    function.name, metadata.definition_id, definition.body_symbol
                ));
            }
            if definition.environment_id != metadata.environment_id {
                errors.push(format!(
                    "closure body function `{}` environment `{}` does not match definition environment `{}`",
                    function.name, metadata.environment_id, definition.environment_id
                ));
            }
            if function
                .parameters
                .iter()
                .any(|(value, _)| *value == metadata.environment_parameter)
            {
                errors.push(format!(
                    "closure body function `{}` declares hidden environment parameter {:?} as a source parameter",
                    function.name, metadata.environment_parameter
                ));
            }
            if function.result != definition.signature.result {
                errors.push(format!(
                    "closure body function `{}` result `{}` does not match definition result `{}`",
                    function.name, function.result, definition.signature.result
                ));
            }
            let actual_parameters: Vec<Type> = function
                .parameters
                .iter()
                .map(|(_, ty)| ty.clone())
                .collect();
            if actual_parameters != definition.signature.parameters {
                errors.push(format!(
                    "closure body function `{}` parameters {:?} do not match definition parameters {:?}",
                    function.name, actual_parameters, definition.signature.parameters
                ));
            }
        }
    }
    for (id, definition) in &module.closure_definitions {
        let Some(body) = module
            .functions
            .iter()
            .find(|function| function.name == definition.body_symbol)
        else {
            errors.push(format!(
                "closure definition `{id}` references missing body function `{}`",
                definition.body_symbol
            ));
            continue;
        };
        match &body.closure {
            Some(metadata)
                if metadata.definition_id == *id
                    && metadata.environment_id == definition.environment_id => {}
            _ => errors.push(format!(
                "closure definition `{id}` body function `{}` is missing matching closure metadata",
                definition.body_symbol
            )),
        }
    }
}

fn verify_closure_initialization_plan(
    module: &Module,
    environment: &ClosureEnvironment,
    errors: &mut Vec<String>,
) {
    let id = &environment.environment_id;
    let plan = &environment.initialization;
    if plan.environment_id != *id {
        errors.push(format!(
            "closure environment `{id}` initialization plan belongs to `{}`",
            plan.environment_id
        ));
    }
    if !plan.prefix_only {
        errors.push(format!(
            "closure environment `{id}` initialization plan must use prefix-only cleanup"
        ));
    }
    if plan.initial_field_states.len() != environment.fields.len()
        || plan.final_field_states.len() != environment.fields.len()
    {
        errors.push(format!(
            "closure environment `{id}` initialization state vectors do not match field count"
        ));
    }
    for state in &plan.initial_field_states {
        if *state != ClosureOwnershipState::Uninitialized {
            errors.push(format!(
                "closure environment `{id}` field must start Uninitialized"
            ));
        }
    }
    for state in &plan.final_field_states {
        if *state != ClosureOwnershipState::Initialized {
            errors.push(format!(
                "closure environment `{id}` field must end Initialized"
            ));
        }
    }
    if plan.steps.len() != environment.fields.len() {
        errors.push(format!(
            "closure environment `{id}` initialization plan has {} steps for {} fields",
            plan.steps.len(),
            environment.fields.len()
        ));
    }
    let mut seen_fields = BTreeSet::new();
    for (expected_order, step) in plan.steps.iter().enumerate() {
        if step.order != expected_order || step.field_index != expected_order {
            errors.push(format!(
                "closure environment `{id}` initialization step {expected_order} is out of capture order"
            ));
        }
        if !seen_fields.insert(step.field_index) {
            errors.push(format!(
                "closure environment `{id}` initializes field {} more than once",
                step.field_index
            ));
            continue;
        }
        let Some(field) = environment.fields.get(step.field_index) else {
            errors.push(format!(
                "closure environment `{id}` initialization step references missing field {}",
                step.field_index
            ));
            continue;
        };
        if step.field_name != field.name || step.field_type != field.ty {
            errors.push(format!(
                "closure environment `{id}` initialization step for field {} has mismatched name or type",
                step.field_index
            ));
        }
        let expected_operation = match field.ownership {
            sushi_types::CaptureOwnership::Copy => ClosureCaptureOperation::Copy,
            sushi_types::CaptureOwnership::Owned => ClosureCaptureOperation::Move,
        };
        if step.operation != expected_operation {
            errors.push(format!(
                "closure environment `{id}` initialization step for field {} uses {:?} but field ownership requires {:?}",
                step.field_index, step.operation, expected_operation
            ));
        }
        if step.field_state_before != ClosureOwnershipState::Uninitialized
            || step.field_state_after != ClosureOwnershipState::Initialized
        {
            errors.push(format!(
                "closure environment `{id}` initialization step for field {} must transition Uninitialized -> Initialized",
                step.field_index
            ));
        }
        match (&step.operation, step.source_state_before, step.source_state_after) {
            (
                ClosureCaptureOperation::Copy,
                ClosureOwnershipState::Initialized,
                ClosureOwnershipState::Initialized,
            )
            | (
                ClosureCaptureOperation::Move,
                ClosureOwnershipState::Initialized,
                ClosureOwnershipState::Moved,
            ) => {}
            _ => errors.push(format!(
                "closure environment `{id}` initialization step for field {} has invalid source ownership transition",
                step.field_index
            )),
        }
        match &step.source {
            ClosureInitializationSource::Binding { variable, name, .. } => {
                if *variable != field.variable || *name != field.name {
                    errors.push(format!(
                        "closure environment `{id}` initialization binding source for field {} does not match destination",
                        step.field_index
                    ));
                }
            }
            ClosureInitializationSource::EnclosingField {
                environment_id,
                field_index,
                ..
            } => match module.closure_environments.get(environment_id) {
                Some(parent) => match parent.fields.get(*field_index) {
                    Some(parent_field) => {
                        if parent_field.variable != field.variable
                            || parent_field.ty != field.ty
                        {
                            errors.push(format!(
                                "closure environment `{id}` enclosing-field source for field {} does not match parent field",
                                step.field_index
                            ));
                        }
                    }
                    None => errors.push(format!(
                        "closure environment `{id}` initialization references missing field {field_index} of `{environment_id}`"
                    )),
                },
                None => errors.push(format!(
                    "closure environment `{id}` initialization references missing enclosing environment `{environment_id}`"
                )),
            },
        }
    }
    for index in 0..environment.fields.len() {
        if !seen_fields.contains(&index) {
            errors.push(format!(
                "closure environment `{id}` initialization plan is missing field {index}"
            ));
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

fn verify_layouts(module: &Module, errors: &mut Vec<String>) {
    for (name, fields) in &module.structs {
        let generics: BTreeSet<&str> = module
            .struct_generics
            .get(name)
            .map(|generics| generics.iter().map(String::as_str).collect())
            .unwrap_or_default();
        for field in fields {
            verify_layout_type(
                field,
                &generics,
                module,
                &format!("structure `{name}` field"),
                errors,
            );
        }
    }
    for (name, layout) in &module.enums {
        let generics: BTreeSet<&str> = layout.generics.iter().map(String::as_str).collect();
        for fields in &layout.variants {
            for field in fields {
                verify_layout_type(
                    field,
                    &generics,
                    module,
                    &format!("choice `{name}` payload"),
                    errors,
                );
            }
        }
    }
}

fn verify_layout_type(
    ty: &Type,
    allowed_parameters: &BTreeSet<&str>,
    module: &Module,
    context: &str,
    errors: &mut Vec<String>,
) {
    match ty {
        Type::Parameter(parameter) => {
            if !allowed_parameters.contains(parameter.as_str()) {
                errors.push(format!(
                    "{context}: unresolved generic parameter `{parameter}`"
                ));
            }
        }
        Type::SelfType | Type::Variable(_) | Type::Error => {
            errors.push(format!("{context}: unresolved type `{ty}`"));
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
        | Type::ThreadHandle(inner)
        | Type::Array(inner, _) => {
            verify_layout_type(inner, allowed_parameters, module, context, errors);
        }
        Type::Map(key, value) | Type::Result(key, value) => {
            verify_layout_type(key, allowed_parameters, module, context, errors);
            verify_layout_type(value, allowed_parameters, module, context, errors);
        }
        Type::Function { parameters, result } => {
            for parameter in parameters {
                verify_layout_type(parameter, allowed_parameters, module, context, errors);
            }
            verify_layout_type(result, allowed_parameters, module, context, errors);
        }
        Type::Named { name, arguments } => {
            for argument in arguments {
                verify_layout_type(argument, allowed_parameters, module, context, errors);
            }
            verify_named_arity(name, arguments.len(), module, context, errors);
        }
        Type::WholeNumber
        | Type::NaturalNumber
        | Type::SmallWholeNumber
        | Type::Byte
        | Type::Decimal
        | Type::Truth
        | Type::Text
        | Type::Nothing => {}
    }
}

fn verify_named_arity(
    name: &str,
    arguments: usize,
    module: &Module,
    context: &str,
    errors: &mut Vec<String>,
) {
    if module.structs.contains_key(name) {
        let expected = module.struct_generics.get(name).map_or(0, Vec::len);
        if arguments != expected {
            errors.push(format!(
                "{context}: structure `{name}` expects {expected} type argument(s), found {arguments}"
            ));
        }
    } else if let Some(layout) = module.enums.get(name) {
        let expected = layout.generics.len();
        if arguments != expected {
            errors.push(format!(
                "{context}: choice `{name}` expects {expected} type argument(s), found {arguments}"
            ));
        }
    }
}

fn check_concrete_type(
    module: &Module,
    ty: &Type,
    function: &Function,
    context: &str,
    errors: &mut Vec<String>,
) {
    if ty.contains_unresolved() {
        errors.push(format!(
            "function `{}` {context}: unresolved type `{ty}`",
            function.name
        ));
        return;
    }
    check_named_arities(
        module,
        ty,
        &format!("function `{}` {context}", function.name),
        errors,
    );
}

fn check_named_arities(module: &Module, ty: &Type, context: &str, errors: &mut Vec<String>) {
    match ty {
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
        | Type::ThreadHandle(inner)
        | Type::Array(inner, _) => check_named_arities(module, inner, context, errors),
        Type::Map(key, value) | Type::Result(key, value) => {
            check_named_arities(module, key, context, errors);
            check_named_arities(module, value, context, errors);
        }
        Type::Function { parameters, result } => {
            for parameter in parameters {
                check_named_arities(module, parameter, context, errors);
            }
            check_named_arities(module, result, context, errors);
        }
        Type::Named { name, arguments } => {
            for argument in arguments {
                check_named_arities(module, argument, context, errors);
            }
            verify_named_arity(name, arguments.len(), module, context, errors);
        }
        _ => {}
    }
}

fn check_use(
    function: &Function,
    block_id: BlockId,
    value: ValueId,
    defined: &BTreeMap<ValueId, Type>,
    errors: &mut Vec<String>,
    text: &str,
) {
    if !defined.contains_key(&value) {
        errors.push(format!(
            "function `{}` block {:?}: {text} uses value {:?} before definition",
            function.name, block_id, value
        ));
    }
}

/// Returns a reverse-postorder traversal of reachable blocks followed by unreachable blocks.
#[must_use]
pub fn block_order(function: &Function) -> Vec<usize> {
    let mut index_by_id: BTreeMap<BlockId, usize> = BTreeMap::new();
    for (index, block) in function.blocks.iter().enumerate() {
        index_by_id.insert(block.id, index);
    }
    let mut visited = BTreeSet::new();
    let mut postorder = Vec::new();
    let mut stack: Vec<(usize, bool)> = Vec::new();
    if let Some(entry) = index_by_id.get(&function.entry).copied() {
        stack.push((entry, false));
    }
    while let Some((index, expanded)) = stack.pop() {
        if expanded {
            postorder.push(index);
            continue;
        }
        if !visited.insert(index) {
            continue;
        }
        stack.push((index, true));
        let block = &function.blocks[index];
        let successors: Vec<BlockId> = match &block.terminator {
            Terminator::Jump(target) => vec![*target],
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => vec![*then_block, *else_block],
            Terminator::Return(_) | Terminator::Trap { .. } => Vec::new(),
        };
        for target in successors.into_iter().rev() {
            if let Some(next) = index_by_id.get(&target).copied() {
                if !visited.contains(&next) {
                    stack.push((next, false));
                }
            }
        }
    }
    postorder.reverse();
    for index in 0..function.blocks.len() {
        if !visited.contains(&index) {
            postorder.push(index);
        }
    }
    postorder
}

fn collection_base(ty: &Type, want_map: bool) -> Option<&Type> {
    match ty {
        Type::Borrowed(inner) | Type::Changing(inner) => collection_base(inner, want_map),
        Type::List(element) if !want_map => Some(element.as_ref()),
        Type::Map(key, value) if want_map => {
            // Map base is validated field-by-field by callers.
            let _ = (key, value);
            Some(ty)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn check_callback_symbol(
    module: &Module,
    function: &Function,
    block: BlockId,
    symbol: &str,
    parameters: &[Type],
    result: &Type,
    role: &str,
    errors: &mut Vec<String>,
) {
    if symbol.is_empty() {
        errors.push(format!(
            "function `{}` block {:?}: empty {role} callback symbol",
            function.name, block
        ));
        return;
    }
    let Some(callback) = module.functions.iter().find(|item| item.name == symbol) else {
        errors.push(format!(
            "function `{}` block {:?}: {role} callback `{symbol}` not found in module",
            function.name, block
        ));
        return;
    };
    let actual_parameters: Vec<Type> = callback
        .parameters
        .iter()
        .map(|(_, ty)| ty.clone())
        .collect();
    if actual_parameters != parameters || &callback.result != result {
        errors.push(format!(
            "function `{}` block {:?}: {role} callback `{symbol}` has signature ({actual_parameters:?}) -> `{}`, expected ({parameters:?}) -> `{result}`",
            function.name, block, callback.result
        ));
    }
}

fn verify_collection_instruction(
    instruction: &Instruction,
    function: &Function,
    block: BlockId,
    defined: &BTreeMap<ValueId, Type>,
    module: &Module,
    errors: &mut Vec<String>,
) {
    let label = format!("function `{}` block {:?}", function.name, block);
    let check_type = |ty: &Type, role: &str, errors: &mut Vec<String>| {
        check_concrete_type(module, ty, function, role, errors);
        if matches!(ty, Type::Borrowed(_) | Type::Changing(_)) {
            errors.push(format!(
                "{label}: {role} must be a concrete owned type, found view `{ty}`"
            ));
        }
    };
    let check_operand = |value: ValueId, context: &str, errors: &mut Vec<String>| {
        check_use(function, block, value, defined, errors, context);
    };
    let expect = |value: ValueId, expected: &Type, context: &str, errors: &mut Vec<String>| {
        if let Some(actual) = defined.get(&value) {
            if actual != expected {
                errors.push(format!(
                    "{label}: {context} expects `{expected}`, found `{actual}`"
                ));
            }
        }
    };
    let expect_list = |value: ValueId, element: &Type, errors: &mut Vec<String>| {
        if let Some(actual) = defined.get(&value) {
            match collection_base(actual, false) {
                Some(inner)
                    if inner == element
                        && matches!(
                            actual,
                            Type::List(_) | Type::Borrowed(_) | Type::Changing(_)
                        ) => {}
                _ => errors.push(format!(
                    "{label}: list operand expects `list of {element}`, found `{actual}`"
                )),
            }
        }
    };
    let expect_map = |value: ValueId, key: &Type, value_ty: &Type, errors: &mut Vec<String>| {
        if let Some(actual) = defined.get(&value) {
            let expected = Type::Map(Box::new(key.clone()), Box::new(value_ty.clone()));
            match collection_base(actual, true) {
                Some(_) if crate::data_layout::strip_views(actual) == expected => {}
                _ => errors.push(format!(
                    "{label}: map operand expects `{expected}`, found `{actual}`"
                )),
            }
        }
    };
    match instruction {
        Instruction::ListNew { element, .. } => {
            check_type(element, "list element type", errors);
        }
        Instruction::ListWithCapacity {
            capacity, element, ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*capacity, "list initial capacity", errors);
            expect(
                *capacity,
                &Type::NaturalNumber,
                "list initial capacity",
                errors,
            );
        }
        Instruction::ListLen { list, element, .. } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list length receiver", errors);
            expect_list(*list, element, errors);
        }
        Instruction::ListCapacity { list, element, .. } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list capacity receiver", errors);
            expect_list(*list, element, errors);
        }
        Instruction::ListGetPtr {
            list,
            index,
            element,
            ..
        }
        | Instruction::ListGetOption {
            list,
            index,
            element,
            ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list access receiver", errors);
            check_operand(*index, "list index", errors);
            expect_list(*list, element, errors);
            expect(*index, &Type::WholeNumber, "list index", errors);
        }
        Instruction::ListPush {
            list,
            value,
            element,
            ..
        }
        | Instruction::ListInsertAt {
            list,
            value,
            element,
            ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list mutation receiver", errors);
            check_operand(*value, "list element value", errors);
            expect_list(*list, element, errors);
            expect(*value, element, "list element value", errors);
            if let Instruction::ListInsertAt { index, .. } = instruction {
                check_operand(*index, "list insert index", errors);
                expect(*index, &Type::WholeNumber, "list insert index", errors);
            }
        }
        Instruction::ListPop { list, element, .. }
        | Instruction::ListPopFront { list, element, .. } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list receiver", errors);
            expect_list(*list, element, errors);
        }
        Instruction::ListRemoveAt {
            list,
            index,
            element,
            ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list remove receiver", errors);
            check_operand(*index, "list remove index", errors);
            expect_list(*list, element, errors);
            expect(*index, &Type::WholeNumber, "list remove index", errors);
        }
        Instruction::ListClear {
            list,
            element,
            drop_callback,
            ..
        }
        | Instruction::ListDestroy {
            list,
            element,
            drop_callback,
            ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list destruction receiver", errors);
            expect_list(*list, element, errors);
            check_callback_symbol(
                module,
                function,
                block,
                drop_callback,
                &[Type::RawPointer(Box::new(element.clone()))],
                &Type::Nothing,
                "list drop",
                errors,
            );
        }
        Instruction::ListClone {
            list,
            element,
            clone_callback,
            ..
        } => {
            check_type(element, "list element type", errors);
            check_operand(*list, "list clone receiver", errors);
            expect_list(*list, element, errors);
            let raw = Type::RawPointer(Box::new(element.clone()));
            check_callback_symbol(
                module,
                function,
                block,
                clone_callback,
                &[raw.clone(), raw],
                &Type::Nothing,
                "list clone",
                errors,
            );
        }
        Instruction::MapNew { key, value, .. } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
        }
        Instruction::MapLen {
            map, key, value, ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map length receiver", errors);
            expect_map(*map, key, value, errors);
        }
        Instruction::MapContains {
            map,
            key_operand,
            key,
            value,
            hash_callback,
            eq_callback,
            ..
        }
        | Instruction::MapGetOption {
            map,
            key_operand,
            key,
            value,
            hash_callback,
            eq_callback,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map lookup receiver", errors);
            check_operand(*key_operand, "map key operand", errors);
            expect_map(*map, key, value, errors);
            expect(*key_operand, key, "map key operand", errors);
            let raw_key = Type::RawPointer(Box::new(key.clone()));
            check_callback_symbol(
                module,
                function,
                block,
                hash_callback,
                std::slice::from_ref(&raw_key),
                &Type::NaturalNumber,
                "map hash",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                eq_callback,
                &[raw_key.clone(), raw_key],
                &Type::Byte,
                "map equality",
                errors,
            );
        }
        Instruction::MapInsert {
            map,
            key_operand,
            value_operand,
            key,
            value,
            hash_callback,
            eq_callback,
            key_drop_callback,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map insert receiver", errors);
            check_operand(*key_operand, "map insert key", errors);
            check_operand(*value_operand, "map insert value", errors);
            expect_map(*map, key, value, errors);
            expect(*key_operand, key, "map insert key", errors);
            expect(*value_operand, value, "map insert value", errors);
            let raw_key = Type::RawPointer(Box::new(key.clone()));
            check_callback_symbol(
                module,
                function,
                block,
                hash_callback,
                std::slice::from_ref(&raw_key),
                &Type::NaturalNumber,
                "map hash",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                eq_callback,
                &[raw_key.clone(), raw_key.clone()],
                &Type::Byte,
                "map equality",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                key_drop_callback,
                &[raw_key],
                &Type::Nothing,
                "map key drop",
                errors,
            );
        }
        Instruction::MapRemove {
            map,
            key_operand,
            key,
            value,
            hash_callback,
            eq_callback,
            key_drop_callback,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map remove receiver", errors);
            check_operand(*key_operand, "map remove key", errors);
            expect_map(*map, key, value, errors);
            expect(*key_operand, key, "map remove key", errors);
            let raw_key = Type::RawPointer(Box::new(key.clone()));
            check_callback_symbol(
                module,
                function,
                block,
                hash_callback,
                std::slice::from_ref(&raw_key),
                &Type::NaturalNumber,
                "map hash",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                eq_callback,
                &[raw_key.clone(), raw_key.clone()],
                &Type::Byte,
                "map equality",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                key_drop_callback,
                &[raw_key],
                &Type::Nothing,
                "map key drop",
                errors,
            );
        }
        Instruction::MapClear {
            map,
            key,
            value,
            key_drop_callback,
            value_drop_callback,
            ..
        }
        | Instruction::MapDestroy {
            map,
            key,
            value,
            key_drop_callback,
            value_drop_callback,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map cleanup receiver", errors);
            expect_map(*map, key, value, errors);
            check_callback_symbol(
                module,
                function,
                block,
                key_drop_callback,
                &[Type::RawPointer(Box::new(key.clone()))],
                &Type::Nothing,
                "map key drop",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                value_drop_callback,
                &[Type::RawPointer(Box::new(value.clone()))],
                &Type::Nothing,
                "map value drop",
                errors,
            );
        }
        Instruction::MapClone {
            map,
            key,
            value,
            hash_callback,
            eq_callback,
            clone_key_callback,
            clone_value_callback,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map clone receiver", errors);
            expect_map(*map, key, value, errors);
            let raw_key = Type::RawPointer(Box::new(key.clone()));
            let raw_value = Type::RawPointer(Box::new(value.clone()));
            check_callback_symbol(
                module,
                function,
                block,
                hash_callback,
                std::slice::from_ref(&raw_key),
                &Type::NaturalNumber,
                "map hash",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                eq_callback,
                &[raw_key.clone(), raw_key.clone()],
                &Type::Byte,
                "map equality",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                clone_key_callback,
                &[raw_key.clone(), raw_key],
                &Type::Nothing,
                "map key clone",
                errors,
            );
            check_callback_symbol(
                module,
                function,
                block,
                clone_value_callback,
                &[raw_value.clone(), raw_value],
                &Type::Nothing,
                "map value clone",
                errors,
            );
        }
        Instruction::MapCapacity {
            map, key, value, ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map receiver", errors);
            expect_map(*map, key, value, errors);
        }
        Instruction::MapSlotState {
            map,
            index,
            key,
            value,
            ..
        }
        | Instruction::MapSlotKeyPtr {
            map,
            index,
            key,
            value,
            ..
        }
        | Instruction::MapSlotValuePtr {
            map,
            index,
            key,
            value,
            ..
        }
        | Instruction::MapTakeSlotKey {
            map,
            index,
            key,
            value,
            ..
        }
        | Instruction::MapTakeSlotValue {
            map,
            index,
            key,
            value,
            ..
        } => {
            check_type(key, "map key type", errors);
            check_type(value, "map value type", errors);
            check_operand(*map, "map slot receiver", errors);
            check_operand(*index, "map slot index", errors);
            expect_map(*map, key, value, errors);
            expect(*index, &Type::WholeNumber, "map slot index", errors);
        }
        _ => {}
    }
}

fn collection_result_type(instruction: &Instruction) -> Option<(ValueId, Type)> {
    let option_of = |ty: Type| Type::Option(Box::new(ty));
    match instruction {
        Instruction::ListNew { dest, element } => {
            Some((*dest, Type::List(Box::new(element.clone()))))
        }
        Instruction::ListWithCapacity { dest, element, .. } => {
            Some((*dest, Type::List(Box::new(element.clone()))))
        }
        Instruction::ListLen { dest, .. } => Some((*dest, Type::NaturalNumber)),
        Instruction::ListCapacity { dest, .. } => Some((*dest, Type::NaturalNumber)),
        Instruction::ListGetPtr { dest, element, .. } => {
            Some((*dest, Type::RawPointer(Box::new(element.clone()))))
        }
        Instruction::ListGetOption { dest, element, .. } => {
            Some((*dest, option_of(Type::Borrowed(Box::new(element.clone())))))
        }
        Instruction::ListPush { dest, .. }
        | Instruction::ListInsertAt { dest, .. }
        | Instruction::ListClear { dest, .. }
        | Instruction::ListDestroy { dest, .. } => Some((*dest, Type::Nothing)),
        Instruction::ListPop { dest, element, .. }
        | Instruction::ListPopFront { dest, element, .. } => {
            Some((*dest, option_of(element.clone())))
        }
        Instruction::ListRemoveAt { dest, element, .. } => Some((*dest, element.clone())),
        Instruction::ListClone { dest, element, .. } => {
            Some((*dest, Type::List(Box::new(element.clone()))))
        }
        Instruction::MapNew { dest, key, value } => Some((
            *dest,
            Type::Map(Box::new(key.clone()), Box::new(value.clone())),
        )),
        Instruction::MapLen { dest, .. } => Some((*dest, Type::NaturalNumber)),
        Instruction::MapContains { dest, .. } => Some((*dest, Type::Truth)),
        Instruction::MapGetOption { dest, value, .. } => {
            Some((*dest, option_of(Type::Borrowed(Box::new(value.clone())))))
        }
        Instruction::MapInsert { dest, value, .. } | Instruction::MapRemove { dest, value, .. } => {
            Some((*dest, option_of(value.clone())))
        }
        Instruction::MapClear { dest, .. } | Instruction::MapDestroy { dest, .. } => {
            Some((*dest, Type::Nothing))
        }
        Instruction::MapClone {
            dest, key, value, ..
        } => Some((
            *dest,
            Type::Map(Box::new(key.clone()), Box::new(value.clone())),
        )),
        Instruction::MapCapacity { dest, .. } => Some((*dest, Type::NaturalNumber)),
        Instruction::MapSlotState { dest, .. } => Some((*dest, Type::Byte)),
        Instruction::MapSlotKeyPtr { dest, key, .. } => {
            Some((*dest, Type::RawPointer(Box::new(key.clone()))))
        }
        Instruction::MapSlotValuePtr { dest, value, .. } => {
            Some((*dest, Type::RawPointer(Box::new(value.clone()))))
        }
        Instruction::MapTakeSlotKey { dest, key, .. } => Some((*dest, key.clone())),
        Instruction::MapTakeSlotValue { dest, value, .. } => Some((*dest, value.clone())),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_closure_instruction(
    instruction: &Instruction,
    function: &Function,
    block: BlockId,
    defined: &BTreeMap<ValueId, Type>,
    sir_values: &BTreeMap<ValueId, SirType>,
    module: &Module,
    errors: &mut Vec<String>,
) -> Option<(ValueId, SirType)> {
    let label = format!("function `{}` block {:?}", function.name, block);
    let lookup = |value: ValueId| -> Option<SirType> {
        sir_values
            .get(&value)
            .cloned()
            .or_else(|| defined.get(&value).map(SirType::from_source_type))
    };
    let check_use = |value: ValueId, context: &str, errors: &mut Vec<String>| {
        if !defined.contains_key(&value) && !sir_values.contains_key(&value) {
            errors.push(format!(
                "{label}: {context} uses value {:?} before definition",
                value
            ));
        }
    };
    let expect_source =
        |value: ValueId, expected: &Type, context: &str, errors: &mut Vec<String>| {
            if let Some(actual) = lookup(value) {
                if actual.source_type().as_ref() != Some(expected) {
                    errors.push(format!(
                        "{label}: {context} expects `{expected}`, found `{actual}`"
                    ));
                }
            }
        };
    let expect_sir = |value: ValueId, context: &str, errors: &mut Vec<String>| -> Option<SirType> {
        let actual = lookup(value);
        if actual.is_none() {
            check_use(value, context, errors);
        }
        actual
    };
    match instruction {
        Instruction::ClosureEnvironmentCreate { dest, environment } => {
            if !module.closure_environments.contains_key(environment) {
                errors.push(format!(
                    "{label}: closure environment create references unknown environment `{environment}`"
                ));
            }
            return Some((*dest, SirType::Environment(environment.clone())));
        }
        Instruction::ClosureEnvironmentInitializeField {
            environment,
            field_index,
            operation,
            source,
        } => {
            let environment_ty = expect_sir(*environment, "environment capture receiver", errors)?;
            let SirType::Environment(environment_id) = environment_ty else {
                errors.push(format!(
                    "{label}: closure capture initialization requires an environment value, found `{environment_ty}`"
                ));
                return None;
            };
            let Some(metadata) = module.closure_environments.get(&environment_id) else {
                errors.push(format!(
                    "{label}: closure capture initialization references unknown environment `{environment_id}`"
                ));
                return None;
            };
            let Some(field) = metadata.fields.get(*field_index as usize) else {
                errors.push(format!(
                    "{label}: closure capture initialization field {field_index} is out of range for environment `{environment_id}`"
                ));
                return None;
            };
            if field.field_index != *field_index as usize {
                errors.push(format!(
                    "{label}: closure capture initialization field index {field_index} does not match metadata field {}",
                    field.field_index
                ));
            }
            let expected_operation = match field.ownership {
                sushi_types::CaptureOwnership::Copy => ClosureCaptureOperation::Copy,
                sushi_types::CaptureOwnership::Owned => ClosureCaptureOperation::Move,
            };
            if *operation != expected_operation {
                errors.push(format!(
                    "{label}: closure capture field {field_index} expects {expected_operation:?}, found {operation:?}"
                ));
            }
            match source {
                ClosureCaptureSource::Value(value) => {
                    check_use(*value, "closure capture source", errors);
                    expect_source(*value, &field.ty, "closure capture source", errors);
                    if let Some(step) = metadata.initialization.steps.get(*field_index as usize) {
                        if matches!(
                            step.source,
                            ClosureInitializationSource::EnclosingField { .. }
                        ) {
                            errors.push(format!(
                                "{label}: closure capture field {field_index} has an enclosing-field plan but uses a value source"
                            ));
                        }
                    }
                }
                ClosureCaptureSource::EnclosingField {
                    environment: source_environment,
                    field_index: source_field_index,
                } => {
                    let source_ty =
                        expect_sir(*source_environment, "enclosing environment source", errors)?;
                    let SirType::Environment(source_id) = source_ty else {
                        errors.push(format!(
                            "{label}: enclosing-field capture source requires an environment, found `{source_ty}`"
                        ));
                        return None;
                    };
                    let Some(step) = metadata.initialization.steps.get(*field_index as usize)
                    else {
                        errors.push(format!(
                            "{label}: closure capture initialization has no plan step for field {field_index}"
                        ));
                        return None;
                    };
                    match &step.source {
                        ClosureInitializationSource::EnclosingField {
                            environment_id,
                            field_index: planned_field,
                            ..
                        } => {
                            if environment_id != &source_id
                                || *planned_field as u32 != *source_field_index
                            {
                                errors.push(format!(
                                    "{label}: enclosing-field capture source `{source_id}` field {source_field_index} does not match planned source `{environment_id}` field {planned_field}"
                                ));
                            }
                        }
                        ClosureInitializationSource::Binding { .. } => {
                            errors.push(format!(
                                "{label}: closure capture field {field_index} has a binding plan but uses an enclosing-field source"
                            ));
                        }
                    }
                    let Some(source_metadata) = module.closure_environments.get(&source_id) else {
                        errors.push(format!(
                            "{label}: enclosing capture source references unknown environment `{source_id}`"
                        ));
                        return None;
                    };
                    match source_metadata.fields.get(*source_field_index as usize) {
                        Some(source_field) if source_field.ty == field.ty => {}
                        Some(source_field) => errors.push(format!(
                            "{label}: enclosing capture source field {source_field_index} has type `{}`, expected `{}`",
                            source_field.ty, field.ty
                        )),
                        None => errors.push(format!(
                            "{label}: enclosing capture source field {source_field_index} is out of range for `{source_id}`"
                        )),
                    }
                }
            }
        }
        Instruction::ClosureEnvironmentFinish { environment }
        | Instruction::ClosureEnvironmentDrop { environment } => {
            let actual = expect_sir(*environment, "closure environment", errors)?;
            if !matches!(actual, SirType::Environment(_)) {
                errors.push(format!(
                    "{label}: closure environment operation requires an environment value, found `{actual}`"
                ));
            }
        }
        Instruction::ClosureEnvironmentReadField {
            dest,
            environment,
            field_index,
            field_ty,
        } => {
            let actual = expect_sir(*environment, "closure environment field read", errors)?;
            let SirType::Environment(environment_id) = actual else {
                errors.push(format!(
                    "{label}: closure environment field read requires an environment, found `{actual}`"
                ));
                return None;
            };
            check_concrete_type(module, field_ty, function, "closure field type", errors);
            match module
                .closure_environments
                .get(&environment_id)
                .and_then(|metadata| metadata.fields.get(*field_index as usize))
            {
                Some(field) if field.ty == *field_ty => {}
                Some(field) => errors.push(format!(
                    "{label}: closure environment `{environment_id}` field {field_index} has type `{}`, expected `{field_ty}`",
                    field.ty
                )),
                None => errors.push(format!(
                    "{label}: closure environment `{environment_id}` has no field {field_index}"
                )),
            }
            return Some((*dest, SirType::Value(field_ty.clone())));
        }
        Instruction::ClosureEnvironmentMove { dest, environment } => {
            let actual = expect_sir(*environment, "closure environment move", errors)?;
            if !matches!(actual, SirType::Environment(_)) {
                errors.push(format!(
                    "{label}: closure environment move requires an environment value, found `{actual}`"
                ));
                return None;
            }
            return Some((*dest, actual));
        }
        Instruction::ClosureConstruct {
            dest,
            definition,
            environment,
        } => {
            let Some(definition_metadata) = module.closure_definitions.get(definition) else {
                errors.push(format!(
                    "{label}: closure construct references unknown definition `{definition}`"
                ));
                return None;
            };
            let actual = expect_sir(*environment, "closure construct environment", errors)?;
            match &actual {
                SirType::Environment(environment_id)
                    if environment_id == &definition_metadata.environment_id => {}
                SirType::Environment(environment_id) => errors.push(format!(
                    "{label}: closure construct for `{definition}` uses environment `{environment_id}`, expected `{}`",
                    definition_metadata.environment_id
                )),
                _ => errors.push(format!(
                    "{label}: closure construct requires an environment value, found `{actual}`"
                )),
            }
            return Some((
                *dest,
                SirType::Closure {
                    definition: definition.clone(),
                    signature: definition_metadata.signature.clone(),
                },
            ));
        }
        Instruction::ClosureInvoke {
            dest,
            closure,
            arguments,
            result,
        } => {
            let actual = expect_sir(*closure, "closure invoke", errors)?;
            let SirType::Closure {
                definition,
                signature,
            } = actual
            else {
                errors.push(format!(
                    "{label}: closure invoke requires a concrete closure value, found `{actual}`"
                ));
                return None;
            };
            if !module.closure_definitions.contains_key(&definition) {
                errors.push(format!(
                    "{label}: closure invoke references unknown definition `{definition}`"
                ));
            }
            if arguments.len() != signature.parameters.len() {
                errors.push(format!(
                    "{label}: closure invoke of `{definition}` expects {} argument(s), found {}",
                    signature.parameters.len(),
                    arguments.len()
                ));
            }
            for (index, (argument, expected)) in arguments
                .iter()
                .zip(signature.parameters.iter())
                .enumerate()
            {
                check_use(*argument, "closure invoke argument", errors);
                expect_source(
                    *argument,
                    expected,
                    &format!("closure invoke argument {index}"),
                    errors,
                );
            }
            for argument in arguments.iter().skip(signature.parameters.len()) {
                check_use(*argument, "closure invoke argument", errors);
            }
            if *result != signature.result {
                errors.push(format!(
                    "{label}: closure invoke of `{definition}` has result `{result}`, expected `{}`",
                    signature.result
                ));
            }
            if dest.is_none() && *result != Type::Nothing {
                errors.push(format!(
                    "{label}: closure invoke without destination returns `{result}`"
                ));
            }
            return dest.map(|dest| (dest, SirType::from_source_type(result)));
        }
        Instruction::ClosureMove { dest, closure } => {
            let actual = expect_sir(*closure, "closure move", errors)?;
            if !actual.is_closure() {
                errors.push(format!(
                    "{label}: closure move requires a concrete closure value, found `{actual}`"
                ));
                return None;
            }
            return Some((*dest, actual));
        }
        Instruction::ClosureDrop { closure } => {
            let actual = expect_sir(*closure, "closure drop", errors)?;
            if !actual.is_closure() {
                errors.push(format!(
                    "{label}: closure drop requires a concrete closure value, found `{actual}`"
                ));
            }
        }
        Instruction::ClosureAlloca { dest, definition } => {
            if !module.closure_definitions.contains_key(definition) {
                errors.push(format!(
                    "{label}: closure slot allocation references unknown definition `{definition}`"
                ));
            }
            return Some((*dest, SirType::ClosurePointer(definition.clone())));
        }
        Instruction::ClosureLoad { dest, pointer } => {
            let actual = expect_sir(*pointer, "closure load", errors)?;
            let SirType::ClosurePointer(definition) = actual else {
                errors.push(format!(
                    "{label}: closure load requires a closure slot pointer, found `{actual}`"
                ));
                return None;
            };
            let Some(definition_metadata) = module.closure_definitions.get(&definition) else {
                errors.push(format!(
                    "{label}: closure load references unknown definition `{definition}`"
                ));
                return None;
            };
            return Some((
                *dest,
                SirType::Closure {
                    definition,
                    signature: definition_metadata.signature.clone(),
                },
            ));
        }
        Instruction::ClosureStore { pointer, value } => {
            let pointer_ty = expect_sir(*pointer, "closure store pointer", errors)?;
            let value_ty = expect_sir(*value, "closure store value", errors)?;
            match (&pointer_ty, &value_ty) {
                (SirType::ClosurePointer(expected), SirType::Closure { definition, .. })
                    if expected == definition => {}
                (SirType::ClosurePointer(expected), _) => errors.push(format!(
                    "{label}: closure store into slot `{expected}` requires matching closure value, found `{value_ty}`"
                )),
                _ => errors.push(format!(
                    "{label}: closure store requires a closure slot pointer, found `{pointer_ty}`"
                )),
            }
        }
        Instruction::ClosureMoveOut { dest, pointer } => {
            let actual = expect_sir(*pointer, "closure move-out", errors)?;
            let SirType::ClosurePointer(definition) = actual else {
                errors.push(format!(
                    "{label}: closure move-out requires a closure slot pointer, found `{actual}`"
                ));
                return None;
            };
            let Some(definition_metadata) = module.closure_definitions.get(&definition) else {
                errors.push(format!(
                    "{label}: closure move-out references unknown definition `{definition}`"
                ));
                return None;
            };
            return Some((
                *dest,
                SirType::Closure {
                    definition,
                    signature: definition_metadata.signature.clone(),
                },
            ));
        }
        Instruction::ClosureDropPlace { pointer } => {
            let actual = expect_sir(*pointer, "closure slot drop", errors)?;
            if !matches!(actual, SirType::ClosurePointer(_)) {
                errors.push(format!(
                    "{label}: closure slot drop requires a closure slot pointer, found `{actual}`"
                ));
            }
        }
        Instruction::FunctionPointer { dest, symbol } => {
            let Some(target) = module.functions.iter().find(|item| &item.name == symbol) else {
                errors.push(format!(
                    "{label}: function pointer references unknown function `{symbol}`"
                ));
                return None;
            };
            if target.closure.is_some() {
                errors.push(format!(
                    "{label}: cannot form a plain function pointer to closure body `{symbol}`"
                ));
            }
            let signature = FunctionSignature {
                parameters: target.parameters.iter().map(|(_, ty)| ty.clone()).collect(),
                result: target.result.clone(),
            };
            return Some((*dest, SirType::FunctionPointer(signature)));
        }
        Instruction::FunctionValueFromPointer { dest, pointer } => {
            let actual = expect_sir(*pointer, "function value conversion", errors)?;
            let SirType::FunctionPointer(signature) = actual else {
                errors.push(format!(
                    "{label}: function value conversion requires a function pointer, found `{actual}`"
                ));
                return None;
            };
            return Some((*dest, SirType::FunctionValue(signature)));
        }
        Instruction::FunctionValueFromClosure { dest, closure } => {
            let actual = expect_sir(*closure, "closure function-value conversion", errors)?;
            let SirType::Closure { signature, .. } = actual else {
                errors.push(format!(
                    "{label}: closure function-value conversion requires a closure, found `{actual}`"
                ));
                return None;
            };
            return Some((*dest, SirType::FunctionValue(signature)));
        }
        Instruction::FunctionValueInvoke {
            dest,
            callable,
            arguments,
            result,
        } => {
            let actual = expect_sir(*callable, "function value invoke", errors)?;
            let SirType::FunctionValue(signature) = actual else {
                errors.push(format!(
                    "{label}: function value invoke requires a structural function value, found `{actual}`"
                ));
                return None;
            };
            if arguments.len() != signature.parameters.len() {
                errors.push(format!(
                    "{label}: function value invoke expects {} argument(s), found {}",
                    signature.parameters.len(),
                    arguments.len()
                ));
            }
            for (index, (argument, expected)) in arguments
                .iter()
                .zip(signature.parameters.iter())
                .enumerate()
            {
                check_use(*argument, "function value invoke argument", errors);
                expect_source(
                    *argument,
                    expected,
                    &format!("function value invoke argument {index}"),
                    errors,
                );
            }
            for argument in arguments.iter().skip(signature.parameters.len()) {
                check_use(*argument, "function value invoke argument", errors);
            }
            if *result != signature.result {
                errors.push(format!(
                    "{label}: function value invoke has result `{result}`, expected `{}`",
                    signature.result
                ));
            }
            if dest.is_none() && *result != Type::Nothing {
                errors.push(format!(
                    "{label}: function value invoke without destination returns `{result}`"
                ));
            }
            return dest.map(|dest| (dest, SirType::from_source_type(result)));
        }
        Instruction::FunctionValueDrop { value } => {
            let actual = expect_sir(*value, "function value drop", errors)?;
            if !matches!(actual, SirType::FunctionValue(_)) {
                errors.push(format!(
                    "{label}: function value drop requires a structural function value, found `{actual}`"
                ));
            }
        }
        _ => {}
    }
    None
}

fn verify_function(function: &Function, module: &Module, errors: &mut Vec<String>) {
    box_liveness::verify(function, module, errors);
    if function.blocks.is_empty() {
        errors.push(format!("function `{}` has no blocks", function.name));
        return;
    }
    let block_ids: BTreeSet<BlockId> = function.blocks.iter().map(|b| b.id).collect();
    if function.blocks[0].id != function.entry {
        errors.push(format!(
            "function `{}` entry must be the first block",
            function.name
        ));
    }
    check_concrete_type(module, &function.result, function, "return type", errors);
    let mut defined: BTreeMap<ValueId, Type> = BTreeMap::new();
    let mut sir_values: BTreeMap<ValueId, SirType> = BTreeMap::new();
    let mut globally_seen = BTreeSet::new();
    for (value, ty) in &function.parameters {
        if !globally_seen.insert(*value) {
            errors.push(format!(
                "function `{}` redefines value {:?}",
                function.name, value
            ));
        }
        check_concrete_type(module, ty, function, "parameter type", errors);
        defined.insert(*value, ty.clone());
    }
    if let Some(metadata) = &function.closure {
        if !globally_seen.insert(metadata.environment_parameter) {
            errors.push(format!(
                "function `{}` hidden environment parameter {:?} conflicts with a source parameter",
                function.name, metadata.environment_parameter
            ));
        }
        sir_values.insert(
            metadata.environment_parameter,
            SirType::Environment(metadata.environment_id.clone()),
        );
    }
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        let mut local_defined = BTreeSet::new();
        for instruction in &block.instructions {
            let closure_defined = verify_closure_instruction(
                instruction,
                function,
                block.id,
                &defined,
                &sir_values,
                module,
                errors,
            );
            verify_collection_instruction(
                instruction,
                function,
                block.id,
                &defined,
                module,
                errors,
            );
            match instruction {
                Instruction::ConstInt { ty, .. } | Instruction::Alloca { ty, .. } => {
                    check_concrete_type(module, ty, function, "instruction type", errors);
                }
                Instruction::Call { result, .. } => {
                    check_concrete_type(module, result, function, "call result type", errors);
                }
                Instruction::Convert { target, .. } => {
                    check_concrete_type(module, target, function, "conversion target type", errors);
                }
                Instruction::FieldPtr { field_ty, .. }
                | Instruction::VariantField { field_ty, .. } => {
                    check_concrete_type(module, field_ty, function, "field type", errors);
                }
                Instruction::MakeVariant { ty, .. } | Instruction::AllocBox { ty, .. } => {
                    check_concrete_type(module, ty, function, "instruction type", errors);
                }
                _ => {}
            }
            match instruction {
                Instruction::Copy { source, .. } => {
                    check_use(function, block.id, *source, &defined, errors, "copy");
                    if defined.get(source) == Some(&Type::Text) {
                        errors.push(format!(
                            "function `{}` block {:?}: Text is non-Copy; use TextClone",
                            function.name, block.id
                        ));
                    }
                }
                Instruction::TextClone { source, .. } => {
                    check_use(function, block.id, *source, &defined, errors, "TextClone");
                    if let Some(source_ty) = defined.get(source) {
                        if source_ty != &Type::Text {
                            errors.push(format!(
                                "function `{}` block {:?}: TextClone requires Text, found `{source_ty}`",
                                function.name, block.id
                            ));
                        }
                    }
                }
                Instruction::Unary { operand, .. } => {
                    check_use(function, block.id, *operand, &defined, errors, "unary")
                }
                Instruction::Binary {
                    left, right, op, ..
                } => {
                    check_use(function, block.id, *left, &defined, errors, "binary left");
                    check_use(function, block.id, *right, &defined, errors, "binary right");
                    if let (Some(left_ty), Some(right_ty)) = (defined.get(left), defined.get(right))
                    {
                        if op.result_type(left_ty, right_ty).is_none() {
                            errors.push(format!(
                                "function `{}` block {:?}: invalid operand types `{left_ty}` and `{right_ty}` for {op:?}",
                                function.name, block.id
                            ));
                        }
                    }
                }
                Instruction::Call { arguments, .. } => {
                    for argument in arguments {
                        check_use(
                            function,
                            block.id,
                            *argument,
                            &defined,
                            errors,
                            "call argument",
                        );
                    }
                }
                Instruction::Drop { value } => {
                    check_use(function, block.id, *value, &defined, errors, "drop");
                    if defined.get(value) == Some(&Type::Text) {
                        errors.push(format!(
                            "function `{}` block {:?}: Text must be destroyed with TextDrop",
                            function.name, block.id
                        ));
                    }
                }
                Instruction::TextDrop { value } => {
                    check_use(function, block.id, *value, &defined, errors, "TextDrop");
                    if let Some(value_ty) = defined.get(value) {
                        if value_ty != &Type::Text {
                            errors.push(format!(
                                "function `{}` block {:?}: TextDrop requires Text, found `{value_ty}`",
                                function.name, block.id
                            ));
                        }
                    }
                }
                Instruction::Load { pointer, .. } => {
                    check_use(function, block.id, *pointer, &defined, errors, "load")
                }
                Instruction::Store { pointer, value } => {
                    check_use(
                        function,
                        block.id,
                        *pointer,
                        &defined,
                        errors,
                        "store pointer",
                    );
                    check_use(function, block.id, *value, &defined, errors, "store value");
                }
                Instruction::Convert { value, .. } => {
                    check_use(function, block.id, *value, &defined, errors, "convert")
                }
                Instruction::MoveOut { pointer, .. } => {
                    check_use(function, block.id, *pointer, &defined, errors, "move-out");
                }
                Instruction::Reinitialize { pointer, value } => {
                    check_use(
                        function,
                        block.id,
                        *pointer,
                        &defined,
                        errors,
                        "reinitialize pointer",
                    );
                    check_use(
                        function,
                        block.id,
                        *value,
                        &defined,
                        errors,
                        "reinitialize value",
                    );
                }
                Instruction::Borrow { pointer, .. } => {
                    check_use(function, block.id, *pointer, &defined, errors, "borrow");
                }
                Instruction::EndBorrow { borrow } => {
                    check_use(function, block.id, *borrow, &defined, errors, "end borrow");
                }
                Instruction::DropPlace { pointer } => {
                    check_use(function, block.id, *pointer, &defined, errors, "drop place");
                }
                Instruction::MakeVariant { fields, .. } => {
                    for field in fields {
                        check_use(
                            function,
                            block.id,
                            *field,
                            &defined,
                            errors,
                            "variant payload",
                        );
                    }
                }
                Instruction::VariantTag { value, .. } => {
                    check_use(function, block.id, *value, &defined, errors, "variant tag");
                }
                Instruction::VariantField { value, .. } => {
                    check_use(
                        function,
                        block.id,
                        *value,
                        &defined,
                        errors,
                        "variant field",
                    );
                }
                Instruction::AllocBox { value, .. } => {
                    check_use(function, block.id, *value, &defined, errors, "box payload");
                }
                Instruction::FreeBox { value } => {
                    check_use(function, block.id, *value, &defined, errors, "box free");
                    match defined.get(value) {
                        Some(Type::Boxed(_)) => {}
                        Some(other) => errors.push(format!(
                            "function `{}` block {:?}: FreeBox of non-box value `{other}`",
                            function.name, block.id
                        )),
                        None => {}
                    }
                }
                Instruction::FieldPtr {
                    base,
                    field_ty,
                    index,
                    ..
                } => {
                    check_use(function, block.id, *base, &defined, errors, "field base");
                    if let Some(Type::RawPointer(inner)) = defined.get(base) {
                        if let Type::Named { name, arguments } = inner.as_ref() {
                            if let Some(fields) = struct_fields_for(
                                &module.structs,
                                &module.struct_generics,
                                name,
                                arguments,
                            ) {
                                match fields.get(*index as usize) {
                                    Some(expected) if expected == field_ty => {}
                                    Some(expected) => errors.push(format!(
                                        "function `{}` block {:?}: field `{index}` type `{expected}` != `{field_ty}`",
                                        function.name, block.id
                                    )),
                                    None => errors.push(format!(
                                        "function `{}` block {:?}: field index {index} out of range for `{name}`",
                                        function.name, block.id
                                    )),
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            let defined_value: Option<(ValueId, Type)> = match instruction {
                Instruction::ConstInt { dest, ty, .. } => {
                    if !ty.is_integer() {
                        errors.push(format!(
                            "function `{}` block {:?}: ConstInt requires integer type",
                            function.name, block.id
                        ));
                    }
                    Some((*dest, ty.clone()))
                }
                Instruction::ConstTruth { dest, .. } => Some((*dest, Type::Truth)),
                Instruction::ConstText { dest, .. } => Some((*dest, Type::Text)),
                Instruction::Copy { dest, source } => {
                    defined.get(source).cloned().map(|ty| (*dest, ty))
                }
                Instruction::TextClone { dest, .. } => Some((*dest, Type::Text)),
                Instruction::Unary { dest, op, operand } => {
                    let operand_ty = defined.get(operand).cloned();
                    match (op, operand_ty) {
                        (UnaryOp::Not, Some(Type::Truth)) => Some((*dest, Type::Truth)),
                        (UnaryOp::Negate, Some(ty)) if ty.is_numeric() => Some((*dest, ty)),
                        (UnaryOp::BitwiseNot, Some(ty)) if ty.is_integer() => Some((*dest, ty)),
                        (_, Some(ty)) => {
                            errors.push(format!(
                                "function `{}` block {:?}: invalid unary operand `{ty}`",
                                function.name, block.id
                            ));
                            None
                        }
                        _ => None,
                    }
                }
                Instruction::Binary {
                    dest,
                    op,
                    left,
                    right,
                } => match (defined.get(left), defined.get(right)) {
                    (Some(left_ty), Some(right_ty)) => {
                        op.result_type(left_ty, right_ty).map(|ty| (*dest, ty))
                    }
                    _ => None,
                },
                Instruction::Call { dest, result, .. } => {
                    if dest.is_none() && result != &Type::Nothing && result != &Type::Error {
                        errors.push(format!(
                            "function `{}` block {:?}: call without destination returns `{result}`",
                            function.name, block.id
                        ));
                    }
                    dest.map(|dest| (dest, result.clone()))
                }
                Instruction::ConstDecimal { dest, .. } => Some((*dest, Type::Decimal)),
                Instruction::Alloca { dest, ty } => {
                    Some((*dest, Type::RawPointer(Box::new(ty.clone()))))
                }
                Instruction::Load { dest, pointer } => match defined.get(pointer) {
                    Some(Type::RawPointer(inner)) | Some(Type::Boxed(inner)) => {
                        Some((*dest, (**inner).clone()))
                    }
                    Some(other) => {
                        errors.push(format!(
                            "function `{}` block {:?}: load from non-pointer `{other}`",
                            function.name, block.id
                        ));
                        None
                    }
                    None => None,
                },
                Instruction::Store { pointer, value } => {
                    if let (Some(Type::RawPointer(inner)), Some(value_ty)) =
                        (defined.get(pointer), defined.get(value))
                    {
                        if **inner != *value_ty {
                            errors.push(format!(
                                "function `{}` block {:?}: store of `{value_ty}` into `{inner}` slot",
                                function.name, block.id
                            ));
                        }
                    }
                    None
                }
                Instruction::Convert {
                    dest,
                    value,
                    target,
                } => {
                    if let Some(source) = defined.get(value).cloned() {
                        let allowed = (source == *target && source != Type::Text)
                            || (source.is_integer()
                                && (target.is_integer()
                                    || *target == Type::Decimal
                                    || *target == Type::Text))
                            || (source == Type::Decimal
                                && (target.is_integer() || *target == Type::Text))
                            || (source == Type::Truth
                                && (target.is_integer() || *target == Type::Text));
                        if !allowed {
                            errors.push(format!(
                                "function `{}` block {:?}: unsupported conversion `{source}` to `{target}`",
                                function.name, block.id
                            ));
                        }
                    }
                    Some((*dest, target.clone()))
                }
                Instruction::MoveOut { dest, pointer } => match defined.get(pointer) {
                    Some(Type::RawPointer(inner)) => Some((*dest, (**inner).clone())),
                    _ => {
                        errors.push(format!(
                            "function `{}` block {:?}: move-out pointer has non-pointer type",
                            function.name, block.id
                        ));
                        None
                    }
                },
                Instruction::Reinitialize { .. }
                | Instruction::EndBorrow { .. }
                | Instruction::DropPlace { .. } => None,
                Instruction::Borrow { dest, pointer, .. } => match defined.get(pointer) {
                    Some(Type::RawPointer(inner)) => Some((*dest, Type::RawPointer(inner.clone()))),
                    _ => {
                        errors.push(format!(
                            "function `{}` block {:?}: borrow of non-pointer place",
                            function.name, block.id
                        ));
                        None
                    }
                },
                Instruction::MakeVariant {
                    dest,
                    ty,
                    tag,
                    fields,
                } => {
                    match variants_for_type(&module.enums, ty) {
                        Some(variants) => match variants.get(*tag as usize) {
                            Some(expected) => {
                                let expected_fields: Vec<&Type> = expected
                                    .iter()
                                    .filter(|field| **field != Type::Nothing)
                                    .collect();
                                if expected_fields.len() != fields.len() {
                                    errors.push(format!(
                                            "function `{}` block {:?}: variant tag {tag} of `{ty}` expects {} field(s), found {}",
                                            function.name,
                                            block.id,
                                            expected_fields.len(),
                                            fields.len()
                                        ));
                                }
                                for (index, (field, expected_ty)) in
                                    fields.iter().zip(expected_fields.iter()).enumerate()
                                {
                                    if let Some(actual) = defined.get(field) {
                                        if *actual != **expected_ty {
                                            errors.push(format!(
                                                    "function `{}` block {:?}: variant field {index} expects `{expected_ty}`, found `{actual}`",
                                                    function.name, block.id
                                                ));
                                        }
                                    }
                                }
                            }
                            None => errors.push(format!(
                                "function `{}` block {:?}: invalid variant tag {tag} for `{ty}`",
                                function.name, block.id
                            )),
                        },
                        None => errors.push(format!(
                            "function `{}` block {:?}: MakeVariant for non-algebraic type `{ty}`",
                            function.name, block.id
                        )),
                    }
                    Some((*dest, ty.clone()))
                }
                Instruction::VariantTag { dest, value } => {
                    let algebraic = defined
                        .get(value)
                        .is_some_and(|ty| variants_for_type(&module.enums, ty).is_some());
                    if !algebraic {
                        errors.push(format!(
                            "function `{}` block {:?}: variant tag of non-algebraic value",
                            function.name, block.id
                        ));
                    }
                    Some((*dest, Type::WholeNumber))
                }
                Instruction::VariantField {
                    dest,
                    value,
                    tag,
                    index,
                    field_ty,
                } => {
                    let value_ty = defined.get(value).cloned();
                    if let Some(value_ty) = value_ty {
                        match variants_for_type(&module.enums, &value_ty) {
                            Some(variants) => {
                                let payload_fields: Vec<&Type> = variants
                                    .get(*tag as usize)
                                    .map(|fields| {
                                        fields
                                            .iter()
                                            .filter(|field| **field != Type::Nothing)
                                            .collect::<Vec<_>>()
                                    })
                                    .unwrap_or_default();
                                match payload_fields.get(*index as usize) {
                                    Some(expected) if *expected == field_ty => {}
                                    Some(expected) => errors.push(format!(
                                        "function `{}` block {:?}: variant payload type `{expected}` does not match `{field_ty}`",
                                        function.name, block.id
                                    )),
                                    None => errors.push(format!(
                                        "function `{}` block {:?}: invalid variant payload ({tag}, {index}) for `{value_ty}`",
                                        function.name, block.id
                                    )),
                                }
                            }
                            None => errors.push(format!(
                                "function `{}` block {:?}: payload extraction from non-algebraic `{value_ty}`",
                                function.name, block.id
                            )),
                        }
                    }
                    Some((*dest, field_ty.clone()))
                }
                Instruction::AllocBox { dest, ty, .. } => {
                    if matches!(ty, Type::Borrowed(_) | Type::Changing(_)) {
                        errors.push(format!(
                            "function `{}` block {:?}: box of view type `{ty}`",
                            function.name, block.id
                        ));
                    }
                    Some((*dest, Type::Boxed(Box::new(ty.clone()))))
                }
                Instruction::FreeBox { .. } => None,
                Instruction::FieldPtr {
                    dest,
                    base,
                    field_ty,
                    ..
                } => {
                    let base_is_struct_pointer = matches!(
                        defined.get(base),
                        Some(Type::RawPointer(inner)) if matches!(inner.as_ref(), Type::Named { .. })
                    );
                    if !base_is_struct_pointer {
                        errors.push(format!(
                            "function `{}` block {:?}: field pointer base must be a structure pointer",
                            function.name, block.id
                        ));
                    }
                    Some((*dest, Type::RawPointer(Box::new(field_ty.clone()))))
                }
                Instruction::Drop { .. } | Instruction::TextDrop { .. } => None,
                Instruction::ListNew { .. }
                | Instruction::ListWithCapacity { .. }
                | Instruction::ListLen { .. }
                | Instruction::ListCapacity { .. }
                | Instruction::ListGetPtr { .. }
                | Instruction::ListGetOption { .. }
                | Instruction::ListPush { .. }
                | Instruction::ListPop { .. }
                | Instruction::ListPopFront { .. }
                | Instruction::ListInsertAt { .. }
                | Instruction::ListRemoveAt { .. }
                | Instruction::ListClear { .. }
                | Instruction::ListDestroy { .. }
                | Instruction::ListClone { .. }
                | Instruction::MapNew { .. }
                | Instruction::MapLen { .. }
                | Instruction::MapContains { .. }
                | Instruction::MapGetOption { .. }
                | Instruction::MapInsert { .. }
                | Instruction::MapRemove { .. }
                | Instruction::MapClear { .. }
                | Instruction::MapDestroy { .. }
                | Instruction::MapClone { .. }
                | Instruction::MapCapacity { .. }
                | Instruction::MapSlotState { .. }
                | Instruction::MapSlotKeyPtr { .. }
                | Instruction::MapSlotValuePtr { .. }
                | Instruction::MapTakeSlotKey { .. }
                | Instruction::MapTakeSlotValue { .. } => collection_result_type(instruction),
                Instruction::ClosureEnvironmentCreate { .. }
                | Instruction::ClosureEnvironmentInitializeField { .. }
                | Instruction::ClosureEnvironmentFinish { .. }
                | Instruction::ClosureEnvironmentReadField { .. }
                | Instruction::ClosureEnvironmentMove { .. }
                | Instruction::ClosureEnvironmentDrop { .. }
                | Instruction::ClosureConstruct { .. }
                | Instruction::ClosureInvoke { .. }
                | Instruction::ClosureMove { .. }
                | Instruction::ClosureDrop { .. }
                | Instruction::ClosureAlloca { .. }
                | Instruction::ClosureLoad { .. }
                | Instruction::ClosureStore { .. }
                | Instruction::ClosureMoveOut { .. }
                | Instruction::ClosureDropPlace { .. }
                | Instruction::FunctionPointer { .. }
                | Instruction::FunctionValueFromPointer { .. }
                | Instruction::FunctionValueFromClosure { .. }
                | Instruction::FunctionValueInvoke { .. }
                | Instruction::FunctionValueDrop { .. } => None,
            };
            if let Some((dest, ty)) = defined_value {
                check_concrete_type(module, &ty, function, "defined value type", errors);
                if !globally_seen.insert(dest) {
                    errors.push(format!(
                        "function `{}` block {:?}: duplicate definition of value {:?}",
                        function.name, block.id, dest
                    ));
                }
                if !local_defined.insert(dest) {
                    errors.push(format!(
                        "function `{}` block {:?}: duplicate local definition of value {:?}",
                        function.name, block.id, dest
                    ));
                }
                defined.insert(dest, ty);
            }
            if let Some((dest, ty)) = closure_defined {
                if let Some(source) = ty.source_type() {
                    check_concrete_type(
                        module,
                        &source,
                        function,
                        "defined closure value type",
                        errors,
                    );
                }
                if !globally_seen.insert(dest) {
                    errors.push(format!(
                        "function `{}` block {:?}: duplicate definition of value {:?}",
                        function.name, block.id, dest
                    ));
                }
                if !local_defined.insert(dest) {
                    errors.push(format!(
                        "function `{}` block {:?}: duplicate local definition of value {:?}",
                        function.name, block.id, dest
                    ));
                }
                if let SirType::Value(source) = &ty {
                    defined.insert(dest, source.clone());
                } else if let SirType::FunctionValue(signature) = &ty {
                    defined.insert(dest, signature.as_function_type());
                }
                sir_values.insert(dest, ty);
            }
        }
        match &block.terminator {
            Terminator::Return(value) => match value {
                Some(value) => {
                    if !defined.contains_key(value) && !sir_values.contains_key(value) {
                        check_use(function, block.id, *value, &defined, errors, "return");
                    }
                    if let Some(ty) = defined.get(value) {
                        if ty != &function.result {
                            errors.push(format!(
                                "function `{}` block {:?}: return type `{ty}` does not match `{}`",
                                function.name, block.id, function.result
                            ));
                        }
                    } else if let Some(ty) = sir_values.get(value) {
                        match ty.source_type() {
                            Some(source) if source == function.result => {}
                            _ => errors.push(format!(
                                "function `{}` block {:?}: return value of SIR type `{ty}` does not match `{}`",
                                function.name, block.id, function.result
                            )),
                        }
                    }
                }
                None => {
                    if function.result != Type::Nothing {
                        errors.push(format!(
                            "function `{}` block {:?}: bare return in function returning `{}`",
                            function.name, block.id, function.result
                        ));
                    }
                }
            },
            Terminator::Jump(target) => {
                if !block_ids.contains(target) {
                    errors.push(format!(
                        "function `{}` block {:?}: jump to unknown block {:?}",
                        function.name, block.id, target
                    ));
                }
            }
            Terminator::Branch {
                condition,
                then_block,
                else_block,
            } => {
                check_use(
                    function,
                    block.id,
                    *condition,
                    &defined,
                    errors,
                    "branch condition",
                );
                if let Some(ty) = defined.get(condition) {
                    if ty != &Type::Truth {
                        errors.push(format!(
                            "function `{}` block {:?}: branch condition has type `{ty}`",
                            function.name, block.id
                        ));
                    }
                }
                for target in [then_block, else_block] {
                    if !block_ids.contains(target) {
                        errors.push(format!(
                            "function `{}` block {:?}: branch to unknown block {:?}",
                            function.name, block.id, target
                        ));
                    }
                }
            }
            Terminator::Trap { .. } => {}
        }
    }
}

/// Builder for one SIR function.
#[derive(Clone, Debug)]
pub struct FunctionBuilder {
    function: Function,
    next_value: u32,
    current_block: usize,
}

impl FunctionBuilder {
    /// Creates a function with an entry block.
    #[must_use]
    pub fn new(name: impl Into<String>, result: Type) -> Self {
        let mut builder = Self {
            function: Function {
                name: name.into(),
                parameters: Vec::new(),
                result,
                entry: BlockId(0),
                blocks: Vec::new(),
                closure: None,
            },
            next_value: 0,
            current_block: 0,
        };
        builder.function.blocks.push(BasicBlock {
            id: BlockId(0),
            instructions: Vec::new(),
            terminator: Terminator::Trap {
                message: "unterminated block".to_owned(),
            },
            label: "entry".to_owned(),
        });
        builder
    }

    /// Adds a parameter.
    pub fn parameter(&mut self, ty: Type) -> ValueId {
        let id = self.fresh_value();
        self.function.parameters.push((id, ty));
        id
    }

    /// Allocates a fresh value id.
    pub fn fresh_value(&mut self) -> ValueId {
        let id = ValueId(self.next_value);
        self.next_value += 1;
        id
    }

    /// Adds a block without changing the current block.
    pub fn create_block(&mut self, label: impl Into<String>) -> BlockId {
        let id = BlockId(self.function.blocks.len() as u32);
        self.function.blocks.push(BasicBlock {
            id,
            instructions: Vec::new(),
            terminator: Terminator::Trap {
                message: "unterminated block".to_owned(),
            },
            label: label.into(),
        });
        id
    }

    /// Returns the current block id.
    #[must_use]
    pub fn current_block(&self) -> BlockId {
        self.function.blocks[self.current_block].id
    }

    /// Creates a fresh join block without making it current.
    pub fn fresh_join(&mut self) -> BlockId {
        self.create_block("join")
    }

    /// Adds a block and makes it current.
    pub fn block(&mut self, label: impl Into<String>) -> BlockId {
        let id = BlockId(self.function.blocks.len() as u32);
        self.function.blocks.push(BasicBlock {
            id,
            instructions: Vec::new(),
            terminator: Terminator::Trap {
                message: "unterminated block".to_owned(),
            },
            label: label.into(),
        });
        self.current_block = self.function.blocks.len() - 1;
        id
    }

    /// Switches to a block.
    pub fn select_block(&mut self, id: BlockId) {
        if let Some(index) = self.function.blocks.iter().position(|b| b.id == id) {
            self.current_block = index;
        }
    }

    /// Emits an instruction.
    pub fn emit(&mut self, instruction: Instruction) {
        self.function.blocks[self.current_block]
            .instructions
            .push(instruction);
    }

    /// Sets the current block terminator.
    pub fn terminate(&mut self, terminator: Terminator) {
        self.function.blocks[self.current_block].terminator = terminator;
    }

    /// Emits an integer constant.
    pub fn const_int(&mut self, value: i64, ty: Type) -> ValueId {
        let dest = self.fresh_value();
        self.emit(Instruction::ConstInt { dest, value, ty });
        dest
    }

    /// Emits a truth constant.
    pub fn const_truth(&mut self, value: bool) -> ValueId {
        let dest = self.fresh_value();
        self.emit(Instruction::ConstTruth { dest, value });
        dest
    }

    /// Emits a text constant.
    pub fn const_text(&mut self, value: impl Into<String>) -> ValueId {
        let dest = self.fresh_value();
        self.emit(Instruction::ConstText {
            dest,
            value: value.into(),
        });
        dest
    }

    /// Emits a binary operation.
    pub fn binary(&mut self, op: BinaryOp, left: ValueId, right: ValueId) -> ValueId {
        let dest = self.fresh_value();
        self.emit(Instruction::Binary {
            dest,
            op,
            left,
            right,
        });
        dest
    }

    /// Marks this function as a closure body and allocates its hidden
    /// environment parameter SSA value.
    pub fn closure_environment_parameter(
        &mut self,
        definition: impl Into<String>,
        environment: impl Into<String>,
    ) -> ValueId {
        let id = self.fresh_value();
        self.function.closure = Some(ClosureFunctionMetadata {
            definition_id: definition.into(),
            environment_id: environment.into(),
            environment_parameter: id,
        });
        id
    }

    /// Returns the completed function.
    #[must_use]
    pub fn finish(self) -> Function {
        self.function
    }
}

const OWN_INIT: u8 = 1;
const OWN_UNINIT: u8 = 2;
const OWN_MOVED: u8 = 4;
const OWN_DROPPED: u8 = 8;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
struct OwnPlace {
    root: u32,
    fields: Vec<u32>,
}

const CLOSURE_BORROWED: u8 = 16;
const ENV_OPEN: u8 = 1;
const ENV_FINISHED: u8 = 2;
const ENV_MOVED: u8 = 4;
const ENV_DROPPED: u8 = 8;
const ENV_UNAVAILABLE: u8 = 16;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct EnvOwnership {
    phase: u8,
    fields: Vec<u8>,
}

impl EnvOwnership {
    fn open(field_count: usize) -> Self {
        Self {
            phase: ENV_OPEN,
            fields: vec![OWN_UNINIT; field_count],
        }
    }

    fn finished(field_count: usize) -> Self {
        Self {
            phase: ENV_FINISHED,
            fields: vec![OWN_INIT; field_count],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct OwnState {
    places: BTreeMap<OwnPlace, u8>,
    borrows: BTreeMap<u32, (OwnPlace, bool)>,
    environments: BTreeMap<u32, EnvOwnership>,
    closures: BTreeMap<u32, u8>,
    function_values: BTreeMap<u32, u8>,
    closure_slots: BTreeMap<u32, u8>,
    moved_values: BTreeMap<u32, u8>,
}

fn own_overlap(a: &OwnPlace, b: &OwnPlace) -> bool {
    if a.root != b.root {
        return false;
    }
    let common = a.fields.len().min(b.fields.len());
    a.fields[..common] == b.fields[..common]
}

fn own_effective(state: &OwnState, place: &OwnPlace) -> u8 {
    if let Some(value) = state.places.get(place) {
        return *value;
    }
    for length in (0..place.fields.len()).rev() {
        let ancestor = OwnPlace {
            root: place.root,
            fields: place.fields[..length].to_vec(),
        };
        if let Some(value) = state.places.get(&ancestor) {
            return *value;
        }
    }
    OWN_UNINIT
}

fn own_set(state: &mut OwnState, place: &OwnPlace, value: u8) {
    state.places.insert(place.clone(), value);
}

fn own_clear_descendants(state: &mut OwnState, place: &OwnPlace) {
    state.places.retain(|key, _| {
        !(key.root == place.root
            && key.fields.len() > place.fields.len()
            && key.fields.starts_with(&place.fields))
    });
}

fn merge_value_states(left: &BTreeMap<u32, u8>, right: &BTreeMap<u32, u8>) -> BTreeMap<u32, u8> {
    let mut keys: BTreeSet<u32> = left.keys().copied().collect();
    keys.extend(right.keys().copied());
    let mut merged = BTreeMap::new();
    for key in keys {
        let value = left.get(&key).copied().unwrap_or(0) | right.get(&key).copied().unwrap_or(0);
        merged.insert(key, value);
    }
    merged
}

fn merge_environments(
    left: &BTreeMap<u32, EnvOwnership>,
    right: &BTreeMap<u32, EnvOwnership>,
) -> BTreeMap<u32, EnvOwnership> {
    let mut keys: BTreeSet<u32> = left.keys().copied().collect();
    keys.extend(right.keys().copied());
    let mut merged = BTreeMap::new();
    for key in keys {
        match (left.get(&key), right.get(&key)) {
            (Some(a), Some(b)) => {
                let mut phase = a.phase | b.phase;
                let max_len = a.fields.len().max(b.fields.len());
                let mut fields = Vec::with_capacity(max_len);
                for index in 0..max_len {
                    let left_field = a.fields.get(index).copied().unwrap_or(OWN_UNINIT);
                    let right_field = b.fields.get(index).copied().unwrap_or(OWN_UNINIT);
                    fields.push(left_field | right_field);
                }
                if left_field_counts_differ(a, b) {
                    phase |= ENV_UNAVAILABLE;
                }
                merged.insert(key, EnvOwnership { phase, fields });
            }
            (Some(value), None) | (None, Some(value)) => {
                let mut unavailable = value.clone();
                unavailable.phase |= ENV_UNAVAILABLE;
                merged.insert(key, unavailable);
            }
            (None, None) => {}
        }
    }
    merged
}

fn left_field_counts_differ(left: &EnvOwnership, right: &EnvOwnership) -> bool {
    left.fields.len() != right.fields.len()
}

fn own_merge(left: &OwnState, right: &OwnState) -> OwnState {
    let mut keys: BTreeSet<OwnPlace> = left.places.keys().cloned().collect();
    keys.extend(right.places.keys().cloned());
    let mut places = BTreeMap::new();
    for key in keys {
        let value = own_effective(left, &key) | own_effective(right, &key);
        places.insert(key, value);
    }
    let mut borrows = left.borrows.clone();
    for (id, borrow) in &right.borrows {
        borrows.entry(*id).or_insert_with(|| borrow.clone());
    }
    OwnState {
        places,
        borrows,
        environments: merge_environments(&left.environments, &right.environments),
        closures: merge_value_states(&left.closures, &right.closures),
        function_values: merge_value_states(&left.function_values, &right.function_values),
        closure_slots: merge_value_states(&left.closure_slots, &right.closure_slots),
        moved_values: merge_value_states(&left.moved_values, &right.moved_values),
    }
}

fn verify_ownership(function: &Function, module: &Module, errors: &mut Vec<String>) {
    // Compute static pointer-to-place keys.
    let mut pointer_keys: BTreeMap<ValueId, OwnPlace> = BTreeMap::new();
    let mut pointer_types: BTreeMap<ValueId, Type> = BTreeMap::new();
    for block in &function.blocks {
        for instruction in &block.instructions {
            match instruction {
                Instruction::Alloca { dest, ty } => {
                    pointer_keys.insert(
                        *dest,
                        OwnPlace {
                            root: dest.0,
                            fields: Vec::new(),
                        },
                    );
                    pointer_types.insert(*dest, ty.clone());
                }
                Instruction::FieldPtr {
                    dest, base, index, ..
                } => {
                    if let Some(base_key) = pointer_keys.get(base).cloned() {
                        let mut key = base_key;
                        key.fields.push(*index);
                        pointer_keys.insert(*dest, key);
                    }
                }
                _ => {}
            }
        }
    }
    let block_count = function.blocks.len();
    if block_count == 0 {
        return;
    }
    let mut successors = vec![Vec::new(); block_count];
    let block_index: BTreeMap<BlockId, usize> = function
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.id, index))
        .collect();
    for (index, block) in function.blocks.iter().enumerate() {
        match &block.terminator {
            Terminator::Jump(target) => {
                if let Some(target) = block_index.get(target) {
                    successors[index].push(*target);
                }
            }
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => {
                if let Some(target) = block_index.get(then_block) {
                    successors[index].push(*target);
                }
                if let Some(target) = block_index.get(else_block) {
                    successors[index].push(*target);
                }
            }
            Terminator::Return(_) | Terminator::Trap { .. } => {}
        }
    }
    let entry_index = block_index.get(&function.entry).copied().unwrap_or(0);
    let mut inputs: Vec<Option<OwnState>> = vec![None; block_count];
    let mut outputs: Vec<Option<OwnState>> = vec![None; block_count];
    let mut initial_state = OwnState::default();
    for (value, ty) in &function.parameters {
        if matches!(ty, Type::Function { .. }) {
            initial_state.function_values.insert(value.0, OWN_INIT);
        }
    }
    if let Some(metadata) = &function.closure {
        let field_count = module
            .closure_environments
            .get(&metadata.environment_id)
            .map(|environment| environment.fields.len())
            .unwrap_or(0);
        initial_state.environments.insert(
            metadata.environment_parameter.0,
            EnvOwnership::finished(field_count),
        );
    }
    inputs[entry_index] = Some(initial_state);
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(entry_index);
    let mut reported = BTreeSet::new();
    macro_rules! report {
        ($($arg:tt)*) => {{
            let message = format!($($arg)*);
            if reported.insert(message.clone()) {
                errors.push(message);
            }
        }};
    }
    let mut steps = 0usize;
    while let Some(index) = queue.pop_front() {
        steps += 1;
        if steps > 100_000 {
            break;
        }
        let Some(input) = inputs[index].clone() else {
            continue;
        };
        let mut state = input;
        for instruction in &function.blocks[index].instructions {
            match instruction {
                Instruction::Alloca { dest, .. } => {
                    let key = OwnPlace {
                        root: dest.0,
                        fields: Vec::new(),
                    };
                    state.places.entry(key).or_insert(OWN_UNINIT);
                }
                Instruction::Reinitialize { pointer, value } => {
                    if let Some(place) = pointer_keys.get(pointer) {
                        if let Some((_, _)) = state
                            .borrows
                            .values()
                            .find(|(borrow_place, _)| own_overlap(borrow_place, place))
                        {
                            let message = format!(
                                "function `{}`: reinitialize of borrowed place {:?}",
                                function.name, place
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        if !place.fields.is_empty() {
                            let root = OwnPlace {
                                root: place.root,
                                fields: Vec::new(),
                            };
                            let root_state = own_effective(&state, &root);
                            if root_state & OWN_INIT == 0
                                && root_state & (OWN_MOVED | OWN_DROPPED) != 0
                            {
                                let message = format!(
                                    "function `{}`: reinitialize of field in unavailable aggregate {:?}",
                                    function.name, place
                                );
                                if reported.insert(message.clone()) {
                                    errors.push(message);
                                }
                            }
                        }
                        own_clear_descendants(&mut state, place);
                        own_set(&mut state, place, OWN_INIT);
                        if place.fields.is_empty() {
                            let root = OwnPlace {
                                root: place.root,
                                fields: Vec::new(),
                            };
                            own_clear_descendants(&mut state, &root);
                            own_set(&mut state, &root, OWN_INIT);
                        }
                    }
                    if matches!(pointer_types.get(pointer), Some(Type::Function { .. })) {
                        if let Some(function_state) = state.function_values.get(&value.0).copied() {
                            if function_state == OWN_INIT {
                                state.function_values.insert(value.0, OWN_MOVED);
                            }
                        }
                    }
                }
                Instruction::MoveOut { dest, pointer } => {
                    if let Some(place) = pointer_keys.get(pointer).cloned() {
                        let current = own_effective(&state, &place);
                        if current & OWN_INIT == 0 {
                            let message = if current & OWN_MOVED != 0 {
                                format!(
                                    "function `{}`: use after move of {:?}",
                                    function.name, place
                                )
                            } else if current & OWN_DROPPED != 0 {
                                format!(
                                    "function `{}`: use after destruction of {:?}",
                                    function.name, place
                                )
                            } else {
                                format!(
                                    "function `{}`: move of uninitialized place {:?}",
                                    function.name, place
                                )
                            };
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        if place.fields.is_empty() {
                            let has_moved_child = state.places.iter().any(|(key, value)| {
                                key.root == place.root
                                    && !key.fields.is_empty()
                                    && *value != OWN_INIT
                                    && *value != OWN_UNINIT
                            });
                            if has_moved_child {
                                let message = format!(
                                    "function `{}`: invalid ownership transfer of partially moved aggregate {:?}",
                                    function.name, place
                                );
                                if reported.insert(message.clone()) {
                                    errors.push(message);
                                }
                            }
                        }
                        if let Some((borrowed, _)) = state
                            .borrows
                            .values()
                            .find(|(borrow_place, _)| own_overlap(borrow_place, &place))
                        {
                            let message = format!(
                                "function `{}`: move of borrowed place {:?} ({:?})",
                                function.name, place, borrowed
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        if place.fields.is_empty() {
                            own_clear_descendants(&mut state, &place);
                        }
                        own_set(&mut state, &place, OWN_MOVED);
                        if matches!(pointer_types.get(pointer), Some(Type::Function { .. }))
                            && current & OWN_INIT != 0
                        {
                            state.function_values.insert(dest.0, OWN_INIT);
                        }
                    }
                }
                Instruction::DropPlace { pointer } => {
                    if let Some(place) = pointer_keys.get(pointer).cloned() {
                        let current = own_effective(&state, &place);
                        if current & OWN_INIT == 0 {
                            let message = format!(
                                "function `{}`: invalid or duplicate drop of {:?}",
                                function.name, place
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        if let Some((borrowed, _)) = state
                            .borrows
                            .values()
                            .find(|(borrow_place, _)| own_overlap(borrow_place, &place))
                        {
                            let message = format!(
                                "function `{}`: drop of borrowed place {:?} ({:?})",
                                function.name, place, borrowed
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        own_clear_descendants(&mut state, &place);
                        own_set(&mut state, &place, OWN_DROPPED);
                    }
                }
                Instruction::Borrow {
                    dest,
                    pointer,
                    mutable,
                } => {
                    if let Some(place) = pointer_keys.get(pointer).cloned() {
                        let current = own_effective(&state, &place);
                        if current & OWN_INIT == 0 {
                            let message = format!(
                                "function `{}`: borrow of unavailable place {:?}",
                                function.name, place
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        }
                        for (existing_id, (existing_place, existing_mut)) in &state.borrows {
                            if own_overlap(existing_place, &place) && (*mutable || *existing_mut) {
                                let message = format!(
                                    "function `{}`: conflicting borrows on {:?} and {:?} (ids {}, {})",
                                    function.name, existing_place, place, existing_id, dest.0
                                );
                                if reported.insert(message.clone()) {
                                    errors.push(message);
                                }
                            }
                        }
                        state.borrows.insert(dest.0, (place, *mutable));
                    }
                }
                Instruction::EndBorrow { borrow } => {
                    if state.borrows.remove(&borrow.0).is_none() {
                        let message = format!(
                            "function `{}`: end-borrow for inactive borrow %v{}",
                            function.name, borrow.0
                        );
                        if reported.insert(message.clone()) {
                            errors.push(message);
                        }
                    }
                }
                Instruction::Load { dest, pointer } => {
                    if let Some(place) = pointer_keys.get(pointer) {
                        let current = own_effective(&state, place);
                        if current & OWN_INIT == 0 && current & OWN_MOVED != 0 {
                            let message = format!(
                                "function `{}`: load from moved place {:?}",
                                function.name, place
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        } else if current & OWN_INIT == 0 && current & OWN_DROPPED != 0 {
                            let message = format!(
                                "function `{}`: load from destroyed place {:?}",
                                function.name, place
                            );
                            if reported.insert(message.clone()) {
                                errors.push(message);
                            }
                        } else if matches!(pointer_types.get(pointer), Some(Type::Function { .. }))
                            && current & OWN_INIT != 0
                        {
                            state.function_values.insert(dest.0, OWN_INIT);
                        }
                    }
                }
                Instruction::Copy { dest, source } => {
                    if state.closures.contains_key(&source.0) {
                        report!(
                            "function `{}`: cannot copy closure value %v{}",
                            function.name,
                            source.0
                        );
                    }
                    if state.environments.contains_key(&source.0) {
                        report!(
                            "function `{}`: cannot copy closure environment %v{}",
                            function.name,
                            source.0
                        );
                    }
                    if state.function_values.contains_key(&source.0) {
                        report!(
                            "function `{}`: cannot copy function value %v{}",
                            function.name,
                            source.0
                        );
                    }
                    if let Some(moved) = state.moved_values.get(&source.0).copied() {
                        if moved != OWN_INIT {
                            report!(
                                "function `{}`: use after move of value %v{} in copy",
                                function.name,
                                source.0
                            );
                        }
                    }
                    let _ = dest;
                }
                Instruction::TextClone { dest, source } => {
                    let source_state = state
                        .moved_values
                        .get(&source.0)
                        .copied()
                        .unwrap_or(OWN_INIT);
                    if source_state != OWN_INIT {
                        report!(
                            "function `{}`: TextClone uses moved or destroyed value %v{}",
                            function.name,
                            source.0
                        );
                    }
                    state.moved_values.insert(dest.0, OWN_INIT);
                }
                Instruction::TextDrop { value } => {
                    let value_state = state
                        .moved_values
                        .get(&value.0)
                        .copied()
                        .unwrap_or(OWN_INIT);
                    if value_state != OWN_INIT {
                        report!(
                            "function `{}`: duplicate or invalid TextDrop of value %v{}",
                            function.name,
                            value.0
                        );
                    } else {
                        state.moved_values.insert(value.0, OWN_DROPPED);
                    }
                }
                Instruction::Drop { value } => {
                    if state.closures.contains_key(&value.0)
                        || state.environments.contains_key(&value.0)
                        || state.function_values.contains_key(&value.0)
                    {
                        report!(
                            "function `{}`: generic Drop cannot destroy closure or function value %v{}",
                            function.name,
                            value.0
                        );
                    }
                }
                Instruction::ClosureEnvironmentCreate { dest, environment } => {
                    let field_count = module
                        .closure_environments
                        .get(environment)
                        .map(|metadata| metadata.fields.len())
                        .unwrap_or(0);
                    if state.environments.contains_key(&dest.0) {
                        report!(
                            "function `{}`: duplicate environment value %v{}",
                            function.name,
                            dest.0
                        );
                    }
                    state
                        .environments
                        .insert(dest.0, EnvOwnership::open(field_count));
                }
                Instruction::ClosureEnvironmentInitializeField {
                    environment,
                    field_index,
                    operation,
                    source,
                } => {
                    let Some(environment_state) = state.environments.get(&environment.0).cloned()
                    else {
                        report!(
                            "function `{}`: capture initialization of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    let field_index = *field_index as usize;
                    let mut valid_environment = true;
                    if environment_state.phase == ENV_OPEN {
                        // still open
                    } else if environment_state.phase & ENV_FINISHED != 0
                        && environment_state.phase & ENV_OPEN == 0
                    {
                        report!(
                            "function `{}`: capture initialization of already finished environment %v{}",
                            function.name,
                            environment.0
                        );
                        valid_environment = false;
                    } else if environment_state.phase & ENV_MOVED != 0 {
                        report!(
                            "function `{}`: capture initialization of moved environment %v{}",
                            function.name,
                            environment.0
                        );
                        valid_environment = false;
                    } else if environment_state.phase & ENV_DROPPED != 0 {
                        report!(
                            "function `{}`: capture initialization of destroyed environment %v{}",
                            function.name,
                            environment.0
                        );
                        valid_environment = false;
                    } else if environment_state.phase & ENV_UNAVAILABLE != 0
                        || environment_state.phase != ENV_OPEN
                    {
                        report!(
                            "function `{}`: capture initialization of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        valid_environment = false;
                    }
                    if valid_environment && field_index >= environment_state.fields.len() {
                        report!(
                            "function `{}`: capture field {field_index} is out of range for environment %v{}",
                            function.name,
                            environment.0
                        );
                        valid_environment = false;
                    }
                    if valid_environment {
                        let field_state = environment_state.fields[field_index];
                        if field_state != OWN_UNINIT {
                            report!(
                                "function `{}`: duplicate initialization of capture field {field_index} in environment %v{}",
                                function.name,
                                environment.0
                            );
                            valid_environment = false;
                        }
                        if !environment_state.fields[..field_index]
                            .iter()
                            .all(|state| *state == OWN_INIT)
                        {
                            report!(
                                "function `{}`: capture field {field_index} initialized out of order before earlier fields in environment %v{}",
                                function.name,
                                environment.0
                            );
                            valid_environment = false;
                        }
                    }
                    match source {
                        ClosureCaptureSource::Value(value) => {
                            if state.closures.contains_key(&value.0)
                                || state.environments.contains_key(&value.0)
                                || state.closure_slots.contains_key(&value.0)
                            {
                                report!(
                                    "function `{}`: capture source %v{} must be an ordinary or function value",
                                    function.name,
                                    value.0
                                );
                            } else if let Some(function_state) =
                                state.function_values.get(&value.0).copied()
                            {
                                if *operation == ClosureCaptureOperation::Copy {
                                    report!(
                                        "function `{}`: function capture source %v{} is not Copy",
                                        function.name,
                                        value.0
                                    );
                                } else if function_state == OWN_INIT {
                                    state.function_values.insert(value.0, OWN_MOVED);
                                } else {
                                    report!(
                                        "function `{}`: use of unavailable function capture source %v{}",
                                        function.name,
                                        value.0
                                    );
                                }
                            } else {
                                let current = state
                                    .moved_values
                                    .get(&value.0)
                                    .copied()
                                    .unwrap_or(OWN_INIT);
                                if current != OWN_INIT {
                                    let reason = if current & OWN_DROPPED != 0 {
                                        "destroyed"
                                    } else {
                                        "moved"
                                    };
                                    report!(
                                        "function `{}`: capture source %v{} was already {reason}",
                                        function.name,
                                        value.0
                                    );
                                } else if *operation == ClosureCaptureOperation::Move {
                                    state.moved_values.insert(value.0, OWN_MOVED);
                                }
                            }
                        }
                        ClosureCaptureSource::EnclosingField {
                            environment: source_environment,
                            field_index: source_field_index,
                        } => {
                            let source_index = *source_field_index as usize;
                            let Some(source_state) =
                                state.environments.get(&source_environment.0).cloned()
                            else {
                                report!(
                                    "function `{}`: enclosing capture source environment %v{} is unavailable",
                                    function.name,
                                    source_environment.0
                                );
                                continue;
                            };
                            if source_state.phase != ENV_FINISHED {
                                report!(
                                    "function `{}`: enclosing capture source environment %v{} is not fully initialized",
                                    function.name,
                                    source_environment.0
                                );
                                valid_environment = false;
                            }
                            let source_field_state = source_state.fields.get(source_index).copied();
                            if source_field_state != Some(OWN_INIT) {
                                report!(
                                    "function `{}`: enclosing capture source field {source_index} of environment %v{} is unavailable",
                                    function.name,
                                    source_environment.0
                                );
                                valid_environment = false;
                            } else if *operation == ClosureCaptureOperation::Move {
                                if let Some(source_env) =
                                    state.environments.get_mut(&source_environment.0)
                                {
                                    if let Some(field) = source_env.fields.get_mut(source_index) {
                                        *field = OWN_MOVED;
                                    }
                                }
                            }
                        }
                    }
                    if valid_environment {
                        if let Some(environment_state) = state.environments.get_mut(&environment.0)
                        {
                            environment_state.fields[field_index] = OWN_INIT;
                        }
                    }
                }
                Instruction::ClosureEnvironmentFinish { environment } => {
                    let Some(environment_state) = state.environments.get(&environment.0) else {
                        report!(
                            "function `{}`: finish of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    if environment_state.phase != ENV_OPEN {
                        report!(
                            "function `{}`: finish of environment %v{} that is not under construction",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    if environment_state
                        .fields
                        .iter()
                        .any(|state| *state != OWN_INIT)
                    {
                        report!(
                            "function `{}`: finish of partially initialized environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    if let Some(environment_state) = state.environments.get_mut(&environment.0) {
                        environment_state.phase = ENV_FINISHED;
                    }
                }
                Instruction::ClosureEnvironmentReadField {
                    dest,
                    environment,
                    field_index,
                    field_ty,
                } => {
                    let Some(environment_state) = state.environments.get(&environment.0) else {
                        report!(
                            "function `{}`: read of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    if environment_state.phase != ENV_FINISHED {
                        report!(
                            "function `{}`: read from environment %v{} that is not finished",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    let field_index = *field_index as usize;
                    if environment_state.fields.get(field_index) != Some(&OWN_INIT) {
                        report!(
                            "function `{}`: read of unavailable capture field {field_index} from environment %v{}",
                            function.name,
                            environment.0
                        );
                    } else if matches!(field_ty, Type::Function { .. }) {
                        state.function_values.insert(dest.0, OWN_INIT);
                    }
                }
                Instruction::ClosureEnvironmentMove { dest, environment } => {
                    let Some(mut environment_state) =
                        state.environments.get(&environment.0).cloned()
                    else {
                        report!(
                            "function `{}`: move of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    if environment_state.phase != ENV_FINISHED {
                        report!(
                            "function `{}`: move of environment %v{} that is not finished",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    if let Some((field_index, _)) = environment_state
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| **field != OWN_INIT)
                    {
                        report!(
                            "function `{}`: move of environment %v{} with moved capture field {field_index}",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    environment_state.phase = ENV_MOVED;
                    state.environments.insert(environment.0, environment_state);
                    let mut moved_state = state
                        .environments
                        .get(&environment.0)
                        .cloned()
                        .unwrap_or_else(|| EnvOwnership::finished(0));
                    moved_state.phase = ENV_FINISHED;
                    state.environments.insert(dest.0, moved_state);
                }
                Instruction::ClosureEnvironmentDrop { environment } => {
                    let Some(environment_state) = state.environments.get(&environment.0).cloned()
                    else {
                        report!(
                            "function `{}`: drop of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    if environment_state.phase == ENV_FINISHED {
                        if let Some((field_index, _)) = environment_state
                            .fields
                            .iter()
                            .enumerate()
                            .find(|(_, field)| **field != OWN_INIT)
                        {
                            report!(
                                "function `{}`: drop of environment %v{} with moved capture field {field_index}",
                                function.name,
                                environment.0
                            );
                            continue;
                        }
                        if let Some(environment_state) = state.environments.get_mut(&environment.0)
                        {
                            environment_state.phase = ENV_DROPPED;
                        }
                    } else if environment_state.phase & ENV_DROPPED != 0 {
                        report!(
                            "function `{}`: double drop of environment %v{}",
                            function.name,
                            environment.0
                        );
                    } else if environment_state.phase & ENV_MOVED != 0 {
                        report!(
                            "function `{}`: drop of moved environment %v{}",
                            function.name,
                            environment.0
                        );
                    } else if environment_state.phase == ENV_OPEN {
                        report!(
                            "function `{}`: drop of partially initialized environment %v{}",
                            function.name,
                            environment.0
                        );
                    } else {
                        report!(
                            "function `{}`: drop of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                    }
                }
                Instruction::ClosureConstruct {
                    dest, environment, ..
                } => {
                    let Some(environment_state) = state.environments.get(&environment.0).cloned()
                    else {
                        report!(
                            "function `{}`: closure construction of unavailable environment %v{}",
                            function.name,
                            environment.0
                        );
                        continue;
                    };
                    if environment_state.phase != ENV_FINISHED {
                        report!(
                            "function `{}`: closure construction requires a finished environment, %v{} is not finished",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    if let Some((field_index, _)) = environment_state
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| **field != OWN_INIT)
                    {
                        report!(
                            "function `{}`: closure construction of environment %v{} with moved capture field {field_index}",
                            function.name,
                            environment.0
                        );
                        continue;
                    }
                    if let Some(environment_state) = state.environments.get_mut(&environment.0) {
                        environment_state.phase = ENV_MOVED;
                    }
                    state.closures.insert(dest.0, OWN_INIT);
                }
                Instruction::ClosureInvoke {
                    dest,
                    closure,
                    arguments,
                    result,
                } => {
                    let Some(closure_state) = state.closures.get(&closure.0).copied() else {
                        report!(
                            "function `{}`: invoke of unavailable closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    };
                    if closure_state & OWN_INIT == 0
                        || closure_state & (OWN_MOVED | OWN_DROPPED) != 0
                    {
                        report!(
                            "function `{}`: invoke of moved or destroyed closure %v{}",
                            function.name,
                            closure.0
                        );
                    }
                    for argument in arguments {
                        if let Some(function_state) =
                            state.function_values.get(&argument.0).copied()
                        {
                            if function_state == OWN_INIT {
                                state.function_values.insert(argument.0, OWN_MOVED);
                            }
                        }
                    }
                    if let Some(dest) = dest {
                        if matches!(result, Type::Function { .. }) {
                            state.function_values.insert(dest.0, OWN_INIT);
                        }
                    }
                }
                Instruction::ClosureMove { dest, closure } => {
                    let Some(closure_state) = state.closures.get(&closure.0).copied() else {
                        report!(
                            "function `{}`: move of unavailable closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    };
                    if closure_state & CLOSURE_BORROWED != 0 {
                        report!(
                            "function `{}`: cannot move borrowed closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    }
                    if closure_state != OWN_INIT {
                        report!(
                            "function `{}`: move of already moved or destroyed closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    }
                    state.closures.insert(closure.0, OWN_MOVED);
                    state.closures.insert(dest.0, OWN_INIT);
                }
                Instruction::ClosureDrop { closure } => {
                    let Some(closure_state) = state.closures.get(&closure.0).copied() else {
                        report!(
                            "function `{}`: drop of unavailable closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    };
                    if closure_state & CLOSURE_BORROWED != 0 {
                        report!(
                            "function `{}`: cannot drop borrowed closure %v{}",
                            function.name,
                            closure.0
                        );
                    } else if closure_state != OWN_INIT {
                        report!(
                            "function `{}`: drop of moved or destroyed closure %v{}",
                            function.name,
                            closure.0
                        );
                    } else {
                        state.closures.insert(closure.0, OWN_DROPPED);
                    }
                }
                Instruction::ClosureAlloca { dest, .. } => {
                    state.closure_slots.insert(dest.0, OWN_UNINIT);
                }
                Instruction::ClosureLoad { dest, pointer } => {
                    let Some(slot_state) = state.closure_slots.get(&pointer.0).copied() else {
                        report!(
                            "function `{}`: load of unknown closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    };
                    if slot_state != OWN_INIT {
                        report!(
                            "function `{}`: load of uninitialized or unavailable closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    }
                    state.closures.insert(dest.0, OWN_INIT | CLOSURE_BORROWED);
                }
                Instruction::ClosureStore { pointer, value } => {
                    let Some(slot_state) = state.closure_slots.get(&pointer.0).copied() else {
                        report!(
                            "function `{}`: store to unknown closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    };
                    if slot_state == OWN_INIT {
                        report!(
                            "function `{}`: overwrite of initialized closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    }
                    let Some(value_state) = state.closures.get(&value.0).copied() else {
                        report!(
                            "function `{}`: store of unavailable closure %v{}",
                            function.name,
                            value.0
                        );
                        continue;
                    };
                    if value_state != OWN_INIT {
                        report!(
                            "function `{}`: store of borrowed, moved, or destroyed closure %v{}",
                            function.name,
                            value.0
                        );
                        continue;
                    }
                    state.closures.insert(value.0, OWN_MOVED);
                    state.closure_slots.insert(pointer.0, OWN_INIT);
                }
                Instruction::ClosureMoveOut { dest, pointer } => {
                    let Some(slot_state) = state.closure_slots.get(&pointer.0).copied() else {
                        report!(
                            "function `{}`: move-out of unknown closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    };
                    if slot_state != OWN_INIT {
                        report!(
                            "function `{}`: move-out of uninitialized or unavailable closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    }
                    state.closure_slots.insert(pointer.0, OWN_MOVED);
                    state.closures.insert(dest.0, OWN_INIT);
                }
                Instruction::ClosureDropPlace { pointer } => {
                    let Some(slot_state) = state.closure_slots.get(&pointer.0).copied() else {
                        report!(
                            "function `{}`: drop of unknown closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    };
                    if slot_state != OWN_INIT {
                        report!(
                            "function `{}`: invalid or duplicate drop of closure slot %v{}",
                            function.name,
                            pointer.0
                        );
                        continue;
                    }
                    state.closure_slots.insert(pointer.0, OWN_DROPPED);
                }
                Instruction::FunctionValueFromPointer { dest, .. } => {
                    state.function_values.insert(dest.0, OWN_INIT);
                }
                Instruction::FunctionValueFromClosure { dest, closure } => {
                    let Some(closure_state) = state.closures.get(&closure.0).copied() else {
                        report!(
                            "function `{}`: function-value conversion of unavailable closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    };
                    if closure_state != OWN_INIT {
                        report!(
                            "function `{}`: function-value conversion of borrowed, moved, or destroyed closure %v{}",
                            function.name,
                            closure.0
                        );
                        continue;
                    }
                    state.closures.insert(closure.0, OWN_MOVED);
                    state.function_values.insert(dest.0, OWN_INIT);
                }
                Instruction::FunctionValueInvoke {
                    dest,
                    callable,
                    arguments,
                    result,
                } => {
                    let Some(callable_state) = state.function_values.get(&callable.0).copied()
                    else {
                        report!(
                            "function `{}`: invoke of unavailable function value %v{}",
                            function.name,
                            callable.0
                        );
                        continue;
                    };
                    if callable_state != OWN_INIT {
                        report!(
                            "function `{}`: invoke of moved or destroyed function value %v{}",
                            function.name,
                            callable.0
                        );
                    }
                    for argument in arguments {
                        if let Some(function_state) =
                            state.function_values.get(&argument.0).copied()
                        {
                            if function_state == OWN_INIT {
                                state.function_values.insert(argument.0, OWN_MOVED);
                            }
                        }
                    }
                    if let Some(dest) = dest {
                        if matches!(result, Type::Function { .. }) {
                            state.function_values.insert(dest.0, OWN_INIT);
                        }
                    }
                }
                Instruction::FunctionValueDrop { value } => {
                    let Some(function_state) = state.function_values.get(&value.0).copied() else {
                        report!(
                            "function `{}`: drop of unavailable function value %v{}",
                            function.name,
                            value.0
                        );
                        continue;
                    };
                    if function_state != OWN_INIT {
                        report!(
                            "function `{}`: drop of moved or destroyed function value %v{}",
                            function.name,
                            value.0
                        );
                    } else {
                        state.function_values.insert(value.0, OWN_DROPPED);
                    }
                }
                Instruction::Store { pointer, value } => {
                    if matches!(pointer_types.get(pointer), Some(Type::Function { .. })) {
                        if let Some(function_state) = state.function_values.get(&value.0).copied() {
                            if function_state == OWN_INIT {
                                state.function_values.insert(value.0, OWN_MOVED);
                            }
                        }
                    }
                }
                Instruction::VariantField { dest, field_ty, .. } => {
                    if matches!(field_ty, Type::Function { .. }) {
                        state.function_values.insert(dest.0, OWN_INIT);
                    }
                }
                Instruction::FunctionPointer { .. } => {}
                Instruction::Call {
                    dest,
                    arguments,
                    result,
                    ..
                } => {
                    for argument in arguments {
                        if let Some(function_state) =
                            state.function_values.get(&argument.0).copied()
                        {
                            if function_state == OWN_INIT {
                                state.function_values.insert(argument.0, OWN_MOVED);
                            }
                        }
                    }
                    if let Some(dest) = dest {
                        if matches!(result, Type::Function { .. }) {
                            state.function_values.insert(dest.0, OWN_INIT);
                        }
                    }
                }
                _ => {}
            }
        }
        let changed = outputs[index].as_ref() != Some(&state);
        outputs[index] = Some(state.clone());
        if changed {
            for target in &successors[index] {
                let merged = match &inputs[*target] {
                    Some(existing) => own_merge(existing, &state),
                    None => state.clone(),
                };
                if inputs[*target].as_ref() != Some(&merged) {
                    inputs[*target] = Some(merged.clone());
                    if !queue.contains(target) {
                        queue.push_back(*target);
                    }
                }
            }
        }
    }
}
