//! Heap provenance, alias tracking and interprocedural ownership contracts.
//!
//! A forward data-flow fixpoint over the SIR CFG tracks every box pointer's
//! allocation identity. Identities are distinct from SSA `ValueId`s: each
//! `AllocBox` introduces a fresh identity that survives copies and pointer
//! derivations, transfers on moves, is invalidated by `FreeBox`, and is
//! recreated when a slot is reinitialized.
//!
//! Provenance is a set of allocation identities per value. Box slots are part
//! of the data-flow state: `Reinitialize`/`Store` replace a slot's contents on
//! the current path, branch/loop joins merge slot may-sets, and `Load`/`MoveOut`
//! from a slot read the current may-set. This lets reallocation-after-free be
//! accepted while a stale alias of an earlier instance stays rejected. Unknown
//! provenance is an explicit fresh per-value tag.
//!
//! Interprocedural ownership is summarized from verified signatures: box
//! parameters are owned (consumed), borrowed box views are never freed (checked
//! in callee bodies), box results are returned-owned, and calls to functions
//! without a verified summary are conservative.
//!
//! States per identity: `Uninit=0, Live=1, Freed=2, Moved=4,
//! MaybeFreed=Live|Freed`. Joins are monotone, so the worklist converges.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sushi_hir::Type;

use crate::{BlockId, Function, Instruction, Module, Terminator, ValueId, block_order};

const LIVE: u8 = 1;
const FREED: u8 = 2;
const MOVED: u8 = 4;

fn is_box(ty: &Type) -> bool {
    matches!(ty, Type::Boxed(_))
}

/// Box references include owned boxes and borrowed/changing box views; freeing
/// a borrowed view must be reported even though its type is not `Boxed`.
fn is_box_ref(ty: &Type) -> bool {
    matches!(ty, Type::Boxed(_))
        || matches!(ty, Type::Borrowed(inner) | Type::Changing(inner) if is_box(inner))
}

fn known_key(id: u32) -> u64 {
    u64::from(id) << 1
}

fn unknown_key(tag: u32) -> u64 {
    (u64::from(tag) << 1) | 1
}

/// Data-flow frame: identity states, slot may-sets and per-value provenance.
#[derive(Clone, Debug, Default, PartialEq)]
struct Frame {
    /// Identity -> abstract state bits.
    ids: BTreeMap<u64, u8>,
    /// Box slot -> identities it may currently hold (may-set across paths).
    slots: BTreeMap<ValueId, BTreeSet<u64>>,
    /// Value -> identities it may refer to (path-sensitive provenance).
    values: BTreeMap<ValueId, BTreeSet<u64>>,
}

fn merge_frames(existing: &Frame, other: &Frame) -> Frame {
    let mut ids = existing.ids.clone();
    for (key, value) in &other.ids {
        let current = ids.get(key).copied().unwrap_or(0);
        ids.insert(*key, current | *value);
    }
    let mut slots = existing.slots.clone();
    for (pointer, ids_set) in &other.slots {
        slots
            .entry(*pointer)
            .or_default()
            .extend(ids_set.iter().copied());
    }
    let mut values = existing.values.clone();
    for (value, ids_set) in &other.values {
        values
            .entry(*value)
            .or_default()
            .extend(ids_set.iter().copied());
    }
    Frame { ids, slots, values }
}

/// Per-function ownership summary derived from the signature.
struct Summary {
    /// Parameter indices whose type is `Boxed` (owned and consumed by callee).
    owned: BTreeSet<usize>,
    /// Parameter indices whose type is a borrowed view of a box.
    borrowed: BTreeSet<usize>,
}

fn summary_of(function: &Function) -> Summary {
    let mut owned = BTreeSet::new();
    let mut borrowed = BTreeSet::new();
    for (index, (_, ty)) in function.parameters.iter().enumerate() {
        match ty {
            Type::Boxed(_) => {
                owned.insert(index);
            }
            Type::Borrowed(inner) | Type::Changing(inner) if is_box(inner) => {
                borrowed.insert(index);
            }
            _ => {}
        }
    }
    let _ = is_box(&function.result); // returned boxes get fresh identities
    Summary { owned, borrowed }
}

