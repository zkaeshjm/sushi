use std::fs;
use std::process::Command;

fn build_and_run_source(name: &str, source: &str) -> String {
    let directory = std::env::temp_dir().join(format!(
        "sushi-ownership-native-{}-{name}",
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
        "sushi-ownership-check-{}-{name}",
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
fn early_return_drops_locals_and_owned_parameters_exactly_once() {
    let source = format!(
        "{}define early with item as Tracked giving nothing
    remember local = Tracked(label = \"local\")
    when true
        give back
    end
    show \"unreachable\"
end
define main giving nothing
    remember arg = Tracked(label = \"arg\")
    early(arg)
    show \"after\"
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("early_return", &source),
        "clean local\nclean arg\nafter\n"
    );
}

#[test]
fn reassignment_after_move_drops_each_value_once() {
    let source = format!(
        "{}define consume with item as Tracked giving nothing
    show \"use \" joined with item.label
end
define main giving nothing
    remember item = Tracked(label = \"old\")
    consume(item)
    set item to Tracked(label = \"new\")
    show \"done\"
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("reassign", &source),
        "use old\nclean old\ndone\nclean new\n"
    );
}

#[test]
fn conditional_and_partial_field_moves_drop_remaining_fields_once() {
    let source = "\
define structure Left
    label is text
end
implement Cleanup for Left
    define clean_up with changing this giving nothing
        show \"left \" joined with this.label
    end
end
define structure Pack
    first is Left
    second is Left
end
define main giving nothing
    remember pack = Pack(first = Left(label = \"a\"), second = Left(label = \"b\"))
    when 1 is equal to 1
        remember moved = pack.first
        show \"moved \" joined with moved.label
    end
    show \"end\"
end
";
    assert_eq!(
        build_and_run_source("partial_move", source),
        "moved a\nleft a\nend\nleft b\n"
    );
}

#[test]
fn reinitializing_a_moved_nested_field_restores_drop_tracking() {
    let source = "\
define structure Part
    label is text
end
implement Cleanup for Part
    define clean_up with changing this giving nothing
        show \"part \" joined with this.label
    end
end
define structure Pack
    first is Part
    second is Part
end
define main giving nothing
    remember pack = Pack(first = Part(label = \"a\"), second = Part(label = \"b\"))
    remember moved = pack.first
    set pack.first to Part(label = \"c\")
    show \"restored\"
end
";
    assert_eq!(
        build_and_run_source("reinit_field", source),
        "restored\npart a\npart c\npart b\n"
    );
}

#[test]
fn borrowed_parameters_are_never_dropped() {
    let source = format!(
        "{}define observe with item as borrowed Tracked giving nothing
    show \"observe \" joined with item.label
end
define main giving nothing
    remember item = Tracked(label = \"x\")
    observe(item)
    show \"done\"
end
",
        tracked_prefix()
    );
    assert_eq!(
        build_and_run_source("borrowed_param", &source),
        "observe x\ndone\nclean x\n"
    );
}

#[test]
fn invalid_ownership_programs_fail_before_codegen_with_clear_diagnostics() {
    let cases = [
        (
            "use_after_move",
            "define main giving nothing\n    remember a as text = \"x\"\n    remember b = a\n    show a\nend\n",
            "E0400",
        ),
        (
            "borrow_conflict",
            "define both with a as borrowed text and b as changing text giving nothing\nend\ndefine main giving nothing\n    remember s = \"x\"\n    both(s, s)\nend\n",
            "E0403",
        ),
        (
            "move_out_of_borrow",
            "define take with item as borrowed text giving nothing\n    remember copy_item = item\n    show copy_item\nend\n",
            "E0404",
        ),
        (
            "dangling_return",
            "define dangle giving borrowed text\n    remember local_text = \"x\"\n    give back local_text\nend\ndefine main giving nothing\n    show dangle()\nend\n",
            "E0405",
        ),
    ];
    for (name, source, expected) in cases {
        let error = check_source(name, source).expect_err("invalid program must be rejected");
        assert!(
            error.contains(expected),
            "{name}: expected {expected} in:\n{error}"
        );
        assert!(
            error.contains("expected") || error.contains("cannot") || error.contains("returned"),
            "{name}: unclear diagnostic:\n{error}"
        );
    }
}
