use sushi_hir::Type;
use sushi_ir::{
    BinaryOp, BlockId, FunctionBuilder, Instruction, Module, Terminator, verify_module,
};

#[test]
fn valid_ssa_module_verifies() {
    let mut builder = FunctionBuilder::new("add", Type::WholeNumber);
    let a = builder.parameter(Type::WholeNumber);
    let b = builder.parameter(Type::WholeNumber);
    let sum = builder.binary(BinaryOp::Add, a, b);
    builder.terminate(Terminator::Return(Some(sum)));
    let module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
}

#[test]
fn branch_blocks_and_types_verify() {
    let mut builder = FunctionBuilder::new("sign", Type::WholeNumber);
    let value = builder.parameter(Type::WholeNumber);
    let zero = builder.const_int(0, Type::WholeNumber);
    let is_zero = builder.binary(BinaryOp::Equal, value, zero);
    let then_block = builder.block("then");
    builder.terminate(Terminator::Branch {
        condition: is_zero,
        then_block,
        else_block: BlockId(0),
    });
    builder.select_block(then_block);
    builder.terminate(Terminator::Return(Some(zero)));
    let module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
}

#[test]
fn verifier_rejects_misuse_duplicate_definitions_and_bad_terminators() {
    let mut builder = FunctionBuilder::new("bad", Type::WholeNumber);
    let a = builder.parameter(Type::WholeNumber);
    let b = builder.parameter(Type::Text);
    let _ = builder.binary(BinaryOp::Add, a, b);
    builder.emit(Instruction::ConstTruth {
        dest: a,
        value: true,
    });
    builder.terminate(Terminator::Jump(BlockId(9)));
    let module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let verification = verify_module(&module);
    assert!(!verification.is_ok());
    let joined = verification.errors.join("\n");
    assert!(joined.contains("invalid operand types"), "{joined}");
    assert!(joined.contains("duplicate definition"), "{joined}");
    assert!(joined.contains("unknown block"), "{joined}");
}

#[test]
fn verifier_rejects_use_before_definition_and_wrong_return_type() {
    let mut builder = FunctionBuilder::new("bad_return", Type::WholeNumber);
    let missing = sushi_ir::ValueId(99);
    builder.binary(BinaryOp::Add, missing, missing);
    let truth = builder.const_truth(true);
    builder.terminate(Terminator::Return(Some(truth)));
    let module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let verification = verify_module(&module);
    let joined = verification.errors.join("\n");
    assert!(joined.contains("before definition"), "{joined}");
    assert!(joined.contains("does not match"), "{joined}");
}

#[test]
fn verifier_rejects_malformed_collection_operands_and_types() {
    let mut builder = FunctionBuilder::new("bad_collections", Type::Nothing);
    let whole_capacity = builder.const_int(4, Type::WholeNumber);
    let list = builder.fresh_value();
    builder.emit(Instruction::ListWithCapacity {
        dest: list,
        capacity: whole_capacity,
        element: Type::WholeNumber,
    });
    let map = builder.fresh_value();
    builder.emit(Instruction::MapNew {
        dest: map,
        key: Type::Text,
        value: Type::WholeNumber,
    });
    let length = builder.fresh_value();
    builder.emit(Instruction::MapLen {
        dest: length,
        map,
        key: Type::WholeNumber,
        value: Type::WholeNumber,
    });
    builder.terminate(Terminator::Return(None));
    let module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let joined = verify_module(&module).errors.join("\n");
    assert!(joined.contains("list initial capacity"), "{joined}");
    assert!(joined.contains("map operand expects"), "{joined}");
}
