use std::collections::BTreeMap;

use sushi_closures::{
    ClosureEnvironment, ClosureEnvironmentProgram, ClosureOwnershipFacts, EnvironmentId,
    InitializationOperation, InitializationSource, OwnershipState, StoragePolicy,
    generate_closure_environments, validate_closure_environments,
};
use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, collect_module_interface};
use sushi_mono::{MonoProgram, monomorphize};
use sushi_ownership::{OwnershipOutput, check_ownership, check_ownership_instance};
use sushi_source::FileId;
use sushi_syntax::ast::Module;
use sushi_syntax::parse;
use sushi_types::{TypedProgram, check_module};

const FILE: FileId = FileId::from_raw(0);

struct Analyzed {
    module: Module,
    interface: ModuleInterface,
    catalog: BTreeMap<String, ModuleInterface>,
    typed: TypedProgram,
    mono: MonoProgram,
    ownership: ClosureOwnershipFacts,
}

fn analyze(source: &str) -> Analyzed {
    let parsed = parse(source, FILE);
    assert!(
        parsed.diagnostics.is_empty(),
        "syntax errors: {:?}",
        parsed
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
            .collect::<Vec<_>>()
    );
    let catalog = BTreeMap::new();
    let mut interface_diagnostics = DiagnosticBag::new();
    let interface =
        collect_module_interface(&parsed.module, "main", &catalog, &mut interface_diagnostics);
    assert!(
        interface_diagnostics.iter().next().is_none(),
        "interface errors: {:?}",
        interface_diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>()
    );
    let typed = check_module(&parsed.module, &interface, &catalog);
    assert!(
        typed.diagnostics.iter().next().is_none(),
        "type errors: {:?}",
        typed
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
            .collect::<Vec<_>>()
    );
    let mono =
        monomorphize(&parsed.module, &interface, &catalog, &typed).unwrap_or_else(|diagnostics| {
            panic!(
                "mono errors: {}",
                diagnostics
                    .iter()
                    .map(|d| d.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    let module_ownership = check_ownership(&parsed.module, &interface, &catalog, &typed);
    assert!(
        module_ownership.diagnostics.iter().next().is_none(),
        "ownership errors: {:?}",
        module_ownership
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
            .collect::<Vec<_>>()
    );
    let mut instance_outputs: BTreeMap<String, OwnershipOutput> = BTreeMap::new();
    for instance in mono.instances() {
        let output = check_ownership_instance(
            &parsed.module,
            &interface,
            &catalog,
            &typed,
            &instance.canonical,
            &instance.substitutions,
        );
        assert!(
            output.diagnostics.iter().next().is_none(),
            "instance ownership errors: {:?}",
            output
                .diagnostics
                .iter()
                .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
                .collect::<Vec<_>>()
        );
        instance_outputs.insert(instance.symbol.clone(), output);
    }
    let ownership =
        ClosureOwnershipFacts::from_outputs(&mono, &module_ownership, &instance_outputs);
    Analyzed {
        module: parsed.module,
        interface,
        catalog,
        typed,
        mono,
        ownership,
    }
}

fn generate(source: &str) -> Result<ClosureEnvironmentProgram, String> {
    let analyzed = analyze(source);
    match generate_closure_environments(
        &analyzed.module,
        &analyzed.interface,
        &analyzed.catalog,
        &analyzed.typed,
        &analyzed.mono,
        &analyzed.ownership,
    ) {
        Ok(program) => {
            assert!(
                validate_closure_environments(&program).is_empty(),
                "generated program must validate"
            );
            Ok(program)
        }
        Err(errors) => Err(format!(
            "source diagnostics: {:?}; internal: {:?}",
            errors
                .diagnostics
                .iter()
                .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
                .collect::<Vec<_>>(),
            errors.internal_errors
        )),
    }
}

fn only_environment(program: &ClosureEnvironmentProgram) -> &ClosureEnvironment {
    assert_eq!(program.environments.len(), 1);
    program.environments.values().next().expect("environment")
}

fn environment_with_field<'a>(
    program: &'a ClosureEnvironmentProgram,
    name: &str,
) -> &'a ClosureEnvironment {
    program
        .environments
        .values()
        .find(|environment| environment.fields.iter().any(|field| field.name == name))
        .unwrap_or_else(|| panic!("missing environment with field {name}"))
}

#[test]
fn empty_and_copy_move_environments_are_deterministic_with_canonical_layout() {
    let source = "\
define main giving nothing
    remember empty = taking value as whole number giving value plus 1
    remember factor as whole number = 10
    remember label as text = \"x\"
    remember mixed = taking value as whole number
        when label is equal to \"x\"
            give back value multiplied by factor
        end
        give back 0
    end
    remember moved_label as text = \"y\"
    remember moved = taking giving moved_label
end
";
    let first = generate(source).expect("valid closure environments");
    let second = generate(source).expect("deterministic regeneration");
    assert_eq!(first, second, "generation must be deterministic");

    let empty = first
        .environments
        .values()
        .find(|environment| environment.is_empty())
        .expect("empty closure environment");
    assert_eq!(empty.storage_policy, StoragePolicy::NoStorage);
    assert_eq!(empty.layout.size, 0);
    assert_eq!(empty.layout.align, 1);
    assert!(empty.fields.is_empty());
    assert!(empty.initialization.steps.is_empty());
    assert!(empty.initialization.initial_field_states.is_empty());
    assert!(empty.initialization.final_field_states.is_empty());
    assert_eq!(
        empty.environment_id.as_str(),
        format!("{}", empty.environment_id)
    );

    let mixed = environment_with_field(&first, "label");
    assert_eq!(mixed.fields.len(), 2);
    assert_eq!(mixed.fields[0].field_index, 0);
    assert_eq!(mixed.fields[0].name, "label");
    assert_eq!(mixed.fields[0].ty, sushi_hir::Type::Text);
    assert_eq!(
        mixed.fields[0].ownership,
        sushi_types::CaptureOwnership::Owned
    );
    assert_eq!(mixed.fields[0].offset, 0);
    assert_eq!(mixed.fields[0].size, 8);
    assert_eq!(mixed.fields[0].align, 8);
    assert_eq!(mixed.fields[1].field_index, 1);
    assert_eq!(mixed.fields[1].name, "factor");
    assert_eq!(mixed.fields[1].ty, sushi_hir::Type::WholeNumber);
    assert_eq!(
        mixed.fields[1].ownership,
        sushi_types::CaptureOwnership::Copy
    );
    assert_eq!(mixed.fields[1].offset, 8);
    assert_eq!(mixed.fields[1].size, 8);
    assert_eq!(mixed.fields[1].align, 8);
    assert_eq!(mixed.layout.target, "x86_64-linux-gnu (System V)");
    assert_eq!(mixed.layout.size, 16);
    assert_eq!(mixed.layout.align, 8);
    assert_eq!(mixed.storage_policy, StoragePolicy::Deferred);
    assert_eq!(
        mixed.field_index_for_variable(mixed.fields[0].variable),
        Some(0)
    );

    let plan = &mixed.initialization;
    assert_eq!(plan.steps.len(), 2);
    assert_eq!(
        plan.initial_field_states,
        vec![OwnershipState::Uninitialized; 2]
    );
    assert_eq!(
        plan.final_field_states,
        vec![OwnershipState::Initialized; 2]
    );
    let label_step = &plan.steps[0];
    assert_eq!(label_step.order, 0);
    assert_eq!(label_step.field_index, 0);
    assert_eq!(label_step.field_name, "label");
    assert_eq!(label_step.field_type, sushi_hir::Type::Text);
    assert_eq!(label_step.operation, InitializationOperation::Move);
    assert_eq!(label_step.source_state_before, OwnershipState::Initialized);
    assert_eq!(label_step.source_state_after, OwnershipState::Moved);
    assert_eq!(label_step.field_state_before, OwnershipState::Uninitialized);
    assert_eq!(label_step.field_state_after, OwnershipState::Initialized);
    match &label_step.source {
        InitializationSource::Binding { name, .. } => assert_eq!(name, "label"),
        other => panic!("expected binding source, found {other:?}"),
    }
    let factor_step = &plan.steps[1];
    assert_eq!(factor_step.operation, InitializationOperation::Copy);
    assert_eq!(factor_step.source_state_before, OwnershipState::Initialized);
    assert_eq!(factor_step.source_state_after, OwnershipState::Initialized);

    assert_eq!(plan.initialized_fields_after(0), Vec::<usize>::new());
    assert_eq!(plan.initialized_fields_after(1), vec![0]);
    assert_eq!(plan.initialized_fields_after(2), vec![0, 1]);
    assert_eq!(plan.initialized_fields_after(99), vec![0, 1]);
    assert_eq!(
        plan.field_states_after(1),
        vec![OwnershipState::Initialized, OwnershipState::Uninitialized]
    );
    assert_eq!(
        plan.field_states_after(2),
        vec![OwnershipState::Initialized, OwnershipState::Initialized]
    );

    let moved = first
        .environments
        .values()
        .find(|environment| {
            environment.fields.len() == 1 && environment.fields[0].name == "moved_label"
        })
        .expect("single label move environment");
    assert_eq!(
        moved.fields[0].ownership,
        sushi_types::CaptureOwnership::Owned
    );
    assert_eq!(
        moved.initialization.steps[0].operation,
        InitializationOperation::Move
    );

    // Environment identities are stable and keyed independently of map order.
    let ids: Vec<&str> = first
        .environments
        .keys()
        .map(EnvironmentId::as_str)
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}

#[test]
fn nested_closures_link_parent_environments_and_read_enclosing_fields() {
    let source = "\
define main giving nothing
    remember outer_value as whole number = 7
    remember outer_callback = taking
        remember inner_callback = taking giving outer_value
        give back inner_callback
    end
end
";
    let program = generate(source).expect("nested closure environments");
    assert_eq!(program.environments.len(), 2);
    let outer = program
        .environments
        .values()
        .find(|environment| environment.parent_environment.is_none())
        .expect("outer environment");
    let inner = program
        .environments
        .values()
        .find(|environment| environment.parent_environment.is_some())
        .expect("inner environment");
    let outer_id = outer.environment_id.clone();
    let inner_id = inner.environment_id.clone();

    assert_eq!(outer.fields.len(), 1);
    assert_eq!(outer.fields[0].name, "outer_value");
    assert_eq!(outer.nested_environments, vec![inner_id.clone()]);
    assert_eq!(inner.parent_environment.as_ref(), Some(&outer_id));
    assert_eq!(inner.parent_closure, Some(outer.closure_id));
    assert_eq!(inner.fields.len(), 1);
    assert_eq!(inner.fields[0].name, "outer_value");
    assert_eq!(
        inner.initialization.steps[0].source,
        InitializationSource::EnclosingField {
            environment_id: outer_id.clone(),
            closure_id: outer.closure_id,
            field_index: 0,
        }
    );
    assert!(program.environments.contains_key(&outer_id));
    assert!(program.environments.contains_key(&inner_id));
    assert_eq!(program.instances.len(), 2);
}

#[test]
fn nested_closure_capturing_an_enclosing_local_uses_a_binding_source() {
    let source = "\
define main giving nothing
    remember outer_callback = taking
        remember local_value = 5
        give back taking giving local_value
    end
end
";
    let program = generate(source).expect("nested closure local capture");
    let outer = program
        .environments
        .values()
        .find(|environment| environment.is_empty())
        .expect("empty outer environment");
    let inner = program
        .environments
        .values()
        .find(|environment| environment.parent_environment.is_some())
        .expect("inner environment");
    assert!(outer.fields.is_empty());
    assert_eq!(outer.storage_policy, StoragePolicy::NoStorage);
    assert_eq!(inner.fields.len(), 1);
    assert_eq!(inner.fields[0].name, "local_value");
    match &inner.initialization.steps[0].source {
        InitializationSource::Binding { name, .. } => assert_eq!(name, "local_value"),
        other => panic!("expected binding source, found {other:?}"),
    }
    assert_eq!(
        outer.nested_environments,
        vec![inner.environment_id.clone()]
    );
}

#[test]
fn generic_instances_produce_concrete_environments_and_copy_move_modes() {
    let source = "\
define make of T with value as T giving function from () to T
    give back taking giving value
end
define main giving nothing
    remember whole_callback = make(42)
    remember text_callback = make(\"x\")
    show whole_callback()
    show text_callback()
end
";
    let program = generate(source).expect("generic closure environments");
    assert_eq!(program.environments.len(), 2);
    assert_eq!(program.instances.len(), 2);
    let whole = program
        .environments
        .values()
        .find(|environment| environment.fields[0].ty == sushi_hir::Type::WholeNumber)
        .expect("whole number environment");
    let text = program
        .environments
        .values()
        .find(|environment| environment.fields[0].ty == sushi_hir::Type::Text)
        .expect("text environment");
    assert_ne!(whole.environment_id, text.environment_id);
    assert_eq!(
        whole.fields[0].ownership,
        sushi_types::CaptureOwnership::Copy
    );
    assert_eq!(
        whole.initialization.steps[0].operation,
        InitializationOperation::Copy
    );
    assert_eq!(
        text.fields[0].ownership,
        sushi_types::CaptureOwnership::Owned
    );
    assert_eq!(
        text.initialization.steps[0].operation,
        InitializationOperation::Move
    );
    for environment in [whole, text] {
        let generic = environment
            .generic_instance
            .as_ref()
            .expect("generic instance identity");
        assert_eq!(generic.canonical, "main.make");
        assert_eq!(generic.symbol, environment.enclosing_symbol);
        assert_eq!(generic.arguments.len(), 1);
        assert!(!generic.arguments[0].contains_unresolved());
        assert!(
            generic
                .substitutions
                .iter()
                .all(|(_, ty)| !ty.contains_unresolved())
        );
        assert!(
            program
                .environment_for_closure(&environment.enclosing_symbol, environment.closure_id)
                .is_some()
        );
    }
}

#[test]
fn implementation_method_closures_are_keyed_by_the_lowering_method_symbol() {
    let source = "\
define contract Producer
    define callback giving function from (whole number) to whole number
end
define structure Offset
    value is whole number
end
implement Producer for Offset
    define callback giving function from (whole number) to whole number
        remember base = this.value
        give back taking value as whole number giving value plus base
    end
end
define main giving nothing
    remember offset = Offset(value = 3)
end
";
    let program = generate(source).expect("method closure environment");
    assert_eq!(program.environments.len(), 1);
    let environment = only_environment(&program);
    assert_eq!(environment.fields.len(), 1);
    assert_eq!(environment.fields[0].name, "base");
    assert_eq!(environment.fields[0].ty, sushi_hir::Type::WholeNumber);
    assert!(
        environment
            .enclosing_symbol
            .starts_with("__impl__main.Producer__"),
        "unexpected enclosing symbol {}",
        environment.enclosing_symbol
    );
    assert!(environment.enclosing_symbol.ends_with("__callback"));
    assert_eq!(
        environment.initialization.steps[0].operation,
        InitializationOperation::Copy
    );
}

#[test]
fn canonical_copy_classification_accounts_for_cleanup_implementations() {
    let source = "\
define structure Point
    x is whole number
end
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show this.label
    end
end
define main giving nothing
    remember point = Point(x = 1)
    remember tracked = Tracked(label = \"x\")
    remember point_callback = taking giving point
    show point.x
end
";
    let program = generate(source).expect("canonical ownership closure environments");
    let point = environment_with_field(&program, "point");
    assert_eq!(
        point.fields[0].ownership,
        sushi_types::CaptureOwnership::Copy
    );
    assert_eq!(
        point.initialization.steps[0].operation,
        InitializationOperation::Copy
    );
}

#[test]
fn validator_rejects_malformed_generated_representations() {
    let source = "\
define main giving nothing
    remember factor as whole number = 10
    remember label as text = \"x\"
    remember mixed = taking value as whole number
        when label is equal to \"x\"
            give back value multiplied by factor
        end
        give back 0
    end
end
";
    let valid = generate(source).expect("valid environment");
    assert!(validate_closure_environments(&valid).is_empty());

    let id = valid
        .environments
        .keys()
        .next()
        .expect("environment id")
        .clone();

    let mut overlap = valid.clone();
    overlap
        .environments
        .get_mut(&id)
        .expect("environment")
        .fields[1]
        .offset = 0;
    assert!(
        validate_closure_environments(&overlap)
            .iter()
            .any(|error| error.contains("overlaps a preceding field")),
        "{:?}",
        validate_closure_environments(&overlap)
    );

    let mut bad_layout = valid.clone();
    bad_layout
        .environments
        .get_mut(&id)
        .expect("environment")
        .layout
        .align = 0;
    assert!(
        validate_closure_environments(&bad_layout)
            .iter()
            .any(|error| error.contains("invalid layout alignment"))
    );

    let mut bad_storage = valid.clone();
    bad_storage
        .environments
        .get_mut(&id)
        .expect("environment")
        .storage_policy = StoragePolicy::NoStorage;
    assert!(
        validate_closure_environments(&bad_storage)
            .iter()
            .any(|error| error.contains("cannot use NoStorage"))
    );

    let mut duplicate_step = valid.clone();
    {
        let plan = &mut duplicate_step
            .environments
            .get_mut(&id)
            .expect("environment")
            .initialization;
        plan.steps[1] = plan.steps[0].clone();
    }
    let errors = validate_closure_environments(&duplicate_step);
    assert!(
        errors.iter().any(|error| error.contains("more than once")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|error| error.contains("missing field 1")),
        "{errors:?}"
    );

    let mut missing_step = valid.clone();
    missing_step
        .environments
        .get_mut(&id)
        .expect("environment")
        .initialization
        .steps
        .pop();
    assert!(
        validate_closure_environments(&missing_step)
            .iter()
            .any(|error| error.contains("missing field 1"))
    );

    let mut wrong_operation = valid.clone();
    wrong_operation
        .environments
        .get_mut(&id)
        .expect("environment")
        .initialization
        .steps[0]
        .operation = InitializationOperation::Copy;
    assert!(
        validate_closure_environments(&wrong_operation)
            .iter()
            .any(|error| error.contains("uses Copy but ownership requires Move")),
        "{:?}",
        validate_closure_environments(&wrong_operation)
    );

    let mut bad_transition = valid.clone();
    bad_transition
        .environments
        .get_mut(&id)
        .expect("environment")
        .initialization
        .steps[0]
        .source_state_after = OwnershipState::Initialized;
    assert!(
        validate_closure_environments(&bad_transition)
            .iter()
            .any(|error| error.contains("must transition source Initialized -> Moved"))
    );

    let mut bad_source = valid.clone();
    {
        let environment = valid.environments.get(&id).expect("environment");
        let other_id = environment.environment_id.clone();
        let entered = bad_source.environments.get_mut(&id).expect("environment");
        entered.initialization.steps[0].source = InitializationSource::EnclosingField {
            environment_id: other_id,
            closure_id: environment.closure_id,
            field_index: 0,
        };
    }
    assert!(
        validate_closure_environments(&bad_source)
            .iter()
            .any(|error| error.contains("is not an enclosing environment"))
    );

    let mut unresolved = valid.clone();
    unresolved
        .environments
        .get_mut(&id)
        .expect("environment")
        .fields[0]
        .ty = sushi_hir::Type::Parameter("T".to_owned());
    let errors = validate_closure_environments(&unresolved);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("has unresolved type")),
        "{errors:?}"
    );

    let mut bad_identity = valid.clone();
    let environment = bad_identity.environments.remove(&id).expect("environment");
    let other_id = EnvironmentId("__sushi_env__wrong".to_owned());
    bad_identity.environments.insert(other_id, environment);
    assert!(
        validate_closure_environments(&bad_identity)
            .iter()
            .any(|error| error.contains("map key")
                || error.contains("canonical structural identity"))
    );

    let mut bad_instance = valid.clone();
    bad_instance.instances.clear();
    assert!(
        validate_closure_environments(&bad_instance)
            .iter()
            .any(|error| error.contains("has no concrete instance index entry"))
    );
}

#[test]
fn validator_rejects_broken_nested_links() {
    let source = "\
define main giving nothing
    remember outer_value as whole number = 7
    remember outer_callback = taking
        remember inner_callback = taking giving outer_value
        give back inner_callback
    end
end
";
    let valid = generate(source).expect("nested environment");
    let inner_id = valid
        .environments
        .values()
        .find(|environment| environment.parent_environment.is_some())
        .expect("inner")
        .environment_id
        .clone();
    let outer_id = valid
        .environments
        .values()
        .find(|environment| environment.parent_environment.is_none())
        .expect("outer")
        .environment_id
        .clone();

    let mut missing_child = valid.clone();
    missing_child
        .environments
        .get_mut(&outer_id)
        .expect("outer")
        .nested_environments
        .clear();
    assert!(
        validate_closure_environments(&missing_child)
            .iter()
            .any(|error| error.contains("does not list child")),
        "{:?}",
        validate_closure_environments(&missing_child)
    );

    let mut missing_parent = valid.clone();
    missing_parent
        .environments
        .get_mut(&inner_id)
        .expect("inner")
        .parent_environment = Some(EnvironmentId("__sushi_env__missing".to_owned()));
    let errors = validate_closure_environments(&missing_parent);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("references missing parent environment")),
        "{errors:?}"
    );

    let mut bad_source_field = valid.clone();
    let entered = bad_source_field
        .environments
        .get_mut(&inner_id)
        .expect("inner");
    match &mut entered.initialization.steps[0].source {
        InitializationSource::EnclosingField { field_index, .. } => *field_index = 9,
        other => panic!("expected enclosing field source, found {other:?}"),
    }
    assert!(
        validate_closure_environments(&bad_source_field)
            .iter()
            .any(|error| error.contains("does not exist"))
    );
}