fn build_types(function: &Function) -> BTreeMap<ValueId, Type> {
    let mut types: BTreeMap<ValueId, Type> = function
        .parameters
        .iter()
        .map(|(value, ty)| (*value, ty.clone()))
        .collect();
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        for instruction in &block.instructions {
            match instruction {
                Instruction::ConstInt { dest, ty, .. } => {
                    types.insert(*dest, ty.clone());
                }
                Instruction::ConstTruth { dest, .. } => {
                    types.insert(*dest, Type::Truth);
                }
                Instruction::ConstText { dest, .. } => {
                    types.insert(*dest, Type::Text);
                }
                Instruction::TextClone { dest, .. } => {
                    types.insert(*dest, Type::Text);
                }
                Instruction::ConstDecimal { dest, .. } => {
                    types.insert(*dest, Type::Decimal);
                }
                Instruction::Copy { dest, source } => {
                    if let Some(ty) = types.get(source).cloned() {
                        types.insert(*dest, ty);
                    }
                }
                Instruction::Unary { dest, operand, .. } => {
                    if let Some(ty) = types.get(operand).cloned() {
                        types.insert(*dest, ty);
                    }
                }
                Instruction::Binary { dest, .. } => {
                    types.insert(*dest, Type::WholeNumber);
                }
                Instruction::Call {
                    dest: Some(dest),
                    result,
                    ..
                } => {
                    types.insert(*dest, result.clone());
                }
                Instruction::Call { dest: None, .. } => {}
                Instruction::Load { dest, pointer } => match types.get(pointer) {
                    Some(Type::RawPointer(inner)) | Some(Type::Boxed(inner)) => {
                        types.insert(*dest, (**inner).clone());
                    }
                    _ => {}
                },
                Instruction::Alloca { dest, ty } => {
                    types.insert(*dest, Type::RawPointer(Box::new(ty.clone())));
                }
                Instruction::MoveOut { dest, pointer } => {
                    if let Some(Type::RawPointer(inner)) = types.get(pointer) {
                        types.insert(*dest, (**inner).clone());
                    }
                }
                Instruction::Borrow { dest, pointer, .. } => {
                    if let Some(ty) = types.get(pointer).cloned() {
                        types.insert(*dest, ty);
                    }
                }
                Instruction::Convert { dest, target, .. } => {
                    types.insert(*dest, target.clone());
                }
                Instruction::FieldPtr { dest, field_ty, .. } => {
                    types.insert(*dest, Type::RawPointer(Box::new(field_ty.clone())));
                }
                Instruction::MakeVariant { dest, ty, .. } => {
                    types.insert(*dest, ty.clone());
                }
                Instruction::VariantTag { dest, .. } => {
                    types.insert(*dest, Type::WholeNumber);
                }
                Instruction::VariantField { dest, field_ty, .. } => {
                    types.insert(*dest, field_ty.clone());
                }
                Instruction::AllocBox { dest, ty, .. } => {
                    types.insert(*dest, Type::Boxed(Box::new(ty.clone())));
                }
                Instruction::ListNew { dest, element } => {
                    types.insert(*dest, Type::List(Box::new(element.clone())));
                }
                Instruction::ListWithCapacity { dest, element, .. } => {
                    types.insert(*dest, Type::List(Box::new(element.clone())));
                }
                Instruction::ListLen { dest, .. } => {
                    types.insert(*dest, Type::NaturalNumber);
                }
                Instruction::ListCapacity { dest, .. } => {
                    types.insert(*dest, Type::NaturalNumber);
                }
                Instruction::ListGetPtr { dest, element, .. } => {
                    types.insert(*dest, Type::RawPointer(Box::new(element.clone())));
                }
                Instruction::ListGetOption { dest, element, .. } => {
                    types.insert(
                        *dest,
                        Type::Option(Box::new(Type::Borrowed(Box::new(element.clone())))),
                    );
                }
                Instruction::ListPush { dest, .. }
                | Instruction::ListInsertAt { dest, .. }
                | Instruction::ListClear { dest, .. }
                | Instruction::ListDestroy { dest, .. }
                | Instruction::MapClear { dest, .. }
                | Instruction::MapDestroy { dest, .. } => {
                    types.insert(*dest, Type::Nothing);
                }
                Instruction::ListPop { dest, element, .. }
                | Instruction::ListPopFront { dest, element, .. } => {
                    types.insert(*dest, Type::Option(Box::new(element.clone())));
                }
                Instruction::ListRemoveAt { dest, element, .. } => {
                    types.insert(*dest, element.clone());
                }
                Instruction::ListClone { dest, element, .. } => {
                    types.insert(*dest, Type::List(Box::new(element.clone())));
                }
                Instruction::MapNew { dest, key, value } => {
                    types.insert(
                        *dest,
                        Type::Map(Box::new(key.clone()), Box::new(value.clone())),
                    );
                }
                Instruction::MapLen { dest, .. } | Instruction::MapCapacity { dest, .. } => {
                    types.insert(*dest, Type::NaturalNumber);
                }
                Instruction::MapContains { dest, .. } => {
                    types.insert(*dest, Type::Truth);
                }
                Instruction::MapGetOption { dest, value, .. } => {
                    types.insert(
                        *dest,
                        Type::Option(Box::new(Type::Borrowed(Box::new(value.clone())))),
                    );
                }
                Instruction::MapInsert { dest, value, .. }
                | Instruction::MapRemove { dest, value, .. } => {
                    types.insert(*dest, Type::Option(Box::new(value.clone())));
                }
                Instruction::MapClone {
                    dest, key, value, ..
                } => {
                    types.insert(
                        *dest,
                        Type::Map(Box::new(key.clone()), Box::new(value.clone())),
                    );
                }
                Instruction::MapSlotState { dest, .. } => {
                    types.insert(*dest, Type::Byte);
                }
                Instruction::MapSlotKeyPtr { dest, key, .. } => {
                    types.insert(*dest, Type::RawPointer(Box::new(key.clone())));
                }
                Instruction::MapSlotValuePtr { dest, value, .. } => {
                    types.insert(*dest, Type::RawPointer(Box::new(value.clone())));
                }
                Instruction::MapTakeSlotKey { dest, key, .. } => {
                    types.insert(*dest, key.clone());
                }
                Instruction::MapTakeSlotValue { dest, value, .. } => {
                    types.insert(*dest, value.clone());
                }
                _ => {}
            }
        }
    }
    types
}

