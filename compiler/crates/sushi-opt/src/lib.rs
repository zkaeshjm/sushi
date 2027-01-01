#![forbid(unsafe_code)]
//! SIR optimization passes: constant folding and dead-code elimination.

use std::collections::{BTreeMap, BTreeSet};

use sushi_hir::Type;
use sushi_ir::{BinaryOp, Function, Instruction, Module, Terminator, UnaryOp, ValueId};

/// Statistics collected during optimization.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OptStats {
    /// Instructions constant-folded.
    pub folded: usize,
    /// Instructions removed as dead.
    pub removed: usize,
}

#[derive(Clone, Debug)]
enum Constant {
    Int(i128, Type),
    Truth(bool),
    Decimal(f64),
}

/// Optimizes all functions in a module and returns statistics.
pub fn optimize_module(module: &mut Module) -> OptStats {
    let mut stats = OptStats::default();
    for function in &mut module.functions {
        optimize_function(function, &mut stats);
    }
    stats
}

fn optimize_function(function: &mut Function, stats: &mut OptStats) {
    let mut constants: BTreeMap<ValueId, Constant> = BTreeMap::new();
    for block in &mut function.blocks {
        for instruction in &mut block.instructions {
            let folded = try_fold(instruction, &mut constants);
            if let Some((replacement, dest, constant)) = folded {
                *instruction = replacement;
                constants.insert(dest, constant);
                stats.folded += 1;
            } else {
                record_constant(instruction, &mut constants);
            }
        }
    }
    let removed = eliminate_dead_code(function);
    stats.removed += removed;
}

fn record_constant(instruction: &Instruction, constants: &mut BTreeMap<ValueId, Constant>) {
    match instruction {
        Instruction::ConstInt { dest, value, ty } => {
            constants.insert(*dest, Constant::Int(i128::from(*value), ty.clone()));
        }
        Instruction::ConstTruth { dest, value } => {
            constants.insert(*dest, Constant::Truth(*value));
        }
        Instruction::ConstDecimal { dest, bits } => {
            constants.insert(*dest, Constant::Decimal(f64::from_bits(*bits)));
        }
        _ => {}
    }
}

