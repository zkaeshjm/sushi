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
    /// Structure layouts by canonical name.
    pub structs: BTreeMap<String, Vec<Type>>,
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

fn verify_function(function: &Function, module: &Module, errors: &mut Vec<String>) {
    box_liveness::verify(function, errors);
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
    let mut defined: BTreeMap<ValueId, Type> = BTreeMap::new();
    let mut globally_seen = BTreeSet::new();
    for (value, ty) in &function.parameters {
        if !globally_seen.insert(*value) {
            errors.push(format!(
                "function `{}` redefines value {:?}",
                function.name, value
            ));
        }
        if ty.has_variable() || matches!(ty, Type::Error | Type::Parameter(_)) {
            errors.push(format!(
                "function `{}` unresolved parameter type `{ty}`",
                function.name
            ));
        }
        defined.insert(*value, ty.clone());
    }
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        let mut local_defined = BTreeSet::new();
        for instruction in &block.instructions {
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
                        if let Type::Named { name, .. } = inner.as_ref() {
                            if let Some(fields) = module.structs.get(name) {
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
            };
            if let Some((dest, ty)) = defined_value {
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
