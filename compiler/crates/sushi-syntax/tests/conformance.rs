//! Manifest-driven syntax conformance runner.
//!
//! The manifest at `tests/conformance/manifest.tsv` maps stable case IDs and
//! specification rules to source files and expected outcomes. The runner is
//! intentionally dependency-free: rows are tab-separated, comments start with
//! `#`, and `expect` is either `ok` or a comma-separated list of diagnostic
//! codes in source order (`errors:E0100,E0105`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::HumanRenderer;
use sushi_source::SourceMap;
use sushi_syntax::parse_file;

fn conformance_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance")
}

fn collect_case_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.expect("directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_case_files(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "sushi")
        {
            files.push(path);
        }
    }
}

#[test]
fn conformance_manifest_cases_match_expectations() {
    let directory = conformance_dir();
    let manifest_path = directory.join("manifest.tsv");
    let manifest = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", manifest_path.display()));

    let mut ids = BTreeSet::new();
    let mut referenced = BTreeSet::new();
    let mut case_count = 0_usize;

    for (line_index, raw_line) in manifest.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            columns.len(),
            4,
            "manifest line {} must have four tab-separated columns: {line:?}",
            line_index + 1
        );
        let (id, rule, case, expectation) = (columns[0], columns[1], columns[2], columns[3]);
        assert!(!id.is_empty(), "case id must not be empty");
        assert!(!rule.is_empty(), "rule id must not be empty: {id}");
        assert!(ids.insert(id.to_owned()), "duplicate conformance id {id}");

        let case_path = directory.join(case);
        assert!(
            referenced.insert(case_path.clone()),
            "case {case} is referenced more than once"
        );
        let source = fs::read_to_string(&case_path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", case_path.display()));
        let mut sources = SourceMap::new();
        let file = sources
            .add_file(&case_path, &source)
            .unwrap_or_else(|error| panic!("cannot register {}: {error}", case_path.display()));
        let output = parse_file(&sources, file)
            .unwrap_or_else(|| panic!("{} was not registered", case_path.display()));
        let rendered = HumanRenderer::new(&sources).render_all(output.diagnostics.iter());

        if expectation == "ok" {
            assert!(
                output.diagnostics.is_empty(),
                "{id} ({rule}, {}): expected no diagnostics, found:\n{rendered}",
                case_path.display()
            );
        } else {
            let expected_codes = expectation
                .strip_prefix("errors:")
                .unwrap_or_else(|| {
                    panic!("{id}: expectation must be `ok` or `errors:...`, found {expectation:?}")
                })
                .split(',')
                .filter(|code| !code.is_empty())
                .collect::<Vec<_>>();
            let actual_codes = output
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code.as_str())
                .collect::<Vec<_>>();
            assert_eq!(
                actual_codes,
                expected_codes,
                "{id} ({rule}, {}): diagnostic codes differ:\n{rendered}",
                case_path.display()
            );
        }
        case_count += 1;
    }

    let cases_dir = directory.join("cases");
    let mut files = Vec::new();
    collect_case_files(&cases_dir, &mut files);
    let unreferenced = files
        .iter()
        .filter(|path| !referenced.contains(*path))
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    assert!(
        unreferenced.is_empty(),
        "conformance case files are not referenced by the manifest: {unreferenced:?}"
    );
    assert!(
        case_count >= 15,
        "expected a substantive conformance corpus"
    );
}
