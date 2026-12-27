use std::path::PathBuf;

use sushi_source::{FileId, LineCol, SourceError, SourceMap, Span};

#[test]
fn span_normalises_reversed_ranges_and_joins_same_file() {
    let file = FileId::from_raw(3);
    let other = FileId::from_raw(4);

    let span = Span::new(file, 10, 4);
    assert_eq!(span.start(), 10);
    assert_eq!(span.end(), 10);
    assert!(span.is_empty());
    assert_eq!(span.len(), 0);
    assert!(!span.contains(10));

    let empty = Span::empty(file, 7);
    assert_eq!(empty.start(), 7);
    assert_eq!(empty.end(), 7);

    let first = Span::new(file, 2, 5);
    let second = Span::new(file, 8, 11);
    let joined = first.join(second).expect("same file joins");
    assert_eq!(joined, Span::new(file, 2, 11));
    assert!(joined.contains(2));
    assert!(joined.contains(10));
    assert!(!joined.contains(11));
    assert_eq!(first.join(Span::new(other, 0, 1)), None);
}

#[test]
fn adds_utf8_file_and_maps_lines_and_columns() {
    let mut map = SourceMap::new();
    let id = map
        .add_file("sample.sushi", "first line\nsecond line\nthird")
        .expect("valid UTF-8");

    assert_eq!(id, FileId::from_raw(0));
    assert_eq!(map.len(), 1);
    assert!(!map.is_empty());

    let file = map.file(id).expect("file exists");
    assert_eq!(file.id(), id);
    assert_eq!(file.path(), std::path::Path::new("sample.sushi"));
    assert_eq!(file.text(), "first line\nsecond line\nthird");
    assert_eq!(file.len(), 28);
    assert!(!file.is_empty());
    assert_eq!(file.line_count(), 3);

    assert_eq!(file.line_start(0), Some(0));
    assert_eq!(file.line_start(1), Some(11));
    assert_eq!(file.line_start(2), Some(23));
    assert_eq!(file.line_start(3), None);

    assert_eq!(file.line_bounds(0), Some(0..10));
    assert_eq!(file.line_bounds(1), Some(11..22));
    assert_eq!(file.line_bounds(2), Some(23..28));
    assert_eq!(file.line_bounds(3), None);

    assert_eq!(file.line_text(0), Some("first line"));
    assert_eq!(file.line_text(1), Some("second line"));
    assert_eq!(file.line_text(2), Some("third"));
    assert_eq!(file.line_text(3), None);
    assert_eq!(file.line_span(0), Some(Span::new(id, 0, 10)));

    assert_eq!(file.line_col(0), LineCol { line: 1, column: 1 });
    assert_eq!(
        file.line_col(10),
        LineCol {
            line: 1,
            column: 11
        }
    );
    assert_eq!(file.line_col(11), LineCol { line: 2, column: 1 });
    assert_eq!(file.line_col(15), LineCol { line: 2, column: 5 });
    assert_eq!(file.line_col(28), LineCol { line: 3, column: 6 });
    // Offsets past the end are clamped to the end of the file.
    assert_eq!(file.line_col(999), LineCol { line: 3, column: 6 });
    assert_eq!(map.line_col(id, 16), Some(LineCol { line: 2, column: 6 }));
}

#[test]
fn empty_file_has_one_empty_line() {
    let mut map = SourceMap::new();
    let id = map.add_file("empty.sushi", "").expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    assert!(file.is_empty());
    assert_eq!(file.text(), "");
    assert_eq!(file.len(), 0);
    assert_eq!(file.line_count(), 1);
    assert_eq!(file.line_bounds(0), Some(0..0));
    assert_eq!(file.line_text(0), Some(""));
    assert_eq!(file.line_span(0), Some(Span::new(id, 0, 0)));
    assert_eq!(file.line_col(0), LineCol { line: 1, column: 1 });
    assert_eq!(file.line_col(10), LineCol { line: 1, column: 1 });
    assert_eq!(file.line_bounds(1), None);
}

#[test]
fn trailing_newline_creates_a_final_empty_line() {
    let mut map = SourceMap::new();
    let id = map.add_file("trailing.sushi", "a\n").expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    assert_eq!(file.line_count(), 2);
    assert_eq!(file.line_bounds(0), Some(0..1));
    assert_eq!(file.line_bounds(1), Some(2..2));
    assert_eq!(file.line_text(1), Some(""));
    assert_eq!(file.line_col(1), LineCol { line: 1, column: 2 });
    assert_eq!(file.line_col(2), LineCol { line: 2, column: 1 });
    assert_eq!(file.line_index(0), 0);
    assert_eq!(file.line_index(1), 0);
    assert_eq!(file.line_index(2), 1);
}

