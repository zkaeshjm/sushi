use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, collect_module_interface};
use sushi_ownership::check_ownership;
use sushi_source::{FileId, SourceMap};
use sushi_syntax::{parse, parse_file};
use sushi_types::check_module;

const FILE: FileId = FileId::from_raw(0);

fn ownership_codes(source: &str) -> Vec<String> {
    let parsed = parse(source, FILE);
    assert!(
        parsed.diagnostics.is_empty(),
        "syntax errors: {:?}",
        parsed
            .diagnostics
            .iter()
            .map(|d| (&d.code, &d.message))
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
        .map(|diagnostic| diagnostic.code.as_str().to_owned())
        .collect()
}

#[test]
fn positive_ownership_move_and_borrow_patterns_are_accepted() {
    let cases = [
        "define main giving nothing\n    remember a = 1\n    remember b = a\n    show a\n    show b\nend\n",
        "define main giving nothing\n    remember a as text = \"hello\"\n    remember b = a\n    show b\nend\n",
        "define take with value as whole number and text_value as borrowed text giving nothing\n    show text_value\nend\ndefine main giving nothing\n    remember x = 1\n    remember s = \"ok\"\n    take(x, s)\n    show x\n    show s\nend\n",
        "define bump with value as changing whole number giving nothing\n    set value to value plus 1\nend\ndefine main giving nothing\n    remember x = 1\n    bump(x)\n    show x\nend\n",
        "define main giving nothing\n    remember items as list of whole number = [1, 2]\n    repeat for each item in items\n        show item\n    end\n    show items.length()\n    repeat for each changing item in items\n        set item to item plus 1\n    end\n    show items[0]\nend\n",
        "define main giving nothing\n    remember items as list of whole number = [1, 2]\n    repeat for each item in moving items\n        show item\n    end\nend\n",
        "define find giving result of whole number or text\n    give back success(1)\nend\ndefine main giving nothing\n    attempt find() as value\n    otherwise problem\n        give back\n    end\n    show value\nend\n",
        "define main giving nothing\n    remember prefix as text = \"x\"\n    remember callback as function from (whole number) to text = taking value as whole number giving prefix joined with convert value to text\n    show callback(1)\n    show callback(2)\nend\n",
    ];
    for source in cases {
        let codes = ownership_codes(source);
        assert!(
            codes.is_empty(),
            "unexpected diagnostics {codes:?} for {source}"
        );
    }
}

#[test]
fn negative_ownership_cases_report_stable_codes() {
    let move_source = "define main giving nothing\n    remember a as text = \"hello\"\n    remember b = a\n    show a\nend\n";
    assert!(ownership_codes(move_source).contains(&"E0400".to_owned()));
    let borrowed_source = "define take with value as borrowed text giving nothing\n    remember copy_value = value\n    show copy_value\nend\n";
    assert!(ownership_codes(borrowed_source).contains(&"E0404".to_owned()));
    let mutate_source =
        "define bad with value as borrowed whole number giving nothing\n    set value to 2\nend\n";
    assert!(ownership_codes(mutate_source).contains(&"E0402".to_owned()));
    let moving_loop_source = "define main giving nothing\n    remember items as list of whole number = [1]\n    repeat for each item in moving items\n        show items\n    end\nend\n";
    assert!(ownership_codes(moving_loop_source).contains(&"E0400".to_owned()));
    let changing_loop_source = "define main giving nothing\n    remember items as list of whole number = [1]\n    repeat for each changing item in items\n        set item to 1\n        show items\n    end\nend\n";
    assert!(ownership_codes(changing_loop_source).contains(&"E0403".to_owned()));
    let borrowing_loop_source = "define main giving nothing\n    remember items as list of whole number = [1]\n    repeat for each item in items\n        show item\n        set items[0] to 2\n    end\nend\n";
    assert!(ownership_codes(borrowing_loop_source).contains(&"E0403".to_owned()));
    let pattern_source = "define main giving nothing\n    remember label as text = \"x\"\n    inspect label\n    case value\n        remember copy_label = value\n        show copy_label\n    end\nend\n";
    assert!(ownership_codes(pattern_source).contains(&"E0404".to_owned()));
    let attempt_falls_source = "define produce giving result of whole number or text\n    give back success(1)\nend\ndefine main giving nothing\n    attempt produce() as value\n    otherwise problem\n        show problem\n    end\n    show value\nend\n";
    assert!(ownership_codes(attempt_falls_source).contains(&"E0401".to_owned()));
    let closure_source = "define main giving nothing\n    remember label as text = \"x\"\n    remember callback = taking giving label\n    show label\nend\n";
    assert!(ownership_codes(closure_source).contains(&"E0400".to_owned()));
    let region_source = "define main giving nothing\n    remember outer as list of whole number = new_list()\n    within scratch region\n        remember inner as list of whole number = new_list()\n        set outer to inner\n    end\nend\n";
    assert!(ownership_codes(region_source).contains(&"E0407".to_owned()));
    let sendable_source = "use module threads\ndefine main giving nothing\n    remember address_value = null pointer to whole number\n    remember handle = threads.start(taking giving address_value)\nend\n";
    assert!(ownership_codes(sendable_source).contains(&"E0406".to_owned()));
    let double_borrow_source = "define both with a as changing whole number and b as changing whole number giving nothing\nend\ndefine main giving nothing\n    remember x = 1\n    both(x, x)\nend\n";
    assert!(ownership_codes(double_borrow_source).contains(&"E0403".to_owned()));
}

#[test]
fn partial_field_moves_allow_other_fields_but_not_whole_aggregate() {
    let positive = "\
define structure Pair
    name is text
    age is whole number
end
define main giving nothing
    remember p = Pair(name = \"a\", age = 1)
    remember name = p.name
    remember age = p.age
    show name
    show age
end
";
    assert!(
        ownership_codes(positive).is_empty(),
        "{:?}",
        ownership_codes(positive)
    );
    let negative = "\
define structure Pair
    name is text
    age is whole number
end
define main giving nothing
    remember p = Pair(name = \"a\", age = 1)
    remember name = p.name
    show p
    show name
end
";
    assert!(ownership_codes(negative).contains(&"E0400".to_owned()));
}

#[test]
fn attempt_handler_paths_merge_initialization_states() {
    let source = "\
define produce giving result of whole number or text
    give back success(1)
end
define main giving nothing
    attempt produce() as value
    otherwise problem
        give back
    end
    show value
end
";
    assert!(
        ownership_codes(source).is_empty(),
        "{:?}",
        ownership_codes(source)
    );
    let source = "\
define produce giving result of whole number or text
    give back success(1)
end
define main giving nothing
    attempt produce() as value
    otherwise problem
        show problem
    end
    show value
end
";
    assert!(ownership_codes(source).contains(&"E0401".to_owned()));
}

#[test]
fn all_example_programs_pass_ownership_and_borrow_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let mut mains = Vec::new();
    for entry in fs::read_dir(&root).unwrap() {
        let main = entry.unwrap().path().join("main.sushi");
        if main.is_file() {
            mains.push(main);
        }
    }
    mains.sort();
    assert_eq!(mains.len(), 35);
    for main in mains {
        let directory = main.parent().unwrap();
        let source = fs::read_to_string(&main).unwrap();
        let mut catalog: BTreeMap<String, ModuleInterface> = BTreeMap::new();
        if source.contains("geometry.sushi") {
            let geometry_source = fs::read_to_string(directory.join("geometry.sushi")).unwrap();
            let parsed = parse(&geometry_source, FILE);
            let mut bag = DiagnosticBag::new();
            let interface =
                collect_module_interface(&parsed.module, "geometry", &catalog, &mut bag);
            assert!(bag.iter().next().is_none());
            catalog.insert("geometry".to_owned(), interface);
        }
        let mut sources = SourceMap::new();
        let file = sources.add_file(&main, &source).unwrap();
        let parsed = parse_file(&sources, file).unwrap();
        assert!(parsed.diagnostics.is_empty(), "{} syntax", main.display());
        let mut bag = DiagnosticBag::new();
        let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
        let typed = check_module(&parsed.module, &interface, &catalog);
        let owned = check_ownership(&parsed.module, &interface, &catalog, &typed);
        let mut messages = Vec::new();
        for diagnostic in bag
            .iter()
            .chain(typed.diagnostics.iter())
            .chain(owned.diagnostics.iter())
        {
            messages.push(format!(
                "{}: {} @ {:?}",
                diagnostic.code, diagnostic.message, diagnostic.primary.span
            ));
        }
        assert!(
            messages.is_empty(),
            "{}:\n{}",
            main.display(),
            messages.join("\n")
        );
    }
}
