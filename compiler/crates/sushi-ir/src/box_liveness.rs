//! Path-sensitive box liveness and pointer-provenance verification.
//!
//! A forward data-flow fixpoint over the SIR CFG tracks, for every box-pointer
//! value, the abstract state of its originating allocation:
//!
//! ```text
//! Uninit = 0
//! Live   = LIVE
//! Freed  = FREED
//! Moved  = MOVED
//! MaybeFreed = LIVE | FREED   (freed on at least one incoming path)
//! ```
//!
//! Joins are bitwise unions (monotone, finite, so the worklist converges without
//! an iteration limit). Uses through a box pointer or a derived pointer require
//! the originating allocation to be live on every path; frees require it not to
//! be already freed or moved on any path.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sushi_hir::Type;

use crate::{BlockId, Function, Instruction, Terminator, ValueId, block_order};

const LIVE: u8 = 1;
const FREED: u8 = 2;
const MOVED: u8 = 4;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Event {
    /// A new allocation, origin = value.
    Alloc(ValueId),
    /// Free an allocation.
    Free(ValueId),
    /// Free guarded by a runtime drop flag (drop-glue block): treated as
    /// conditional, never a definite error, because the flag is cleared when
    /// the value is moved.
    CondFree(ValueId),
    /// Use guarded by a runtime drop flag (drop-glue block): treated as
    /// conditional, never a definite error.
    CondUse(ValueId),
    /// Use/dereference of a box value (load-through-box, call argument,
    /// return value, stored value, variant payload, etc).
    Use(ValueId),
    /// A new live owner produced by MoveOut/VariantField/Load of a box field.
    Live(ValueId),
    /// Ownership transferred to a callee on an owned box argument.
    Moved(ValueId),
}

fn is_box(ty: &Type) -> bool {
    matches!(ty, Type::Boxed(_))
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
                _ => {}
            }
        }
    }
    types
}

