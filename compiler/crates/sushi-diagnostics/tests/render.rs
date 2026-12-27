use sushi_diagnostics::{
    Applicability, Diagnostic, DiagnosticBag, DiagnosticCode, HumanRenderer, Label, Severity,
    Suggestion,
};
use sushi_source::{FileId, SourceMap, Span};

fn span_of(file: FileId, text: &str, needle: &str) -> Span {
    let start = text.find(needle).expect("needle must exist in test source");
    let start = u32::try_from(start).expect("test source fits in u32");
    let len = u32::try_from(needle.len()).expect("test needle fits in u32");
    Span::new(file, start, start + len)
}

#[test]
fn renders_hand_written_source_with_every_diagnostic_component() {
    let mut map = SourceMap::new();
    let source = "\
function main giving nothing
    set total to 1 pluss 2
    show total
    give total
end
";
    let file = map.add_file("sample.sushi", source).expect("valid UTF-8");

    let pluss = span_of(file, source, "pluss");
    let give_total = span_of(file, source, "give total");
    let diagnostic = Diagnostic::error(
        "E0201",
        "unknown operator word",
        Label::new(pluss, "unknown operator `pluss`"),
    )
    .with_secondary(Label::new(give_total, "function returns `nothing`"))
    .with_note("operator words are spelled `plus`")
    .with_suggestion(Suggestion::new(pluss, "plus", "did you mean `plus`?").machine_applicable());

    let rendered = HumanRenderer::new(&map).render(&diagnostic);
    let expected = concat!(
        "error[E0201]: unknown operator word\n",
        " --> sample.sushi:2:20\n",
        "  |\n",
        "2 |     set total to 1 pluss 2\n",
        "  |                    ^^^^^ unknown operator `pluss`\n",
        "4 |     give total\n",
        "  |     ---------- function returns `nothing`\n",
        "  = note: operator words are spelled `plus`\n",
        "help: did you mean `plus`? (machine-applicable)\n",
        "  at sample.sushi:2:20\n",
        "  replace with `plus`\n",
    );
    assert_eq!(rendered, expected);
}

