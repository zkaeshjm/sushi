use std::collections::BTreeMap;

use sushi_hir::Type;
use sushi_ir::{
    EnumLayout, FunctionBuilder, Instruction, Module, Terminator, ValueId, variants_for_type,
    verify_module,
};

fn module(builder: FunctionBuilder) -> Module {
    Module {
        functions: vec![builder.finish()],
        structs: BTreeMap::new(),
        enums: BTreeMap::new(),
    }
}

fn errors(module: &Module) -> String {
    verify_module(module).errors.join("\n")
}

#[test]
fn valid_variant_construction_discrimination_and_extraction_verify() {
    let mut builder = FunctionBuilder::new("option_destructure", Type::WholeNumber);
    let seven = builder.const_int(7, Type::WholeNumber);
    let option_ty = Type::Option(Box::new(Type::WholeNumber));
    let some = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: some,
        ty: option_ty.clone(),
        tag: 0,
        fields: vec![seven],
    });
    let tag = builder.fresh_value();
    builder.emit(Instruction::VariantTag {
        dest: tag,
        value: some,
    });
    let payload = builder.fresh_value();
    builder.emit(Instruction::VariantField {
        dest: payload,
        value: some,
        tag: 0,
        index: 0,
        field_ty: Type::WholeNumber,
    });
    let sum = builder.binary(sushi_ir::BinaryOp::Add, payload, tag);
    builder.terminate(Terminator::Return(Some(sum)));
    let verification = verify_module(&module(builder));
    assert!(verification.is_ok(), "{:?}", verification.errors);
}

#[test]
fn named_choice_generic_layout_substitutes_variant_fields() {
    let mut enums = BTreeMap::new();
    enums.insert(
        "main.Pair".to_owned(),
        EnumLayout {
            generics: vec!["Left".to_owned(), "Right".to_owned()],
            variants: vec![
                vec![
                    Type::Parameter("Left".to_owned()),
                    Type::Parameter("Right".to_owned()),
                ],
                Vec::new(),
            ],
        },
    );
    let pair_ty = Type::Named {
        name: "main.Pair".to_owned(),
        arguments: vec![Type::WholeNumber, Type::Text],
    };
    let variants = variants_for_type(&enums, &pair_ty).expect("pair layout");
    assert_eq!(
        variants,
        vec![vec![Type::WholeNumber, Type::Text], Vec::new()]
    );
}

#[test]
fn verifier_rejects_invalid_make_variant_shapes() {
    let mut builder = FunctionBuilder::new("bad_make", Type::Nothing);
    let one = builder.const_int(1, Type::WholeNumber);
    let truth = builder.const_truth(true);
    let non_algebraic = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: non_algebraic,
        ty: Type::WholeNumber,
        tag: 0,
        fields: vec![one],
    });
    let option_ty = Type::Option(Box::new(Type::WholeNumber));
    let invalid_tag = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: invalid_tag,
        ty: option_ty.clone(),
        tag: 2,
        fields: Vec::new(),
    });
    let wrong_count = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: wrong_count,
        ty: option_ty.clone(),
        tag: 0,
        fields: Vec::new(),
    });
    let wrong_type = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: wrong_type,
        ty: option_ty,
        tag: 0,
        fields: vec![truth],
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("non-algebraic type"), "{joined}");
    assert!(joined.contains("invalid variant tag 2"), "{joined}");
    assert!(joined.contains("expects 1 field(s), found 0"), "{joined}");
    assert!(joined.contains("variant field 0 expects"), "{joined}");
}

#[test]
fn verifier_rejects_invalid_discrimination_and_payload_extraction() {
    let mut builder = FunctionBuilder::new("bad_extract", Type::Nothing);
    let one = builder.const_int(1, Type::WholeNumber);
    let option_ty = Type::Option(Box::new(Type::WholeNumber));
    let some = builder.fresh_value();
    builder.emit(Instruction::MakeVariant {
        dest: some,
        ty: option_ty,
        tag: 0,
        fields: vec![one],
    });
    let bad_tag = builder.fresh_value();
    builder.emit(Instruction::VariantTag {
        dest: bad_tag,
        value: one,
    });
    let bad_index = builder.fresh_value();
    builder.emit(Instruction::VariantField {
        dest: bad_index,
        value: some,
        tag: 1,
        index: 0,
        field_ty: Type::WholeNumber,
    });
    let bad_field_type = builder.fresh_value();
    builder.emit(Instruction::VariantField {
        dest: bad_field_type,
        value: some,
        tag: 0,
        index: 0,
        field_ty: Type::Text,
    });
    let non_algebraic = builder.fresh_value();
    builder.emit(Instruction::VariantField {
        dest: non_algebraic,
        value: one,
        tag: 0,
        index: 0,
        field_ty: Type::WholeNumber,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(
        joined.contains("variant tag of non-algebraic value"),
        "{joined}"
    );
    assert!(
        joined.contains("invalid variant payload (1, 0)"),
        "{joined}"
    );
    assert!(
        joined.contains("payload type `whole number` does not match `text`"),
        "{joined}"
    );
    assert!(
        joined.contains("payload extraction from non-algebraic `whole number`"),
        "{joined}"
    );
}

#[test]
fn box_alloc_and_free_verify_and_misuse_is_rejected() {
    let mut builder = FunctionBuilder::new("box_ok", Type::Nothing);
    let seven = builder.const_int(7, Type::WholeNumber);
    let boxed = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: boxed,
        ty: Type::WholeNumber,
        value: seven,
    });
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Return(None));
    let verification = verify_module(&module(builder));
    assert!(verification.is_ok(), "{:?}", verification.errors);
}

