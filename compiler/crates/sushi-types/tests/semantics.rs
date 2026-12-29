use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sushi_diagnostics::{DiagnosticBag, HumanRenderer};
use sushi_hir::{ModuleInterface, collect_module_interface};
use sushi_source::{FileId, SourceMap};
use sushi_syntax::{parse, parse_file};
use sushi_types::{ResolvedCall, check_module};

const FILE: FileId = FileId::from_raw(0);

fn check(source: &str) -> (sushi_types::TypedProgram, DiagnosticBag) {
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
    (typed, bag)
}

fn codes(bag: &DiagnosticBag, typed: &sushi_types::TypedProgram) -> Vec<String> {
    bag.iter()
        .chain(typed.diagnostics.iter())
        .map(|d| d.code.as_str().to_owned())
        .collect()
}

#[test]
fn type_checks_core_programs_and_records_expression_types() {
    let source = "\
define identity of T with value as T giving T
    give back value
end
define main giving nothing
    remember answer = identity(42)
    remember pair = Pair(first = answer, second = \"text\")
    show pair.first
    remember callback = taking value as whole number giving value plus 1
    remember outcome = callback(4)
end
define structure Pair of First, Second
    first is First
    second is Second
end
";
    let (typed, bag) = check(source);
    assert!(
        bag.iter().next().is_none(),
        "unexpected interface diagnostics"
    );
    let rendered = typed
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.message.clone()))
        .collect::<Vec<_>>();
    assert!(typed.diagnostics.iter().next().is_none(), "{rendered:?}");
    assert!(!typed.expression_types.is_empty());
    // Generic instantiation records concrete type arguments.
    let call = typed
        .calls
        .values()
        .find(|call| matches!(call, ResolvedCall::Function { canonical, .. } if canonical == "main.identity"))
        .expect("identity call");
    match call {
        ResolvedCall::Function { type_arguments, .. } => {
            assert_eq!(type_arguments[0].to_string(), "whole number");
        }
        _ => unreachable!(),
    }
}

#[test]
fn closure_metadata_records_copy_move_and_nested_captures() {
    let source = "\
define main giving nothing
    remember factor = 10
    remember prefix = \"value: \"
    remember first = taking value as whole number giving value multiplied by factor
    remember second = taking
        remember nested = taking giving prefix
        give back nested
    end
    show first(2)
    remember nested_result = second()
    show nested_result()
end
";
    let (typed, bag) = check(source);
    assert!(bag.iter().next().is_none());
    assert!(
        typed.diagnostics.iter().next().is_none(),
        "unexpected diagnostics: {:?}",
        typed
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.clone()))
            .collect::<Vec<_>>()
    );

    assert_eq!(typed.closure_captures.len(), 3);
    let first_descriptor = typed
        .closure_captures
        .values()
        .find(|captures| captures.iter().any(|capture| capture.name == "factor"))
        .expect("factor capture");
    assert_eq!(first_descriptor.len(), 1);
    assert_eq!(
        first_descriptor[0].ownership,
        sushi_types::CaptureOwnership::Copy
    );

    let prefix_descriptor = typed
        .closure_captures
        .values()
        .find(|captures| captures.iter().any(|capture| capture.name == "prefix"))
        .expect("prefix capture");
    assert_eq!(
        prefix_descriptor[0].ownership,
        sushi_types::CaptureOwnership::Owned
    );

    assert!(typed.closure_environments.iter().all(|(id, descriptor)| {
        descriptor.closure_id == *id
            && descriptor.fields.len()
                == descriptor
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(index, field)| field.field_index == *index)
                    .count()
    }));
    assert!(typed.validate_closure_metadata().is_empty());
}

