use sushi_hir::Type;
use sushi_ir::{
    BinaryOp, FunctionBuilder, Instruction, Module, Terminator, UnaryOp, verify_module,
};
use sushi_opt::{OptStats, optimize_module};

#[test]
fn folds_integer_and_truth_constants_and_eliminates_dead_code() {
    let mut builder = FunctionBuilder::new("folded", Type::WholeNumber);
    let two = builder.const_int(2, Type::WholeNumber);
    let three = builder.const_int(3, Type::WholeNumber);
    let five = builder.binary(BinaryOp::Add, two, three);
    let truth = builder.const_truth(true);
    let _negated = {
        let dest = builder.fresh_value();
        builder.emit(Instruction::Unary {
            dest,
            op: UnaryOp::Not,
            operand: truth,
        });
        dest
    };
    let unused = builder.const_int(99, Type::WholeNumber);
    let _ = unused;
    builder.terminate(Terminator::Return(Some(five)));
    let mut module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let stats = optimize_module(&mut module);
    assert!(stats.folded >= 2, "{stats:?}");
    assert!(stats.removed >= 3, "{stats:?}");
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
    let function = &module.functions[0];
    let instructions = &function.blocks[0].instructions;
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::ConstInt { value: 5, .. })),
        "{instructions:?}"
    );
    assert!(
        !instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::Binary { .. }))
    );
    assert!(
        !instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::Unary { .. }))
    );
    assert!(instructions.iter().all(|instruction| !matches!(
        instruction,
        Instruction::ConstInt {
            value: 2 | 3 | 99,
            ..
        }
    )));
}

#[test]
fn folding_respects_wrapping_widths_and_defined_shifts() {
    let mut builder = FunctionBuilder::new("shift", Type::SmallWholeNumber);
    let one = builder.const_int(1, Type::SmallWholeNumber);
    let count = builder.const_int(32, Type::SmallWholeNumber);
    let shifted = builder.binary(BinaryOp::ShiftLeft, one, count);
    let byte_value = builder.const_int(250, Type::Byte);
    let ten = builder.const_int(10, Type::Byte);
    let wrapped = builder.binary(BinaryOp::Add, byte_value, ten);
    let total = builder.binary(BinaryOp::Add, shifted, wrapped);
    builder.terminate(Terminator::Return(Some(total)));
    let mut module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let stats: OptStats = optimize_module(&mut module);
    assert!(stats.folded >= 3, "{stats:?}");
    let instructions = &module.functions[0].blocks[0].instructions;
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::ConstInt { value: 4, .. })),
        "{instructions:?}"
    );
    assert!(verify_module(&module).is_ok());
}

#[test]
fn dead_code_elimination_preserves_side_effecting_instructions() {
    let mut builder = FunctionBuilder::new("side_effects", Type::Nothing);
    let text = builder.const_text("hello");
    let slot = builder.fresh_value();
    builder.emit(Instruction::Alloca {
        dest: slot,
        ty: Type::Text,
    });
    builder.emit(Instruction::Store {
        pointer: slot,
        value: text,
    });
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: slot,
    });
    let dead = builder.fresh_value();
    builder.emit(Instruction::Copy {
        dest: dead,
        source: loaded,
    });
    builder.emit(Instruction::Call {
        dest: None,
        callee: "sushi_show_text".to_owned(),
        arguments: vec![loaded],
        result: Type::Nothing,
    });
    builder.terminate(Terminator::Return(None));
    let mut module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    let stats = optimize_module(&mut module);
    assert!(stats.removed >= 1);
    let instructions = &module.functions[0].blocks[0].instructions;
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::Store { .. }))
    );
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::Call { .. }))
    );
    assert!(
        !instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::Copy { .. }))
    );
    assert!(verify_module(&module).is_ok());
}

#[test]
fn optimization_preserves_box_alloc_and_free_with_valid_verification() {
    let mut builder = FunctionBuilder::new("box_flow", Type::Nothing);
    let seven = builder.const_int(7, Type::WholeNumber);
    let boxed = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: boxed,
        ty: Type::WholeNumber,
        value: seven,
    });
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: boxed,
    });
    builder.emit(Instruction::Call {
        dest: None,
        callee: "sushi_show_whole".to_owned(),
        arguments: vec![loaded],
        result: Type::Nothing,
    });
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Return(None));
    let mut module = Module {
        functions: vec![builder.finish()],
        structs: std::collections::BTreeMap::new(),
        enums: std::collections::BTreeMap::new(),
        struct_generics: std::collections::BTreeMap::new(),
    };
    assert!(verify_module(&module).is_ok());
    let stats = optimize_module(&mut module);
    let _ = stats;
    let instructions = &module.functions[0].blocks[0].instructions;
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::AllocBox { .. })),
        "{instructions:?}"
    );
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::FreeBox { .. })),
        "{instructions:?}"
    );
    assert!(
        verify_module(&module).is_ok(),
        "{:?}",
        verify_module(&module).errors
    );
}
