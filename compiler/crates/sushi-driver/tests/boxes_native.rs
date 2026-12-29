use std::fs;
use std::process::Command;

fn build_and_run_source(name: &str, source: &str) -> String {
    let directory =
        std::env::temp_dir().join(format!("sushi-box-native-{}-{name}", std::process::id()));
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
    let directory =
        std::env::temp_dir().join(format!("sushi-box-check-{}-{name}", std::process::id()));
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

fn tree_choice() -> &'static str {
    "\
define choice Tree
    case leaf
    case node with value as whole number and low as box of Tree and high as box of Tree
end
"
}

#[test]
fn box_construction_move_unbox_and_nested_boxes() {
    let source = format!(
        "{}define main giving nothing
    remember b as box of whole number = box(7)
    show unbox(b)
    remember t as box of Tracked = box(Tracked(label = \"inner\"))
    remember moved = unbox(t)
    show moved.label
    remember nb as box of box of whole number = box(box(9))
    show unbox(unbox(nb))
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("box_ownership", &source),
        "7\ninner\n9\nclean inner\n"
    );
}

#[test]
fn box_deref_borrow_and_recursive_tree_destruction() {
    let source = format!(
        "{}\
define total with tree as borrowed Tree giving whole number
    inspect tree
    case Tree.leaf
        give back 0
    case Tree.node(value, low, high)
        give back value plus total(low) plus total(high)
    end
end

define peek with tree as borrowed Tree giving whole number
    inspect tree
    case Tree.node(value, low, high)
        give back value
    case Tree.leaf
        give back 0
    end
end

define main giving nothing
    remember low as box of Tree = box(Tree.node(4, box(Tree.leaf), box(Tree.leaf)))
    show peek(low)
    remember tree as Tree = Tree.node(5, box(Tree.node(3, box(Tree.leaf), box(Tree.leaf))), box(Tree.leaf))
    show total(tree)

    remember single as box of Tree = box(Tree.node(6, box(Tree.leaf), box(Tree.leaf)))
    inspect moving single
    case box(tree)
        show total(tree)
    end
end
",
        tree_choice()
    );
    assert_eq!(build_and_run_source("recursive", &source), "4\n8\n6\n");
}

#[test]
fn early_return_and_error_propagation_cleanup_box_payloads() {
    let prefix = format!("{}{}", tracked_prefix(), tree_choice());
    let source = format!(
        "{prefix}define build with value as whole number giving Tree
    remember local = Tracked(label = \"build\")
    give back Tree.node(value, box(Tree.leaf), box(Tree.leaf))
end

define fail_with giving result of Tree or Tracked
    remember guard = Tracked(label = \"guard\")
    give back failure(Tracked(label = \"problem\"))
end

define main giving nothing
    remember tree = build(7)
    inspect tree
    case Tree.node(value, low, high)
        show value
    case Tree.leaf
        show 0
    end

    inspect fail_with()
    case success(value)
        show \"unexpected\"
    case failure(problem)
        show \"error \" joined with problem.label
    end
end
"
    );
    assert_eq!(
        build_and_run_source("error_cleanup", &source),
        "clean build\n7\nclean guard\nerror problem\nclean problem\n"
    );
}

#[test]
fn zero_sized_payloads_and_empty_variants() {
    let source = format!(
        "{}define report with value as whole number giving result of nothing or Tracked
    when value is less than 0
        give back failure(Tracked(label = \"bad\"))
    end
    give back success(nothing)
end

define main giving nothing
    attempt report(3)
    otherwise problem
        show \"error \" joined with problem.label
        give back
    end
    show \"ok\"

    remember present as option of nothing = some(nothing)
    remember absent as option of nothing = none
    inspect present
    case some(x)
        show \"present\"
    case none
        show \"absent\"
    end
    inspect absent
    case some(x)
        show \"present\"
    case none
        show \"absent\"
    end
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("zero_sized", &source),
        "ok\npresent\nabsent\n"
    );
}

#[test]
fn shared_payload_layout_appears_in_generated_ir() {
    let source = format!(
        "{}\
define main giving nothing
    remember maybe as option of whole number = some(1)
    inspect moving maybe
    case some(value)
        show value
    case none
        show 0
    end
    remember tree as Tree = Tree.leaf
    show 1
end
",
        tree_choice()
    );
    let directory = std::env::temp_dir().join(format!("sushi-layout-check-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("layout.sushi");
    fs::write(&input, source).expect("write source");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("emit ir");
    // Option of whole number: i64 discriminant + 8-byte shared payload storage.
    assert!(ir.contains("{ i64, { i64 } }"), "{ir}");
    // Tree: node payload is { i64, ptr, ptr } (24 bytes) in shared storage.
    assert!(ir.contains("{ i64, { i64, ptr, ptr } }"), "{ir}");
    // The old per-variant layout is gone.
    assert!(!ir.contains("{ i32, { i64 }, {} }"), "{ir}");
}

#[test]
fn invalid_recursive_layouts_are_rejected() {
    let choice_case = "\
define choice Bad
    case self_ref with value as Bad
end
define main giving nothing
    remember x = Bad.self_ref
end
";
    let error = check_source("bad_choice", choice_case).expect_err("must reject");
    assert!(error.contains("E0315"), "{error}");

    let struct_case = "\
define structure Node
    next is Node
end
";
    let error = check_source("bad_struct", struct_case).expect_err("must reject");
    assert!(error.contains("E0315"), "{error}");
}