#[test]
fn negative_type_cases_report_stable_codes() {
    let cases: &[(&str, &str)] = &[
        (
            "define main giving nothing\n    remember x as whole number = \"text\"\nend\n",
            "E0300",
        ),
        (
            "define main giving nothing\n    show missing\nend\n",
            "E0200",
        ),
        (
            "define main giving nothing\n    when 1\n        show 1\n    end\nend\n",
            "E0311",
        ),
        (
            "define main giving nothing\n    remember x as whole number = true plus false\nend\n",
            "E0309",
        ),
        (
            "define main giving nothing\n    remember x = convert \"text\" to whole number\nend\n",
            "E0310",
        ),
        (
            "define structure Point\n    x is whole number\nend\ndefine main giving nothing\n    remember p = Point(x = 1)\n    show p.y\nend\n",
            "E0301",
        ),
        (
            "define main giving nothing\n    remember p = 1\n    show p.nope()\nend\n",
            "E0304",
        ),
        (
            "define f with a as whole number giving nothing\nend\ndefine main giving nothing\n    f(1, 2)\nend\n",
            "E0303",
        ),
        (
            "define f with a as whole number giving nothing\nend\ndefine main giving nothing\n    f(a = 1)\nend\n",
            "E0314",
        ),
        (
            "define choice Shape\n    case circle with radius as decimal\nend\ndefine main giving nothing\n    remember s = Shape.square()\nend\n",
            "E0302",
        ),
        (
            "define structure Plain\n    x is whole number\nend\ndefine describe of T following Displayable with value as borrowed T giving text\n    give back value.to_text()\nend\ndefine main giving nothing\n    remember p = Plain(x = 1)\n    show describe(p)\nend\n",
            "E0305",
        ),
        (
            "define main giving nothing\n    inspect some(1)\n    case some(x)\n        show x\n    end\nend\n",
            "E0307",
        ),
        (
            "define main giving nothing\n    inspect some(1)\n    case some(x)\n        show x\n    case some(y)\n        show y\n    case none\n        show 0\n    end\nend\n",
            "E0308",
        ),
        (
            "define f giving whole number\n    when true\n        give back 1\n    end\nend\n",
            "E0312",
        ),
        (
            "define main giving nothing\n    remember x = 1\n    show x()\nend\n",
            "E0313",
        ),
        ("define structure Node\n    next is Node\nend\n", "E0315"),
        (
            "define main giving nothing\n    remember x = none\nend\n",
            "E0306",
        ),
        ("constant BOXED = box(1)\n", "E0317"),
    ];
    for (source, expected) in cases {
        let (typed, bag) = check(source);
        let all = codes(&bag, &typed);
        assert!(
            all.contains(&(*expected).to_owned()),
            "expected {expected} for {source:?}, found {all:?}"
        );
    }
}

#[test]
fn exhaustiveness_and_reachability_cover_choices_options_results_and_truth() {
    let source = "\
define choice Shape
    case circle with radius as decimal
    case point
end
define main giving nothing
    inspect Shape.point
    case Shape.circle(radius)
        show radius
    case Shape.point
        show 100
    end
    inspect some(1)
    case some(x)
        show x
    case none
        show 0
    end
    remember outcome as result of whole number or text = success(1)
    inspect outcome
    case success(v)
        show v
    case failure(e)
        show e
    end
    inspect true
    case true
        show 1
    case false
        show 0
    end
end
";
    let (typed, bag) = check(source);
    assert!(bag.iter().next().is_none());
    let found: Vec<_> = typed
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), &d.message))
        .collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn guarded_cases_do_not_contribute_coverage_but_are_reachability_checked() {
    let reachable = "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x) guarded by x is greater than 10
        show x
    case some(y)
        show y
    case none
        show 0
    end
end
";
    let (typed, bag) = check(reachable);
    let all = codes(&bag, &typed);
    assert!(!all.contains(&"E0307".to_owned()), "{all:?}");
    assert!(!all.contains(&"E0308".to_owned()), "{all:?}");

    let non_exhaustive = "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x) guarded by x is greater than 0
        show x
    case none
        show 0
    end
end
";
    let (typed, bag) = check(non_exhaustive);
    let all = codes(&bag, &typed);
    assert!(all.contains(&"E0307".to_owned()), "{all:?}");

    let unreachable = "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x)
        show x
    case some(y) guarded by y is greater than 0
        show y
    case none
        show 0
    end
end
";
    let (typed, bag) = check(unreachable);
    let all = codes(&bag, &typed);
    assert!(all.contains(&"E0308".to_owned()), "{all:?}");

    let bad_guard = "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x) guarded by x plus 1
        show x
    otherwise
        show 0
    end
end
";
    let (typed, bag) = check(bad_guard);
    let all = codes(&bag, &typed);
    assert!(all.contains(&"E0311".to_owned()), "{all:?}");
}

