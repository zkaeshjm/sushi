use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sushi_hir::Type;
use sushi_ir::{
    ClosureCaptureOperation, ClosureCaptureSource, ClosureDefinition, ClosureEnvironment,
    ClosureEnvironmentField, ClosureEnvironmentLayout, ClosureInitializationPlan,
    ClosureInitializationSource, ClosureInitializationStep, ClosureOwnershipState,
    ClosureStoragePolicy, FunctionBuilder, FunctionSignature, Instruction, Module, Terminator,
    verify_module,
};
use sushi_llvm::{emit_module, mangle_symbol};
use sushi_source::{FileId, Span};
use sushi_syntax::ast::NodeId;
use sushi_types::{CaptureOwnership, ClosureId, VariableId};

fn test_span() -> Span {
    Span::new(FileId::from_raw(0), 0, 1)
}

fn field(
    index: usize,
    variable: u32,
    name: &str,
    ty: Type,
    ownership: CaptureOwnership,
    size: u64,
    align: u64,
) -> ClosureEnvironmentField {
    ClosureEnvironmentField {
        field_index: index,
        variable: VariableId(NodeId::from_raw(variable)),
        name: name.to_owned(),
        ty,
        ownership,
        span: test_span(),
        offset: 0,
        size,
        align,
        requires_initialization: true,
    }
}

fn make_env(
    id: &str,
    closure_id: u32,
    fields: Vec<ClosureEnvironmentField>,
    storage_policy: ClosureStoragePolicy,
) -> ClosureEnvironment {
    let mut offset = 0u64;
    let mut align = 1u64;
    let mut laid_out = Vec::new();
    for (index, mut entry) in fields.into_iter().enumerate() {
        entry.field_index = index;
        align = align.max(entry.align);
        let remainder = offset % entry.align;
        if remainder != 0 {
            offset += entry.align - remainder;
        }
        entry.offset = offset;
        offset += entry.size;
        laid_out.push(entry);
    }
    let remainder = offset % align;
    let size = if remainder == 0 {
        offset
    } else {
        offset + (align - remainder)
    };
    let steps = laid_out
        .iter()
        .enumerate()
        .map(|(order, entry)| {
            let (operation, source_after) = match entry.ownership {
                CaptureOwnership::Copy => (
                    ClosureCaptureOperation::Copy,
                    ClosureOwnershipState::Initialized,
                ),
                CaptureOwnership::Owned => {
                    (ClosureCaptureOperation::Move, ClosureOwnershipState::Moved)
                }
            };
            ClosureInitializationStep {
                order,
                field_index: entry.field_index,
                field_name: entry.name.clone(),
                field_type: entry.ty.clone(),
                operation,
                source: ClosureInitializationSource::Binding {
                    variable: entry.variable,
                    name: entry.name.clone(),
                    span: test_span(),
                },
                source_state_before: ClosureOwnershipState::Initialized,
                source_state_after: source_after,
                field_state_before: ClosureOwnershipState::Uninitialized,
                field_state_after: ClosureOwnershipState::Initialized,
                span: test_span(),
            }
        })
        .collect();
    let count = laid_out.len();
    ClosureEnvironment {
        environment_id: id.to_owned(),
        closure_id: ClosureId(NodeId::from_raw(closure_id)),
        enclosing_symbol: "main".to_owned(),
        generic_instance: None,
        fields: laid_out,
        layout: ClosureEnvironmentLayout {
            target: "x86_64-linux-gnu (System V)".to_owned(),
            size,
            align,
        },
        storage_policy,
        parent_closure: None,
        parent_environment: None,
        nested_environments: Vec::new(),
        initialization: ClosureInitializationPlan {
            environment_id: id.to_owned(),
            steps,
            initial_field_states: vec![ClosureOwnershipState::Uninitialized; count],
            final_field_states: vec![ClosureOwnershipState::Initialized; count],
            prefix_only: true,
        },
    }
}

fn drop_helper(
    environment_id: &str,
    field_index: usize,
    ty: Type,
    marker: i64,
) -> sushi_ir::Function {
    let name = format!("__sushi_closure_env_drop_{environment_id}_{field_index}");
    let mut builder = FunctionBuilder::new(name, Type::Nothing);
    let _parameter = builder.parameter(ty);
    let marker_value = builder.const_int(marker, Type::WholeNumber);
    builder.emit(Instruction::Call {
        dest: None,
        callee: "sushi_show_whole".to_owned(),
        arguments: vec![marker_value],
        result: Type::Nothing,
    });
    builder.terminate(Terminator::Return(None));
    builder.finish()
}

