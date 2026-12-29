use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn work_dir(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "sushi-generics-native-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("temp dir");
    directory
}

fn build_and_run_source(name: &str, source: &str) -> String {
    let directory = work_dir(name);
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
    let directory = work_dir(name);
    let input = directory.join(format!("{name}.sushi"));
    fs::write(&input, source).expect("write source");
    sushi_driver::check_file(&input)
}

#[test]
fn generic_functions_structs_choices_nested_types_and_recursion_run_natively() {
    let source = "\
define structure Pair of First, Second
    first is First
    second is Second
end

define choice Either of LeftValue, RightValue
    case left_side with value as LeftValue
    case right_side with value as RightValue
end

define identity of T with value as T giving T
    give back value
end

define swap_pair of A, B with pair as Pair of A, B giving Pair of B, A
    give back Pair(first = pair.second, second = pair.first)
end

define choose_right of A, B with value as B giving Either of A, B
    give back Either.right_side(value)
end

define repeat_identity of T with value as T and times as whole number giving T
    when times is at most 0
        give back identity(value)
    end
    give back repeat_identity(identity(value), times minus 1)
end

define main giving nothing
    remember number = identity(42)
    remember text_value = identity(\"sushi\")
    show number
    show text_value

    remember nested = identity(some(7))
    inspect nested
    case some(value)
        show value
    case none
        show 0
    end

    remember pair as Pair of whole number, text = Pair(first = 1, second = \"one\")
    remember swapped = swap_pair(pair)
    show swapped.first
    show swapped.second

    remember selected as Either of text, whole number = choose_right(11)
    inspect selected
    case Either.left_side(value)
        show value
    case Either.right_side(value)
        show value
    end

    show repeat_identity(\"tail\", 3)
end
";
    assert_eq!(
        build_and_run_source("features", source),
        "42\nsushi\n7\none\n1\n11\ntail\n"
    );
}

#[test]
fn generic_contract_bounds_work_for_builtins_and_user_implementations() {
    let source = "\
define structure Thing
    n is whole number
end

implement Displayable for Thing
    define to_text giving text
        give back \"thing \" joined with convert this.n to text
    end
end

implement Addable for Thing
    define add with other as borrowed Self giving Self
        give back Thing(n = this.n plus other.n)
    end
end

define describe of T following Displayable with value as borrowed T giving text
    give back \"value = \" joined with value.to_text()
end

define add of T following Addable with a as T and b as T giving T
    give back a plus b
end

define add_twice of T following Addable with a as T and b as T giving T
    give back add(a, b)
end

define count_down of T with value as borrowed T and depth as whole number giving whole number
    when depth is at most 0
        give back 0
    end
    give back 1 plus count_down(value, depth minus 1)
end

define main giving nothing
    show describe(Thing(n = 7))
    show describe(\"text\")
    remember whole_sum = add_twice(2, 3)
    show whole_sum
    remember thing_sum = add_twice(Thing(n = 4), Thing(n = 5))
    show thing_sum.n
    remember marker = 42
    show count_down(marker, 5)
end
";
    assert_eq!(
        build_and_run_source("bounds", source),
        "value = thing 7\nvalue = text\n5\n9\n5\n"
    );
}

#[test]
fn generic_cleanup_and_box_ownership_run_natively() {
    let source = "\
define structure Tracked
    label is text
end

implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end

define structure Holder of T
    item is T
end

define choice Wrap of T
    case empty
    case full with value as T
end

define consume of T with value as T giving nothing
    remember local = Tracked(label = \"local\")
    show \"consume\"
end

define main giving nothing
    remember h as Holder of box of Tracked = Holder(item = box(Tracked(label = \"hbox\")))
    show \"made h\"
    consume(unbox(h.item))
    remember w as Wrap of box of Tracked = Wrap.full(box(Tracked(label = \"wbox\")))
    show \"made w\"
    inspect w
    case Wrap.empty
        show \"empty\"
    case Wrap.full(v)
        show \"full\"
    end
end
";
    assert_eq!(
        build_and_run_source("cleanup", source),
        "made h\nconsume\nclean local\nclean hbox\nmade w\nfull\nclean wbox\n"
    );
}

#[test]
fn payload_free_generic_choice_uses_expected_type_and_runs_natively() {
    let source = "\
define choice Tree of T
    case leaf
    case node with value as T and low as box of Tree of T and high as box of Tree of T
end

define main giving nothing
    remember empty as Tree of text = Tree.leaf
    remember tree as Tree of text = Tree.node(\"root\", box(empty), box(Tree.leaf))
    inspect tree
    case Tree.leaf
        show \"leaf\"
    case Tree.node(value, low, high)
        show value
    end
end
";
    assert_eq!(
        build_and_run_source("zero_payload_choice", source),
        "root\n"
    );
    let unresolved = "\
define choice Tree of T
    case leaf
end
define main giving nothing
    remember empty = Tree.leaf
    show 1
end
";
    let error = check_source("zero_payload_choice_unresolved", unresolved)
        .expect_err("payload-free generic choice needs an expected type");
    assert!(error.contains("E0306"), "{error}");
}

#[test]
fn recursive_generic_choice_instances_clean_up_concrete_payloads() {
    let source = "\
define structure Tracked
    label is text
end

implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end

define choice Tree of T
    case leaf with marker as T
    case node with value as T and low as box of Tree of T and high as box of Tree of T
end

define main giving nothing
    remember empty as Tree of Tracked = Tree.leaf(Tracked(label = \"empty\"))
    remember branch as Tree of Tracked = Tree.node(Tracked(label = \"branch\"), box(Tree.leaf(Tracked(label = \"b1\"))), box(Tree.leaf(Tracked(label = \"b2\"))))
    remember tree as Tree of Tracked = Tree.node(Tracked(label = \"root\"), box(branch), box(empty))
    show \"built\"
    inspect tree
    case Tree.leaf(marker)
        show \"leaf\"
    case Tree.node(value, low, high)
        show value.label
    end
end
";
    assert_eq!(
        build_and_run_source("recursive_cleanup", source),
        "built\nroot\nclean root\nclean branch\nclean b1\nclean b2\nclean empty\n"
    );
}

#[test]
fn generic_lowering_is_deterministic_and_uses_structural_symbols() {
    let directory = work_dir("determinism");
    let input = directory.join("generic.sushi");
    fs::write(
        &input,
        "\
define identity of T with value as T giving T
    give back value
end
define main giving nothing
    show identity(1)
    show identity(\"two\")
end
",
    )
    .expect("write source");
    let first = sushi_driver::emit_llvm_ir(&input).expect("emit ir");
    let second = sushi_driver::emit_llvm_ir(&input).expect("emit ir again");
    assert_eq!(first, second, "generic lowering must be deterministic");
    assert!(
        first.matches("sushi__mono").count() >= 4 || first.matches("__sushi_mono__").count() >= 2,
        "{first}"
    );
    assert!(!first.contains('$'), "no legacy `$` instance symbols");
}

#[test]
fn generic_diagnostics_are_structured_and_never_panic() {
    let expanding = "\
define grow of T with value as T giving whole number
    remember wrapped = some(value)
    give back grow(wrapped)
end
define main giving nothing
    show grow(1)
end
";
    let error = check_source("expanding", expanding).expect_err("must reject expansion");
    assert!(error.contains("E0319"), "{error}");
    assert!(error.contains("expanding generic instantiation"), "{error}");
    assert!(error.contains("instantiation chain"), "{error}");

    let missing_bound = "\
define add of T following Addable with a as T and b as T giving T
    give back a plus b
end
define forward of T with a as T and b as T giving T
    give back add(a, b)
end
define main giving nothing
    show forward(1, 2)
end
";
    let error = check_source("bound_forward", missing_bound).expect_err("must reject");
    assert!(error.contains("E0305"), "{error}");

    let ownership_violation = "\
define use_twice of T with items as list of T giving whole number
    remember first = items
    remember second = items
    give back 1
end
define main giving nothing
    remember values as list of text = [\"a\"]
    show use_twice(values)
end
";
    let error =
        check_source("ownership_move", ownership_violation).expect_err("must reject concrete move");
    assert!(error.contains("E0400"), "{error}");

    let borrow_violation = "\
define steal of T with value as borrowed T giving whole number
    remember owned = value
    give back 1
end
define main giving nothing
    remember values as list of text = [\"a\"]
    show steal(values)
end
";
    let error =
        check_source("ownership_borrow", borrow_violation).expect_err("must reject concrete move");
    assert!(error.contains("E0404"), "{error}");

    let duplicate = "\
define identity of T with value as T giving T
    give back value
end
define identity of T with value as T giving T
    give back value
end
define main giving nothing
end
";
    let error = check_source("duplicate", duplicate).expect_err("must reject duplicates");
    assert!(error.contains("E0201"), "{error}");

    let unresolved = "\
define identity of T with value as T giving T
    give back value
end
define main giving nothing
    remember answer = identity(none)
    show answer
end
";
    let error = check_source("unresolved", unresolved).expect_err("must reject unresolved");
    assert!(error.contains("E0306"), "{error}");
}

#[test]
fn imported_generic_instantiation_reports_invalid_instantiation() {
    let directory = work_dir("imported");
    let library = directory.join("library.sushi");
    fs::write(
        &library,
        "\
public define identity of T with value as T giving T
    give back value
end
",
    )
    .expect("write library");
    let input = directory.join("main.sushi");
    fs::write(
        &input,
        "\
use module library from \"library.sushi\" as lib
define main giving nothing
    remember answer = lib.identity(7)
    show answer
end
",
    )
    .expect("write main");
    let error = sushi_driver::check_file(&input).expect_err("imported generic body unavailable");
    assert!(error.contains("E0318"), "{error}");
    assert!(
        error.contains("imported or missing generic function"),
        "{error}"
    );
}

#[test]
fn generics_example_compiles_and_runs_natively() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/generics/main.sushi");
    let directory = work_dir("example");
    let output = directory.join("generic-example");
    let result = sushi_driver::build_file(&root, &output).expect("build generics example");
    assert!(result.llvm_ir.contains("define"));
    let output_result = Command::new(&output).output().expect("run");
    assert!(output_result.status.success());
    assert_eq!(
        String::from_utf8(output_result.stdout).expect("utf8"),
        "42\n7\nseven\nseven\n7\nvalue = sushi\nvalue = 2026\n"
    );
}
