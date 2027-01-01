use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn work_dir(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "sushi-closure-driver-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("temp dir");
    directory
}

fn write_source(name: &str, source: &str) -> PathBuf {
    let input = work_dir(name).join(format!("{name}.sushi"));
    fs::write(&input, source).expect("write source");
    input
}

#[test]
fn closure_environments_are_generated_during_frontend_checks() {
    let source = "\
define contract Producer
    define callback giving function from (whole number) to whole number
end
define structure Offset
    value is whole number
end
implement Producer for Offset
    define callback giving function from (whole number) to whole number
        remember base = this.value
        give back taking value as whole number giving value plus base
    end
end
define make of T with value as T giving function from () to T
    give back taking giving value
end
define main giving nothing
    remember factor as whole number = 2
    remember empty = taking value as whole number giving value plus 1
    remember copy_callback = taking value as whole number giving value multiplied by factor
    remember whole_callback = make(42)
    remember text_callback = make(\"text\")
    remember outer_value as whole number = 7
    remember nested = taking
        remember inner = taking giving outer_value
        give back inner
    end
    remember offset = Offset(value = 3)
end
";
    let input = write_source("valid_closures", source);
    sushi_driver::check_file(&input).expect("closure frontend checks pass");
}

#[test]
fn unsupported_capture_layout_is_a_rendered_source_diagnostic() {
    let source = "\
define main giving nothing
    remember inner = taking value as whole number giving value plus 1
    remember outer = taking giving inner
end
";
    let input = write_source("unsupported_layout", source);
    let error = sushi_driver::check_file(&input).expect_err("function capture has no layout");
    assert!(error.contains("E0320"), "{error}");
    assert!(error.contains("closure capture `inner`"), "{error}");
    assert!(
        error.contains("no concrete native environment layout"),
        "{error}"
    );
    assert!(
        error.contains("capture type has no environment layout"),
        "{error}"
    );
    assert!(!error.contains("internal compiler invariant"), "{error}");
}

#[test]
fn copy_closure_emits_native_llvm() {
    let source = "\
define main giving nothing
    remember factor as whole number = 2
    remember callback = taking value as whole number giving value multiplied by factor
    show callback(3)
end
";
    let input = write_source("stops_at_llvm", source);
    sushi_driver::check_file(&input).expect("frontend accepts closure");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("LLVM closure emission succeeds");
    assert!(ir.contains("__sclosure__env"), "{ir}");
    assert!(ir.contains("insertvalue { ptr, ptr }"), "{ir}");
    assert!(ir.contains("extractvalue { ptr, ptr }"), "{ir}");
}

#[test]
fn escaping_closure_lifetime_is_explicitly_unsupported() {
    let source = "\
define make with value as whole number giving function from () to whole number
    give back taking giving value
end
define main giving nothing
    remember factor as whole number = 2
    remember empty = taking value as whole number giving value plus 1
    remember copy_callback = taking value as whole number giving value multiplied by factor
    remember whole_callback = make(42)
    remember outer_value as whole number = 7
    remember nested = taking
        remember inner = taking giving outer_value
        give back inner
    end
    show empty(1)
    show copy_callback(factor)
    show whole_callback()
    remember inner_cb = nested()
    show inner_cb()
end
";
    let input = write_source("complex_verified_sir", source);
    sushi_driver::check_file(&input).expect("frontend accepts complex closures");
    let error =
        sushi_driver::emit_llvm_ir(&input).expect_err("escaping closure lifetime is unsupported");
    assert!(
        error.contains("unsupported escaping closure lowering"),
        "{error}"
    );
}

#[test]
fn move_capture_and_immediate_closure_invocation_emit_native_llvm() {
    let source = "\
define main giving nothing
    remember message as text = \"hello\"
    remember greet = taking giving clone(message)
    show greet()
    show (taking x as whole number giving x plus 10)(5)
end
";
    let input = write_source("move_and_immediate", source);
    sushi_driver::check_file(&input).expect("frontend accepts move and immediate closures");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("move capture LLVM emission succeeds");
    assert!(ir.contains("__sclosure__env"), "{ir}");
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn copy_closure_runs_natively_when_llc18_is_available() {
    let source = "\
define main giving nothing
    remember factor as whole number = 2
    remember offset as whole number = 1
    remember callback = taking value as whole number giving value multiplied by factor plus offset
    show callback(3)
    show callback(4)
end
";
    let input = write_source("copy_closure_native", source);
    let output = work_dir("copy_closure_native_bin").join("copy_closure_native");
    let result = sushi_driver::build_file(&input, &output).expect("native closure build");
    assert!(result.llvm_ir.contains("extractvalue { ptr, ptr }"));
    let output = Command::new(&output).output().expect("run native closure");
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "7\n9\n");
}

#[test]
fn owned_capture_cleanup_uses_per_field_glue() {
    let source = "\
define structure Tracked
    number is whole number
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show this.number
    end
end
define main giving nothing
    remember tracked = Tracked(number = 9)
    remember other = Tracked(number = 10)
    remember callback = taking giving tracked.number plus other.number
    show callback()
end
";
    let input = write_source("owned_capture_cleanup", source);
    let ir = sushi_driver::emit_llvm_ir(&input).expect("LLVM closure cleanup emission");
    let drop_helper_count = ir.matches("closure__env__drop").count();
    assert_eq!(
        drop_helper_count, 4,
        "expected two per-field helpers and two calls: {ir}"
    );
    assert!(
        ir.contains("call void @__s") && ir.contains("clean__up"),
        "capture cleanup must call the existing Cleanup implementation: {ir}"
    );
    let cleanup_calls: Vec<&str> = ir
        .lines()
        .filter(|line| {
            line.trim_start().starts_with("call void @") && line.contains("closure__env__drop")
        })
        .collect();
    assert_eq!(cleanup_calls.len(), 2, "{ir}");
    assert!(
        cleanup_calls[0].contains("__1(") && cleanup_calls[1].contains("__0("),
        "owned capture cleanup must visit fields in reverse order: {cleanup_calls:?}\n{ir}"
    );
}

#[test]
fn zero_sized_owned_capture_preserves_move_and_cleanup_semantics() {
    let source = "\
define structure Empty
    unit is nothing
end
implement Cleanup for Empty
    define clean_up with changing this giving nothing
        show \"clean empty\"
    end
end
define initialize_empty giving nothing
    show \"initialized empty\"
end
define examine with item as borrowed Empty giving whole number
    give back 1
end
define main giving nothing
    remember empty = Empty(unit = initialize_empty())
    remember callback = taking giving examine(empty)
    show callback()
end
";
    let input = write_source("zero_sized_owned_capture", source);
    sushi_driver::check_file(&input).expect("zero-sized owned capture checks");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("zero-sized capture LLVM emission");
    assert!(
        ir.contains("= type {}"),
        "empty environment/type must have no storage: {ir}"
    );
    assert!(
        ir.contains("closure__env__drop") && ir.contains("clean__up"),
        "the zero-sized owned capture must retain its destructor glue: {ir}"
    );
    assert!(
        ir.lines()
            .any(|line| { line.contains("call void @") && line.contains("initialize__empty()") }),
        "a nothing-typed field initializer must still be evaluated: {ir}"
    );
    let cleanup_calls = ir
        .lines()
        .filter(|line| {
            line.trim_start().starts_with("call void @") && line.contains("closure__env__drop")
        })
        .count();
    assert_eq!(
        cleanup_calls, 1,
        "the moved zero-sized source must be cleaned through the environment once: {ir}"
    );
}

#[test]
fn nested_owned_structure_capture_cleanup_uses_existing_lowerer_glue() {
    let source = "\
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end
define structure Wrapper
    inner is Tracked
    count is whole number
end
define main giving nothing
    remember outer = Wrapper(inner = Tracked(label = \"nested\"), count = 3)
    remember callback = taking giving outer.count
    show callback()
end
";
    let input = write_source("nested_owned_cleanup", source);
    sushi_driver::check_file(&input).expect("nested owned capture checks");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("nested owned capture LLVM emission");
    assert!(
        ir.contains("closure__env__drop") && ir.contains("clean__up"),
        "wrapper capture drop glue must reach the inner Cleanup implementation: {ir}"
    );
}

#[test]
fn nested_owned_capture_move_is_explicitly_rejected() {
    let source = "\
define structure Tracked
    number is whole number
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show this.number
    end
end
define main giving nothing
    remember tracked = Tracked(number = 4)
    remember outer = taking
        remember inner = taking giving tracked.number
        show inner()
        give back 1
    end
    show outer()
end
";
    let input = write_source("nested_owned_move", source);
    sushi_driver::check_file(&input).expect("frontend accepts nested owned capture");
    let error = sushi_driver::emit_llvm_ir(&input)
        .expect_err("nested owned-capture move must be rejected explicitly");
    assert!(
        error.contains("unsupported nested owned-capture move"),
        "{error}"
    );
}

#[test]
fn early_return_and_branch_paths_emit_closure_cleanup_per_path() {
    let source = "\
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end
define run with flag as truth giving nothing
    remember tracked = Tracked(label = \"closure\")
    remember callback = taking giving tracked.label
    show callback()
    when flag
        give back
    end
    show \"after\"
end
define main giving nothing
    run(true)
    run(false)
end
";
    let input = write_source("branch_cleanup", source);
    sushi_driver::check_file(&input).expect("branch closure cleanup checks");
    let ir = sushi_driver::emit_llvm_ir(&input).expect("branch closure cleanup LLVM emission");
    let cleanup_calls = ir
        .lines()
        .filter(|line| {
            line.trim_start().starts_with("call void @") && line.contains("closure__env__drop")
        })
        .count();
    assert_eq!(
        cleanup_calls, 2,
        "early-return and normal paths must each emit one closure cleanup call: {ir}"
    );
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn owned_capture_cleanup_runs_natively_in_reverse_order_exactly_once() {
    let source = "\
define structure Tracked
    number is whole number
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show this.number
    end
end
define main giving nothing
    remember tracked = Tracked(number = 9)
    remember other = Tracked(number = 10)
    remember callback = taking giving tracked.number plus other.number
    show callback()
end
";
    let input = write_source("owned_capture_cleanup_native", source);
    let output = work_dir("owned_capture_cleanup_native_bin").join("owned_capture_cleanup_native");
    sushi_driver::build_file(&input, &output).expect("native owned closure cleanup build");
    let output = Command::new(&output).output().expect("run native cleanup");
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "19\n10\n9\n");
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn early_return_and_normal_closure_cleanup_run_natively_once_per_path() {
    let source = "\
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end
define run with flag as truth giving nothing
    remember tracked = Tracked(label = \"closure\")
    remember callback = taking giving tracked.label
    show callback()
    when flag
        give back
    end
    show \"after\"
end
define main giving nothing
    run(true)
    run(false)
end
";
    let input = write_source("branch_cleanup_native", source);
    let output = work_dir("branch_cleanup_native_bin").join("branch_cleanup_native");
    sushi_driver::build_file(&input, &output).expect("native branch closure cleanup build");
    let output = Command::new(&output)
        .output()
        .expect("run native branch cleanup");
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "closure\nclean closure\nclosure\nafter\nclean closure\n"
    );
}

#[test]
#[ignore = "requires LLVM 18 llc; run with --ignored when the toolchain is available"]
fn nested_owned_structure_capture_cleanup_runs_natively() {
    let source = "\
define structure Tracked
    label is text
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show \"clean \" joined with this.label
    end
end
define structure Wrapper
    inner is Tracked
    count is whole number
end
define main giving nothing
    remember outer = Wrapper(inner = Tracked(label = \"nested\"), count = 3)
    remember callback = taking giving outer.count
    show callback()
end
";
    let input = write_source("nested_owned_cleanup_native", source);
    let output = work_dir("nested_owned_cleanup_native_bin").join("nested_owned_cleanup_native");
    sushi_driver::build_file(&input, &output).expect("native nested owned cleanup build");
    let output = Command::new(&output)
        .output()
        .expect("run native nested cleanup");
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "3\nclean nested\n"
    );
}

#[test]
fn moving_non_copy_capture_out_of_closure_is_rejected() {
    let source = "\
define structure Tracked
    number is whole number
end
implement Cleanup for Tracked
    define clean_up with changing this giving nothing
        show this.number
    end
end
define main giving nothing
    remember tracked = Tracked(number = 9)
    remember callback = taking giving tracked
end
";
    let input = write_source("capture_move_out", source);
    let error = sushi_driver::emit_llvm_ir(&input).expect_err("capture move-out is unsupported");
    assert!(
        error.contains("moving non-Copy capture `tracked` out of a closure"),
        "{error}"
    );
}
