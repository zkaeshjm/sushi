#![forbid(unsafe_code)]
//! Typed SSA intermediate representation (SIR), builder and verifier.

use std::collections::{BTreeMap, BTreeSet};

use sushi_hir::Type;

mod box_liveness;
pub mod data_layout;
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
    /// Explicit drop marker.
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
    let mut names = BTreeSet::new();
    for function in &module.functions {
        if !names.insert(function.name.clone()) {
            errors.push(format!("duplicate function `{}`", function.name));
        }
        verify_function(function, module, &mut errors);
        verify_ownership(function, &mut errors);
    }
    Verification { errors }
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
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        let mut local_defined = BTreeSet::new();
        for instruction in &block.instructions {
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
                    check_use(function, block.id, *source, &defined, errors, "copy")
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
                    check_use(function, block.id, *value, &defined, errors, "drop")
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
                        let allowed = source == *target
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
                Instruction::Drop { .. } => None,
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
        }
        match &block.terminator {
            Terminator::Return(value) => match value {
                Some(value) => {
                    check_use(function, block.id, *value, &defined, errors, "return");
                    if let Some(ty) = defined.get(value) {
                        if ty != &function.result {
                            errors.push(format!(
                                "function `{}` block {:?}: return type `{ty}` does not match `{}`",
                                function.name, block.id, function.result
                            ));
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

#[derive(Clone, Debug, Default, PartialEq)]
struct OwnState {
    places: BTreeMap<OwnPlace, u8>,
    borrows: BTreeMap<u32, (OwnPlace, bool)>,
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
    OwnState { places, borrows }
}

fn verify_ownership(function: &Function, errors: &mut Vec<String>) {
    // Compute static pointer-to-place keys.
    let mut pointer_keys: BTreeMap<ValueId, OwnPlace> = BTreeMap::new();
    for block in &function.blocks {
        for instruction in &block.instructions {
            match instruction {
                Instruction::Alloca { dest, .. } => {
                    pointer_keys.insert(
                        *dest,
                        OwnPlace {
                            root: dest.0,
                            fields: Vec::new(),
                        },
                    );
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
    inputs[entry_index] = Some(OwnState::default());
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(entry_index);
    let mut reported = BTreeSet::new();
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
                Instruction::Reinitialize { pointer, .. } => {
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
                }
                Instruction::MoveOut { pointer, .. } => {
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
                Instruction::Load { pointer, .. } => {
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
