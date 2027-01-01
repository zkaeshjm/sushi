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
        ..Module::default()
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
        ..Module::default()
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
        ..Module::default()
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
        ..Module::default()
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
        ..Module::default()
    };
    let joined = verify_module(&module).errors.join("\n");
    assert!(joined.contains("list initial capacity"), "{joined}");
    assert!(joined.contains("map operand expects"), "{joined}");
}

mod closure_verifier_tests {
    use std::collections::BTreeMap;

    use sushi_hir::Type;
    use sushi_ir::{
        BinaryOp, ClosureCaptureOperation, ClosureCaptureSource, ClosureDefinition,
        ClosureEnvironment, ClosureEnvironmentField, ClosureEnvironmentLayout,
        ClosureInitializationPlan, ClosureInitializationSource, ClosureInitializationStep,
        ClosureOwnershipState, ClosureStoragePolicy, FunctionBuilder, FunctionSignature,
        Instruction, Module, Terminator, verify_module,
    };
    use sushi_source::{FileId, Span};
    use sushi_syntax::ast::NodeId;
    use sushi_types::{CaptureOwnership, ClosureId, VariableId};

    fn test_span() -> Span {
        Span::new(FileId::from_raw(0), 0, 1)
    }

    fn whole_field(
        index: usize,
        variable: u32,
        name: &str,
        ownership: CaptureOwnership,
    ) -> ClosureEnvironmentField {
        let ty = match ownership {
            CaptureOwnership::Copy => Type::WholeNumber,
            CaptureOwnership::Owned => Type::Text,
        };
        let (size, align) = match ownership {
            CaptureOwnership::Copy => (8, 8),
            CaptureOwnership::Owned => (24, 8),
        };
        ClosureEnvironmentField {
            field_index: index,
            variable: VariableId(NodeId::from_raw(variable)),
            name: name.to_owned(),
            ty,
            ownership,
            span: test_span(),
            offset: (index as u64) * 24,
            size,
            align,
            requires_initialization: true,
        }
    }

    fn zero_field(
        index: usize,
        variable: u32,
        name: &str,
        ownership: CaptureOwnership,
    ) -> ClosureEnvironmentField {
        ClosureEnvironmentField {
            field_index: index,
            variable: VariableId(NodeId::from_raw(variable)),
            name: name.to_owned(),
            ty: Type::Nothing,
            ownership,
            span: test_span(),
            offset: 0,
            size: 0,
            align: 1,
            requires_initialization: true,
        }
    }

