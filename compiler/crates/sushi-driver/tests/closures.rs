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
    show empty(1)
    show copy_callback(factor)
    show whole_callback()
    show text_callback()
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
    remember greet = taking giving message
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
fn copy_closure_runs_natively_when_llc18_is_available() {
    let llc_available = std::env::var("SUSHI_LLC")
        .map(|path| PathBuf::from(path).is_file())
        .unwrap_or(false)
        || PathBuf::from("/usr/bin/llc").is_file()
        || PathBuf::from("/usr/lib/llvm-18/bin/llc").is_file()
        || PathBuf::from("/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/llc").is_file();
    if !llc_available {
        eprintln!("skipping native closure test: LLVM 18 llc not found");
        return;
    }

    let source = "\
define main giving nothing
    remember factor as whole number = 2
    remember callback = taking value as whole number giving value multiplied by factor
    show callback(3)
end
";
    let input = write_source("copy_closure_native", source);
    let output = work_dir("copy_closure_native").join("copy_closure_native");
    let result = sushi_driver::build_file(&input, &output).expect("native closure build");
    assert!(result.llvm_ir.contains("extractvalue { ptr, ptr }"));
    let output = Command::new(&output).output().expect("run native closure");
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "6\n");
}