fn closure_body(
    definition_id: &str,
    environment_id: &str,
    closure_id: u32,
    body_symbol: &str,
    signature: FunctionSignature,
) -> (ClosureDefinition, sushi_ir::Function) {
    let definition = ClosureDefinition {
        definition_id: definition_id.to_owned(),
        environment_id: environment_id.to_owned(),
        source_closure_id: ClosureId(NodeId::from_raw(closure_id)),
        enclosing_symbol: "main".to_owned(),
        signature: signature.clone(),
        body_symbol: body_symbol.to_owned(),
        generic_instance: None,
    };
    let mut body = FunctionBuilder::new(body_symbol, signature.result.clone());
    let _environment = body.closure_environment_parameter(definition_id, environment_id);
    if signature.result == Type::Nothing {
        body.terminate(Terminator::Return(None));
    } else {
        let result = body.fresh_value();
        body.terminate(Terminator::Return(Some(result)));
    }
    (definition, body.finish())
}

fn helper_call_symbol(environment_id: &str, field_index: usize) -> String {
    mangle_symbol(&format!(
        "__sushi_closure_env_drop_{environment_id}_{field_index}"
    ))
}

fn call_void_position(ir: &str, symbol: &str) -> usize {
    let needle = format!("  call void @{symbol}(");
    ir.find(&needle)
        .unwrap_or_else(|| panic!("missing call to {symbol}:\n{ir}"))
}

