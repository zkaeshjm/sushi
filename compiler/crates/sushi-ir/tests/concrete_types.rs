use std::collections::BTreeMap;

use sushi_hir::Type;
use sushi_ir::{FunctionBuilder, Instruction, Module, Terminator, verify_module};

fn module_with(function: sushi_ir::Function) -> Module {
    Module {
        functions: vec![function],
        structs: BTreeMap::new(),
        enums: BTreeMap::new(),
        struct_generics: BTreeMap::new(),
    }
}

#[test]
fn verifier_rejects_unresolved_types_in_concrete_functions() {
    for unresolved in [
        Type::Parameter("T".to_owned()),
        Type::SelfType,
        Type::Variable(3),
        Type::Error,
    ] {
        let mut builder = FunctionBuilder::new("bad_signature", unresolved.clone());
        builder.terminate(Terminator::Trap {
            message: "unreachable".to_owned(),
        });
        let result = verify_module(&module_with(builder.finish()));
        assert!(!result.is_ok(), "signature with {unresolved} must fail");
        assert!(
            result
                .errors
                .iter()
                .any(|error| error.contains("return type")),
            "{:?}",
            result.errors
        );

        let mut builder = FunctionBuilder::new("bad_instruction", Type::Nothing);
        let slot = builder.fresh_value();
        builder.emit(Instruction::Alloca {
            dest: slot,
            ty: unresolved.clone(),
        });
        builder.terminate(Terminator::Return(None));
        let result = verify_module(&module_with(builder.finish()));
        assert!(!result.is_ok(), "instruction with {unresolved} must fail");
        assert!(
            result
                .errors
                .iter()
                .any(|error| error.contains("unresolved type")),
            "{:?}",
            result.errors
        );
    }

    let mut builder = FunctionBuilder::new("bad_parameter", Type::Nothing);
    let value = builder.parameter(Type::Borrowed(Box::new(Type::Parameter("T".to_owned()))));
    builder.emit(Instruction::Drop { value });
    builder.terminate(Terminator::Return(None));
    let result = verify_module(&module_with(builder.finish()));
    assert!(!result.is_ok());
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.contains("parameter type")),
        "{:?}",
        result.errors
    );
}

#[test]
fn verifier_accepts_parameterised_layout_templates_but_rejects_stray_parameters() {
    let valid_template = Module {
        functions: Vec::new(),
        structs: BTreeMap::from([(
            "main.Pair".to_owned(),
            vec![
                Type::Parameter("First".to_owned()),
                Type::Parameter("Second".to_owned()),
            ],
        )]),
        struct_generics: BTreeMap::from([(
            "main.Pair".to_owned(),
            vec!["First".to_owned(), "Second".to_owned()],
        )]),
        enums: BTreeMap::new(),
    };
    let valid = verify_module(&valid_template);
    assert!(valid.is_ok(), "{:?}", valid.errors);

    let stray_parameter = Module {
        structs: BTreeMap::from([(
            "main.Bad".to_owned(),
            vec![Type::Parameter("Missing".to_owned())],
        )]),
        struct_generics: BTreeMap::from([("main.Bad".to_owned(), vec!["T".to_owned()])]),
        ..Module::default()
    };
    let result = verify_module(&stray_parameter);
    assert!(!result.is_ok());
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.contains("unresolved generic parameter `Missing`")),
        "{:?}",
        result.errors
    );

    let wrong_arity = Module {
        functions: Vec::new(),
        structs: BTreeMap::from([(
            "main.Pair".to_owned(),
            vec![Type::Parameter("T".to_owned())],
        )]),
        struct_generics: BTreeMap::from([("main.Pair".to_owned(), vec!["T".to_owned()])]),
        enums: BTreeMap::new(),
    };
    let mut builder = FunctionBuilder::new("bad_arity", Type::Nothing);
    let pair_without_arguments = Type::Named {
        name: "main.Pair".to_owned(),
        arguments: Vec::new(),
    };
    let value = builder.parameter(pair_without_arguments);
    builder.emit(Instruction::Drop { value });
    builder.terminate(Terminator::Return(None));
    let mut wrong = wrong_arity;
    wrong.functions.push(builder.finish());
    let result = verify_module(&wrong);
    assert!(!result.is_ok());
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.contains("expects 1 type argument(s), found 0")),
        "{:?}",
        result.errors
    );
}
