use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn examples_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples")
}

fn build_and_run(example: &str) -> String {
    let directory = std::env::temp_dir().join(format!("sushi-native-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = examples_root().join(example).join("main.sushi");
    let output = directory.join(example.replace('/', "_"));
    let result = sushi_driver::build_file(&input, &output).unwrap_or_else(|error| {
        panic!("build failed for {}:\n{error}", input.display());
    });
    assert!(result.llvm_ir.contains("define"));
    let output_result = Command::new(&output).output().expect("run built program");
    assert!(
        output_result.status.success(),
        "program failed for {example}: {}",
        String::from_utf8_lossy(&output_result.stderr)
    );
    String::from_utf8(output_result.stdout).expect("utf8 output")
}

#[test]
fn native_hello_world_and_core_examples_compile_and_run() {
    let cases: &[(&str, &str)] = &[
        ("hello-world", "Hello, world!\n"),
        ("variables", "Saad\n20\n1.75\ntrue\n21\n"),
        (
            "arithmetic",
            "22\n12\n85\n3\n2\n-17\n11\n4\n-2147483648\n0\n4294967296\n",
        ),
        ("constants", "Sushi 101\n50\n100\nroom for a class\n"),
        ("conditions", "Adult\nB\nGo outside\n"),
        ("loops", "1\n2\n3\n4\n5\n3\n2\n1\n30\n"),
        (
            "maps",
            "1\n1\n2\n3\nsushi appears 3 times\nremoved count 2\ntrue\n2\ntrue\n",
        ),
        ("functions", "1\n120\n6\n1\n"),
        (
            "structures",
            "Saad (age 20, grade 3.75)\nSaad\n20\nSaad (age 21, grade 3.75)\nSara\n",
        ),
        (
            "operator-overloading",
            "(2, 5)\nequal\nsum differs from first\n",
        ),
        (
            "destructors",
            "cleaning up second\nusing third\ncleaning up third\nend of main\ncleaning up second replacement\ncleaning up first\n",
        ),
    ];
    for (example, expected) in cases {
        let stdout = build_and_run(example);
        assert_eq!(stdout, *expected, "example {example}");
    }
}

#[test]
fn check_file_reports_semantic_errors_with_rendered_source() {
    let directory = std::env::temp_dir().join(format!("sushi-check-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("bad.sushi");
    fs::write(
        &input,
        "define main giving nothing\n    remember x as whole number = \"text\"\nend\n",
    )
    .expect("write");
    let error = sushi_driver::check_file(&input).expect_err("must fail");
    assert!(error.contains("E0300"), "{error}");
    assert!(error.contains("type mismatch"), "{error}");
}

#[test]
fn collection_element_borrows_block_structural_mutation_until_last_use() {
    let directory = std::env::temp_dir().join(format!(
        "sushi-collection-borrow-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("borrow-conflict.sushi");
    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of whole number = [1]\n    remember held = values.get(0)\n    values.push(2)\n    inspect held\n    case some(value)\n        show value\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write");
    let error = sushi_driver::check_file(&input).expect_err("mutation must conflict");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as map from text to whole number = [\"one\" : 1]\n    remember held = values.get(\"one\")\n    remember inserted = values.insert(\"two\", 2)\n    inspect held\n    case some(value)\n        show value\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write");
    let error = sushi_driver::check_file(&input).expect_err("map mutation must conflict");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as map from text to whole number = [\"one\" : 1]\n    remember held = values.get(\"one\")\n    repeat for each key key and changing value value in values\n        set value to value plus 1\n    end\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write changing-borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("changing iteration must conflict with a live immutable get borrow");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of whole number = [1]\n    remember held = values.get(0)\n    when true\n        values.push(2)\n    end\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write branch borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("a branch must not release a stored borrow prematurely");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of whole number = [1]\n    remember held = values.get(0)\n    remember index = 0\n    repeat while index is less than 1\n        values.push(2)\n        set index to index plus 1\n    end\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write loop borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("a loop must not release a stored borrow prematurely");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of option of whole number = [some(1)]\n    remember held = values.get(0)\n    values.push(some(2))\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write nested-option borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("nested Option borrow must retain the collection borrow");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of whole number = [1]\n    remember held = some(values.get(0))\n    values.push(2)\nend\n",
    )
    .expect("write wrapped-borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("an Option wrapper must retain its nested collection borrow");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as list of whole number = [1]\n    remember held = values.get(0)\n    repeat for each number in moving values\n        show number\n    end\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write borrowed-list consume conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("moving a collection must not invalidate a live borrowed result");
    assert!(error.contains("E0403"), "{error}");

    fs::write(
        &input,
        "define main giving nothing\n    remember values as map from text to whole number = [\"one\" : 1]\n    remember held = values.get(\"one\")\n    repeat for each key key and value value in moving values\n        show value\n    end\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write borrowed-map consume conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("moving a Map must not invalidate a live borrowed result");
    assert!(error.contains("E0403"), "{error}");
}

#[test]
fn collection_borrow_returns_require_and_retain_borrowed_sources() {
    let directory = std::env::temp_dir().join(format!(
        "sushi-collection-borrow-return-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("borrow-return.sushi");
    fs::write(
        &input,
        "define first with values as list of whole number giving option of borrowed whole number\n    give back values.get(0)\nend\ndefine main giving nothing\n    remember values as list of whole number = [1]\n    remember held = first(values)\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write owned-parameter borrow return");
    let error = sushi_driver::check_file(&input)
        .expect_err("a collection borrow cannot escape an owned helper parameter");
    assert!(error.contains("E0405"), "{error}");

    fs::write(
        &input,
        "define first with values as borrowed list of whole number giving option of borrowed whole number\n    give back values.get(0)\nend\ndefine main giving nothing\n    remember values as list of whole number = [1]\n    remember held = first(values)\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write borrowed-parameter helper");
    let output = directory.join("borrow-return-native");
    sushi_driver::build_file(&input, &output).expect("borrowed helper should build");
    let result = Command::new(output).output().expect("run borrowed helper");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stdout).expect("utf8 output"),
        "1\n"
    );

    fs::write(
        &input,
        "define first with values as borrowed list of whole number giving option of borrowed whole number\n    give back values.get(0)\nend\ndefine main giving nothing\n    remember values as list of whole number = [1]\n    remember held = first(values)\n    values.push(2)\n    inspect held\n    case some(number)\n        show number\n    case none\n        show 0\n    end\nend\n",
    )
    .expect("write helper borrow conflict");
    let error = sushi_driver::check_file(&input)
        .expect_err("a helper result must retain its borrowed argument's borrow");
    assert!(error.contains("E0403"), "{error}");
}

#[test]
fn moving_map_iteration_transfers_entries_and_cleans_remainder_on_break() {
    let directory =
        std::env::temp_dir().join(format!("sushi-moving-map-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("moving-map.sushi");
    fs::write(
        &input,
        "define structure Item\n    label is text\nend\nimplement Cleanup for Item\n    define clean_up with changing this giving nothing\n        show this.label\n    end\nend\ndefine stop_after_one with items as map from text to Item giving nothing\n    repeat for each key key and value item in moving items\n        show \"yielded\"\n        stop repeating\n    end\nend\ndefine main giving nothing\n    remember empty as map from text to Item = new_map()\n    stop_after_one(empty)\n    remember items as map from text to Item = new_map()\n    remember a = items.insert(\"a\", Item(label = \"entry a\"))\n    remember b = items.insert(\"b\", Item(label = \"entry b\"))\n    remember c = items.insert(\"c\", Item(label = \"entry c\"))\n    remember removed = items.remove(\"b\")\n    stop_after_one(items)\n    remember boxes as map from text to box of whole number = new_map()\n    remember box_previous = boxes.insert(\"box\", box(17))\n    repeat for each key key and value boxed in moving boxes\n        show \"box-yielded\"\n    end\n    remember nested as map from text to list of whole number = new_map()\n    remember nested_previous = nested.insert(\"numbers\", [20, 21])\n    repeat for each key key and value numbers in moving nested\n        repeat for each number in moving numbers\n            show number\n        end\n    end\nend\n",
    )
    .expect("write");
    let output = directory.join("moving-map-native");
    sushi_driver::build_file(&input, &output).expect("moving map should build");
    let result = Command::new(output).output().expect("run moving map");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut lines: Vec<_> = String::from_utf8(result.stdout)
        .expect("utf8 output")
        .lines()
        .map(str::to_owned)
        .collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            "20",
            "21",
            "box-yielded",
            "entry a",
            "entry b",
            "entry c",
            "yielded"
        ]
    );
}

#[test]
fn moving_map_iteration_cleans_entries_on_early_return() {
    let directory = std::env::temp_dir().join(format!(
        "sushi-moving-map-return-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("moving-map-return.sushi");
    fs::write(
        &input,
        r#"define structure Item
    label is text
end
implement Cleanup for Item
    define clean_up with changing this giving nothing
        show this.label
    end
end
define return_after_one with items as map from text to Item giving nothing
    repeat for each key key and value item in moving items
        show "returned"
        give back
    end
end
define main giving nothing
    remember items as map from text to Item = new_map()
    remember a = items.insert("a", Item(label = "entry a"))
    remember b = items.insert("b", Item(label = "entry b"))
    remember c = items.insert("c", Item(label = "entry c"))
    return_after_one(items)
end
"#,
    )
    .expect("write");
    let output = directory.join("moving-map-return-native");
    sushi_driver::build_file(&input, &output).expect("moving map return should build");
    let result = Command::new(output)
        .output()
        .expect("run moving map return");
    assert!(result.status.success());
    let mut lines: Vec<_> = String::from_utf8(result.stdout)
        .expect("utf8 output")
        .lines()
        .map(str::to_owned)
        .collect();
    lines.sort();
    assert_eq!(lines, ["entry a", "entry b", "entry c", "returned"]);
}

#[test]
fn consumed_map_cannot_be_used_after_moving_iteration() {
    let directory =
        std::env::temp_dir().join(format!("sushi-consumed-map-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("consumed-map.sushi");
    fs::write(
        &input,
        "define main giving nothing\n    remember values as map from whole number to whole number = [1 : 2]\n    repeat for each key key and value value in moving values\n        show value\n    end\n    show values.length()\nend\n",
    )
    .expect("write");
    let error = sushi_driver::check_file(&input).expect_err("moving iteration consumes the map");
    assert!(error.contains("E0400"), "{error}");
}

#[test]
fn moving_list_iteration_cleans_yielded_and_unvisited_values_on_early_exit() {
    let directory = std::env::temp_dir().join(format!(
        "sushi-moving-list-cleanup-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("moving-list-cleanup.sushi");
    fs::write(
        &input,
        r#"define structure Item
    label is text
end
implement Cleanup for Item
    define clean_up with changing this giving nothing
        show this.label
    end
end
define stop_after_one with items as list of Item giving nothing
    repeat for each item in moving items
        show "break"
        stop repeating
    end
end
define return_after_one with items as list of Item giving nothing
    repeat for each item in moving items
        show "return"
        give back
    end
end
define main giving nothing
    remember empty as list of Item = new_list()
    stop_after_one(empty)
    remember broken as list of Item = new_list()
    broken.push(Item(label = "break a"))
    broken.push(Item(label = "break b"))
    broken.push(Item(label = "break c"))
    stop_after_one(broken)
    remember returned as list of Item = new_list()
    returned.push(Item(label = "return a"))
    returned.push(Item(label = "return b"))
    returned.push(Item(label = "return c"))
    return_after_one(returned)
end
"#,
    )
    .expect("write");
    let output = directory.join("moving-list-cleanup-native");
    sushi_driver::build_file(&input, &output).expect("moving list cleanup should build");
    let result = Command::new(output)
        .output()
        .expect("run moving list cleanup");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut lines: Vec<_> = String::from_utf8(result.stdout)
        .expect("utf8 output")
        .lines()
        .map(str::to_owned)
        .collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            "break", "break a", "break b", "break c", "return", "return a", "return b", "return c"
        ]
    );
}

#[test]
fn map_resize_replacement_removal_and_drop_preserve_owned_values() {
    let directory = std::env::temp_dir().join(format!(
        "sushi-map-owned-resize-test-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("map-owned-resize.sushi");
    fs::write(
        &input,
        r#"define structure Item
    label is text
end
implement Cleanup for Item
    define clean_up with changing this giving nothing
        show this.label
    end
end
define main giving nothing
    remember values as map from text to Item = new_map()
    repeat for each i from 1 to 20
        remember key = convert i to text
        remember previous = values.insert(key, Item(label = convert i to text))
    end
    remember replaced = values.insert("7", Item(label = "replacement"))
    remember removed = values.remove("11")
end
"#,
    )
    .expect("write");
    let output = directory.join("map-owned-resize-native");
    sushi_driver::build_file(&input, &output).expect("owned map resize should build");
    let result = Command::new(output).output().expect("run owned map resize");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut labels: Vec<_> = String::from_utf8(result.stdout)
        .expect("utf8 output")
        .lines()
        .map(str::to_owned)
        .collect();
    labels.sort();
    let mut expected: Vec<_> = (1..=20).map(|value| value.to_string()).collect();
    expected.extend(["replacement".to_owned()]);
    expected.sort();
    assert_eq!(labels, expected);
}

#[test]
fn collection_source_lowering_emits_native_list_operations() {
    let directory =
        std::env::temp_dir().join(format!("sushi-unsupported-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("list.sushi");
    fs::write(
        &input,
        "define structure Item\n    label is text\nend\nimplement Cleanup for Item\n    define clean_up with changing this giving nothing\n        show this.label\n    end\nend\ndefine main giving nothing\n    remember zero_reserved as list of whole number = new_list(0)\n    show(zero_reserved.capacity())\n    remember reserved as list of whole number = new_list(3)\n    show(reserved.length())\n    show(reserved.capacity())\n    reserved.push(1)\n    reserved.push(2)\n    reserved.push(3)\n    reserved.push(4)\n    show(reserved.capacity())\n    reserved.push(5)\n    show(reserved.capacity())\n    show(reserved.remove_at(0))\n    show(reserved.length())\n    show(reserved.capacity())\n    reserved.clear()\n    show(reserved.length())\n    show(reserved.capacity())\n    remember xs as list of whole number = new_list()\n    xs.push(4)\n    xs.push(9)\n    show(xs.length())\n    set xs[1] to 6\n    show xs[1]\n    show(xs.remove_at(0))\n    show(xs.length())\n    xs.insert_at(1, 8)\n    inspect xs.pop()\n    case some(popped)\n        show popped\n    case none\n        show 0\n    end\n    remember literal as list of whole number = [2, 3]\n    inspect literal.get(1)\n    case some(value)\n        show value\n    case none\n        show 0\n    end\n    repeat for each value in literal\n        show value\n    end\n    remember moved_values as list of whole number = [5, 6]\n    repeat for each value in moving moved_values\n        show value\n    end\n    remember empty as map from text to whole number = new_map()\n    show(empty.length())\n    show(empty.is_empty())\n    remember scores as map from text to whole number = new_map()\n    remember first = scores.insert(\"alpha\", 7)\n    remember replaced = scores.insert(\"alpha\", 11)\n    inspect scores.get(\"alpha\")\n    case some(score)\n        show score\n    case none\n        show 0\n    end\n    show scores.contains(\"alpha\")\n    inspect scores.remove(\"alpha\")\n    case some(score)\n        show score\n    case none\n        show 0\n    end\n    show scores.length()\n    remember inventory as map from text to whole number = [\"apples\" : 4, \"pears\" : 2]\n    remember total = 0\n    repeat for each key name and value score in inventory\n        set total to total plus score\n    end\n    show total\n    repeat for each key name and changing value score in inventory\n        set score to score plus 1\n    end\n    remember updated_total = 0\n    repeat for each key name and value score in inventory\n        set updated_total to updated_total plus score\n    end\n    show updated_total\n    remember nested as map from text to list of whole number = new_map()\n    remember prior_nested = nested.insert(\"items\", [5, 6])\n    show nested.length()\n    remember owned as list of Item = new_list()\n    owned.push(Item(label = \"dropped from list\"))\n    remember owned_map as map from text to Item = new_map()\n    remember no_previous = owned_map.insert(\"key\", Item(label = \"old map value\"))\n    remember previous = owned_map.insert(\"key\", Item(label = \"new map value\"))\nend\n",
    )
    .expect("write");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("list source should lower");
    assert!(ir.contains("@sushi_list_new"));
    assert!(ir.contains("@sushi_list_push"));
    assert!(ir.contains("@sushi_list_remove_at"));
    assert!(ir.contains("@sushi_map_new"));
    assert!(ir.contains("@sushi_map_len"));
    assert!(ir.contains("@sushi_map_insert"));
    assert!(ir.contains("@sushi_map_get_copy"));
    assert!(ir.contains("@sushi_map_remove"));
    assert!(ir.contains("@sushi_list_destroy"));
    let output = directory.join("list-native");
    sushi_driver::build_file(&input, &output).expect("list source should build");
    let result = Command::new(output).output().expect("run list program");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "0\n0\n4\n4\n8\n1\n4\n8\n0\n8\n2\n6\n4\n1\n8\n3\n2\n3\n5\n6\n0\ntrue\n11\ntrue\n11\n0\n6\n8\n1\nold map value\nnew map value\ndropped from list\n"
    );
}
