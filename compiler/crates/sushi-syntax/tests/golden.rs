use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::HumanRenderer;
use sushi_source::SourceMap;
use sushi_syntax::parse_file;

/// Set `SUSHI_UPDATE_GOLDEN=1` to regenerate the `.ast` snapshots after an
/// intentional AST or debug-format change. Normal test runs never write files.
const UPDATE_ENV: &str = "SUSHI_UPDATE_GOLDEN";

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn golden_sources(dir: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    for entry in fs::read_dir(dir).expect("golden directory must be readable") {
        let path = entry.expect("golden directory entry").path();
        if path
            .extension()
            .is_some_and(|extension| extension == "sushi")
        {
            sources.push(path);
        }
    }
    sources.sort();
    sources
}

#[test]
fn golden_ast_snapshots_match() {
    let dir = golden_dir();
    let fixtures = golden_sources(&dir);
    assert_eq!(
        fixtures.len(),
        3,
        "expected the declarations, types and statements golden fixtures"
    );

    let update = std::env::var(UPDATE_ENV).is_ok_and(|value| value != "0" && !value.is_empty());

    for source_path in fixtures {
        let source = fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", source_path.display()));
        let mut sources = SourceMap::new();
        let file = sources
            .add_file(&source_path, &source)
            .unwrap_or_else(|error| panic!("cannot register {}: {error}", source_path.display()));
        let output = parse_file(&sources, file)
            .unwrap_or_else(|| panic!("{} was not registered", source_path.display()));

        assert!(
            output.diagnostics.is_empty(),
            "{}: unexpected diagnostics:\n{}",
            source_path.display(),
            HumanRenderer::new(&sources).render_all(output.diagnostics.iter())
        );

        let actual = format!("{:#?}\n", output.module);
        let snapshot_path = source_path.with_extension("ast");

        if update {
            fs::write(&snapshot_path, actual).unwrap_or_else(|error| {
                panic!("cannot write {}: {error}", snapshot_path.display())
            });
            continue;
        }

        let expected = fs::read_to_string(&snapshot_path).unwrap_or_else(|error| {
            panic!(
                "cannot read {}: {error}; set {UPDATE_ENV}=1 to generate it",
                snapshot_path.display()
            )
        });
        assert_eq!(
            actual,
            expected,
            "golden AST mismatch for {}; set {UPDATE_ENV}=1 to regenerate if intentional",
            source_path.display()
        );
    }
}