#[test]
fn box_verifier_rejects_free_of_non_box() {
    let mut builder = FunctionBuilder::new("free_non_box", Type::Nothing);
    let seven = builder.const_int(7, Type::WholeNumber);
    builder.emit(Instruction::FreeBox { value: seven });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("FreeBox of non-box value"), "{joined}");
}

#[test]
fn box_verifier_rejects_double_free_and_use_after_destruction() {
    let mut builder = FunctionBuilder::new("double_free", Type::Nothing);
    let seven = builder.const_int(7, Type::WholeNumber);
    let boxed = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: boxed,
        ty: Type::WholeNumber,
        value: seven,
    });
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("double free of box"), "{joined}");

    let mut builder = FunctionBuilder::new("use_after_free", Type::WholeNumber);
    let eight = builder.const_int(8, Type::WholeNumber);
    let boxed = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: boxed,
        ty: Type::WholeNumber,
        value: eight,
    });
    builder.emit(Instruction::FreeBox { value: boxed });
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: boxed,
    });
    builder.terminate(Terminator::Return(Some(loaded)));
    let joined = errors(&module(builder));
    assert!(joined.contains("use after box destruction"), "{joined}");
}

#[test]
fn box_verifier_rejects_boxes_of_views() {
    let mut builder = FunctionBuilder::new("box_of_view", Type::Nothing);
    let seven = builder.const_int(7, Type::WholeNumber);
    let boxed = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: boxed,
        ty: Type::Borrowed(Box::new(Type::WholeNumber)),
        value: seven,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("box of view type"), "{joined}");
}

fn alloc_box(builder: &mut FunctionBuilder, inner: Type) -> ValueId {
    let value = builder.const_int(7, inner.clone());
    let dest = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest,
        ty: inner,
        value,
    });
    dest
}

#[test]
fn box_liveness_rejects_use_after_free_on_every_branch() {
    let mut builder = FunctionBuilder::new("both_free", Type::Nothing);
    let boxed = alloc_box(&mut builder, Type::WholeNumber);
    let cond = builder.const_truth(true);
    let then_block = builder.create_block("then");
    let else_block = builder.create_block("else");
    let join = builder.create_block("join");
    builder.terminate(Terminator::Branch {
        condition: cond,
        then_block,
        else_block,
    });
    builder.select_block(then_block);
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Jump(join));
    builder.select_block(else_block);
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Jump(join));
    builder.select_block(join);
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: boxed,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("use after box destruction"), "{joined}");
}

#[test]
fn box_liveness_rejects_potentially_invalid_use_after_one_branch_free() {
    let mut builder = FunctionBuilder::new("one_free", Type::Nothing);
    let boxed = alloc_box(&mut builder, Type::WholeNumber);
    let cond = builder.const_truth(true);
    let then_block = builder.create_block("then");
    let else_block = builder.create_block("else");
    let join = builder.create_block("join");
    builder.terminate(Terminator::Branch {
        condition: cond,
        then_block,
        else_block,
    });
    builder.select_block(then_block);
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Jump(join));
    builder.select_block(else_block);
    builder.terminate(Terminator::Jump(join));
    builder.select_block(join);
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: boxed,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(
        joined.contains("possibly invalid use after box destruction"),
        "{joined}"
    );
}

#[test]
fn box_liveness_rejects_loop_that_frees_a_box_twice() {
    let mut builder = FunctionBuilder::new("loop_free", Type::Nothing);
    let boxed = alloc_box(&mut builder, Type::WholeNumber);
    let condition = builder.create_block("cond");
    builder.terminate(Terminator::Jump(condition));
    builder.select_block(condition);
    let cond = builder.const_truth(true);
    let body = builder.create_block("body");
    let exit = builder.create_block("exit");
    builder.terminate(Terminator::Branch {
        condition: cond,
        then_block: body,
        else_block: exit,
    });
    builder.select_block(body);
    builder.emit(Instruction::FreeBox { value: boxed });
    builder.terminate(Terminator::Jump(condition));
    builder.select_block(exit);
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("potentially invalid free"), "{joined}");
}

#[test]
fn box_liveness_tracks_copy_aliases_after_original_free() {
    let mut builder = FunctionBuilder::new("alias_free", Type::Nothing);
    let boxed = alloc_box(&mut builder, Type::WholeNumber);
    let alias = builder.fresh_value();
    builder.emit(Instruction::Copy {
        dest: alias,
        source: boxed,
    });
    builder.emit(Instruction::FreeBox { value: boxed });
    let loaded = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: loaded,
        pointer: alias,
    });
    builder.terminate(Terminator::Return(None));
    let joined = errors(&module(builder));
    assert!(joined.contains("use after box destruction"), "{joined}");
}

#[test]
fn box_liveness_accepts_nested_boxes_and_early_returns() {
    let mut builder = FunctionBuilder::new("nested_ok", Type::Nothing);
    let inner = alloc_box(&mut builder, Type::WholeNumber);
    let outer = builder.fresh_value();
    builder.emit(Instruction::AllocBox {
        dest: outer,
        ty: Type::Boxed(Box::new(Type::WholeNumber)),
        value: inner,
    });
    let inner_copy = builder.fresh_value();
    builder.emit(Instruction::Load {
        dest: inner_copy,
        pointer: outer,
    });
    builder.emit(Instruction::FreeBox { value: outer });
    builder.emit(Instruction::FreeBox { value: inner_copy });
    builder.terminate(Terminator::Return(None));
    let verification = verify_module(&module(builder));
    assert!(verification.is_ok(), "{:?}", verification.errors);
}