#[test]
fn crlf_endings_are_excluded_from_displayed_lines() {
    let mut map = SourceMap::new();
    let id = map
        .add_file("windows.sushi", "alpha\r\nbeta\r\n")
        .expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    assert_eq!(file.line_count(), 3);
    assert_eq!(file.line_bounds(0), Some(0..5));
    assert_eq!(file.line_bounds(1), Some(7..11));
    assert_eq!(file.line_bounds(2), Some(13..13));
    assert_eq!(file.line_text(0), Some("alpha"));
    assert_eq!(file.line_text(1), Some("beta"));
    assert_eq!(file.line_text(2), Some(""));
    assert_eq!(file.line_col(7), LineCol { line: 2, column: 1 });
    assert_eq!(file.line_col(9), LineCol { line: 2, column: 3 });
    assert_eq!(file.line_col(13), LineCol { line: 3, column: 1 });
    assert_eq!(file.line_span(1), Some(Span::new(id, 7, 11)));
}

#[test]
fn final_cr_without_lf_is_hidden_from_line_content() {
    let mut map = SourceMap::new();
    let id = map.add_file("cr.sushi", "alpha\r").expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    assert_eq!(file.line_count(), 1);
    assert_eq!(file.line_bounds(0), Some(0..5));
    assert_eq!(file.line_text(0), Some("alpha"));
    assert_eq!(file.line_col(6), LineCol { line: 1, column: 7 });
}

#[test]
fn columns_count_unicode_scalars_not_bytes() {
    let mut map = SourceMap::new();
    let text = "show \"αβγ\"\n# héllo\n";
    let id = map.add_file("unicode.sushi", text).expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    let beta = text.find('β').expect("beta present") as u32;
    let gamma = text.find('γ').expect("gamma present") as u32;
    let e_acute = text.find('é').expect("e acute present") as u32;
    let after_e_acute = e_acute + 'é'.len_utf8() as u32;

    // "show \"" is six characters, so alpha is column 7 and beta column 8.
    assert_eq!(file.line_col(beta), LineCol { line: 1, column: 8 });
    assert_eq!(file.line_col(gamma), LineCol { line: 1, column: 9 });

    // An offset in the middle of a multi-byte scalar rounds down safely.
    assert_eq!(file.line_col(beta + 1), LineCol { line: 1, column: 8 });
    assert_eq!(file.line_col(gamma + 1), LineCol { line: 1, column: 9 });

    // "# h" is three characters, so é is column 4 on line 2.
    assert_eq!(file.line_col(e_acute), LineCol { line: 2, column: 4 });
    assert_eq!(file.line_col(after_e_acute), LineCol { line: 2, column: 5 });
    assert_eq!(file.line_text(1), Some("# héllo"));
}

#[test]
fn leading_bom_is_stripped_before_assigning_offsets() {
    let mut map = SourceMap::new();
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(b"show");
    let id = map.add_file("bom.sushi", &bytes).expect("valid UTF-8");
    let file = map.file(id).expect("file exists");

    assert_eq!(file.text(), "show");
    assert_eq!(file.len(), 4);
    assert_eq!(file.line_col(0), LineCol { line: 1, column: 1 });
    assert_eq!(file.line_text(0), Some("show"));
}

#[test]
fn invalid_utf8_is_rejected_without_registering_a_file() {
    let mut map = SourceMap::new();
    let bytes = b"valid\xFFx";
    let error = map
        .add_file("bad.sushi", bytes)
        .expect_err("invalid UTF-8 must fail");

    assert_eq!(
        error,
        SourceError::InvalidUtf8 {
            path: PathBuf::from("bad.sushi"),
            valid_up_to: 5,
        }
    );
    assert_eq!(
        error.to_string(),
        "bad.sushi: invalid UTF-8 starting at byte 5"
    );
    assert!(map.is_empty());
    assert!(map.file(FileId::from_raw(0)).is_none());

    // A failed insertion does not consume an id.
    let id = map.add_file("good.sushi", "show").expect("valid UTF-8");
    assert_eq!(id, FileId::from_raw(0));
    assert_eq!(map.text(id), Some("show"));
    assert_eq!(map.path(id), Some(std::path::Path::new("good.sushi")));
    assert_eq!(map.files().count(), 1);
}

#[test]
fn unknown_file_ids_return_none() {
    let map = SourceMap::new();
    let missing = FileId::from_raw(42);

    assert!(map.file(missing).is_none());
    assert!(map.text(missing).is_none());
    assert!(map.path(missing).is_none());
    assert_eq!(map.line_col(missing, 0), None);
}

#[test]
fn source_errors_render_readable_messages() {
    assert_eq!(
        SourceError::TooManyFiles.to_string(),
        "too many source files"
    );
    assert_eq!(
        SourceError::FileTooLarge {
            path: PathBuf::from("huge.sushi"),
            len: 10,
        }
        .to_string(),
        "huge.sushi: source file is too large (10 bytes exceeds the span limit)"
    );
}