/// Static allocation-site identities and fresh unknown tags.
///
/// Dynamic slot loads resolve provenance from the data-flow slot state instead;
/// this map is the fallback for values whose provenance is fixed at definition.
fn build_static_origins(
    function: &Function,
    types: &BTreeMap<ValueId, Type>,
) -> BTreeMap<ValueId, BTreeSet<u64>> {
    let mut known_counter: u32 = 1;
    let mut unknown_counter: u32 = 1;
    let mut origins: BTreeMap<ValueId, BTreeSet<u64>> = BTreeMap::new();
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        for instruction in &block.instructions {
            match instruction {
                Instruction::AllocBox { dest, .. } => {
                    origins.insert(*dest, BTreeSet::from([known_key(known_counter)]));
                    known_counter += 1;
                }
                Instruction::Copy { dest, source }
                    if types.get(dest).is_some_and(is_box)
                        && types.get(source).is_some_and(is_box) =>
                {
                    if let Some(source_ids) = origins.get(source).cloned() {
                        origins.insert(*dest, source_ids);
                    }
                }
                _ => {}
            }
        }
    }
    for (value, ty) in types {
        if is_box_ref(ty) && !origins.contains_key(value) {
            origins.insert(
                *value,
                BTreeSet::from([unknown_key(fresh_unknown(&mut unknown_counter))]),
            );
        }
    }
    origins
}

