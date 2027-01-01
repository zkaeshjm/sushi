use std::fs;
use std::process::Command;

fn emit_ir(name: &str, source: &str) -> String {
    let directory = std::env::temp_dir().join(format!(
        "sushi-text-ownership-{}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join(format!("{name}.sushi"));
    fs::write(&input, source).expect("write source");
    let ir = sushi_driver::emit_llvm_ir(&input).unwrap_or_else(|error| {
        panic!(
            "LLVM IR generation failed for {}:\n{error}",
            input.display()
        );
    });
    fs::remove_dir_all(directory).expect("remove temp dir");
    ir
}

#[test]
fn text_literals_clone_and_drop_use_the_length_tagged_abi() {
    let ir = emit_ir(
        "embedded_nul",
        r#"define main giving nothing
    remember source as text = "a\0b"
    remember duplicate = clone(source)
    show duplicate
end
"#,
    );
    assert!(
        ir.contains("i64 9223372036854775811"),
        "literal must encode the static tag and three-byte payload:\n{ir}"
    );
    assert!(
        ir.contains("call ptr @sushi_text_clone"),
        "Text clone must be deep:\n{ir}"
    );
    assert!(
        ir.contains("call void @sushi_text_drop"),
        "owned Text values must be cleaned up:\n{ir}"
    );
    assert!(
        ir.contains(r#"c"\61\00\62""#),
        "embedded NUL must remain part of the literal payload:\n{ir}"
    );
}

#[test]
fn list_and_map_clone_callbacks_deep_clone_text_elements() {
    let ir = emit_ir(
        "text_collections",
        r#"define main giving nothing
    remember values as list of text = ["left"]
    remember copied_values = clone(values)
    remember entries as map from text to text = ["key" : "value"]
    remember copied_entries = clone(entries)
end
"#,
    );
    assert!(ir.contains("call ptr @sushi_list_clone"), "{ir}");
    assert!(ir.contains("call ptr @sushi_map_clone"), "{ir}");
    assert!(
        ir.contains("call ptr @sushi_text_clone"),
        "collection clone callback must deep-clone Text:\n{ir}"
    );
    assert!(
        ir.contains("call void @sushi_text_drop"),
        "collection drop callback must destroy Text:\n{ir}"
    );
}

#[test]
fn builtin_problem_clone_deep_clones_its_text_field() {
    let ir = emit_ir(
        "problem_clone",
        r#"define main giving nothing
    remember original = Problem(message = "details")
    remember duplicate = clone(original)
    show duplicate.message
end
"#,
    );
    assert!(ir.contains("call ptr @sushi_text_clone"), "{ir}");
    assert!(
        ir.contains("call void @sushi_text_drop"),
        "all Problem values must release their independent text fields:\n{ir}"
    );
}

#[test]
fn text_temporaries_are_dropped_after_display() {
    let ir = emit_ir(
        "temporary_join",
        r#"define main giving nothing
    show "one" joined with "two"
end
"#,
    );
    let show = ir
        .find("call void @sushi_show_text")
        .expect("show call emitted");
    let drop = ir[show..]
        .find("call void @sushi_text_drop")
        .map(|offset| show + offset)
        .expect("temporary drop emitted after show");
    assert!(show < drop);
}

#[test]
fn text_local_is_cleaned_on_both_early_return_and_fallthrough() {
    let ir = emit_ir(
        "text_branch_cleanup",
        r#"define choose with flag as truth giving text
    remember prefix as text = "prefix"
    when flag
        give back prefix joined with "early"
    end
    give back prefix joined with "normal"
end
define main giving nothing
    show choose(true)
end
"#,
    );
    assert!(
        ir.matches("call void @sushi_text_drop").count() >= 3,
        "local and displayed Text values must be dropped on both exits:\n{ir}"
    );
}

#[test]
#[ignore = "requires LLVM 18 llc and the Sushi runtime archive; run with --ignored"]
fn embedded_nul_clone_and_join_run_natively() {
    let directory = std::env::temp_dir().join(format!("sushi-text-native-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("text_native.sushi");
    let output = directory.join("text_native");
    fs::write(
        &input,
        r#"define main giving nothing
    remember source as text = "a\0b"
    remember duplicate = clone(source)
    show duplicate
    show source joined with "c"
end
"#,
    )
    .expect("write source");
    sushi_driver::build_file(&input, &output).expect("build native Text program");
    let run = Command::new(&output)
        .output()
        .expect("run native Text program");
    assert!(
        run.status.success(),
        "native Text program failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(run.stdout, b"a\0b\na\0bc\n");
    fs::remove_dir_all(directory).expect("remove temp dir");
}

#[test]
fn text_captures_have_cleanup_glue() {
    let ir = emit_ir(
        "text_closure_capture",
        r#"define main giving nothing
    remember message as text = "captured"
    remember callback = taking giving clone(message)
    show callback()
end
"#,
    );
    assert!(
        ir.contains("call void @sushi_text_drop"),
        "closure environment cleanup must drop the owned capture:\n{ir}"
    );
    assert!(ir.contains("call ptr @sushi_text_clone"), "{ir}");
}