#[test]
fn contract_and_operator_impls_resolve_and_check() {
    let source = "\
define structure Vector2
    x is whole number
    y is whole number
end
implement Addable for Vector2
    define add with other as borrowed Self giving Self
        give back Vector2(x = this.x plus other.x, y = this.y plus other.y)
    end
end
implement Equal for Vector2
    define equals with other as borrowed Self giving truth
        give back this.x is equal to other.x and this.y is equal to other.y
    end
end
define main giving nothing
    remember a = Vector2(x = 1, y = 2)
    remember b = Vector2(x = 3, y = 4)
    remember c = a plus b
    when a is equal to b
        show 1
    end
    show c.x
end
";
    let (typed, bag) = check(source);
    assert!(bag.iter().next().is_none());
    let found: Vec<_> = typed
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), &d.message))
        .collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn imports_and_qualified_calls_type_check_across_modules() {
    let geometry_source = "\
public define structure Rectangle
    width is decimal
    height is decimal
end
private define structure Hidden
    value is whole number
end
public define area with rectangle as borrowed Rectangle giving decimal
    give back rectangle.width multiplied by rectangle.height
end
";
    let parsed_geometry = parse(geometry_source, FILE);
    assert!(parsed_geometry.diagnostics.is_empty());
    let mut bag = DiagnosticBag::new();
    let geometry_interface = collect_module_interface(
        &parsed_geometry.module,
        "geometry",
        &BTreeMap::new(),
        &mut bag,
    );
    assert!(bag.iter().next().is_none());
    let mut catalog = BTreeMap::new();
    catalog.insert("geometry".to_owned(), geometry_interface);

    let main_source = "\
use module geometry from \"geometry.sushi\" as geo
define main with square as borrowed geo.Rectangle giving nothing
    show geo.area(square)
end
";
    let parsed_main = parse(main_source, FILE);
    assert!(parsed_main.diagnostics.is_empty());
    let mut bag = DiagnosticBag::new();
    let main_interface = collect_module_interface(&parsed_main.module, "main", &catalog, &mut bag);
    let typed = check_module(&parsed_main.module, &main_interface, &catalog);
    let found: Vec<_> = bag
        .iter()
        .chain(typed.diagnostics.iter())
        .map(|d| (d.code.as_str(), &d.message))
        .collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn all_example_programs_type_check_with_zero_diagnostics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let mut mains = Vec::new();
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        let main = path.join("main.sushi");
        if main.is_file() {
            mains.push(main);
        }
    }
    mains.sort();
    assert_eq!(mains.len(), 35);
    for main in mains {
        let directory = main.parent().unwrap();
        let mut catalog: BTreeMap<String, ModuleInterface> = BTreeMap::new();
        // Load sibling modules referenced by `from "...sushi"` imports.
        let source = fs::read_to_string(&main).unwrap();
        if source.contains("geometry.sushi") {
            let geometry_path = directory.join("geometry.sushi");
            let geometry_source = fs::read_to_string(&geometry_path).unwrap();
            let parsed = parse(&geometry_source, FILE);
            assert!(parsed.diagnostics.is_empty());
            let mut bag = DiagnosticBag::new();
            let interface =
                collect_module_interface(&parsed.module, "geometry", &catalog, &mut bag);
            assert!(bag.iter().next().is_none(), "{}", geometry_path.display());
            catalog.insert("geometry".to_owned(), interface);
        }
        let mut sources = SourceMap::new();
        let file = sources.add_file(&main, &source).unwrap();
        let parsed = parse_file(&sources, file).unwrap();
        assert!(parsed.diagnostics.is_empty(), "{} syntax", main.display());
        let mut bag = DiagnosticBag::new();
        let interface = collect_module_interface(&parsed.module, "main", &catalog, &mut bag);
        let typed = check_module(&parsed.module, &interface, &catalog);
        let mut rendered = String::new();
        for diagnostic in bag.iter().chain(typed.diagnostics.iter()) {
            rendered.push_str(&format!(
                "{}: {} @ {:?}\n",
                diagnostic.code, diagnostic.message, diagnostic.primary.span
            ));
        }
        if !rendered.is_empty() {
            let _ = HumanRenderer::new(&sources);
        }
        assert!(rendered.is_empty(), "{}:\n{rendered}", main.display());
    }
}