#[test]
fn multiple_owned_fields_cleanup_is_reverse_order_then_heap_free() {
    let environment_id = "env_multi";
    let environment = make_env(
        environment_id,
        400,
        vec![
            field(
                0,
                1,
                "first",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
            field(
                1,
                2,
                "second",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
            field(
                2,
                3,
                "third",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
        ],
        ClosureStoragePolicy::Heap,
    );
    let mut main = FunctionBuilder::new("multi_main", Type::Nothing);
    let first = main.const_int(10, Type::WholeNumber);
    let second = main.const_int(20, Type::WholeNumber);
    let third = main.const_int(30, Type::WholeNumber);
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    for (field_index, value) in [first, second, third].into_iter().enumerate() {
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: field_index as u32,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(value),
        });
    }
    main.emit(Instruction::ClosureEnvironmentFinish { environment: env });
    main.emit(Instruction::ClosureEnvironmentDrop { environment: env });
    main.terminate(Terminator::Return(None));

    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let module = Module {
        functions: vec![
            main.finish(),
            drop_helper(environment_id, 0, Type::WholeNumber, 1),
            drop_helper(environment_id, 1, Type::WholeNumber, 2),
            drop_helper(environment_id, 2, Type::WholeNumber, 3),
        ],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let ir = emit_module(&module, None).expect("LLVM emission succeeds");
    assert!(ir.contains("= type { i64, i64, i64 }"), "{ir}");
    let first_call = call_void_position(&ir, &helper_call_symbol(environment_id, 0));
    let second_call = call_void_position(&ir, &helper_call_symbol(environment_id, 1));
    let third_call = call_void_position(&ir, &helper_call_symbol(environment_id, 2));
    assert!(
        third_call < second_call && second_call < first_call,
        "reverse-order cleanup expected:\n{ir}"
    );
    let free = ir
        .find("  call void @sushi_free_box(ptr %v")
        .unwrap_or_else(|| panic!("missing heap free:\n{ir}"));
    assert!(
        first_call < free,
        "heap storage must be freed after all field cleanup:\n{ir}"
    );
    assert_eq!(ir.matches("call void @sushi_free_box(ptr %v").count(), 1);
    for field_index in 0..3 {
        assert_eq!(
            ir.matches(&format!(
                "  call void @{}(",
                helper_call_symbol(environment_id, field_index)
            ))
            .count(),
            1,
            "each field cleanup must run exactly once:\n{ir}"
        );
    }
}

#[test]
fn closure_drop_place_cleans_fields_before_freeing_heap_environment() {
    let environment_id = "env_slot";
    let environment = make_env(
        environment_id,
        410,
        vec![field(
            0,
            1,
            "value",
            Type::WholeNumber,
            CaptureOwnership::Owned,
            8,
            8,
        )],
        ClosureStoragePolicy::Heap,
    );
    let signature = FunctionSignature {
        parameters: Vec::new(),
        result: Type::Nothing,
    };
    let (definition, body) = closure_body(
        "closure::env_slot",
        environment_id,
        410,
        "__sushi_closure_body__env_slot",
        signature,
    );
    let mut main = FunctionBuilder::new("slot_main", Type::Nothing);
    let value = main.const_int(5, Type::WholeNumber);
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentInitializeField {
        environment: env,
        field_index: 0,
        operation: ClosureCaptureOperation::Move,
        source: ClosureCaptureSource::Value(value),
    });
    main.emit(Instruction::ClosureEnvironmentFinish { environment: env });
    let closure = main.fresh_value();
    main.emit(Instruction::ClosureConstruct {
        dest: closure,
        definition: "closure::env_slot".to_owned(),
        environment: env,
    });
    let slot = main.fresh_value();
    main.emit(Instruction::ClosureAlloca {
        dest: slot,
        definition: "closure::env_slot".to_owned(),
    });
    main.emit(Instruction::ClosureStore {
        pointer: slot,
        value: closure,
    });
    main.emit(Instruction::ClosureDropPlace { pointer: slot });
    main.terminate(Terminator::Return(None));

    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let mut definitions = BTreeMap::new();
    definitions.insert(definition.definition_id.clone(), definition);
    let module = Module {
        functions: vec![
            main.finish(),
            body,
            drop_helper(environment_id, 0, Type::WholeNumber, 9),
        ],
        closure_environments: environments,
        closure_definitions: definitions,
        ..Module::default()
    };
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
    let ir = emit_module(&module, None).expect("LLVM emission succeeds");
    let cleanup = call_void_position(&ir, &helper_call_symbol(environment_id, 0));
    let free = ir
        .find("  call void @sushi_free_box(ptr %v")
        .unwrap_or_else(|| panic!("missing heap free:\n{ir}"));
    assert!(cleanup < free, "cleanup must precede free:\n{ir}");
}

#[test]
fn closure_backed_function_value_drop_cleans_fields_before_freeing_heap_environment() {
    let environment_id = "env_function_value";
    let environment = make_env(
        environment_id,
        415,
        vec![field(
            0,
            1,
            "value",
            Type::WholeNumber,
            CaptureOwnership::Owned,
            8,
            8,
        )],
        ClosureStoragePolicy::Heap,
    );
    let signature = FunctionSignature {
        parameters: Vec::new(),
        result: Type::Nothing,
    };
    let (definition, body) = closure_body(
        "closure::env_function_value",
        environment_id,
        415,
        "__sushi_closure_body__env_function_value",
        signature,
    );
    let mut main = FunctionBuilder::new("function_value_main", Type::Nothing);
    let value = main.const_int(5, Type::WholeNumber);
    let environment_value = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: environment_value,
        environment: environment_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentInitializeField {
        environment: environment_value,
        field_index: 0,
        operation: ClosureCaptureOperation::Move,
        source: ClosureCaptureSource::Value(value),
    });
    main.emit(Instruction::ClosureEnvironmentFinish {
        environment: environment_value,
    });
    let closure = main.fresh_value();
    main.emit(Instruction::ClosureConstruct {
        dest: closure,
        definition: definition.definition_id.clone(),
        environment: environment_value,
    });
    let function_value = main.fresh_value();
    main.emit(Instruction::FunctionValueFromClosure {
        dest: function_value,
        closure,
    });
    main.emit(Instruction::FunctionValueDrop {
        value: function_value,
    });
    main.terminate(Terminator::Return(None));

    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let mut definitions = BTreeMap::new();
    definitions.insert(definition.definition_id.clone(), definition);
    let module = Module {
        functions: vec![
            main.finish(),
            body,
            drop_helper(environment_id, 0, Type::WholeNumber, 15),
        ],
        closure_environments: environments,
        closure_definitions: definitions,
        ..Module::default()
    };
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
    let ir = emit_module(&module, None).expect("LLVM emission succeeds");
    let cleanup = call_void_position(&ir, &helper_call_symbol(environment_id, 0));
    let free = ir
        .find("  call void @sushi_free_box(ptr %v")
        .unwrap_or_else(|| panic!("missing heap free:\n{ir}"));
    assert_eq!(
        ir.matches(&format!(
            "  call void @{}(",
            helper_call_symbol(environment_id, 0)
        ))
        .count(),
        1,
        "function-value drop must call field cleanup exactly once:\n{ir}"
    );
    assert!(cleanup < free, "cleanup must precede free:\n{ir}");
}

