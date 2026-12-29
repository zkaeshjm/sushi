use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{Type, collect_module_interface, standard_modules};
use sushi_ownership::check_ownership_instance;
use sushi_source::FileId;
use sushi_syntax::parse;
use sushi_types::check_module;

const FILE: FileId = FileId::from_raw(0);

#[test]
fn concrete_generic_instances_use_substituted_ownership_semantics() {
    let source = "\
define take_twice of T with value as T giving whole number
    remember first = value
    remember second = value
    give back 1
end
define main giving nothing
    remember answer = take_twice(1)
    show answer
end
";
    let parsed = parse(source, FILE);
    assert!(parsed.diagnostics.is_empty());
    let catalog = standard_modules();
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
    assert!(bag.iter().next().is_none());
    let typed = check_module(&parsed.module, &interface, &catalog);
    assert!(typed.diagnostics.iter().next().is_none());
    let canonical = interface.functions["take_twice"].canonical.clone();

    let whole = check_ownership_instance(
        &parsed.module,
        &interface,
        &catalog,
        &typed,
        &canonical,
        &[("T".to_owned(), Type::WholeNumber)],
    );
    assert!(
        whole.diagnostics.iter().next().is_none(),
        "copying a whole number through the same binding twice is valid: {:?}",
        whole
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>()
    );

    let text = check_ownership_instance(
        &parsed.module,
        &interface,
        &catalog,
        &typed,
        &canonical,
        &[("T".to_owned(), Type::Text)],
    );
    let codes: Vec<&str> = text
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert!(
        codes.contains(&"E0400"),
        "moving a concrete text value twice must be rejected, got {codes:?}"
    );
}

#[test]
fn borrowed_generic_parameters_reject_moves_for_every_concrete_type() {
    let source = "\
define steal of T with value as borrowed T giving whole number
    remember owned = value
    give back 1
end
define main giving nothing
    remember values as list of text = [\"a\"]
    show steal(values)
end
";
    let parsed = parse(source, FILE);
    assert!(parsed.diagnostics.is_empty());
    let catalog: BTreeMap<String, sushi_hir::ModuleInterface> = BTreeMap::new();
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
    assert!(bag.iter().next().is_none());
    let typed = check_module(&parsed.module, &interface, &catalog);
    assert!(typed.diagnostics.iter().next().is_none());
    let canonical = interface.functions["steal"].canonical.clone();
    let owned = check_ownership_instance(
        &parsed.module,
        &interface,
        &catalog,
        &typed,
        &canonical,
        &[("T".to_owned(), Type::List(Box::new(Type::Text)))],
    );
    let codes: Vec<&str> = owned
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert!(codes.contains(&"E0404"), "{codes:?}");
}
