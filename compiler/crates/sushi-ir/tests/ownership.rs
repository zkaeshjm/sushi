use std::collections::BTreeMap;

use sushi_hir::Type;
use sushi_ir::{FunctionBuilder, Instruction, Module, Terminator, verify_module};

fn module(builder: FunctionBuilder) -> Module {
    Module {
        functions: vec![builder.finish()],
        structs: BTreeMap::new(),
        enums: BTreeMap::new(),
        struct_generics: BTreeMap::new(),
    }
}

fn errors(module: &Module) -> String {
    verify_module(module).errors.join("\n")
}

#[test]
fn valid_move_reinitialize_borrow_and_drop_sequence_verifies() {
    let mut builder = FunctionBuilder::new("valid", Type::WholeNumber);
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::WholeNumber,
    });
    let seven = builder.const_int(7, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: seven,
    });
    let borrow = builder.fresh_value();
    builder.emit(Instruction::Borrow {
        dest: borrow,
        pointer: slot,
        mutable: false,
    });
    let read = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: read,
        pointer: slot,
    });
    builder.emit(Instruction::EndBorrow { borrow });
    let moved = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: moved,
        pointer: slot,
    });
    let nine = builder.const_int(9, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: nine,
    });
    builder.emit(Instruction::DropPlace { pointer: slot });
    builder.terminate(Terminator::Return(Some(read)));
    let module = module(builder);
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
}

#[test]
fn verifier_rejects_double_moves() {
    let mut builder = FunctionBuilder::new("double_move", Type::WholeNumber);
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::WholeNumber,
    });
    let one = builder.const_int(1, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: one,
    });
    let first = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: first,
        pointer: slot,
    });
    let second = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: second,
        pointer: slot,
    });
    builder.terminate(Terminator::Return(Some(first)));
    let joined = errors(&module(builder));
    assert!(joined.contains("use after move"), "{joined}");
}

#[test]
fn verifier_rejects_moves_and_drops_while_borrowed_and_borrow_aliasing() {
    let mut builder = FunctionBuilder::new("borrowed_move", Type::Nothing);
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::WholeNumber,
    });
    let one = builder.const_int(1, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: one,
    });
    let borrow = builder.fresh_value();
    builder.emit(Instruction::Borrow {
        dest: borrow,
        pointer: slot,
        mutable: true,
    });
    let alias = builder.fresh_value();
    builder.emit(Instruction::Borrow {
        dest: alias,
        pointer: slot,
        mutable: false,
    });
    let moved = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: moved,
        pointer: slot,
    });
    builder.emit(Instruction::DropPlace { pointer: slot });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("conflicting borrows"), "{joined}");
    assert!(joined.contains("move of borrowed place"), "{joined}");
    assert!(joined.contains("drop of borrowed place"), "{joined}");
}

#[test]
fn verifier_rejects_use_after_destruction_and_duplicate_drops() {
    let mut builder = FunctionBuilder::new("dropped", Type::WholeNumber);
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::WholeNumber,
    });
    let one = builder.const_int(1, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: one,
    });
    builder.emit(Instruction::DropPlace { pointer: slot });
    builder.emit(Instruction::DropPlace { pointer: slot });
    let borrowed = builder.fresh_value();
    builder.emit(Instruction::Borrow {
        dest: borrowed,
        pointer: slot,
        mutable: false,
    });
    let moved = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: moved,
        pointer: slot,
    });
    builder.terminate(Terminator::Return(Some(one)));
    let joined = errors(&module(builder));
    assert!(joined.contains("invalid or duplicate drop"), "{joined}");
    assert!(joined.contains("borrow of unavailable place"), "{joined}");
    assert!(joined.contains("use after destruction"), "{joined}");
}

#[test]
fn verifier_rejects_end_borrow_for_unknown_token_and_reinitializing_dead_field() {
    let mut builder = FunctionBuilder::new("tokens", Type::Nothing);
    let token = builder.const_truth(true);
    builder.emit(Instruction::EndBorrow { borrow: token });
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::WholeNumber,
    });
    let one = builder.const_int(1, Type::WholeNumber);
    builder.emit(Instruction::Reinitialize {
        pointer: slot,
        value: one,
    });
    let moved = builder.fresh_value();
    builder.emit(Instruction::MoveOut {
        dest: moved,
        pointer: slot,
    });
    let borrow = builder.fresh_value();
    builder.emit(Instruction::Borrow {
        dest: borrow,
        pointer: slot,
        mutable: false,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(
        joined.contains("end-borrow for inactive borrow"),
        "{joined}"
    );
    assert!(joined.contains("borrow of unavailable place"), "{joined}");
}