#[test]
fn zero_sized_capture_has_defined_ssa_and_destructor_runs_once() {
    let environment_id = "env_zero";
    let empty_ty = Type::Named {
        name: "Empty".to_owned(),
        arguments: Vec::new(),
    };
    let environment = make_env(
        environment_id,
        420,
        vec![field(
            0,
            1,
            "empty",
            empty_ty.clone(),
            CaptureOwnership::Copy,
            0,
            1,
        )],
        ClosureStoragePolicy::Heap,
    );
    let signature = FunctionSignature {
        parameters: Vec::new(),
        result: empty_ty.clone(),
    };
    let definition = ClosureDefinition {
        definition_id: "closure::env_zero".to_owned(),
        environment_id: environment_id.to_owned(),
        source_closure_id: ClosureId(NodeId::from_raw(420)),
        enclosing_symbol: "main".to_owned(),
        signature,
        body_symbol: "__sushi_closure_body__env_zero".to_owned(),
        generic_instance: None,
    };
    let mut body = FunctionBuilder::new("__sushi_closure_body__env_zero", empty_ty.clone());
    let env_parameter = body.closure_environment_parameter("closure::env_zero", environment_id);
    let read = body.fresh_value();
    body.emit(Instruction::ClosureEnvironmentReadField {
        dest: read,
        environment: env_parameter,
        field_index: 0,
        field_ty: empty_ty.clone(),
    });
    body.terminate(Terminator::Return(Some(read)));

    let mut make_empty = FunctionBuilder::new("make_empty", empty_ty.clone());
    let empty_slot = make_empty.fresh_value();
    make_empty.emit(Instruction::Alloca {
        dest: empty_slot,
        ty: empty_ty.clone(),
    });
    let empty_value = make_empty.fresh_value();
    make_empty.emit(Instruction::Load {
        dest: empty_value,
        pointer: empty_slot,
    });
    make_empty.terminate(Terminator::Return(Some(empty_value)));

    let mut main = FunctionBuilder::new("zero_main", Type::Nothing);
    let source = main.fresh_value();
    main.emit(Instruction::Call {
        dest: Some(source),
        callee: "make_empty".to_owned(),
        arguments: Vec::new(),
        result: empty_ty.clone(),
    });
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentInitializeField {
        environment: env,
        field_index: 0,
        operation: ClosureCaptureOperation::Copy,
        source: ClosureCaptureSource::Value(source),
    });
    main.emit(Instruction::ClosureEnvironmentFinish { environment: env });
    let closure = main.fresh_value();
    main.emit(Instruction::ClosureConstruct {
        dest: closure,
        definition: "closure::env_zero".to_owned(),
        environment: env,
    });
    let invoked = main.fresh_value();
    main.emit(Instruction::ClosureInvoke {
        dest: Some(invoked),
        closure,
        arguments: Vec::new(),
        result: empty_ty.clone(),
    });
    main.emit(Instruction::ClosureDrop { closure });
    main.terminate(Terminator::Return(None));

    let mut structs = BTreeMap::new();
    structs.insert("Empty".to_owned(), vec![Type::Nothing]);
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let mut definitions = BTreeMap::new();
    definitions.insert(definition.definition_id.clone(), definition);
    let module = Module {
        structs,
        functions: vec![
            main.finish(),
            body.finish(),
            make_empty.finish(),
            drop_helper(environment_id, 0, empty_ty, 7),
        ],
        closure_environments: environments,
        closure_definitions: definitions,
        ..Module::default()
    };
    let verification = verify_module(&module);
    assert!(verification.is_ok(), "{:?}", verification.errors);
    let ir = emit_module(&module, None).expect("zero-sized capture emission succeeds");
    assert!(!ir.contains("= type { void"), "{ir}");
    assert!(!ir.contains("alloca void"), "{ir}");
    assert!(
        ir.contains("freeze {} zeroinitializer"),
        "zero-sized loads/reads must define SSA values:\n{ir}"
    );
    let helper = helper_call_symbol(environment_id, 0);
    assert_eq!(
        ir.matches(&format!("  call void @{helper}({{}} zeroinitializer)"))
            .count(),
        1,
        "zero-sized destructor must run exactly once:\n{ir}"
    );
    let cleanup = call_void_position(&ir, &helper);
    let free = ir
        .find("  call void @sushi_free_box(ptr %v")
        .unwrap_or_else(|| panic!("missing heap free:\n{ir}"));
    assert!(cleanup < free, "cleanup must precede heap free:\n{ir}");
}