fn fresh_unknown(counter: &mut u32) -> u32 {
    let tag = *counter;
    *counter += 1;
    tag
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Event {
    Alloc(ValueId),
    Free(ValueId),
    Use(ValueId),
    Live(ValueId),
    CondUse(ValueId),
    CondFree(ValueId),
    Call {
        callee: String,
        arguments: Vec<ValueId>,
    },
    SlotStore {
        pointer: ValueId,
        value: ValueId,
    },
    SlotMoveOut {
        pointer: ValueId,
        dest: ValueId,
    },
    SlotLoad {
        pointer: ValueId,
        dest: ValueId,
    },
}

fn is_box_slot(types: &BTreeMap<ValueId, Type>, pointer: &ValueId) -> bool {
    matches!(types.get(pointer), Some(Type::RawPointer(inner)) if is_box(inner))
}

fn events_for(instruction: &Instruction, types: &BTreeMap<ValueId, Type>) -> Vec<Event> {
    let mut events = Vec::new();
    match instruction {
        Instruction::AllocBox { dest, .. } => events.push(Event::Alloc(*dest)),
        Instruction::FreeBox { value } => {
            if types.get(value).is_some_and(is_box_ref) {
                events.push(Event::Free(*value));
            }
        }
        Instruction::Load { dest, pointer } => {
            if is_box_slot(types, pointer) {
                events.push(Event::SlotLoad {
                    pointer: *pointer,
                    dest: *dest,
                });
            } else if let Some(ty) = types.get(pointer) {
                if is_box(ty) {
                    events.push(Event::Use(*pointer));
                    if types.get(dest).is_some_and(is_box) {
                        events.push(Event::Live(*dest));
                    }
                }
            }
        }
        Instruction::Call {
            callee, arguments, ..
        } => {
            events.push(Event::Call {
                callee: callee.clone(),
                arguments: arguments
                    .iter()
                    .filter(|argument| types.get(argument).is_some_and(is_box))
                    .copied()
                    .collect(),
            });
        }
        Instruction::MoveOut { dest, pointer } => {
            if is_box_slot(types, pointer) {
                events.push(Event::SlotMoveOut {
                    pointer: *pointer,
                    dest: *dest,
                });
            }
        }
        Instruction::VariantField { dest, field_ty, .. } => {
            if is_box(field_ty) {
                events.push(Event::Live(*dest));
            }
        }
        Instruction::Store { pointer, value } | Instruction::Reinitialize { pointer, value } => {
            if types.get(value).is_some_and(is_box) || is_box_slot(types, pointer) {
                events.push(Event::SlotStore {
                    pointer: *pointer,
                    value: *value,
                });
            }
        }
        Instruction::MakeVariant { fields, .. } => {
            for field in fields {
                if types.get(field).is_some_and(is_box) {
                    events.push(Event::Use(*field));
                }
            }
        }
        Instruction::ListPush { value, .. } | Instruction::ListInsertAt { value, .. } => {
            if types.get(value).is_some_and(is_box) {
                events.push(Event::Use(*value));
            }
        }
        Instruction::MapInsert {
            key_operand,
            value_operand,
            ..
        } => {
            if types.get(key_operand).is_some_and(is_box) {
                events.push(Event::Use(*key_operand));
            }
            if types.get(value_operand).is_some_and(is_box) {
                events.push(Event::Use(*value_operand));
            }
        }
        Instruction::MapContains { key_operand, .. }
        | Instruction::MapGetOption { key_operand, .. }
        | Instruction::MapRemove { key_operand, .. } => {
            if types.get(key_operand).is_some_and(is_box) {
                events.push(Event::Use(*key_operand));
            }
        }
        Instruction::Copy { dest, source }
            if types.get(dest).is_some_and(is_box) && types.get(source).is_some_and(is_box) =>
        {
            events.push(Event::Use(*source));
            events.push(Event::Live(*dest));
        }
        _ => {}
    }
    events
}

fn ids_of(
    frame: &Frame,
    value: &ValueId,
    static_origins: &BTreeMap<ValueId, BTreeSet<u64>>,
) -> BTreeSet<u64> {
    frame
        .values
        .get(value)
        .cloned()
        .or_else(|| static_origins.get(value).cloned())
        .unwrap_or_default()
}

pub(crate) fn verify(function: &Function, module: &Module, errors: &mut Vec<String>) {
    let types = build_types(function);
    let static_origins = build_static_origins(function, &types);
    let mut seen = BTreeSet::new();
    let mut emit = |message: String| {
        if seen.insert(message.clone()) {
            errors.push(message);
        }
    };

    let count = function.blocks.len();
    let index_of: BTreeMap<BlockId, usize> = function
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.id, index))
        .collect();
    let mut successors = vec![Vec::new(); count];
    let mut predecessors = vec![Vec::new(); count];
    for (index, block) in function.blocks.iter().enumerate() {
        match &block.terminator {
            Terminator::Jump(target) => {
                if let Some(next) = index_of.get(target) {
                    successors[index].push(*next);
                    predecessors[*next].push(index);
                }
            }
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => {
                if let Some(next) = index_of.get(then_block) {
                    successors[index].push(*next);
                    predecessors[*next].push(index);
                }
                if let Some(next) = index_of.get(else_block) {
                    successors[index].push(*next);
                    predecessors[*next].push(index);
                }
            }
            Terminator::Return(_) | Terminator::Trap { .. } => {}
        }
    }
    let flag_conditions: BTreeSet<ValueId> = function
        .blocks
        .iter()
        .flat_map(|block| block.instructions.iter())
        .filter_map(|instruction| match instruction {
            Instruction::Load { dest, pointer } => {
                let _ = pointer;
                if types.get(dest) == Some(&Type::Truth) {
                    Some(*dest)
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();
    let mut guarded_blocks = BTreeSet::new();
    for (index, _block) in function.blocks.iter().enumerate() {
        let under_flag_guard =
            predecessors[index]
                .iter()
                .any(|&pred| match &function.blocks[pred].terminator {
                    Terminator::Branch { condition, .. } => flag_conditions.contains(condition),
                    _ => false,
                });
        if under_flag_guard {
            guarded_blocks.insert(index);
        }
    }

    let mut block_events: Vec<Vec<Event>> = Vec::with_capacity(function.blocks.len());
    for (index, block) in function.blocks.iter().enumerate() {
        let mut events = Vec::new();
        for instruction in &block.instructions {
            for event in events_for(instruction, &types) {
                if guarded_blocks.contains(&index) {
                    match event {
                        Event::Free(value) => events.push(Event::CondFree(value)),
                        Event::Use(value) => events.push(Event::CondUse(value)),
                        other => events.push(other),
                    }
                } else {
                    events.push(event);
                }
            }
        }
        events.extend(match &block.terminator {
            Terminator::Return(Some(value)) if types.get(value).is_some_and(is_box) => {
                vec![Event::Use(*value)]
            }
            _ => Vec::new(),
        });
        block_events.push(events);
    }

    let mut summaries: BTreeMap<String, Summary> = BTreeMap::new();
    for candidate in &module.functions {
        summaries.insert(candidate.name.clone(), summary_of(candidate));
    }

    let mut borrowed_param_ids: BTreeSet<u64> = BTreeSet::new();
    for (value, ty) in &function.parameters {
        if matches!(ty, Type::Borrowed(inner) | Type::Changing(inner) if is_box(inner)) {
            if let Some(ids) = static_origins.get(value) {
                borrowed_param_ids.extend(ids);
            }
        }
    }

    let mut entry = vec![None::<Frame>; count];
    let mut output = vec![None::<Frame>; count];
    let mut incoming = Frame::default();
    for (value, ty) in &function.parameters {
        if is_box_ref(ty) {
            if let Some(ids) = static_origins.get(value).cloned() {
                incoming.values.insert(*value, ids.clone());
                for id in &ids {
                    incoming.ids.insert(*id, LIVE);
                }
            }
        }
    }
    let entry_index = function
        .blocks
        .iter()
        .position(|block| block.id == function.entry)
        .unwrap_or(0);
    entry[entry_index] = Some(incoming);
    let mut queue = VecDeque::new();
    queue.push_back(entry_index);

    while let Some(block) = queue.pop_front() {
        let Some(input) = entry[block].clone() else {
            continue;
        };
        let mut frame = input.clone();
        for event in &block_events[block] {
            match event {
                Event::Alloc(dest) => {
                    if let Some(ids) = static_origins.get(dest).cloned() {
                        frame.values.insert(*dest, ids.clone());
                        for id in &ids {
                            frame.ids.insert(*id, LIVE);
                        }
                    }
                }
                Event::Free(value) => {
                    let ids: Vec<u64> =
                        ids_of(&frame, value, &static_origins).into_iter().collect();
                    for id in &ids {
                        if borrowed_param_ids.contains(id) {
                            emit(format!(
                                "function `{}` block {:?}: freeing borrowed box parameter %v{}",
                                function.name, function.blocks[block].id, value.0
                            ));
                        }
                        let current = frame.ids.get(id).copied().unwrap_or(0);
                        if current & MOVED != 0 {
                            emit(format!(
                                "function `{}` block {:?}: cannot free moved box %v{}",
                                function.name, function.blocks[block].id, value.0
                            ));
                        } else if current & FREED != 0 {
                            if current == FREED {
                                emit(format!(
                                    "function `{}` block {:?}: double free of box %v{}",
                                    function.name, function.blocks[block].id, value.0
                                ));
                            } else {
                                emit(format!(
                                    "function `{}` block {:?}: potentially invalid free of box %v{}",
                                    function.name, function.blocks[block].id, value.0
                                ));
                            }
                        }
                        frame.ids.insert(*id, FREED);
                    }
                }
                Event::Use(value) => {
                    let ids: Vec<u64> =
                        ids_of(&frame, value, &static_origins).into_iter().collect();
                    for id in &ids {
                        let current = frame.ids.get(id).copied().unwrap_or(0);
                        if current & FREED != 0 {
                            if current == FREED {
                                emit(format!(
                                    "function `{}` block {:?}: use after box destruction of %v{}",
                                    function.name, function.blocks[block].id, value.0
                                ));
                            } else {
                                emit(format!(
                                    "function `{}` block {:?}: possibly invalid use after box destruction of %v{}",
                                    function.name, function.blocks[block].id, value.0
                                ));
                            }
                        } else if current & MOVED != 0 {
                            emit(format!(
                                "function `{}` block {:?}: use of moved box %v{}",
                                function.name, function.blocks[block].id, value.0
                            ));
                        }
                    }
                }
                Event::Live(value) => {
                    if let Some(ids) = static_origins.get(value).cloned() {
                        frame.values.insert(*value, ids.clone());
                        for id in &ids {
                            frame.ids.insert(*id, LIVE);
                        }
                    }
                }
                Event::CondUse(_value) => {}
                Event::CondFree(value) => {
                    for id in ids_of(&frame, value, &static_origins) {
                        frame.ids.insert(id, FREED);
                    }
                }
                Event::SlotStore { pointer, value } => {
                    let ids = ids_of(&frame, value, &static_origins);
                    if ids.is_empty() {
                        frame.slots.remove(pointer);
                    } else {
                        frame.slots.insert(*pointer, ids);
                    }
                }
                Event::SlotMoveOut { pointer, dest } => {
                    let ids = frame.slots.get(pointer).cloned().unwrap_or_default();
                    if !ids.is_empty() {
                        frame.values.insert(*dest, ids);
                    }
                    frame.slots.remove(pointer);
                }
                Event::SlotLoad { pointer, dest } => {
                    let ids = frame.slots.get(pointer).cloned().unwrap_or_default();
                    if !ids.is_empty() {
                        frame.values.insert(*dest, ids);
                    }
                }
                Event::Call { callee, arguments } => {
                    let summary = summaries.get(callee);
                    for (index, argument) in arguments.iter().enumerate() {
                        let ids: Vec<u64> = ids_of(&frame, argument, &static_origins)
                            .into_iter()
                            .collect();
                        let owned = summary.is_some_and(|s| s.owned.contains(&index));
                        let borrowed = summary.is_some_and(|s| s.borrowed.contains(&index));
                        for id in ids {
                            let current = frame.ids.get(&id).copied().unwrap_or(0);
                            if current & FREED != 0 {
                                emit(format!(
                                    "function `{}` block {:?}: passing freed box %v{} to function `{callee}`",
                                    function.name, function.blocks[block].id, argument.0
                                ));
                            }
                            if owned {
                                frame.ids.insert(id, MOVED | (current & !LIVE));
                            } else if borrowed {
                                frame.ids.insert(id, LIVE);
                            } else if summary.is_none() {
                                frame.ids.insert(id, FREED | LIVE);
                            }
                        }
                    }
                }
            }
        }
        let out = frame;
        let changed = output[block].as_ref() != Some(&out);
        output[block] = Some(out.clone());
        if changed {
            for target in &successors[block] {
                let merged = match &entry[*target] {
                    Some(existing) => merge_frames(existing, &out),
                    None => out.clone(),
                };
                if entry[*target].as_ref() != Some(&merged) {
                    entry[*target] = Some(merged);
                    if !queue.contains(target) {
                        queue.push_back(*target);
                    }
                }
            }
        }
    }
}