#[test]
fn renders_a_primary_only_diagnostic_with_exact_caret_position() {
    let mut map = SourceMap::new();
    let source = "show total\n";
    let file = map.add_file("tiny.sushi", source).expect("valid UTF-8");
    let total = span_of(file, source, "total");
    let diagnostic = Diagnostic::error(
        "E0001",
        "unknown name `total`",
        Label::new(total, "not declared"),
    );

    let expected = "\
error[E0001]: unknown name `total`
 --> tiny.sushi:1:6
  |
1 | show total
  |      ^^^^^ not declared
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn renders_a_span_that_crosses_line_boundaries() {
    let mut map = SourceMap::new();
    let source = "alpha\nbeta\ngamma\n";
    let file = map.add_file("multi.sushi", source).expect("valid UTF-8");
    // Starts at 'h' in "alpha" (column 4) and ends after "be" in "beta".
    let span = Span::new(file, 3, 8);
    let diagnostic = Diagnostic::error("E0100", "invalid block", Label::new(span, "crosses lines"));

    let expected = "\
error[E0100]: invalid block
 --> multi.sushi:1:4
  |
1 | alpha
  |    ^^ crosses lines
2 | beta
  | ^^
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn renders_an_empty_span_at_eof_on_the_final_empty_line() {
    let mut map = SourceMap::new();
    let source = "show total\n";
    let file = map.add_file("eof.sushi", source).expect("valid UTF-8");
    let eof = Span::empty(
        file,
        u32::try_from(source.len()).expect("length fits in u32"),
    );
    let diagnostic = Diagnostic::error(
        "E0002",
        "expected an expression",
        Label::new(eof, "expected an expression"),
    );

    let expected = "\
error[E0002]: expected an expression
 --> eof.sushi:2:1
  |
2 |
  | ^ expected an expression
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn tabs_before_a_marker_are_preserved_for_alignment() {
    let mut map = SourceMap::new();
    let source = "\tshow total\n";
    let file = map.add_file("tabs.sushi", source).expect("valid UTF-8");
    let total = span_of(file, source, "total");
    let diagnostic = Diagnostic::error(
        "E0003",
        "unknown name `total`",
        Label::new(total, "unknown name"),
    );

    let expected = concat!(
        "error[E0003]: unknown name `total`\n",
        " --> tabs.sushi:1:7\n",
        "  |\n",
        "1 | \tshow total\n",
        "  | \t     ^^^^^ unknown name\n",
    );
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn unicode_columns_and_markers_count_scalar_values() {
    let mut map = SourceMap::new();
    let source = "show \"αβγ\"\n";
    let file = map.add_file("unicode.sushi", source).expect("valid UTF-8");
    let beta_start = source.find('β').expect("beta present");
    let beta_end = beta_start + 'β'.len_utf8();
    let beta = Span::new(
        file,
        u32::try_from(beta_start).expect("offset fits"),
        u32::try_from(beta_end).expect("offset fits"),
    );
    let diagnostic = Diagnostic::error(
        "E0004",
        "unexpected character",
        Label::new(beta, "unexpected character"),
    );

    let expected = "\
error[E0004]: unexpected character
 --> unicode.sushi:1:8
  |
1 | show \"αβγ\"
  |        ^ unexpected character
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn secondary_labels_in_another_file_get_their_own_snippet() {
    let mut map = SourceMap::new();
    let first_source = "first\n";
    let second_source = "second\n";
    let first = map.add_file("a.sushi", first_source).expect("valid UTF-8");
    let second = map.add_file("b.sushi", second_source).expect("valid UTF-8");
    let primary = span_of(first, first_source, "first");
    let secondary = span_of(second, second_source, "second");
    let diagnostic = Diagnostic::warning(
        "W0001",
        "suspicious value",
        Label::new(primary, "primary here"),
    )
    .with_secondary(Label::new(secondary, "secondary here"))
    .with_note("see both");

    assert_eq!(diagnostic.labels().count(), 2);
    let expected = "\
warning[W0001]: suspicious value
 --> a.sushi:1:1
  |
1 | first
  | ^^^^^ primary here
 --> b.sushi:1:1
  |
1 | second
  | ------ secondary here
  = note: see both
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn missing_source_files_are_skipped_without_panicking() {
    let map = SourceMap::new();
    let missing = Span::new(FileId::from_raw(7), 0, 3);
    let also_missing = Span::new(FileId::from_raw(8), 0, 1);
    let diagnostic = Diagnostic::error("E0005", "no source here", Label::new(missing, "missing"))
        .with_secondary(Label::new(also_missing, "also missing"))
        .with_note("source was not loaded")
        .with_suggestion(Suggestion::new(missing, "x", "use `x`"));

    let expected = "\
error[E0005]: no source here
  = note: source was not loaded
help: use `x` (maybe incorrect)
  replace with `x`
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn diagnostic_bag_counts_and_renders_in_order() {
    let mut map = SourceMap::new();
    let source = "show x\n";
    let file = map.add_file("bag.sushi", source).expect("valid UTF-8");
    let show = span_of(file, source, "show");
    let x = span_of(file, source, "x");

    let mut bag = DiagnosticBag::new();
    assert!(bag.is_empty());
    bag.push(Diagnostic::error(
        "E0001",
        "unknown name",
        Label::new(x, "x is unknown"),
    ));
    bag.push(Diagnostic::warning(
        "W0001",
        "unused call",
        Label::new(show, "this has no effect"),
    ));

    assert_eq!(bag.len(), 2);
    assert!(!bag.is_empty());
    assert_eq!(bag.error_count(), 1);
    assert_eq!(bag.warning_count(), 1);
    assert!(bag.has_errors());
    assert_eq!(bag.as_slice().len(), 2);
    assert_eq!(
        bag.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(),
        vec!["E0001", "W0001"]
    );

    let renderer = HumanRenderer::new(&map);
    let expected = "\
error[E0001]: unknown name
 --> bag.sushi:1:6
  |
1 | show x
  |      ^ x is unknown

warning[W0001]: unused call
 --> bag.sushi:1:1
  |
1 | show x
  | ^^^^ this has no effect
";
    assert_eq!(bag.render(&map), expected);
    assert_eq!(renderer.render_all(bag.iter()), expected);
    assert_eq!(bag.clone().into_vec().len(), 2);
    assert_eq!(DiagnosticBag::new().render(&map), "");
}

#[test]
fn suggestion_previews_escape_control_characters_and_backticks() {
    let mut map = SourceMap::new();
    let source = "x\n";
    let file = map.add_file("esc.sushi", source).expect("valid UTF-8");
    let diagnostic = Diagnostic::error(
        "E0006",
        "bad value",
        Label::new(Span::new(file, 0, 1), "bad"),
    )
    .with_suggestion(
        Suggestion::new(Span::new(file, 0, 1), "a\nb\t`c`\\d", "")
            .with_applicability(Applicability::Manual),
    );

    let rendered = HumanRenderer::new(&map).render(&diagnostic);
    assert!(rendered.contains("help: suggested replacement (manual)\n"));
    assert!(rendered.contains(r#"  replace with `a\nb\t\`c\`\\d`"#));
}

#[test]
fn out_of_bounds_and_mid_character_spans_are_clamped_safely() {
    let mut map = SourceMap::new();
    let source = "show \"αβ\"\n";
    let file = map.add_file("tolerant.sushi", source).expect("valid UTF-8");
    // Byte 9 is the middle of the two-byte 'β'; 999 is far past EOF.
    let malformed = Span::new(file, 9, 999);
    let diagnostic = Diagnostic::error(
        "E0008",
        "malformed span",
        Label::new(malformed, "malformed"),
    );

    let expected = "\
error[E0008]: malformed span
 --> tolerant.sushi:1:8
  |
1 | show \"αβ\"
  |        ^^ malformed
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn gutter_width_expands_for_multi_digit_line_numbers() {
    let mut map = SourceMap::new();
    let source = (1..=10)
        .map(|line| format!("line{line:02}\n"))
        .collect::<String>();
    let file = map.add_file("gutter.sushi", &source).expect("valid UTF-8");
    let tenth = span_of(file, &source, "line10");
    let diagnostic = Diagnostic::error("E0007", "on line ten", Label::new(tenth, "line ten"));

    let expected = "\
error[E0007]: on line ten
  --> gutter.sushi:10:1
   |
10 | line10
   | ^^^^^^ line ten
";
    assert_eq!(HumanRenderer::new(&map).render(&diagnostic), expected);
}

#[test]
fn metadata_helpers_expose_codes_severities_and_label_messages() {
    let code: DiagnosticCode = "E0308".into();
    assert_eq!(code.as_str(), "E0308");
    assert_eq!(code.to_string(), "E0308");
    assert_eq!(Severity::Error.as_str(), "error");
    assert_eq!(Severity::Warning.to_string(), "warning");

    let bare = Label::bare(Span::new(FileId::from_raw(0), 0, 1));
    assert!(bare.message.is_empty());

    let span = Span::new(FileId::from_raw(0), 0, 1);
    let suggestion = Suggestion::new(span, "new", "replace it");
    assert_eq!(suggestion.applicability, Applicability::MaybeIncorrect);
    assert_eq!(suggestion.applicability.description(), "maybe incorrect");
    assert_eq!(
        suggestion
            .with_applicability(Applicability::Manual)
            .applicability
            .description(),
        "manual"
    );
    assert_eq!(
        Applicability::MachineApplicable.description(),
        "machine-applicable"
    );
}