#[test]
fn zero_sized_nothing_capture_cannot_be_read_as_value() {
    let environment_id = "env_nothing";
    let environment = make_env(
        environment_id,
        430,
        vec![field(
            0,
            1,
            "nothing_field",
            Type::Nothing,
            CaptureOwnership::Copy,
            0,
            1,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let mut body = FunctionBuilder::new("__sushi_closure_body__env_nothing", Type::Nothing);
    let env_parameter = body.closure_environment_parameter("closure::env_nothing", environment_id);
    let read = body.fresh_value();
    body.emit(Instruction::ClosureEnvironmentReadField {
        dest: read,
        environment: env_parameter,
        field_index: 0,
        field_ty: Type::Nothing,
    });
    body.terminate(Terminator::Return(None));
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let module = Module {
        functions: vec![body.finish()],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let error = emit_module(&module, None)
        .expect_err("reading a zero-sized nothing capture must be rejected explicitly");
    assert!(
        error.contains("zero-sized `nothing` type and cannot be read as a value"),
        "{error}"
    );
}

#[test]
fn zero_sized_nothing_capture_cleanup_is_explicitly_rejected() {
    let environment_id = "env_nothing_cleanup";
    let environment = make_env(
        environment_id,
        431,
        vec![field(
            0,
            1,
            "nothing_field",
            Type::Nothing,
            CaptureOwnership::Copy,
            0,
            1,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let mut main = FunctionBuilder::new("nothing_cleanup_main", Type::Nothing);
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentDrop { environment: env });
    main.terminate(Terminator::Return(None));
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let module = Module {
        functions: vec![
            main.finish(),
            drop_helper(environment_id, 0, Type::WholeNumber, 1),
        ],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let error = emit_module(&module, None)
        .expect_err("zero-sized nothing cleanup must be rejected explicitly");
    assert!(
        error.contains("zero-sized closure field 0") && error.contains("cannot have cleanup"),
        "{error}"
    );
}

#[test]
fn zero_sized_nested_move_capture_is_rejected_before_early_return() {
    let parent_id = "env_zero_parent";
    let child_id = "env_zero_child";
    let empty_ty = Type::Named {
        name: "Empty".to_owned(),
        arguments: Vec::new(),
    };
    let parent = make_env(
        parent_id,
        440,
        vec![field(
            0,
            1,
            "empty",
            empty_ty.clone(),
            CaptureOwnership::Owned,
            0,
            1,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let child = make_env(
        child_id,
        441,
        vec![field(
            0,
            1,
            "empty",
            empty_ty,
            CaptureOwnership::Owned,
            0,
            1,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let mut main = FunctionBuilder::new("nested_zero_move", Type::Nothing);
    let parent_env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: parent_env,
        environment: parent_id.to_owned(),
    });
    let child_env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: child_env,
        environment: child_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentInitializeField {
        environment: child_env,
        field_index: 0,
        operation: ClosureCaptureOperation::Move,
        source: ClosureCaptureSource::EnclosingField {
            environment: parent_env,
            field_index: 0,
        },
    });
    main.terminate(Terminator::Return(None));

    let mut structs = BTreeMap::new();
    structs.insert("Empty".to_owned(), vec![Type::Nothing]);
    let mut environments = BTreeMap::new();
    environments.insert(parent_id.to_owned(), parent);
    environments.insert(child_id.to_owned(), child);
    let module = Module {
        structs,
        functions: vec![main.finish()],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let error = emit_module(&module, None)
        .expect_err("nested owned move must be rejected even for zero-sized fields");
    assert!(
        error.contains("unsupported nested owned-capture move"),
        "{error}"
    );
}

#[test]
fn nested_copy_temporary_ssa_names_include_destination_identity() {
    let source_id = "env_source";
    let first_destination_id = "env_dst_first";
    let second_destination_id = "env_dst_second";
    let source = make_env(
        source_id,
        450,
        vec![field(
            0,
            1,
            "value",
            Type::WholeNumber,
            CaptureOwnership::Copy,
            8,
            8,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let first_destination = make_env(
        first_destination_id,
        451,
        vec![field(
            0,
            2,
            "value",
            Type::WholeNumber,
            CaptureOwnership::Copy,
            8,
            8,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let second_destination = make_env(
        second_destination_id,
        452,
        vec![field(
            0,
            3,
            "value",
            Type::WholeNumber,
            CaptureOwnership::Copy,
            8,
            8,
        )],
        ClosureStoragePolicy::Deferred,
    );

    let mut main = FunctionBuilder::new("nested_copy_main", Type::Nothing);
    let source_env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: source_env,
        environment: source_id.to_owned(),
    });
    let first_env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: first_env,
        environment: first_destination_id.to_owned(),
    });
    let second_env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: second_env,
        environment: second_destination_id.to_owned(),
    });
    for destination in [first_env, second_env] {
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: destination,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::EnclosingField {
                environment: source_env,
                field_index: 0,
            },
        });
    }
    main.terminate(Terminator::Return(None));

    let mut environments = BTreeMap::new();
    environments.insert(source_id.to_owned(), source);
    environments.insert(first_destination_id.to_owned(), first_destination);
    environments.insert(second_destination_id.to_owned(), second_destination);
    let module = Module {
        functions: vec![main.finish()],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let ir = emit_module(&module, None).expect("nested copy emission succeeds");
    let first_field = format!("%v{}_nested_field0_0", first_env.0);
    let second_field = format!("%v{}_nested_field0_0", second_env.0);
    let first_value = format!("%v{}_nested_value0_0", first_env.0);
    let second_value = format!("%v{}_nested_value0_0", second_env.0);
    assert_ne!(first_field, second_field);
    assert!(ir.contains(&first_field), "{ir}");
    assert!(ir.contains(&second_field), "{ir}");
    assert!(ir.contains(&first_value), "{ir}");
    assert!(ir.contains(&second_value), "{ir}");
    let old_colliding_name = format!("%v{}_nested_field0 =", source_env.0);
    assert!(!ir.contains(&old_colliding_name), "{ir}");
    assert_eq!(ir.matches(&format!("{first_field} =")).count(), 1, "{ir}");
    assert_eq!(ir.matches(&format!("{second_field} =")).count(), 1, "{ir}");
    assert!(
        ir.contains(&format!(
            "{first_field} = getelementptr inbounds %{}, ptr %v{}, i32 0, i32 0",
            mangle_symbol(&format!("closure_env_{source_id}")),
            source_env.0
        )),
        "{ir}"
    );
}

#[test]
fn unsupported_escaping_closure_signature_is_rejected() {
    let environment_id = "env_escape";
    let environment = make_env(
        environment_id,
        460,
        Vec::new(),
        ClosureStoragePolicy::NoStorage,
    );
    let function_ty = Type::Function {
        parameters: Vec::new(),
        result: Box::new(Type::WholeNumber),
    };
    let mut body = FunctionBuilder::new("__sushi_closure_body__env_escape", function_ty);
    let _environment = body.closure_environment_parameter("closure::env_escape", environment_id);
    body.terminate(Terminator::Return(None));
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let module = Module {
        functions: vec![body.finish()],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let error = emit_module(&module, None).expect_err("escaping closure result is unsupported");
    assert!(
        error.contains("unsupported escaping closure lowering"),
        "{error}"
    );
}

fn find_llc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SUSHI_LLC") {
        let path = PathBuf::from(path);
        if path.is_file() && is_llvm_18_tool(&path) {
            return Some(path);
        }
    }
    let candidates = [
        PathBuf::from("llc"),
        PathBuf::from("/usr/bin/llc"),
        PathBuf::from("/usr/lib/llvm-18/bin/llc"),
    ];
    for candidate in candidates {
        if candidate.is_absolute() {
            if candidate.is_file() && is_llvm_18_tool(&candidate) {
                return Some(candidate);
            }
        } else if let Ok(path) = std::env::var("PATH") {
            for directory in std::env::split_paths(&path) {
                let full = directory.join(&candidate);
                if full.is_file() && is_llvm_18_tool(&full) {
                    return Some(full);
                }
            }
        }
    }
    None
}

fn is_llvm_18_version(output: &str) -> bool {
    output.lines().any(|line| {
        let Some(version) = line.split("LLVM version ").nth(1) else {
            return false;
        };
        version
            .split(|character: char| !character.is_ascii_digit())
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            == Some(18)
    })
}

fn is_llvm_18_tool(path: &std::path::Path) -> bool {
    Command::new(path)
        .arg("--version")
        .output()
        .is_ok_and(|output| {
            if !output.status.success() {
                return false;
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            is_llvm_18_version(&stdout) || is_llvm_18_version(&stderr)
        })
}

fn find_runtime() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SUSHI_RUNTIME_LIB") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for profile in ["debug", "release"] {
        let candidate = manifest
            .join("../../target")
            .join(profile)
            .join("libsushi_runtime.a");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn compile_and_run_ir(name: &str, ir: &str) -> String {
    let llc = find_llc().expect("LLVM 18 llc (or SUSHI_LLC) is required for native tests");
    let runtime = find_runtime().expect("sushi runtime static library is required");
    let directory = std::env::temp_dir().join(format!(
        "sushi-closure-llvm-native-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("temp dir");
    let ir_path = directory.join(format!("{name}.ll"));
    let object_path = directory.join(format!("{name}.o"));
    let output_path = directory.join(name);
    fs::write(&ir_path, ir).expect("write IR");
    let status = Command::new(&llc)
        .args(["-filetype=obj", "-relocation-model=pic", "-O0", "-o"])
        .arg(&object_path)
        .arg(&ir_path)
        .output()
        .expect("run llc");
    assert!(
        status.status.success(),
        "llc failed for {name}:\n{}\n--- IR ---\n{ir}",
        String::from_utf8_lossy(&status.stderr)
    );
    let link = Command::new("cc")
        .arg(&object_path)
        .arg(&runtime)
        .arg("-o")
        .arg(&output_path)
        .args(["-lpthread", "-ldl", "-lm"])
        .output()
        .expect("link");
    assert!(
        link.status.success(),
        "link failed for {name}:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );
    let run = Command::new(&output_path).output().expect("run native");
    assert!(
        run.status.success(),
        "native run failed for {name}:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).expect("utf8 stdout")
}

#[test]
fn native_tool_detection_requires_major_version_18() {
    assert!(is_llvm_18_version("LLVM version 18.1.8\n"));
    assert!(is_llvm_18_version("Debian LLVM version 18.1.8\n"));
    assert!(!is_llvm_18_version("LLVM version 17.0.6\n"));
    assert!(!is_llvm_18_version("LLVM version 118.0.0\n"));
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn synthetic_multiple_owned_cleanup_runs_natively_in_reverse_order() {
    let environment_id = "env_native_multi";
    let environment = make_env(
        environment_id,
        500,
        vec![
            field(
                0,
                1,
                "first",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
            field(
                1,
                2,
                "second",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
            field(
                2,
                3,
                "third",
                Type::WholeNumber,
                CaptureOwnership::Owned,
                8,
                8,
            ),
        ],
        ClosureStoragePolicy::Heap,
    );
    let mut main = FunctionBuilder::new("native_multi", Type::Nothing);
    let values = [
        main.const_int(1, Type::WholeNumber),
        main.const_int(2, Type::WholeNumber),
        main.const_int(3, Type::WholeNumber),
    ];
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    for (field_index, value) in values.into_iter().enumerate() {
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: field_index as u32,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(value),
        });
    }
    main.emit(Instruction::ClosureEnvironmentFinish { environment: env });
    main.emit(Instruction::ClosureEnvironmentDrop { environment: env });
    main.terminate(Terminator::Return(None));
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let module = Module {
        functions: vec![
            main.finish(),
            drop_helper(environment_id, 0, Type::WholeNumber, 1),
            drop_helper(environment_id, 1, Type::WholeNumber, 2),
            drop_helper(environment_id, 2, Type::WholeNumber, 3),
        ],
        closure_environments: environments,
        closure_definitions: BTreeMap::new(),
        ..Module::default()
    };
    let ir = emit_module(&module, Some("native_multi")).expect("emit native IR");
    assert_eq!(compile_and_run_ir("multi_cleanup", &ir), "3\n2\n1\n");
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn synthetic_zero_sized_capture_destructor_runs_natively_once() {
    let environment_id = "env_native_zero";
    let empty_ty = Type::Named {
        name: "Empty".to_owned(),
        arguments: Vec::new(),
    };
    let environment = make_env(
        environment_id,
        510,
        vec![field(
            0,
            1,
            "empty",
            empty_ty.clone(),
            CaptureOwnership::Copy,
            0,
            1,
        )],
        ClosureStoragePolicy::Deferred,
    );
    let signature = FunctionSignature {
        parameters: Vec::new(),
        result: empty_ty.clone(),
    };
    let definition = ClosureDefinition {
        definition_id: "closure::env_native_zero".to_owned(),
        environment_id: environment_id.to_owned(),
        source_closure_id: ClosureId(NodeId::from_raw(510)),
        enclosing_symbol: "native_zero".to_owned(),
        signature,
        body_symbol: "__sushi_closure_body__env_native_zero".to_owned(),
        generic_instance: None,
    };
    let mut body = FunctionBuilder::new("__sushi_closure_body__env_native_zero", empty_ty.clone());
    let env_parameter =
        body.closure_environment_parameter("closure::env_native_zero", environment_id);
    let read = body.fresh_value();
    body.emit(Instruction::ClosureEnvironmentReadField {
        dest: read,
        environment: env_parameter,
        field_index: 0,
        field_ty: empty_ty.clone(),
    });
    body.terminate(Terminator::Return(Some(read)));

    let mut make_empty = FunctionBuilder::new("make_empty_native", empty_ty.clone());
    let empty_slot = make_empty.fresh_value();
    make_empty.emit(Instruction::Alloca {
        dest: empty_slot,
        ty: empty_ty.clone(),
    });
    let empty_value = make_empty.fresh_value();
    make_empty.emit(Instruction::Load {
        dest: empty_value,
        pointer: empty_slot,
    });
    make_empty.terminate(Terminator::Return(Some(empty_value)));

    let mut main = FunctionBuilder::new("native_zero", Type::Nothing);
    let source = main.fresh_value();
    main.emit(Instruction::Call {
        dest: Some(source),
        callee: "make_empty_native".to_owned(),
        arguments: Vec::new(),
        result: empty_ty.clone(),
    });
    let env = main.fresh_value();
    main.emit(Instruction::ClosureEnvironmentCreate {
        dest: env,
        environment: environment_id.to_owned(),
    });
    main.emit(Instruction::ClosureEnvironmentInitializeField {
        environment: env,
        field_index: 0,
        operation: ClosureCaptureOperation::Copy,
        source: ClosureCaptureSource::Value(source),
    });
    main.emit(Instruction::ClosureEnvironmentFinish { environment: env });
    let closure = main.fresh_value();
    main.emit(Instruction::ClosureConstruct {
        dest: closure,
        definition: "closure::env_native_zero".to_owned(),
        environment: env,
    });
    let invoked = main.fresh_value();
    main.emit(Instruction::ClosureInvoke {
        dest: Some(invoked),
        closure,
        arguments: Vec::new(),
        result: empty_ty.clone(),
    });
    main.emit(Instruction::ClosureDrop { closure });
    main.terminate(Terminator::Return(None));

    let mut structs = BTreeMap::new();
    structs.insert("Empty".to_owned(), vec![Type::Nothing]);
    let mut environments = BTreeMap::new();
    environments.insert(environment_id.to_owned(), environment);
    let mut definitions = BTreeMap::new();
    definitions.insert(definition.definition_id.clone(), definition);
    let module = Module {
        structs,
        functions: vec![
            main.finish(),
            body.finish(),
            make_empty.finish(),
            drop_helper(environment_id, 0, empty_ty, 7),
        ],
        closure_environments: environments,
        closure_definitions: definitions,
        ..Module::default()
    };
    let ir = emit_module(&module, Some("native_zero")).expect("emit native zero IR");
    assert_eq!(compile_and_run_ir("zero_cleanup", &ir), "7\n");
}