fn build_origins(
    function: &Function,
    types: &BTreeMap<ValueId, Type>,
) -> BTreeMap<ValueId, ValueId> {
    let mut origins: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    for (value, ty) in types {
        if is_box(ty) {
            origins.insert(*value, *value);
        }
    }
    // Slots of box type remember which allocation was stored in them, so loads
    // and moves out of a slot share that allocation's provenance.
    let mut slot_origin: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    for block_index in block_order(function) {
        let block = &function.blocks[block_index];
        for instruction in &block.instructions {
            match instruction {
                Instruction::Copy { dest, source } => {
                    if is_box(&types[dest]) && is_box(&types[source]) {
                        origins.insert(*dest, origins.get(source).copied().unwrap_or(*source));
                    }
                }
                Instruction::Reinitialize { pointer, value }
                | Instruction::Store { pointer, value } => {
                    if types.get(value).is_some_and(is_box) {
                        slot_origin.insert(*pointer, origins[value]);
                    }
                }
                Instruction::MoveOut { dest, pointer } => {
                    if types.get(dest).is_some_and(is_box) {
                        if let Some(origin) = slot_origin.get(pointer).copied() {
                            origins.insert(*dest, origin);
                        }
                    }
                }
                Instruction::Load { dest, pointer } => {
                    // Loading a box slot yields the stored allocation's
                    // provenance (per-iteration reinitialization is handled by
                    // the Alloc event at the top of each iteration).
                    let slot_box = matches!(
                        types.get(pointer),
                        Some(Type::RawPointer(inner)) if is_box(inner)
                    );
                    if slot_box && types.get(dest).is_some_and(is_box) {
                        if let Some(origin) = slot_origin.get(pointer).copied() {
                            origins.insert(*dest, origin);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    origins
}

fn events_for(instruction: &Instruction, types: &BTreeMap<ValueId, Type>) -> Vec<Event> {
    let mut events = Vec::new();
    match instruction {
        Instruction::AllocBox { dest, .. } => events.push(Event::Alloc(*dest)),
        Instruction::FreeBox { value } => {
            if types.get(value).is_some_and(is_box) {
                events.push(Event::Free(*value));
            }
        }
        Instruction::Load { dest, pointer } => {
            if let Some(ty) = types.get(pointer) {
                if is_box(ty) {
                    events.push(Event::Use(*pointer));
                    if types.get(dest).is_some_and(is_box) {
                        // Nested box dereference yields a new live owner.
                        events.push(Event::Live(*dest));
                    }
                }
            }
        }
        Instruction::Call { arguments, .. } => {
            for argument in arguments {
                if types.get(argument).is_some_and(is_box) {
                    events.push(Event::Use(*argument));
                    events.push(Event::Moved(*argument));
                }
            }
        }
        Instruction::MoveOut { dest, .. } => {
            if types.get(dest).is_some_and(is_box) {
                events.push(Event::Live(*dest));
            }
        }
        Instruction::VariantField { dest, field_ty, .. } => {
            if is_box(field_ty) {
                events.push(Event::Live(*dest));
            }
        }
        Instruction::Store { value, .. } | Instruction::Reinitialize { value, .. } => {
            if types.get(value).is_some_and(is_box) {
                events.push(Event::Use(*value));
            }
        }
        Instruction::MakeVariant { fields, .. } => {
            for field in fields {
                if types.get(field).is_some_and(is_box) {
                    events.push(Event::Use(*field));
                }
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

fn terminator_uses(
    function: &Function,
    block: usize,
    types: &BTreeMap<ValueId, Type>,
) -> Vec<Event> {
    match &function.blocks[block].terminator {
        Terminator::Return(Some(value)) if types.get(value).is_some_and(is_box) => {
            vec![Event::Use(*value)]
        }
        _ => Vec::new(),
    }
}

pub(crate) fn verify(function: &Function, errors: &mut Vec<String>) {
    let types = build_types(function);
    let origins = build_origins(function, &types);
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
    // Flag loads (truth-typed loads) feed drop-glue guard branches; blocks
    // entered only through such branches run guarded cleanup.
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
        events.extend(terminator_uses(function, index, &types));
        block_events.push(events);
    }
    let mut entry = vec![None::<BTreeMap<ValueId, u8>>; count];
    let mut output = vec![None::<BTreeMap<ValueId, u8>>; count];
    let mut incoming: BTreeMap<ValueId, u8> = BTreeMap::new();
    for (value, ty) in &function.parameters {
        if is_box(ty) {
            incoming.insert(origins[value], LIVE);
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
        let mut state = input.clone();
        for event in &block_events[block] {
            match event {
                Event::Alloc(dest) => {
                    let origin = origins[dest];
                    state.insert(origin, LIVE);
                }
                Event::Free(value) => {
                    let origin = origins[value];
                    let current = state.get(&origin).copied().unwrap_or(0);
                    if current & MOVED != 0 {
                        emit(format!(
                            "function `{}` block {:?}: cannot free moved box %v{} (origin %v{})",
                            function.name, function.blocks[block].id, value.0, origin.0
                        ));
                    } else if current & FREED != 0 {
                        if current == FREED {
                            emit(format!(
                                "function `{}` block {:?}: double free of box %v{} (originates from %v{})",
                                function.name, function.blocks[block].id, value.0, origin.0
                            ));
                        } else {
                            emit(format!(
                                "function `{}` block {:?}: potentially invalid free of box %v{} (freed on another path, origin %v{})",
                                function.name, function.blocks[block].id, value.0, origin.0
                            ));
                        }
                    }
                    state.insert(origin, FREED);
                }
                Event::CondUse(_value) => {
                    // Guarded by a runtime drop flag; the flag is false exactly
                    // when the box was moved, so this deref is safe.
                }
                Event::CondFree(value) => {
                    let origin = origins[value];
                    // Guarded by a runtime drop flag; never a definite error.
                    state.insert(origin, FREED);
                }
                Event::Use(value) => {
                    let origin = origins[value];
                    let current = state.get(&origin).copied().unwrap_or(0);
                    if current & FREED != 0 {
                        if current == FREED {
                            emit(format!(
                                "function `{}` block {:?}: use after box destruction (definite) of %v{} (originates from %v{})",
                                function.name, function.blocks[block].id, value.0, origin.0
                            ));
                        } else {
                            emit(format!(
                                "function `{}` block {:?}: possibly invalid use after box destruction of %v{} (freed on another path, origin %v{})",
                                function.name, function.blocks[block].id, value.0, origin.0
                            ));
                        }
                    } else if current & MOVED != 0 {
                        emit(format!(
                            "function `{}` block {:?}: use of moved box %v{} (ownership transferred, origin %v{})",
                            function.name, function.blocks[block].id, value.0, origin.0
                        ));
                    }
                }
                Event::Live(value) => {
                    let origin = origins[value];
                    state.insert(origin, LIVE);
                }
                Event::Moved(value) => {
                    let origin = origins[value];
                    let current = state.get(&origin).copied().unwrap_or(0);
                    if current & FREED != 0 {
                        emit(format!(
                            "function `{}` block {:?}: passing freed box %v{} to a call (origin %v{})",
                            function.name, function.blocks[block].id, value.0, origin.0
                        ));
                    }
                    state.insert(origin, MOVED | (current & !LIVE));
                }
            }
        }
        let out = state;
        let changed = output[block].as_ref() != Some(&out);
        output[block] = Some(out.clone());
        if changed {
            for target in &successors[block] {
                let merged = match &entry[*target] {
                    Some(existing) => {
                        let mut next = existing.clone();
                        for (key, value) in &out {
                            let other = next.get(key).copied().unwrap_or(0);
                            next.insert(*key, other | *value);
                        }
                        next
                    }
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