    fn make_env(
        id: &str,
        closure_id: u32,
        enclosing_symbol: &str,
        fields: Vec<ClosureEnvironmentField>,
    ) -> ClosureEnvironment {
        let mut offset = 0u64;
        let mut align = 1u64;
        let mut laid_out = Vec::new();
        for (idx, mut field) in fields.into_iter().enumerate() {
            field.field_index = idx;
            align = align.max(field.align);
            let rem = offset % field.align;
            if rem != 0 {
                offset += field.align - rem;
            }
            field.offset = offset;
            offset += field.size;
            laid_out.push(field);
        }
        let rem = offset % align;
        let size = if rem == 0 {
            offset
        } else {
            offset + (align - rem)
        };
        let storage_policy = if laid_out.is_empty() {
            ClosureStoragePolicy::NoStorage
        } else {
            ClosureStoragePolicy::Deferred
        };
        let steps = laid_out
            .iter()
            .enumerate()
            .map(|(order, field)| {
                let (operation, source_state_after) = match field.ownership {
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
                    field_index: field.field_index,
                    field_name: field.name.clone(),
                    field_type: field.ty.clone(),
                    operation,
                    source: ClosureInitializationSource::Binding {
                        variable: field.variable,
                        name: field.name.clone(),
                        span: test_span(),
                    },
                    source_state_before: ClosureOwnershipState::Initialized,
                    source_state_after,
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
            enclosing_symbol: enclosing_symbol.to_owned(),
            generic_instance: None,
            fields: laid_out,
            layout: ClosureEnvironmentLayout {
                target: "x86_64-unknown-linux-gnu".to_owned(),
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

    fn make_def(
        def_id: &str,
        env_id: &str,
        closure_id: u32,
        enclosing: &str,
        body: &str,
        sig: FunctionSignature,
    ) -> ClosureDefinition {
        ClosureDefinition {
            definition_id: def_id.to_owned(),
            environment_id: env_id.to_owned(),
            source_closure_id: ClosureId(NodeId::from_raw(closure_id)),
            enclosing_symbol: enclosing.to_owned(),
            signature: sig,
            body_symbol: body.to_owned(),
            generic_instance: None,
        }
    }

    fn base_closure_module() -> Module {
        let env_id = "env_0";
        let def_id = "closure::env_0";
        let body_name = "__sushi_closure_body__env_0";
        let sig = FunctionSignature {
            parameters: vec![Type::WholeNumber],
            result: Type::WholeNumber,
        };
        let env = make_env(
            env_id,
            10,
            "main",
            vec![whole_field(0, 1, "factor", CaptureOwnership::Copy)],
        );
        let def = make_def(def_id, env_id, 10, "main", body_name, sig);

        let mut body = FunctionBuilder::new(body_name, Type::WholeNumber);
        let env_param = body.closure_environment_parameter(def_id, env_id);
        let x = body.parameter(Type::WholeNumber);
        let factor = body.fresh_value();
        body.emit(Instruction::ClosureEnvironmentReadField {
            dest: factor,
            environment: env_param,
            field_index: 0,
            field_ty: Type::WholeNumber,
        });
        let product = body.binary(BinaryOp::Multiply, x, factor);
        body.terminate(Terminator::Return(Some(product)));

        let mut main = FunctionBuilder::new("main", Type::WholeNumber);
        let factor_val = main.const_int(3, Type::WholeNumber);
        let env_val = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentCreate {
            dest: env_val,
            environment: env_id.to_owned(),
        });
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_val,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(factor_val),
        });
        main.emit(Instruction::ClosureEnvironmentFinish {
            environment: env_val,
        });
        let closure_val = main.fresh_value();
        main.emit(Instruction::ClosureConstruct {
            dest: closure_val,
            definition: def_id.to_owned(),
            environment: env_val,
        });
        let arg = main.const_int(4, Type::WholeNumber);
        let out = main.fresh_value();
        main.emit(Instruction::ClosureInvoke {
            dest: Some(out),
            closure: closure_val,
            arguments: vec![arg],
            result: Type::WholeNumber,
        });
        main.emit(Instruction::ClosureDrop {
            closure: closure_val,
        });
        main.terminate(Terminator::Return(Some(out)));

        let mut closure_environments = BTreeMap::new();
        closure_environments.insert(env_id.to_owned(), env);
        let mut closure_definitions = BTreeMap::new();
        closure_definitions.insert(def_id.to_owned(), def);
        Module {
            functions: vec![main.finish(), body.finish()],
            closure_environments,
            closure_definitions,
            ..Module::default()
        }
    }

    #[test]
    fn valid_closure_module_verifies() {
        let module = base_closure_module();
        let verification = verify_module(&module);
        assert!(verification.is_ok(), "{:?}", verification.errors);
    }

    #[test]
    fn rejects_unknown_closure_identity() {
        let mut module = base_closure_module();
        module.functions[0].blocks[0].instructions.retain(|inst| {
            !matches!(
                inst,
                Instruction::ClosureConstruct { .. }
                    | Instruction::ClosureInvoke { .. }
                    | Instruction::ClosureDrop { .. }
            )
        });
        let mut main = FunctionBuilder::new("bad_def", Type::Nothing);
        let slot = main.fresh_value();
        main.emit(Instruction::ClosureAlloca {
            dest: slot,
            definition: "closure::unknown".to_owned(),
        });
        let env = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let c = main.fresh_value();
        main.emit(Instruction::ClosureConstruct {
            dest: c,
            definition: "closure::unknown".to_owned(),
            environment: env,
        });
        main.terminate(Terminator::Return(None));
        module.functions.push(main.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("closure slot allocation references unknown definition"),
            "{joined}"
        );
        assert!(
            joined.contains("closure construct references unknown definition"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_unknown_environment_identity() {
        let mut module = base_closure_module();
        let mut bad = FunctionBuilder::new("bad_env", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_missing".to_owned(),
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("closure environment create references unknown environment"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_mismatched_environment_descriptor() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.environment_id = "env_other".to_owned();
        }
        if let Some(def) = module.closure_definitions.get_mut("closure::env_0") {
            def.enclosing_symbol = "different".to_owned();
        }
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("does not match embedded identity"),
            "{joined}"
        );
        assert!(
            joined
                .contains("does not match its environment's closure identity or enclosing symbol"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_incorrect_environment_layout() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.layout.size = 4;
            env.layout.align = 3;
            env.fields[0].offset = 1;
            env.storage_policy = ClosureStoragePolicy::NoStorage;
        }
        let joined = verify_module(&module).errors.join("\n");
        assert!(joined.contains("invalid layout alignment"), "{joined}");
        assert!(joined.contains("offset 1 is not aligned"), "{joined}");
        assert!(
            joined.contains("smaller than required field extent"),
            "{joined}"
        );
        assert!(joined.contains("cannot use NoStorage"), "{joined}");
    }

    #[test]
    fn rejects_invalid_capture_field_index() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.fields[0].field_index = 2;
        }
        let mut bad = FunctionBuilder::new("bad_index", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let val = bad.const_int(1, Type::WholeNumber);
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 5,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(val),
        });
        let read = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentReadField {
            dest: read,
            environment: env,
            field_index: 5,
            field_ty: Type::WholeNumber,
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("field at position 0 has index 2"),
            "{joined}"
        );
        assert!(joined.contains("field 5 is out of range"), "{joined}");
        assert!(joined.contains("has no field 5"), "{joined}");
    }

    #[test]
    fn rejects_incorrect_capture_field_type() {
        let mut module = base_closure_module();
        let mut bad = FunctionBuilder::new("bad_field_ty", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let wrong = bad.const_text("nope");
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(wrong),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let read = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentReadField {
            dest: read,
            environment: env,
            field_index: 0,
            field_ty: Type::Text,
        });
        bad.emit(Instruction::ClosureEnvironmentDrop { environment: env });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("closure capture source expects `whole number`"),
            "{joined}"
        );
        assert!(
            joined.contains("field 0 has type `whole number`, expected `text`"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_duplicate_field_initialization() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            let dup = env.initialization.steps[0].clone();
            env.initialization.steps.push(dup);
        }
        let mut bad = FunctionBuilder::new("dup_init", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let v = bad.const_int(1, Type::WholeNumber);
        for _ in 0..2 {
            bad.emit(Instruction::ClosureEnvironmentInitializeField {
                environment: env,
                field_index: 0,
                operation: ClosureCaptureOperation::Copy,
                source: ClosureCaptureSource::Value(v),
            });
        }
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        bad.emit(Instruction::ClosureEnvironmentDrop { environment: env });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("initializes field 0 more than once"),
            "{joined}"
        );
        assert!(
            joined.contains("duplicate initialization of capture field 0"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_missing_required_field_initialization_and_incomplete_env() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.fields[0].requires_initialization = false;
            env.initialization.steps.clear();
        }
        let mut bad = FunctionBuilder::new("incomplete_env", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        // Attempt finish and construct without initializing field 0.
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let c = bad.fresh_value();
        bad.emit(Instruction::ClosureConstruct {
            dest: c,
            definition: "closure::env_0".to_owned(),
            environment: env,
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(joined.contains("must require initialization"), "{joined}");
        assert!(
            joined.contains("initialization plan is missing field 0"),
            "{joined}"
        );
        assert!(
            joined.contains("finish of partially initialized environment"),
            "{joined}"
        );
        assert!(
            joined.contains("closure construction requires a finished environment"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_incorrect_copy_move_classification() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.initialization.steps[0].operation = ClosureCaptureOperation::Move;
        }
        let mut bad = FunctionBuilder::new("bad_copy_move", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let v = bad.const_int(5, Type::WholeNumber);
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(v),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        bad.emit(Instruction::ClosureEnvironmentDrop { environment: env });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("uses Move but field ownership requires Copy"),
            "{joined}"
        );
        assert!(joined.contains("expects Copy, found Move"), "{joined}");
    }

    #[test]
    fn rejects_invalid_ownership_transitions_and_double_env_move() {
        let mut module = base_closure_module();
        if let Some(env) = module.closure_environments.get_mut("env_0") {
            env.initialization.steps[0].field_state_before = ClosureOwnershipState::Initialized;
            env.initialization.steps[0].source_state_after = ClosureOwnershipState::Moved;
        }
        let mut bad = FunctionBuilder::new("bad_env_transitions", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        let v = bad.const_int(5, Type::WholeNumber);
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(v),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let moved1 = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentMove {
            dest: moved1,
            environment: env,
        });
        let moved2 = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentMove {
            dest: moved2,
            environment: env,
        });
        bad.emit(Instruction::ClosureEnvironmentDrop {
            environment: moved1,
        });
        bad.emit(Instruction::ClosureEnvironmentDrop {
            environment: moved1,
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("must transition Uninitialized -> Initialized"),
            "{joined}"
        );
        assert!(
            joined.contains("invalid source ownership transition"),
            "{joined}"
        );
        assert!(joined.contains("move of environment"), "{joined}");
        assert!(joined.contains("double drop of environment"), "{joined}");
    }

    #[test]
    fn rejects_invalid_closure_construction_wrong_env() {
        let mut module = base_closure_module();
        let other_env = make_env(
            "env_other",
            20,
            "main",
            vec![whole_field(0, 2, "other", CaptureOwnership::Copy)],
        );
        module
            .closure_environments
            .insert("env_other".to_owned(), other_env);
        let mut bad = FunctionBuilder::new("bad_construct", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_other".to_owned(),
        });
        let v = bad.const_int(1, Type::WholeNumber);
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(v),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let c = bad.fresh_value();
        bad.emit(Instruction::ClosureConstruct {
            dest: c,
            definition: "closure::env_0".to_owned(),
            environment: env,
        });
        let not_env = bad.const_int(9, Type::WholeNumber);
        let c2 = bad.fresh_value();
        bad.emit(Instruction::ClosureConstruct {
            dest: c2,
            definition: "closure::env_0".to_owned(),
            environment: not_env,
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("uses environment `env_other`, expected `env_0`"),
            "{joined}"
        );
        assert!(
            joined.contains("closure construct requires an environment value"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_invalid_invocation_arity_arg_types_and_result() {
        let mut module = base_closure_module();
        let mut bad = FunctionBuilder::new("bad_invoke", Type::Nothing);
        let v = bad.const_int(2, Type::WholeNumber);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(v),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let c = bad.fresh_value();
        bad.emit(Instruction::ClosureConstruct {
            dest: c,
            definition: "closure::env_0".to_owned(),
            environment: env,
        });
        let text = bad.const_text("bad");
        let r1 = bad.fresh_value();
        bad.emit(Instruction::ClosureInvoke {
            dest: Some(r1),
            closure: c,
            arguments: vec![],
            result: Type::WholeNumber,
        });
        let r2 = bad.fresh_value();
        bad.emit(Instruction::ClosureInvoke {
            dest: Some(r2),
            closure: c,
            arguments: vec![text],
            result: Type::Text,
        });
        bad.emit(Instruction::ClosureInvoke {
            dest: None,
            closure: c,
            arguments: vec![v],
            result: Type::WholeNumber,
        });
        bad.emit(Instruction::ClosureDrop { closure: c });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("expects 1 argument(s), found 0"),
            "{joined}"
        );
        assert!(
            joined.contains("closure invoke argument 0 expects `whole number`"),
            "{joined}"
        );
        assert!(
            joined.contains("has result `text`, expected `whole number`"),
            "{joined}"
        );
        assert!(
            joined.contains("closure invoke without destination returns"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_invalid_closure_states() {
        let mut module = base_closure_module();
        let mut bad = FunctionBuilder::new("bad_states", Type::Nothing);
        let v = bad.const_int(2, Type::WholeNumber);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_0".to_owned(),
        });
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(v),
        });
        bad.emit(Instruction::ClosureEnvironmentFinish { environment: env });
        let c = bad.fresh_value();
        bad.emit(Instruction::ClosureConstruct {
            dest: c,
            definition: "closure::env_0".to_owned(),
            environment: env,
        });
        let slot = bad.fresh_value();
        bad.emit(Instruction::ClosureAlloca {
            dest: slot,
            definition: "closure::env_0".to_owned(),
        });
        bad.emit(Instruction::ClosureStore {
            pointer: slot,
            value: c,
        });
        let borrowed = bad.fresh_value();
        bad.emit(Instruction::ClosureLoad {
            dest: borrowed,
            pointer: slot,
        });
        let illegal_move = bad.fresh_value();
        bad.emit(Instruction::ClosureMove {
            dest: illegal_move,
            closure: borrowed,
        });
        bad.emit(Instruction::ClosureDrop { closure: borrowed });
        let moved_out = bad.fresh_value();
        bad.emit(Instruction::ClosureMoveOut {
            dest: moved_out,
            pointer: slot,
        });
        bad.emit(Instruction::ClosureDrop { closure: moved_out });
        let after_drop = bad.fresh_value();
        bad.emit(Instruction::ClosureInvoke {
            dest: Some(after_drop),
            closure: moved_out,
            arguments: vec![v],
            result: Type::WholeNumber,
        });
        bad.emit(Instruction::ClosureDropPlace { pointer: slot });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(joined.contains("cannot move borrowed closure"), "{joined}");
        assert!(joined.contains("cannot drop borrowed closure"), "{joined}");
        assert!(
            joined.contains("invoke of moved or destroyed closure"),
            "{joined}"
        );
        assert!(
            joined.contains("invalid or duplicate drop of closure slot"),
            "{joined}"
        );
    }

    #[test]
    fn rejects_invalid_nested_closure_references() {
        let mut module = base_closure_module();
        let mut child = make_env(
            "env_child",
            30,
            "main",
            vec![whole_field(0, 1, "factor", CaptureOwnership::Copy)],
        );
        child.parent_closure = Some(ClosureId(NodeId::from_raw(999)));
        child.parent_environment = Some("env_missing_parent".to_owned());
        child.initialization.steps[0].source = ClosureInitializationSource::EnclosingField {
            environment_id: "env_missing_parent".to_owned(),
            closure_id: ClosureId(NodeId::from_raw(999)),
            field_index: 0,
        };
        module
            .closure_environments
            .insert("env_child".to_owned(), child);
        if let Some(parent) = module.closure_environments.get_mut("env_0") {
            parent.nested_environments.push("env_child".to_owned());
            parent.nested_environments.push("env_0".to_owned());
        }
        let mut bad = FunctionBuilder::new("bad_nested_init", Type::Nothing);
        let env = bad.fresh_value();
        bad.emit(Instruction::ClosureEnvironmentCreate {
            dest: env,
            environment: "env_child".to_owned(),
        });
        let v = bad.const_int(1, Type::WholeNumber);
        // Plan says EnclosingField, instruction uses Value source.
        bad.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(v),
        });
        bad.terminate(Terminator::Return(None));
        module.functions.push(bad.finish());
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("missing parent environment `env_missing_parent`"),
            "{joined}"
        );
        assert!(joined.contains("cannot be its own child"), "{joined}");
        assert!(joined.contains("whose parent is not `env_0`"), "{joined}");
        assert!(
            joined.contains("has an enclosing-field plan but uses a value source"),
            "{joined}"
        );
    }

    #[test]
    fn valid_nested_closure_and_owned_move_verify() {
        let parent_id = "env_parent";
        let child_id = "env_child";
        let parent_def_id = "closure::env_parent";
        let child_def_id = "closure::env_child";
        let parent_body_name = "__sushi_closure_body__env_parent";
        let child_body_name = "__sushi_closure_body__env_child";

        let mut parent = make_env(
            parent_id,
            100,
            "main",
            vec![whole_field(0, 1, "msg", CaptureOwnership::Owned)],
        );
        parent.nested_environments.push(child_id.to_owned());
        let mut child = make_env(
            child_id,
            101,
            "main",
            vec![whole_field(0, 1, "msg", CaptureOwnership::Owned)],
        );
        child.parent_closure = Some(ClosureId(NodeId::from_raw(100)));
        child.parent_environment = Some(parent_id.to_owned());
        child.initialization.steps[0].source = ClosureInitializationSource::EnclosingField {
            environment_id: parent_id.to_owned(),
            closure_id: ClosureId(NodeId::from_raw(100)),
            field_index: 0,
        };

        let child_sig = FunctionSignature {
            parameters: Vec::new(),
            result: Type::Text,
        };
        let parent_sig = FunctionSignature {
            parameters: Vec::new(),
            result: child_sig.as_function_type(),
        };

        let parent_def = make_def(
            parent_def_id,
            parent_id,
            100,
            "main",
            parent_body_name,
            parent_sig.clone(),
        );
        let child_def = make_def(
            child_def_id,
            child_id,
            101,
            "main",
            child_body_name,
            child_sig,
        );

        let mut child_body = FunctionBuilder::new(child_body_name, Type::Text);
        let child_env_param = child_body.closure_environment_parameter(child_def_id, child_id);
        let msg = child_body.fresh_value();
        child_body.emit(Instruction::ClosureEnvironmentReadField {
            dest: msg,
            environment: child_env_param,
            field_index: 0,
            field_ty: Type::Text,
        });
        child_body.terminate(Terminator::Return(Some(msg)));

        let mut parent_body = FunctionBuilder::new(parent_body_name, parent_sig.result.clone());
        let parent_env_param = parent_body.closure_environment_parameter(parent_def_id, parent_id);
        let inner_env = parent_body.fresh_value();
        parent_body.emit(Instruction::ClosureEnvironmentCreate {
            dest: inner_env,
            environment: child_id.to_owned(),
        });
        parent_body.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: inner_env,
            field_index: 0,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::EnclosingField {
                environment: parent_env_param,
                field_index: 0,
            },
        });
        parent_body.emit(Instruction::ClosureEnvironmentFinish {
            environment: inner_env,
        });
        let inner_closure = parent_body.fresh_value();
        parent_body.emit(Instruction::ClosureConstruct {
            dest: inner_closure,
            definition: child_def_id.to_owned(),
            environment: inner_env,
        });
        let fn_val = parent_body.fresh_value();
        parent_body.emit(Instruction::FunctionValueFromClosure {
            dest: fn_val,
            closure: inner_closure,
        });
        parent_body.terminate(Terminator::Return(Some(fn_val)));

        let mut main = FunctionBuilder::new("main", Type::Text);
        let text = main.const_text("hello");
        let p_env = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentCreate {
            dest: p_env,
            environment: parent_id.to_owned(),
        });
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: p_env,
            field_index: 0,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(text),
        });
        main.emit(Instruction::ClosureEnvironmentFinish { environment: p_env });
        let p_closure = main.fresh_value();
        main.emit(Instruction::ClosureConstruct {
            dest: p_closure,
            definition: parent_def_id.to_owned(),
            environment: p_env,
        });
        let returned_fn = main.fresh_value();
        main.emit(Instruction::ClosureInvoke {
            dest: Some(returned_fn),
            closure: p_closure,
            arguments: Vec::new(),
            result: parent_sig.result,
        });
        let out = main.fresh_value();
        main.emit(Instruction::FunctionValueInvoke {
            dest: Some(out),
            callable: returned_fn,
            arguments: Vec::new(),
            result: Type::Text,
        });
        main.emit(Instruction::FunctionValueDrop { value: returned_fn });
        main.emit(Instruction::ClosureDrop { closure: p_closure });
        main.terminate(Terminator::Return(Some(out)));

        let mut closure_environments = BTreeMap::new();
        closure_environments.insert(parent_id.to_owned(), parent);
        closure_environments.insert(child_id.to_owned(), child);
        let mut closure_definitions = BTreeMap::new();
        closure_definitions.insert(parent_def_id.to_owned(), parent_def);
        closure_definitions.insert(child_def_id.to_owned(), child_def);
        let module = Module {
            functions: vec![main.finish(), parent_body.finish(), child_body.finish()],
            closure_environments,
            closure_definitions,
            ..Module::default()
        };
        let verification = verify_module(&module);
        assert!(verification.is_ok(), "{:?}", verification.errors);
    }

    #[test]
    fn rejects_environment_operations_after_captured_field_move() {
        let parent_id = "env_parent";
        let child_id = "env_child";
        let parent_def_id = "closure::env_parent";
        let parent_body_name = "__sushi_closure_body__env_parent";

        let mut parent = make_env(
            parent_id,
            200,
            "main",
            vec![whole_field(0, 1, "msg", CaptureOwnership::Owned)],
        );
        parent.nested_environments.push(child_id.to_owned());
        let mut child = make_env(
            child_id,
            201,
            "main",
            vec![whole_field(0, 2, "msg", CaptureOwnership::Owned)],
        );
        child.parent_closure = Some(ClosureId(NodeId::from_raw(200)));
        child.parent_environment = Some(parent_id.to_owned());
        child.initialization.steps[0].source = ClosureInitializationSource::EnclosingField {
            environment_id: parent_id.to_owned(),
            closure_id: ClosureId(NodeId::from_raw(200)),
            field_index: 0,
        };
        let parent_sig = FunctionSignature {
            parameters: Vec::new(),
            result: Type::Nothing,
        };
        let parent_def = make_def(
            parent_def_id,
            parent_id,
            200,
            "main",
            parent_body_name,
            parent_sig,
        );

        let mut body = FunctionBuilder::new(parent_body_name, Type::Nothing);
        let _env = body.closure_environment_parameter(parent_def_id, parent_id);
        body.terminate(Terminator::Return(None));

        let mut main = FunctionBuilder::new("main", Type::Nothing);
        let text = main.const_text("owned");
        let parent_env = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentCreate {
            dest: parent_env,
            environment: parent_id.to_owned(),
        });
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: parent_env,
            field_index: 0,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(text),
        });
        main.emit(Instruction::ClosureEnvironmentFinish {
            environment: parent_env,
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
        let moved_env = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentMove {
            dest: moved_env,
            environment: parent_env,
        });
        let closure = main.fresh_value();
        main.emit(Instruction::ClosureConstruct {
            dest: closure,
            definition: parent_def_id.to_owned(),
            environment: parent_env,
        });
        main.emit(Instruction::ClosureEnvironmentDrop {
            environment: parent_env,
        });
        main.terminate(Terminator::Return(None));

        let mut closure_environments = BTreeMap::new();
        closure_environments.insert(parent_id.to_owned(), parent);
        closure_environments.insert(child_id.to_owned(), child);
        let mut closure_definitions = BTreeMap::new();
        closure_definitions.insert(parent_def_id.to_owned(), parent_def);
        let module = Module {
            functions: vec![main.finish(), body.finish()],
            closure_environments,
            closure_definitions,
            ..Module::default()
        };
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("move of environment %v") && joined.contains("moved capture field 0"),
            "{joined}"
        );
        assert!(
            joined.contains("closure construction of environment %v")
                && joined.contains("moved capture field 0"),
            "{joined}"
        );
        assert!(
            joined.contains("drop of environment %v") && joined.contains("moved capture field 0"),
            "{joined}"
        );
    }

    #[test]
    fn zero_sized_captures_verify_initialization_finish_and_exactly_once_drop() {
        let env_id = "env_zero";
        let def_id = "closure::env_zero";
        let body_name = "__sushi_closure_body__env_zero";
        let env = make_env(
            env_id,
            300,
            "main",
            vec![
                zero_field(0, 1, "first", CaptureOwnership::Copy),
                zero_field(1, 2, "second", CaptureOwnership::Owned),
            ],
        );
        let def = make_def(
            def_id,
            env_id,
            300,
            "main",
            body_name,
            FunctionSignature {
                parameters: Vec::new(),
                result: Type::Nothing,
            },
        );
        let mut body = FunctionBuilder::new(body_name, Type::Nothing);
        let _env_param = body.closure_environment_parameter(def_id, env_id);
        body.terminate(Terminator::Return(None));

        let mut main = FunctionBuilder::new("main_zero_ok", Type::Nothing);
        let first = main.parameter(Type::Nothing);
        let second = main.parameter(Type::Nothing);
        let env_value = main.fresh_value();
        main.emit(Instruction::ClosureEnvironmentCreate {
            dest: env_value,
            environment: env_id.to_owned(),
        });
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_value,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(first),
        });
        main.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_value,
            field_index: 1,
            operation: ClosureCaptureOperation::Move,
            source: ClosureCaptureSource::Value(second),
        });
        main.emit(Instruction::ClosureEnvironmentFinish {
            environment: env_value,
        });
        main.emit(Instruction::ClosureEnvironmentDrop {
            environment: env_value,
        });
        main.terminate(Terminator::Return(None));

        let mut closure_environments = BTreeMap::new();
        closure_environments.insert(env_id.to_owned(), env.clone());
        let mut closure_definitions = BTreeMap::new();
        closure_definitions.insert(def_id.to_owned(), def);
        let module = Module {
            functions: vec![main.finish(), body.finish()],
            closure_environments,
            closure_definitions,
            ..Module::default()
        };
        let verification = verify_module(&module);
        assert!(verification.is_ok(), "{:?}", verification.errors);
    }

    #[test]
    fn rejects_partial_init_and_double_drop_of_zero_sized_captures() {
        let env_id = "env_zero_bad";
        let env = make_env(
            env_id,
            310,
            "main",
            vec![
                zero_field(0, 1, "first", CaptureOwnership::Copy),
                zero_field(1, 2, "second", CaptureOwnership::Copy),
            ],
        );

        let mut partial = FunctionBuilder::new("zero_partial", Type::Nothing);
        let first = partial.parameter(Type::Nothing);
        let env_value = partial.fresh_value();
        partial.emit(Instruction::ClosureEnvironmentCreate {
            dest: env_value,
            environment: env_id.to_owned(),
        });
        partial.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_value,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(first),
        });
        partial.emit(Instruction::ClosureEnvironmentFinish {
            environment: env_value,
        });
        partial.emit(Instruction::ClosureEnvironmentDrop {
            environment: env_value,
        });
        partial.terminate(Terminator::Return(None));

        let mut double = FunctionBuilder::new("zero_double", Type::Nothing);
        let a = double.parameter(Type::Nothing);
        let b = double.parameter(Type::Nothing);
        let env_value = double.fresh_value();
        double.emit(Instruction::ClosureEnvironmentCreate {
            dest: env_value,
            environment: env_id.to_owned(),
        });
        double.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_value,
            field_index: 0,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(a),
        });
        double.emit(Instruction::ClosureEnvironmentInitializeField {
            environment: env_value,
            field_index: 1,
            operation: ClosureCaptureOperation::Copy,
            source: ClosureCaptureSource::Value(b),
        });
        double.emit(Instruction::ClosureEnvironmentFinish {
            environment: env_value,
        });
        double.emit(Instruction::ClosureEnvironmentDrop {
            environment: env_value,
        });
        double.emit(Instruction::ClosureEnvironmentDrop {
            environment: env_value,
        });
        double.terminate(Terminator::Return(None));

        let mut closure_environments = BTreeMap::new();
        closure_environments.insert(env_id.to_owned(), env);
        let module = Module {
            functions: vec![partial.finish(), double.finish()],
            closure_environments,
            closure_definitions: BTreeMap::new(),
            ..Module::default()
        };
        let joined = verify_module(&module).errors.join("\n");
        assert!(
            joined.contains("finish of partially initialized environment"),
            "{joined}"
        );
        assert!(
            joined.contains("drop of partially initialized environment"),
            "{joined}"
        );
        assert!(joined.contains("double drop of environment"), "{joined}");
    }
}
