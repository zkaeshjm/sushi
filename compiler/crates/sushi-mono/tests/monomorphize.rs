use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, Type, collect_module_interface, standard_modules};
use sushi_mono::{MAX_INSTANCE_DEPTH, MonoProgram, monomorphize, monomorphized_symbol};
use sushi_source::FileId;
use sushi_syntax::ast::Module;
use sushi_syntax::parse;
use sushi_types::{ResolvedCall, TypedProgram, check_module};

const FILE: FileId = FileId::from_raw(0);

fn frontend(source: &str) -> (Module, ModuleInterface, TypedProgram) {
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
    let catalog = standard_modules();
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
    assert!(
        bag.iter().next().is_none(),
        "interface errors: {:?}",
        bag.iter()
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
    (parsed.module, interface, typed)
}

fn mono(source: &str) -> Result<MonoProgram, DiagnosticBag> {
    let (module, interface, typed) = frontend(source);
    monomorphize(&module, &interface, &standard_modules(), &typed)
}

fn codes(bag: &DiagnosticBag) -> Vec<&str> {
    bag.iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect()
}

#[test]
fn closures_in_generic_functions_get_concrete_environment_descriptors() {
    let source = "\
define make of T with value as T giving function from () to T
    give back taking giving value
end
define main giving nothing
    remember whole_closure = make(42)
    remember text_closure = make(\"x\")
    show whole_closure()
    show text_closure()
end
";
    let (module, interface, typed) = frontend(source);
    let mono = monomorphize(&module, &interface, &standard_modules(), &typed)
        .expect("generic closure monomorphization succeeds");

    assert!(mono.validate_concrete_closure_environments().is_empty());
    let closures: Vec<_> = typed.closure_environments.keys().copied().collect();
    assert_eq!(closures.len(), 1);
    for instance in mono.instances() {
        let descriptor = mono
            .closure_environment(&instance.symbol, closures[0])
            .expect("concrete closure descriptor");
        assert_eq!(descriptor.fields.len(), 1);
        assert!(
            !descriptor.fields[0].ty.contains_unresolved(),
            "descriptor must be concrete: {:?}",
            descriptor.fields[0].ty
        );
    }
}

#[test]
fn concrete_instances_are_deduplicated_sorted_and_deterministic() {
    let source = "\
define identity of T with value as T giving T
    give back value
end
define combine of A, B with first as A and second as B giving A
    give back first
end
define main giving nothing
    remember a = identity(1)
    remember b = identity(2)
    remember c = identity(some(3))
    remember d = identity(\"text\")
    remember e = combine(4, \"x\")
    show a
    show b
    show c
    show d
    show e
end
";
    let first = mono(source).expect("monomorphization succeeds");
    let second = mono(source).expect("monomorphization succeeds deterministically");
    assert!(first.len() >= 4);
    let symbols: Vec<&str> = first
        .instances()
        .iter()
        .map(|instance| instance.symbol.as_str())
        .collect();
    let mut sorted = symbols.clone();
    sorted.sort_unstable();
    assert_eq!(
        symbols, sorted,
        "instances must be sorted deterministically"
    );
    assert_eq!(
        symbols,
        second
            .instances()
            .iter()
            .map(|instance| instance.symbol.as_str())
            .collect::<Vec<_>>()
    );
    let mut unique = symbols.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), symbols.len(), "symbols must be unique");

    let identity_whole = monomorphized_symbol("main.identity", &[Type::WholeNumber]);
    assert!(
        first
            .symbol_for("main.identity", &[Type::WholeNumber])
            .is_some()
    );
    assert!(first.symbol_for("main.identity", &[Type::Text]).is_some());
    assert!(
        first
            .symbol_for(
                "main.identity",
                &[Type::Option(Box::new(Type::WholeNumber))]
            )
            .is_some()
    );
    assert_eq!(first.symbol_for("main.identity", &[Type::Byte]), None);
    let instance = first
        .instances()
        .iter()
        .find(|instance| instance.symbol == identity_whole)
        .expect("whole-number identity instance");
    assert_eq!(instance.arguments, vec![Type::WholeNumber]);
    assert_eq!(
        instance.substitutions,
        vec![("T".to_owned(), Type::WholeNumber)]
    );
    let nested = first
        .instances()
        .iter()
        .find(|instance| {
            instance.canonical == "main.identity"
                && instance.arguments == vec![Type::Option(Box::new(Type::WholeNumber))]
        })
        .expect("nested option instance");
    assert!(nested.symbol.starts_with("__sushi_mono__"));
    assert!(
        nested
            .symbol
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    );
    let combine = first
        .instances()
        .iter()
        .find(|instance| instance.canonical == "main.combine")
        .expect("combine instance");
    assert_eq!(combine.arguments, vec![Type::WholeNumber, Type::Text]);
    assert_eq!(combine.substitutions.len(), 2);
}

#[test]
fn generic_recursion_and_mutual_calls_converge_when_arguments_stay_concrete() {
    let source = "\
define identity of T with value as T giving T
    give back value
end
define repeat_identity of T with value as T and times as whole number giving T
    when times is at most 0
        give back identity(value)
    end
    give back repeat_identity(identity(value), times minus 1)
end
define main giving nothing
    remember answer = repeat_identity(\"tail\", 3)
    show answer
end
";
    let program = mono(source).expect("converges");
    let repeat = program
        .instances()
        .iter()
        .filter(|instance| instance.canonical == "main.repeat_identity")
        .count();
    assert_eq!(repeat, 1, "self-recursion stays one cached instance");
    assert!(program.symbol_for("main.identity", &[Type::Text]).is_some());
}

#[test]
fn user_defined_bounds_are_validated_on_concrete_instances() {
    let source = "\
define contract Named
    define name giving text
end
define structure Person
    full_name is text
end
implement Named for Person
    define name giving text
        give back clone(this.full_name)
    end
end
define describe of T following Named with value as borrowed T giving text
    give back value.name()
end
define main giving nothing
    remember person = Person(full_name = \"Ada\")
    show describe(person)
end
";
    let program = mono(source).expect("concrete Person satisfies Named");
    assert_eq!(program.len(), 1);
    assert_eq!(program.instances()[0].canonical, "main.describe");
    assert_eq!(
        program.instances()[0].arguments,
        vec![Type::Named {
            name: "main.Person".to_owned(),
            arguments: Vec::new(),
        }]
    );
}

#[test]
fn monomorphizer_rejects_missing_bounds_unresolved_arguments_and_wrong_arity() {
    // Missing bound on a concrete call.
    let (module, interface, mut typed) = frontend(
        "\
define add of T following Addable with a as T and b as T giving T
    give back a plus b
end
define main giving nothing
    remember total = add(1, 2)
    show total
end
",
    );
    let catalog = standard_modules();
    let call_id = *typed
        .calls
        .iter()
        .find_map(|(id, call)| {
            matches!(call, ResolvedCall::Function { canonical, .. } if canonical == "main.add")
                .then_some(id)
        })
        .expect("add call");
    if let Some(ResolvedCall::Function { type_arguments, .. }) = typed.calls.get_mut(&call_id) {
        type_arguments[0] = Type::Text;
    }
    let diagnostics = monomorphize(&module, &interface, &catalog, &typed)
        .expect_err("text does not implement Addable");
    assert_eq!(codes(&diagnostics), vec!["E0305"]);

    // Unresolved type parameter leaked into a concrete call.
    let (module, interface, mut typed) = frontend(
        "\
define identity of T with value as T giving T
    give back value
end
define main giving nothing
    remember answer = identity(1)
    show answer
end
",
    );
    let call_id = *typed
        .calls
        .iter()
        .find_map(|(id, call)| {
            matches!(call, ResolvedCall::Function { canonical, .. } if canonical == "main.identity")
                .then_some(id)
        })
        .expect("identity call");
    if let Some(ResolvedCall::Function { type_arguments, .. }) = typed.calls.get_mut(&call_id) {
        type_arguments[0] = Type::Parameter("T".to_owned());
    }
    let diagnostics = monomorphize(&module, &interface, &catalog, &typed)
        .expect_err("unresolved parameter is rejected");
    assert_eq!(codes(&diagnostics), vec!["E0306"]);

    // Wrong arity in resolved type arguments.
    let (module, interface, mut typed) = frontend(
        "\
define identity of T with value as T giving T
    give back value
end
define main giving nothing
    remember answer = identity(1)
    show answer
end
",
    );
    let call_id = *typed
        .calls
        .iter()
        .find_map(|(id, call)| {
            matches!(call, ResolvedCall::Function { canonical, .. } if canonical == "main.identity")
                .then_some(id)
        })
        .expect("identity call");
    if let Some(ResolvedCall::Function { type_arguments, .. }) = typed.calls.get_mut(&call_id) {
        type_arguments.clear();
    }
    let diagnostics =
        monomorphize(&module, &interface, &catalog, &typed).expect_err("wrong arity is rejected");
    assert_eq!(codes(&diagnostics), vec!["E0318"]);
}

#[test]
fn expanding_recursion_reports_chain_and_terminates() {
    let source = "\
define grow of T with value as T giving whole number
    remember wrapped = some(value)
    give back grow(wrapped)
end
define main giving nothing
    show grow(1)
end
";
    let diagnostics = mono(source).expect_err("must not converge");
    let codes = codes(&diagnostics);
    assert_eq!(codes, vec!["E0319"]);
    let message = diagnostics
        .iter()
        .next()
        .expect("diagnostic")
        .message
        .clone();
    assert!(
        message.contains(&format!("exceeded nesting limit {MAX_INSTANCE_DEPTH}"))
            || message.contains("more than"),
        "{message}"
    );
    assert!(message.contains("instantiation chain"), "{message}");
}

#[test]
fn imported_generic_functions_are_rejected_with_invalid_instantiation() {
    let library = frontend(
        "\
public define identity of T with value as T giving T
    give back value
end
",
    );
    let library_interface = library.1;
    let mut catalog = standard_modules();
    catalog.insert("library".to_owned(), library_interface);

    let parsed = parse(
        "\
use module library from \"library.sushi\" as lib
define main giving nothing
    remember answer = lib.identity(7)
    show answer
end
",
        FILE,
    );
    assert!(parsed.diagnostics.is_empty());
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
    assert!(bag.iter().next().is_none());
    let typed = check_module(&parsed.module, &interface, &catalog);
    assert!(typed.diagnostics.iter().next().is_none());
    let diagnostics = monomorphize(&parsed.module, &interface, &catalog, &typed)
        .expect_err("imported generic bodies are not available natively");
    assert_eq!(codes(&diagnostics), vec!["E0318"]);
}

#[test]
fn symbol_encoding_is_injective_for_punctuation_underscores_and_types() {
    let cases = [
        ("a.b", vec![Type::WholeNumber]),
        ("a_b", vec![Type::WholeNumber]),
        ("a__b", vec![Type::WholeNumber]),
        ("a_b.c", vec![Type::WholeNumber]),
        ("a.b", vec![Type::Text]),
        ("a.b", vec![Type::Option(Box::new(Type::WholeNumber))]),
        (
            "a.b",
            vec![Type::Named {
                name: "x_y".to_owned(),
                arguments: vec![Type::WholeNumber],
            }],
        ),
        (
            "a.b",
            vec![Type::Named {
                name: "x.y".to_owned(),
                arguments: vec![Type::WholeNumber],
            }],
        ),
        (
            "a.b",
            vec![Type::Named {
                name: "x_y".to_owned(),
                arguments: vec![Type::Text],
            }],
        ),
        (
            "a.b",
            vec![Type::Named {
                name: "x_y".to_owned(),
                arguments: vec![Type::WholeNumber, Type::Text],
            }],
        ),
    ];
    let mut seen = BTreeMap::new();
    for (canonical, arguments) in cases {
        let symbol = monomorphized_symbol(canonical, &arguments);
        assert!(
            symbol
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_'),
            "{symbol}"
        );
        assert_eq!(
            seen.insert(symbol.clone(), (canonical, arguments.clone())),
            None,
            "collision for {symbol}"
        );
        assert_eq!(symbol, monomorphized_symbol(canonical, &arguments));
    }
}
