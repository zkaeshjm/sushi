use std::fs;
use std::process::Command;

fn build_and_run_source(name: &str, source: &str) -> String {
    let directory = std::env::temp_dir().join(format!(
        "sushi-algebraic-native-{}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join(format!("{name}.sushi"));
    let output = directory.join(format!("{name}.bin"));
    fs::write(&input, source).expect("write source");
    let result = sushi_driver::build_file(&input, &output).unwrap_or_else(|error| {
        panic!("build failed for {name}:\n{error}");
    });
    assert!(result.llvm_ir.contains("define"));
    let output_result = Command::new(&output).output().expect("run");
    assert!(
        output_result.status.success(),
        "run failed for {name}: {}",
        String::from_utf8_lossy(&output_result.stderr)
    );
    String::from_utf8(output_result.stdout).expect("utf8 stdout")
}

fn check_source(name: &str, source: &str) -> Result<(), String> {
    let directory = std::env::temp_dir().join(format!(
        "sushi-algebraic-check-{}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join(format!("{name}.sushi"));
    fs::write(&input, source).expect("write source");
    sushi_driver::check_file(&input)
}

fn tracked_prefix() -> &'static str {
    "\
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end
"
}

#[test]
fn option_some_none_nested_patterns_and_fallback() {
    let source = format!(
        "{}define main giving nothing
    remember nested as option of option of whole number = some(some(7))
    inspect moving nested
    case some(some(x))
        show x
    case some(none)
        show 1
    case none
        show 2
    end

    remember inner_missing as option of option of whole number = some(none)
    inspect inner_missing
    case some(some(x))
        show x
    case some(none)
        show 1
    case none
        show 2
    end

    remember absent as option of option of whole number = none
    inspect absent
    case some(some(x))
        show x
    case some(none)
        show 1
    case none
        show 2
    end

    remember present as option of whole number = some(5)
    remember missing as option of whole number = none
    show option_or(present, 9)
    show option_or(missing, 9)

    remember primary as option of Tracked = some(Tracked(label = \"chosen\"))
    remember chosen as Tracked = option_or(primary, Tracked(label = \"dropped\"))
    show chosen.label

    remember empty as option of Tracked = none
    remember fallback as Tracked = option_or(empty, Tracked(label = \"kept\"))
    show \"fallback \" joined with fallback.label
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("option", &source),
        "7\n1\n2\n5\n9\nclean dropped\nchosen\nfallback kept\nclean kept\nclean chosen\n"
    );
}

#[test]
fn result_attempt_early_returns_and_nested_propagation() {
    let source = format!(
        "{}define fail_with with label as text giving result of whole number or Tracked
    remember local = Tracked(label = \"fn-local\")
    give back failure(Tracked(label = label))
end

define stage with label as text giving result of whole number or Tracked
    remember stage_local = Tracked(label = \"stage-local\")
    attempt fail_with(label) as value
    otherwise problem
        show \"handler \" joined with problem.label
        give back failure(problem)
    end
    show value
    give back success(value)
end

define double with value as whole number giving result of whole number or text
    remember local = Tracked(label = \"double-local\")
    when value is less than 0
        give back failure(\"negative\")
    end
    give back success(value multiplied by 2)
end

define main giving nothing
    remember main_local = Tracked(label = \"main-local\")

    attempt double(3) as doubled
    otherwise problem
        show \"unexpected \" joined with problem
        give back
    end
    show doubled

    remember failed = double(minus 1)
    inspect failed
    case success(value)
        show value
    case failure(problem)
        show \"error \" joined with problem
    end

    inspect stage(\"boom\")
    case success(value)
        show value
    case failure(problem)
        show \"caught \" joined with problem.label
    end

    remember good as result of whole number or Tracked = success(4)
    remember bad as result of whole number or Tracked = failure(Tracked(label = \"unused\"))
    show result_or(good, 8)
    show result_or(bad, 8)
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("result", &source),
        "clean double-local\n6\nclean double-local\nerror negative\nclean fn-local\nhandler boom\nclean stage-local\ncaught boom\nclean boom\n4\nclean unused\n8\nclean main-local\n"
    );
}

#[test]
fn choices_cover_payloads_empty_variants_nesting_and_literal_patterns() {
    let source = "\
define choice Inner
    case first with value as whole number
    case second
end

define choice Outer
    case wrap with inner as Inner and tag as text
    case empty
end

define choice Shape
    case circle with radius as decimal
    case rectangle with width as decimal and height as decimal
    case point
end

define area with shape as Shape giving decimal
    inspect moving shape
    case Shape.circle(radius)
        give back 3.0 multiplied by radius multiplied by radius
    case Shape.rectangle(width, height)
        give back width multiplied by height
    case Shape.point
        give back 0.0
    end
end

define describe with outer as Outer giving text
    inspect moving outer
    case Outer.wrap(Inner.first(x), tag)
        give back tag joined with \" \" joined with convert x to text
    case Outer.wrap(Inner.second, tag)
        give back tag joined with \" second\"
    case Outer.empty
        give back \"empty\"
    end
end

define choice Pair of A, B
    case both with first as A and second as B
    case neither
end

define classify with value as truth giving whole number
    inspect value
    case true
        give back 1
    case false
        give back 2
    end
end

define main giving nothing
    show area(Shape.circle(2.0))
    show area(Shape.rectangle(3.0, 4.0))
    show area(Shape.point)
    show describe(Outer.wrap(Inner.first(7), \"tag\"))
    show describe(Outer.wrap(Inner.second, \"tag\"))
    show describe(Outer.empty)
    show classify(true)
    show classify(false)

    inspect 2
    case 1
        show \"one\"
    case 2
        show \"two\"
    case other
        show other
    end

    inspect \"b\"
    case \"a\"
        show \"A\"
    case \"b\"
        show \"B\"
    case text_value
        show text_value
    end

    remember pair as Pair of whole number, text = Pair.both(4, \"four\")
    inspect moving pair
    case Pair.both(number, text_value)
        show number
        show text_value
    case Pair.neither
        show \"none\"
    end
end
";
    assert_eq!(
        build_and_run_source("choices", source),
        "12\n12\n0\ntag 7\ntag second\nempty\n1\n2\ntwo\nB\n4\nfour\n"
    );
}

#[test]
fn guarded_cases_fall_through_without_consuming_moving_payloads() {
    let source = format!(
        "{}define classify with input as option of whole number giving text
    inspect input
    case some(value) guarded by value is greater than 10
        give back \"big\"
    case some(value) guarded by value is greater than 5
        give back \"medium\"
    case some(value)
        give back \"small\"
    case none
        give back \"none\"
    end
end

define nested_guard with input as option of Tracked giving nothing
    inspect moving input
    case some(item) guarded by item.label is equal to \"large\"
        show \"large \" joined with item.label
    case some(item) guarded by item.label is equal to \"medium\"
        show \"medium \" joined with item.label
    case some(item)
        show \"small \" joined with item.label
    case none
        show \"none\"
    end
end

define discard_guarded with input as option of Tracked giving nothing
    inspect moving input
    case some(item) guarded by item.label is equal to \"never\"
        show \"huge \" joined with item.label
    otherwise
        show \"discarded\"
    end
end

define make_tracked with label as text giving option of Tracked
    give back some(Tracked(label = label))
end

define main giving nothing
    show classify(some(20))
    show classify(some(7))
    show classify(some(2))
    show classify(none)
    nested_guard(some(Tracked(label = \"large\")))
    nested_guard(some(Tracked(label = \"medium\")))
    nested_guard(some(Tracked(label = \"small\")))
    nested_guard(none)
    discard_guarded(some(Tracked(label = \"kept\")))
    inspect make_tracked(\"temp\")
    case some(item) guarded by item.label is equal to \"never\"
        show \"bad\"
    case some(item)
        show \"temp \" joined with item.label
    case none
        show \"none\"
    end
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("guards", &source),
        "big\nmedium\nsmall\nnone\nlarge large\nclean large\nmedium medium\nclean medium\nsmall small\nclean small\nnone\ndiscarded\nclean kept\ntemp temp\nclean temp\n"
    );
}

#[test]
fn active_algebraic_payloads_are_destroyed_exactly_once() {
    let source = format!(
        "{}define choice Inner
    case one with value as Tracked
    case pair with first as Tracked and second as Tracked
end

define choice Outer
    case hold with inner as Inner and tag as Tracked
    case idle
end

define structure Holder
    outer is Outer
    extra is Tracked
end

define main giving nothing
    remember holder = Holder(outer = Outer.hold(Inner.pair(Tracked(label = \"f\"), Tracked(label = \"s\")), Tracked(label = \"t\")), extra = Tracked(label = \"e\"))
    show \"nested built\"

    remember maybe as option of Tracked = some(Tracked(label = \"opt\"))
    remember absent as option of Tracked = none
    remember ok as result of Tracked or Tracked = success(Tracked(label = \"ok\"))
    remember bad as result of Tracked or Tracked = failure(Tracked(label = \"bad\"))
    show \"values built\"

    inspect moving maybe
    case some(item)
        show \"moved \" joined with item.label
    case none
        show \"none\"
    end
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("cleanup", &source),
        "nested built\nvalues built\nmoved opt\nclean opt\nclean bad\nclean ok\nclean f\nclean s\nclean t\nclean e\n"
    );
}

#[test]
fn borrowed_and_moved_pattern_bindings_follow_ownership() {
    let source = format!(
        "{}define consume with item as Tracked giving nothing
    show \"consume \" joined with item.label
end

define main giving nothing
    remember maybe = some(Tracked(label = \"borrow\"))
    inspect maybe
    case some(view)
        show \"view \" joined with view.label
    case none
        show \"none\"
    end
    show \"after view\"

    inspect moving maybe
    case some(item)
        consume(item)
    case none
        show \"none\"
    end
    show \"after move\"
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("bindings", &source),
        "view borrow\nafter view\nconsume borrow\nclean borrow\nafter move\n"
    );
}

#[test]
fn loop_local_slots_and_early_returns_from_borrowed_inspect_are_safe() {
    let loop_source = "\
define main giving nothing
    remember total as whole number = 0
    repeat for each i from 0 to 599999
        remember maybe as option of whole number = some(i)
        inspect moving maybe
        case some(value)
            set total to total plus value
        case none
            set total to total plus 0
        end
    end
    show total
end
";
    assert_eq!(
        build_and_run_source("loop_stack", loop_source),
        "179999700000\n"
    );

    let early_return_source = "\
define inspect_text with input as option of text giving whole number
    inspect input
    case some(text_value)
        show text_value
        give back 1
    case none
        give back 0
    end
end

define main giving nothing
    show inspect_text(some(\"present\"))
    show inspect_text(none)
end
";
    assert_eq!(
        build_and_run_source("inspect_early_return", early_return_source),
        "present\n1\n0\n"
    );
}

#[test]
fn algebraic_diagnostics_report_expected_codes() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "missing_variant",
            "\
define choice Color
    case red
    case green
    case blue
end
define main giving nothing
    remember c = Color.red
    inspect c
    case Color.red
        show 1
    case Color.green
        show 2
    end
end
",
            "E0307",
        ),
        (
            "unreachable_unconditional",
            "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x)
        show x
    case some(y)
        show y
    case none
        show 0
    end
end
",
            "E0308",
        ),
        (
            "unreachable_after_guard",
            "\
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
",
            "E0308",
        ),
        (
            "unknown_case",
            "\
define choice Color
    case red
end
define main giving nothing
    remember c = Color.red
    inspect c
    case Color.purple
        show 1
    otherwise
        show 2
    end
end
",
            "E0302",
        ),
        (
            "wrong_subpattern_count",
            "\
define choice Shape
    case circle with radius as decimal
    case point
end
define main giving nothing
    remember s = Shape.point
    inspect s
    case Shape.circle(radius, extra)
        show radius
    case Shape.point
        show 0.0
    end
end
",
            "E0303",
        ),
        (
            "type_mismatch",
            "\
define main giving nothing
    remember x as option of whole number = failure(\"bad\")
end
",
            "E0300",
        ),
        (
            "guard_type_mismatch",
            "\
define main giving nothing
    remember input as option of whole number = some(1)
    inspect input
    case some(x) guarded by x plus 1
        show x
    otherwise
        show 0
    end
end
",
            "E0311",
        ),
        (
            "guard_cannot_move_binding",
            "\
define consume with value as text giving truth
    show value
    give back true
end
define main giving nothing
    remember input as option of text = some(\"x\")
    inspect moving input
    case some(text_value) guarded by consume(text_value)
        show text_value
    otherwise
        show \"none\"
    end
end
",
            "E0404",
        ),
        (
            "borrowed_pattern_cannot_move",
            "\
define main giving nothing
    remember input as option of text = some(\"x\")
    inspect input
    case some(text_value)
        remember stolen = text_value
        show stolen
    case none
        show \"none\"
    end
end
",
            "E0404",
        ),
        (
            "use_after_moving_inspect",
            "\
define main giving nothing
    remember input as option of text = some(\"x\")
    inspect moving input
    case some(text_value)
        show text_value
    case none
        show \"none\"
    end
    show input
end
",
            "E0400",
        ),
        (
            "attempt_requires_result",
            "\
define main giving nothing
    attempt some(1) as value
    otherwise problem
        show \"bad\"
    end
end
",
            "E0300",
        ),
        (
            "attempt_without_binding_requires_nothing",
            "\
define produce giving result of whole number or text
    give back success(1)
end
define main giving nothing
    attempt produce()
    otherwise problem
        show problem
    end
end
",
            "E0300",
        ),
    ];
    for (name, source, expected) in cases {
        let error = check_source(name, source).expect_err("invalid program must be rejected");
        assert!(
            error.contains(expected),
            "{name}: expected {expected} in:\n{error}"
        );
    }
}
