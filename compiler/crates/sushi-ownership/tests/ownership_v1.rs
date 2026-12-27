use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::collect_module_interface;
use sushi_ownership::check_ownership;
use sushi_source::FileId;
use sushi_syntax::parse;
use sushi_types::check_module;

const FILE: FileId = FileId::from_raw(0);

fn diagnostics(source: &str) -> Vec<(String, String)> {
    let parsed = parse(source, FILE);
    assert!(
        parsed.diagnostics.is_empty(),
        "syntax errors: {:?}",
        parsed
            .diagnostics
            .iter()
            .map(|d| (d.code.as_str(), &d.message))
            .collect::<Vec<_>>()
    );
    let catalog = BTreeMap::new();
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
    let typed = check_module(&parsed.module, &interface, &catalog);
    let owned = check_ownership(&parsed.module, &interface, &catalog, &typed);
    bag.iter()
        .chain(typed.diagnostics.iter())
        .chain(owned.diagnostics.iter())
        .map(|d| (d.code.as_str().to_owned(), d.message.clone()))
        .collect()
}

fn assert_has(source: &str, code: &str) {
    let found = diagnostics(source);
    assert!(
        found.iter().any(|(actual, _)| actual == code),
        "expected {code}, found {found:?}"
    );
}

fn assert_clean(source: &str) {
    let found = diagnostics(source);
    assert!(found.is_empty(), "unexpected diagnostics {found:?}");
}

#[test]
fn branch_sensitive_moves_and_reinitialization() {
    assert_has(
        "define main giving nothing\n    remember v as text = \"x\"\n    when true\n        remember taken = v\n    end\n    show v\nend\n",
        "E0400",
    );
    assert_clean(
        "define main giving nothing\n    remember v as text = \"x\"\n    when true\n        remember taken = v\n        set v to \"y\"\n    end\n    show v\nend\n",
    );
}

#[test]
fn loop_fixpoint_catches_second_iteration_moves_and_accepts_reinit() {
    assert_has(
        "define main giving nothing\n    remember v as text = \"x\"\n    repeat for each i from 0 to 1\n        show v\n        remember taken = v\n    end\nend\n",
        "E0400",
    );
    assert_clean(
        "define main giving nothing\n    remember v as text = \"x\"\n    repeat for each i from 0 to 1\n        remember taken = v\n        set v to \"y\"\n        show v\n    end\nend\n",
    );
}

#[test]
fn partial_moves_nested_fields_and_reinitialization() {
    let positive = "\
define structure Inner
    label is text
    count is whole number
end
define structure Outer
    inner is Inner
    note is text
end
define main giving nothing
    remember outer = Outer(inner = Inner(label = \"a\", count = 1), note = \"n\")
    remember label = outer.inner.label
    show outer.inner.count
    set outer.inner.label to \"b\"
    show outer.inner.label
    show label
end
";
    assert_clean(positive);
    let negative = "\
define structure Inner
    label is text
    count is whole number
end
define main giving nothing
    remember inner = Inner(label = \"a\", count = 1)
    remember label = inner.label
    show inner
end
";
    assert_has(negative, "E0400");
    let moved_field = "\
define structure Pair
    name is text
    age is whole number
end
define main giving nothing
    remember p = Pair(name = \"a\", age = 1)
    remember name = p.name
    show p.name
end
";
    assert_has(moved_field, "E0400");
}

#[test]
fn borrowing_aliasing_and_disjoint_fields() {
    assert_clean(
        "define take with a as borrowed text and b as borrowed text giving nothing\n    show a\n    show b\nend\ndefine main giving nothing\n    remember s as text = \"x\"\n    take(s, s)\n    show s\nend\n",
    );
    assert_has(
        "define both with a as borrowed text and b as changing text giving nothing\nend\ndefine main giving nothing\n    remember s as text = \"x\"\n    both(s, s)\nend\n",
        "E0403",
    );
    assert_has(
        "define both with a as changing text and b as changing text giving nothing\nend\ndefine main giving nothing\n    remember s as text = \"x\"\n    both(s, s)\nend\n",
        "E0403",
    );
    assert_clean(
        "define outer with x as changing whole number giving nothing\n    inner(x)\nend\ndefine inner with x as borrowed whole number giving nothing\n    show x\nend\ndefine main giving nothing\n    remember n = 1\n    outer(n)\n    show n\nend\n",
    );
    assert_clean(
        "define structure Pair\n    name is text\n    age is whole number\nend\ndefine borrow_name with p as borrowed Pair giving borrowed text\n    give back p.name\nend\ndefine main giving nothing\n    remember p = Pair(name = \"a\", age = 1)\n    remember r = borrow_name(p)\n    show p.age\n    show r\nend\n",
    );
    assert_has(
        "define borrow_name with p as borrowed Pair giving borrowed text\n    give back p.name\nend\ndefine structure Pair\n    name is text\n    age is whole number\nend\ndefine main giving nothing\n    remember p = Pair(name = \"a\", age = 1)\n    remember r = borrow_name(p)\n    set p to Pair(name = \"b\", age = 2)\n    show r\nend\n",
        "E0403",
    );
}

#[test]
fn borrow_return_lifetimes_and_dangling_rejection() {
    assert_clean(
        "define head with value as borrowed text giving borrowed text\n    give back value\nend\ndefine main giving nothing\n    remember s = \"abc\"\n    show head(s)\nend\n",
    );
    assert_clean(
        "define structure BoxedText\n    label is text\nend\ndefine get_label with item as borrowed BoxedText giving borrowed text\n    give back item.label\nend\ndefine main giving nothing\n    remember b = BoxedText(label = \"x\")\n    show get_label(b)\nend\n",
    );
    assert_has(
        "define dangle giving borrowed text\n    remember local_text = \"abc\"\n    give back local_text\nend\ndefine main giving nothing\n    show dangle()\nend\n",
        "E0405",
    );
}

#[test]
fn parameter_ownership_and_use_after_destruction_or_move() {
    assert_has(
        "define take with item as borrowed text giving nothing\n    remember copy_item = item\n    show copy_item\nend\n",
        "E0404",
    );
    assert_has(
        "define consume with item as text giving nothing\n    show item\nend\ndefine main giving nothing\n    remember s as text = \"x\"\n    consume(s)\n    show s\nend\n",
        "E0400",
    );
    assert_has(
        "define main giving nothing\n    remember s as text = \"x\"\n    remember t = s\n    remember u = s\nend\n",
        "E0400",
    );
}

#[test]
fn conditional_initialization_and_attempt_flow() {
    assert_has(
        "define produce giving result of whole number or text\n    give back success(1)\nend\ndefine main giving nothing\n    attempt produce() as value\n    otherwise problem\n        show problem\n    end\n    remember copied = value\n    show copied\nend\n",
        "E0401",
    );
    assert_clean(
        "define produce giving result of whole number or text\n    give back success(1)\nend\ndefine main giving nothing\n    attempt produce() as value\n    otherwise problem\n        give back\n    end\n    remember copied = value\n    show copied\nend\n",
    );
}