fn try_fold(
    instruction: &mut Instruction,
    constants: &mut BTreeMap<ValueId, Constant>,
) -> Option<(Instruction, ValueId, Constant)> {
    match instruction {
        Instruction::Unary { dest, op, operand } => {
            let value = constants.get(operand)?.clone();
            match (op, &value) {
                (UnaryOp::Not, Constant::Truth(value)) => {
                    let folded = !*value;
                    Some((
                        Instruction::ConstTruth {
                            dest: *dest,
                            value: folded,
                        },
                        *dest,
                        Constant::Truth(folded),
                    ))
                }
                (UnaryOp::Negate, Constant::Int(value, ty)) => {
                    let ty = ty.clone();
                    let folded = wrap_int(-*value, &ty);
                    let value = folded as i64;
                    Some((
                        Instruction::ConstInt {
                            dest: *dest,
                            value,
                            ty: ty.clone(),
                        },
                        *dest,
                        Constant::Int(folded, ty),
                    ))
                }
                (UnaryOp::BitwiseNot, Constant::Int(value, ty)) => {
                    let ty = ty.clone();
                    let folded = wrap_int(!*value, &ty);
                    let value = folded as i64;
                    Some((
                        Instruction::ConstInt {
                            dest: *dest,
                            value,
                            ty: ty.clone(),
                        },
                        *dest,
                        Constant::Int(folded, ty),
                    ))
                }
                _ => None,
            }
        }
        Instruction::Binary {
            dest,
            op,
            left,
            right,
        } => {
            let left_value = constants.get(left)?.clone();
            let right_value = constants.get(right)?.clone();
            match (op, &left_value, &right_value) {
                (BinaryOp::And, Constant::Truth(a), Constant::Truth(b)) => {
                    let folded = *a && *b;
                    Some((
                        Instruction::ConstTruth {
                            dest: *dest,
                            value: folded,
                        },
                        *dest,
                        Constant::Truth(folded),
                    ))
                }
                (BinaryOp::Or, Constant::Truth(a), Constant::Truth(b)) => {
                    let folded = *a || *b;
                    Some((
                        Instruction::ConstTruth {
                            dest: *dest,
                            value: folded,
                        },
                        *dest,
                        Constant::Truth(folded),
                    ))
                }
                (op, Constant::Int(a, ty), Constant::Int(b, _)) => {
                    let ty = ty.clone();
                    let result = fold_int_binary(*op, *a, *b, &ty)?;
                    match result {
                        IntResult::Int(value) => Some((
                            Instruction::ConstInt {
                                dest: *dest,
                                value: value as i64,
                                ty: ty.clone(),
                            },
                            *dest,
                            Constant::Int(value, ty),
                        )),
                        IntResult::Truth(value) => Some((
                            Instruction::ConstTruth { dest: *dest, value },
                            *dest,
                            Constant::Truth(value),
                        )),
                    }
                }
                (op, Constant::Decimal(a), Constant::Decimal(b)) => {
                    let (a, b) = (*a, *b);
                    let result = match op {
                        BinaryOp::Add => a + b,
                        BinaryOp::Subtract => a - b,
                        BinaryOp::Multiply => a * b,
                        BinaryOp::Divide => a / b,
                        BinaryOp::Equal => {
                            let value = a == b;
                            return Some((
                                Instruction::ConstTruth { dest: *dest, value },
                                *dest,
                                Constant::Truth(value),
                            ));
                        }
                        BinaryOp::NotEqual => {
                            let value = a != b;
                            return Some((
                                Instruction::ConstTruth { dest: *dest, value },
                                *dest,
                                Constant::Truth(value),
                            ));
                        }
                        BinaryOp::LessThan
                        | BinaryOp::GreaterThan
                        | BinaryOp::AtMost
                        | BinaryOp::AtLeast => {
                            let value = match op {
                                BinaryOp::LessThan => a < b,
                                BinaryOp::GreaterThan => a > b,
                                BinaryOp::AtMost => a <= b,
                                BinaryOp::AtLeast => a >= b,
                                _ => unreachable!(),
                            };
                            return Some((
                                Instruction::ConstTruth { dest: *dest, value },
                                *dest,
                                Constant::Truth(value),
                            ));
                        }
                        _ => return None,
                    };
                    Some((
                        Instruction::ConstDecimal {
                            dest: *dest,
                            bits: result.to_bits(),
                        },
                        *dest,
                        Constant::Decimal(result),
                    ))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

enum IntResult {
    Int(i128),
    Truth(bool),
}

fn fold_int_binary(op: BinaryOp, a: i128, b: i128, ty: &Type) -> Option<IntResult> {
    let width = width(ty)?;
    let mask = if width == 64 {
        (1_i128 << 64) - 1
    } else {
        (1_i128 << width) - 1
    };
    let wrap = |value: i128| wrap_int(value, ty);
    match op {
        BinaryOp::Add => Some(IntResult::Int(wrap(a.wrapping_add(b)))),
        BinaryOp::Subtract => Some(IntResult::Int(wrap(a.wrapping_sub(b)))),
        BinaryOp::Multiply => Some(IntResult::Int(wrap(a.wrapping_mul(b)))),
        BinaryOp::Divide => {
            if b == 0 {
                return None;
            }
            let min = -(1_i128 << (width - 1));
            if a == min && b == -1 {
                return None;
            }
            Some(IntResult::Int(wrap(a / b)))
        }
        BinaryOp::Remainder => {
            if b == 0 || b == -1 {
                return None;
            }
            Some(IntResult::Int(wrap(a % b)))
        }
        BinaryOp::BitAnd => Some(IntResult::Int(wrap(a & b))),
        BinaryOp::BitOr => Some(IntResult::Int(wrap(a | b))),
        BinaryOp::BitXor => Some(IntResult::Int(wrap(a ^ b))),
        BinaryOp::ShiftLeft => {
            if b < 0 || b >= i128::from(width) {
                Some(IntResult::Int(0))
            } else {
                Some(IntResult::Int(wrap(a << b)))
            }
        }
        BinaryOp::ShiftRight => {
            if b < 0 || b >= i128::from(width) {
                if matches!(ty, Type::WholeNumber | Type::SmallWholeNumber) {
                    let sign = a & (1_i128 << (width - 1));
                    Some(IntResult::Int(if sign != 0 { mask } else { 0 }))
                } else {
                    Some(IntResult::Int(0))
                }
            } else if matches!(ty, Type::WholeNumber | Type::SmallWholeNumber) {
                Some(IntResult::Int(wrap(a >> b)))
            } else {
                Some(IntResult::Int(wrap((a as u128 >> (b as u32)) as i128)))
            }
        }
        BinaryOp::Equal => Some(IntResult::Truth(wrap(a) == wrap(b))),
        BinaryOp::NotEqual => Some(IntResult::Truth(wrap(a) != wrap(b))),
        BinaryOp::LessThan | BinaryOp::GreaterThan | BinaryOp::AtMost | BinaryOp::AtLeast => {
            let (left, right) = if matches!(ty, Type::WholeNumber | Type::SmallWholeNumber) {
                (a, b)
            } else {
                (wrap(a), wrap(b))
            };
            let value = match op {
                BinaryOp::LessThan => left < right,
                BinaryOp::GreaterThan => left > right,
                BinaryOp::AtMost => left <= right,
                BinaryOp::AtLeast => left >= right,
                _ => unreachable!(),
            };
            Some(IntResult::Truth(value))
        }
        _ => None,
    }
}

fn width(ty: &Type) -> Option<u32> {
    match ty {
        Type::WholeNumber | Type::NaturalNumber => Some(64),
        Type::SmallWholeNumber => Some(32),
        Type::Byte => Some(8),
        _ => None,
    }
}

fn wrap_int(value: i128, ty: &Type) -> i128 {
    match ty {
        Type::WholeNumber => (value as i64) as i128,
        Type::NaturalNumber => (value as u64) as i128,
        Type::SmallWholeNumber => (value as i32) as i128,
        Type::Byte => (value as u8) as i128,
        _ => value,
    }
}

fn eliminate_dead_code(function: &mut Function) -> usize {
    let mut removed_total = 0;
    loop {
        let mut used = BTreeSet::new();
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::Copy { source, .. } => {
                        used.insert(*source);
                    }
                    Instruction::TextClone { source, .. } => {
                        used.insert(*source);
                    }
                    Instruction::Unary { operand, .. } => {
                        used.insert(*operand);
                    }
                    Instruction::Binary { left, right, .. } => {
                        used.insert(*left);
                        used.insert(*right);
                    }
                    Instruction::Load { pointer, .. } => {
                        used.insert(*pointer);
                    }
                    Instruction::Store { pointer, value } => {
                        used.insert(*pointer);
                        used.insert(*value);
                    }
                    Instruction::Call { arguments, .. } => {
                        used.extend(arguments.iter().copied());
                    }
                    Instruction::Drop { value } => {
                        used.insert(*value);
                    }
                    Instruction::TextDrop { value } => {
                        used.insert(*value);
                    }
                    Instruction::Convert { value, .. } => {
                        used.insert(*value);
                    }
                    Instruction::FieldPtr { base, .. } => {
                        used.insert(*base);
                    }
                    Instruction::MoveOut { pointer, .. } => {
                        used.insert(*pointer);
                    }
                    Instruction::Reinitialize { pointer, value } => {
                        used.insert(*pointer);
                        used.insert(*value);
                    }
                    Instruction::Borrow { pointer, .. } => {
                        used.insert(*pointer);
                    }
                    Instruction::EndBorrow { borrow } => {
                        used.insert(*borrow);
                    }
                    Instruction::DropPlace { pointer } => {
                        used.insert(*pointer);
                    }
                    Instruction::MakeVariant { fields, .. } => {
                        used.extend(fields.iter().copied());
                    }
                    Instruction::VariantTag { value, .. }
                    | Instruction::VariantField { value, .. } => {
                        used.insert(*value);
                    }
                    Instruction::AllocBox { value, .. } | Instruction::FreeBox { value } => {
                        used.insert(*value);
                    }
                    Instruction::ListLen { list, .. }
                    | Instruction::ListCapacity { list, .. }
                    | Instruction::ListPop { list, .. }
                    | Instruction::ListPopFront { list, .. }
                    | Instruction::ListClear { list, .. }
                    | Instruction::ListDestroy { list, .. }
                    | Instruction::ListClone { list, .. } => {
                        used.insert(*list);
                    }
                    Instruction::ListGetPtr { list, index, .. }
                    | Instruction::ListGetOption { list, index, .. }
                    | Instruction::ListRemoveAt { list, index, .. } => {
                        used.insert(*list);
                        used.insert(*index);
                    }
                    Instruction::ListPush { list, value, .. } => {
                        used.insert(*list);
                        used.insert(*value);
                    }
                    Instruction::ListInsertAt {
                        list, index, value, ..
                    } => {
                        used.insert(*list);
                        used.insert(*index);
                        used.insert(*value);
                    }
                    Instruction::ListWithCapacity { capacity, .. } => {
                        used.insert(*capacity);
                    }
                    Instruction::MapLen { map, .. }
                    | Instruction::MapClone { map, .. }
                    | Instruction::MapCapacity { map, .. }
                    | Instruction::MapClear { map, .. }
                    | Instruction::MapDestroy { map, .. } => {
                        used.insert(*map);
                    }
                    Instruction::MapContains {
                        map, key_operand, ..
                    }
                    | Instruction::MapGetOption {
                        map, key_operand, ..
                    }
                    | Instruction::MapRemove {
                        map, key_operand, ..
                    } => {
                        used.insert(*map);
                        used.insert(*key_operand);
                    }
                    Instruction::MapInsert {
                        map,
                        key_operand,
                        value_operand,
                        ..
                    } => {
                        used.insert(*map);
                        used.insert(*key_operand);
                        used.insert(*value_operand);
                    }
                    Instruction::MapSlotState { map, index, .. }
                    | Instruction::MapSlotKeyPtr { map, index, .. }
                    | Instruction::MapSlotValuePtr { map, index, .. }
                    | Instruction::MapTakeSlotKey { map, index, .. }
                    | Instruction::MapTakeSlotValue { map, index, .. } => {
                        used.insert(*map);
                        used.insert(*index);
                    }
                    Instruction::ClosureEnvironmentInitializeField {
                        environment,
                        source,
                        ..
                    } => {
                        used.insert(*environment);
                        match source {
                            sushi_ir::ClosureCaptureSource::Value(value) => {
                                used.insert(*value);
                            }
                            sushi_ir::ClosureCaptureSource::EnclosingField {
                                environment, ..
                            } => {
                                used.insert(*environment);
                            }
                        }
                    }
                    Instruction::ClosureEnvironmentFinish { environment }
                    | Instruction::ClosureEnvironmentDrop { environment }
                    | Instruction::ClosureEnvironmentReadField { environment, .. }
                    | Instruction::ClosureEnvironmentMove { environment, .. }
                    | Instruction::ClosureConstruct { environment, .. } => {
                        used.insert(*environment);
                    }
                    Instruction::ClosureInvoke {
                        closure, arguments, ..
                    }
                    | Instruction::FunctionValueInvoke {
                        callable: closure,
                        arguments,
                        ..
                    } => {
                        used.insert(*closure);
                        used.extend(arguments.iter().copied());
                    }
                    Instruction::ClosureMove { closure, .. }
                    | Instruction::ClosureDrop { closure }
                    | Instruction::FunctionValueDrop { value: closure }
                    | Instruction::FunctionValueFromClosure { closure, .. } => {
                        used.insert(*closure);
                    }
                    Instruction::ClosureLoad { pointer, .. }
                    | Instruction::ClosureMoveOut { pointer, .. }
                    | Instruction::ClosureDropPlace { pointer }
                    | Instruction::FunctionValueFromPointer { pointer, .. } => {
                        used.insert(*pointer);
                    }
                    Instruction::ClosureStore { pointer, value } => {
                        used.insert(*pointer);
                        used.insert(*value);
                    }
                    Instruction::ClosureEnvironmentCreate { .. }
                    | Instruction::ClosureAlloca { .. }
                    | Instruction::FunctionPointer { .. }
                    | Instruction::ConstInt { .. }
                    | Instruction::ConstTruth { .. }
                    | Instruction::ConstText { .. }
                    | Instruction::ConstDecimal { .. }
                    | Instruction::Alloca { .. }
                    | Instruction::ListNew { .. }
                    | Instruction::MapNew { .. } => {}
                }
            }
            match &block.terminator {
                Terminator::Return(Some(value)) => {
                    used.insert(*value);
                }
                Terminator::Branch { condition, .. } => {
                    used.insert(*condition);
                }
                Terminator::Return(None) | Terminator::Jump(_) | Terminator::Trap { .. } => {}
            }
        }
        let mut removed = 0;
        for block in &mut function.blocks {
            let before = block.instructions.len();
            block.instructions.retain(|instruction| match instruction {
                Instruction::ConstInt { dest, .. }
                | Instruction::ConstTruth { dest, .. }
                | Instruction::ConstText { dest, .. }
                | Instruction::ConstDecimal { dest, .. }
                | Instruction::Copy { dest, .. }
                | Instruction::TextClone { dest, .. }
                | Instruction::Unary { dest, .. }
                | Instruction::Binary { dest, .. }
                | Instruction::Load { dest, .. }
                | Instruction::Convert { dest, .. }
                | Instruction::FieldPtr { dest, .. }
                | Instruction::MakeVariant { dest, .. }
                | Instruction::VariantTag { dest, .. }
                | Instruction::VariantField { dest, .. } => used.contains(dest),
                Instruction::Alloca { .. }
                | Instruction::Store { .. }
                | Instruction::Call { .. }
                | Instruction::Drop { .. }
                | Instruction::TextDrop { .. }
                | Instruction::MoveOut { .. }
                | Instruction::Reinitialize { .. }
                | Instruction::Borrow { .. }
                | Instruction::EndBorrow { .. }
                | Instruction::DropPlace { .. }
                | Instruction::AllocBox { .. }
                | Instruction::FreeBox { .. }
                | Instruction::ListNew { .. }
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
                | Instruction::MapTakeSlotValue { .. }
                | Instruction::ClosureEnvironmentCreate { .. }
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
                | Instruction::FunctionValueDrop { .. } => true,
            });
            removed += before - block.instructions.len();
        }
        removed_total += removed;
        if removed == 0 {
            break;
        }
    }
    removed_total
}
