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
fn lowering_unsupported_features_reports_clear_error_instead_of_fake_code() {
    let directory =
        std::env::temp_dir().join(format!("sushi-unsupported-test-{}", std::process::id()));
    fs::create_dir_all(&directory).expect("temp dir");
    let input = directory.join("list.sushi");
    fs::write(
        &input,
        "define main giving nothing\n    remember xs as list of whole number = new_list()\nend\n",
    )
    .expect("write");
    let error = sushi_driver::emit_llvm_ir(&input).expect_err("must report unsupported lowering");
    assert!(error.contains("native subset"), "{error}");
}
