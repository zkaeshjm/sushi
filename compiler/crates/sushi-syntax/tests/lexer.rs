use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::{HumanRenderer, Severity, codes};
use sushi_source::{FileId, SourceMap, Span};
use sushi_syntax::{
    Keyword, LexErrorKind, LexOutput, Punctuation, Token, TokenKind, lex, lex_file,
};

const FILE: FileId = FileId::from_raw(0);

fn lex_direct(source: &str) -> LexOutput {
    lex(source, FILE)
}

fn body(output: &LexOutput) -> &[Token] {
    let tokens = &output.tokens;
    assert!(!tokens.is_empty(), "token stream must contain EOF");
    assert!(
        tokens.last().is_some_and(|token| token.kind.is_eof()),
        "last token must be EOF"
    );
    &tokens[..tokens.len() - 1]
}

fn span(start: u32, end: u32) -> Span {
    Span::new(FILE, start, end)
}

fn diag_spans(output: &LexOutput) -> Vec<(&'static str, u32, u32)> {
    output
        .diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code.as_str(),
                diagnostic.primary.span.start(),
                diagnostic.primary.span.end(),
            )
        })
        .collect()
}

fn parse_single_integer(source: &str) -> (u64, Span) {
    let output = lex_direct(source);
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
    assert_eq!(body(&output).len(), 1);
    match &output.tokens[0].kind {
        TokenKind::IntegerLiteral(value) => (*value, output.tokens[0].span),
        other => panic!("expected integer literal, got {other:?}"),
    }
}

fn parse_single_decimal(source: &str) -> (f64, Span) {
    let output = lex_direct(source);
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
    assert_eq!(body(&output).len(), 1);
    match &output.tokens[0].kind {
        TokenKind::DecimalLiteral(value) => (*value, output.tokens[0].span),
        other => panic!("expected decimal literal, got {other:?}"),
    }
}

fn parse_single_text(source: &str) -> (String, Span) {
    let output = lex_direct(source);
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
    assert_eq!(body(&output).len(), 1);
    match &output.tokens[0].kind {
        TokenKind::TextLiteral(value) => (value.clone(), output.tokens[0].span),
        other => panic!("expected text literal, got {other:?}"),
    }
}

#[test]
fn empty_and_whitespace_only_inputs_end_with_eof() {
    let empty = lex_direct("");
    assert_eq!(empty.tokens.len(), 1);
    assert_eq!(empty.tokens[0].kind, TokenKind::Eof);
    assert_eq!(empty.tokens[0].span, span(0, 0));
    assert!(empty.diagnostics.is_empty());
    assert!(empty.doc_comments.is_empty());

    let source = " \t\r\n ";
    let whitespace = lex_direct(source);
    assert_eq!(whitespace.tokens.len(), 1);
    assert_eq!(whitespace.tokens[0].kind, TokenKind::Eof);
    assert_eq!(
        whitespace.tokens[0].span,
        span(
            u32::try_from(source.len()).unwrap(),
            u32::try_from(source.len()).unwrap()
        )
    );
    assert!(whitespace.diagnostics.is_empty());
    assert!(whitespace.doc_comments.is_empty());
}

#[test]
fn leading_bom_is_skipped_via_source_map_and_direct_lexer() {
    let mut map = SourceMap::new();
    let file = map
        .add_file("bom.sushi", "\u{feff}show x\n")
        .expect("valid UTF-8");
    let output = lex_file(&map, file).expect("file is registered");
    assert_eq!(body(&output).len(), 2);
    assert_eq!(output.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(output.tokens[0].span, Span::new(file, 0, 4));
    assert_eq!(output.tokens[1].kind, TokenKind::Identifier);
    assert_eq!(output.tokens[1].span, Span::new(file, 5, 6));
    assert_eq!(output.tokens[2].kind, TokenKind::Eof);
    assert_eq!(output.tokens[2].span, Span::new(file, 7, 7));
    assert!(output.diagnostics.is_empty());

    // Direct lexing keeps offsets relative to the supplied string, so the
    // leading three BOM bytes shift every token.
    let direct = lex("\u{feff}show", FILE);
    assert_eq!(direct.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(direct.tokens[0].span, span(3, 7));
    assert_eq!(direct.tokens[1].span, span(7, 7));
    assert!(direct.diagnostics.is_empty());
}

#[test]
fn lex_file_returns_none_for_unknown_file() {
    let map = SourceMap::new();
    assert!(lex_file(&map, FileId::from_raw(7)).is_none());
}

#[test]
fn every_reserved_word_lexes_as_its_keyword() {
    assert_eq!(Keyword::ALL.len(), 103);
    for keyword in Keyword::ALL {
        let spelling = keyword.as_str();
        assert_eq!(Keyword::from_word(spelling), Some(keyword));
        let output = lex_direct(spelling);
        assert!(
            output.diagnostics.is_empty(),
            "{spelling}: {:?}",
            output.diagnostics
        );
        assert_eq!(output.tokens.len(), 2);
        assert_eq!(output.tokens[0].kind, TokenKind::Keyword(keyword));
        assert_eq!(
            output.tokens[0].span,
            span(0, u32::try_from(spelling.len()).unwrap())
        );
        assert!(output.tokens[1].kind.is_eof());
    }
    assert_eq!(Keyword::ALL[0], Keyword::SelfType);
    assert_eq!(Keyword::from_word("Self"), Some(Keyword::SelfType));
    assert_eq!(Keyword::from_word("choice"), Some(Keyword::Choice));
    assert_eq!(Keyword::from_word("from"), Some(Keyword::From));
}

#[test]
fn spec_reserved_word_list_matches_keyword_all() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../specification/lexical-rules.md");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let section = text
        .split("## 5. Reserved words")
        .nth(1)
        .expect("reserved-word section exists");
    let section = section
        .split("## 6.")
        .next()
        .expect("reserved-word section ends at section 6");
    let list = section
        .split("The word `number`")
        .next()
        .expect("prose about `number` is present");

    let mut words = BTreeSet::new();
    for line in list.lines() {
        if line.starts_with("- ") || line.starts_with("  ") {
            let mut rest = line;
            while let Some(open) = rest.find('`') {
                let after_open = &rest[open + 1..];
                let Some(close) = after_open.find('`') else {
                    break;
                };
                words.insert(after_open[..close].to_owned());
                rest = &after_open[close + 1..];
            }
        }
    }

    let keyword_words: BTreeSet<String> = Keyword::ALL
        .iter()
        .map(|keyword| keyword.as_str().to_owned())
        .collect();
    assert_eq!(words, keyword_words);
    assert_eq!(words.len(), 103);
    assert_eq!(words.len() - 1, 102, "102 words plus `Self`");
    assert!(words.contains("Self"));
    for pair in Keyword::ALL.windows(2) {
        assert!(
            pair[0].as_str() < pair[1].as_str(),
            "Keyword::ALL must be sorted: {} then {}",
            pair[0].as_str(),
            pair[1].as_str()
        );
    }
}

#[test]
fn keyword_lookup_is_case_sensitive_and_number_is_contextual() {
    let identifiers = [
        "number",
        "Number",
        "self",
        "let",
        "var",
        "func",
        "return",
        "else",
        "match",
        "try",
        "class",
        "struct",
        "enum",
        "trait",
        "interface",
        "Whole",
        "TRUE",
        "functions",
        "Function",
        "end2",
    ];
    for word in identifiers {
        let output = lex_direct(word);
        assert!(output.diagnostics.is_empty(), "{word}");
        assert_eq!(body(&output).len(), 1, "{word}");
        assert_eq!(output.tokens[0].kind, TokenKind::Identifier, "{word}");
    }

    let phrase = lex_direct("whole number");
    assert!(phrase.diagnostics.is_empty());
    assert_eq!(body(&phrase).len(), 2);
    assert_eq!(phrase.tokens[0].kind, TokenKind::Keyword(Keyword::Whole));
    assert_eq!(phrase.tokens[1].kind, TokenKind::Identifier);
    assert_eq!(phrase.tokens[1].span, span(6, 12));

    // A digit glued to letters is a malformed number, not an integer plus an
    // identifier.
    let glued = lex_direct("2end");
    assert_eq!(body(&glued).len(), 1);
    assert_eq!(
        glued.tokens[0].kind,
        TokenKind::Error(LexErrorKind::MalformedNumber)
    );
    assert_eq!(glued.tokens[0].span, span(0, 4));
    assert_eq!(diag_spans(&glued), vec![("E0006", 0, 4)]);
}

#[test]
fn identifiers_cover_valid_spellings_and_spans() {
    let words = [
        "alpha",
        "_alpha",
        "_1",
        "a1_b2",
        "__",
        "SelfType",
        "snake_case",
        "UPPER_CASE",
        "x",
        "z9_",
    ];
    let source = words.join(" ");
    let output = lex_direct(&source);
    assert!(output.diagnostics.is_empty());
    assert_eq!(body(&output).len(), words.len());
    for (token, word) in body(&output).iter().zip(words) {
        assert_eq!(token.kind, TokenKind::Identifier);
        let text = &source[token.span.start() as usize..token.span.end() as usize];
        assert_eq!(text, word);
    }
}

#[test]
fn standalone_underscore_is_an_invalid_identifier() {
    let output = lex_direct("_");
    assert_eq!(body(&output).len(), 1);
    assert_eq!(
        output.tokens[0].kind,
        TokenKind::Error(LexErrorKind::InvalidIdentifier)
    );
    assert_eq!(output.tokens[0].span, span(0, 1));
    assert_eq!(output.tokens[1].span, span(1, 1));
    assert_eq!(diag_spans(&output), vec![("E0002", 0, 1)]);
    let diagnostic = &output.diagnostics.as_slice()[0];
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!(diagnostic.message, "invalid identifier `_`");

    let multiple = lex_direct("_ _x _");
    let tokens = body(&multiple);
    assert_eq!(tokens.len(), 3);
    assert_eq!(
        tokens[0].kind,
        TokenKind::Error(LexErrorKind::InvalidIdentifier)
    );
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(2, 4));
    assert_eq!(
        tokens[2].kind,
        TokenKind::Error(LexErrorKind::InvalidIdentifier)
    );
    assert_eq!(tokens[2].span, span(5, 6));
    assert_eq!(
        diag_spans(&multiple),
        vec![("E0002", 0, 1), ("E0002", 5, 6)]
    );
}

#[test]
fn punctuation_tokens_round_trip_and_have_exact_spans() {
    assert_eq!(Punctuation::ALL.len(), 8);
    for punctuation in Punctuation::ALL {
        let spelling = punctuation.as_str();
        assert_eq!(spelling.len(), 1);
        assert_eq!(Punctuation::from_spelling(spelling), Some(punctuation));
        let output = lex_direct(spelling);
        assert!(output.diagnostics.is_empty());
        assert_eq!(body(&output).len(), 1);
        assert_eq!(output.tokens[0].kind, TokenKind::Punctuation(punctuation));
        assert_eq!(output.tokens[0].span, span(0, 1));
    }

    let source = "()[],.=:";
    let output = lex_direct(source);
    assert!(output.diagnostics.is_empty());
    let expected = [
        Punctuation::OpenParen,
        Punctuation::CloseParen,
        Punctuation::OpenBracket,
        Punctuation::CloseBracket,
        Punctuation::Comma,
        Punctuation::Dot,
        Punctuation::Equals,
        Punctuation::Colon,
    ];
    assert_eq!(body(&output).len(), expected.len());
    for (index, (token, punctuation)) in body(&output).iter().zip(expected).enumerate() {
        assert_eq!(token.kind, TokenKind::Punctuation(punctuation));
        let index = u32::try_from(index).unwrap();
        assert_eq!(token.span, span(index, index + 1));
    }
    assert_eq!(output.tokens.last().unwrap().span, span(8, 8));
    assert_eq!(Punctuation::from_spelling("#"), None);
}

#[test]
fn integer_literals_parse_decimal_and_hexadecimal_forms() {
    let decimal = [
        ("0", 0),
        ("1", 1),
        ("42", 42),
        ("1_000", 1_000),
        ("0_0", 0),
        ("007", 7),
        ("00_7", 7),
        ("9223372036854775807", 9_223_372_036_854_775_807),
        ("9223372036854775808", 9_223_372_036_854_775_808),
        ("18446744073709551615", u64::MAX),
    ];
    for (source, expected) in decimal {
        let (value, literal_span) = parse_single_integer(source);
        assert_eq!(value, expected, "{source}");
        assert_eq!(
            literal_span,
            span(0, u32::try_from(source.len()).unwrap()),
            "{source}"
        );
    }

    let hex = [
        ("0x0", 0),
        ("0xFF", 255),
        ("0Xff", 255),
        ("0xFF_FF", 65_535),
        ("0xFFFF_FFFF_FFFF_FFFF", u64::MAX),
        ("0x1_000", 4096),
        ("0xAbCdEf", 0xAB_CD_EF),
        ("0x000", 0),
    ];
    for (source, expected) in hex {
        let (value, literal_span) = parse_single_integer(source);
        assert_eq!(value, expected, "{source}");
        assert_eq!(
            literal_span,
            span(0, u32::try_from(source.len()).unwrap()),
            "{source}"
        );
    }
}

#[test]
fn integer_literals_out_of_range_report_e0007() {
    let cases = [
        "18446744073709551616",
        "999999999999999999999999999999",
        "0x1_0000_0000_0000_0000",
        "0xFFFFFFFFFFFFFFFFF",
    ];
    for source in cases {
        let output = lex_direct(source);
        assert_eq!(body(&output).len(), 1, "{source}");
        let len = u32::try_from(source.len()).unwrap();
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::NumberOutOfRange),
            "{source}"
        );
        assert_eq!(output.tokens[0].span, span(0, len), "{source}");
        assert_eq!(diag_spans(&output), vec![("E0007", 0, len)], "{source}");
        assert_eq!(output.tokens[1].span, span(len, len));
    }
}

#[test]
fn malformed_numbers_report_e0006_over_the_whole_candidate() {
    let cases = [
        "1__0", "1_", "0x", "0X", "0x_1", "0x1_", "0xFF__FF", "0xG", "0x1G", "1abc", "123u",
        "1_000x", "0b101", "0o7", "1__", "1.", "1._5", "1.5_", "1__0.5", "1.5__0", "1.0e", "1.0e+",
        "1.0e-", "1.0e_2", "1.0e2_", "1.0e2x", "1.0e2e3", "1..2", "1.2.3", "1.e2", "1.5f",
        "1.0E+2u", ".5", ".5e3", "1e", "1e3", "1E3", "1e+3", "0x1.2", "0_x1", "1e_3",
    ];
    for source in cases {
        let output = lex_direct(source);
        assert_eq!(body(&output).len(), 1, "{source}");
        let len = u32::try_from(source.len()).unwrap();
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::MalformedNumber),
            "{source}"
        );
        assert_eq!(output.tokens[0].span, span(0, len), "{source}");
        assert_eq!(diag_spans(&output), vec![("E0006", 0, len)], "{source}");
        assert_eq!(output.tokens[1].span, span(len, len));
    }
}

#[test]
fn decimal_literals_parse_finite_values() {
    let cases = [
        ("0.0", 0.0),
        ("1.5", 1.5),
        ("3.141592653589793", std::f64::consts::PI),
        ("1_0.2_5", 10.25),
        ("1.0e3", 1_000.0),
        ("1.0E+3", 1_000.0),
        ("1.0e-3", 0.001),
        ("0.000_1", 0.000_1),
        ("00.50", 0.5),
        ("1.0e0", 1.0),
        ("2.5E-2", 0.025),
        ("1.0e-400", 0.0),
        ("1.7976931348623157e308", f64::MAX),
        ("1.0e1_0", 1.0e10),
    ];
    for (source, expected) in cases {
        let (value, literal_span) = parse_single_decimal(source);
        assert_eq!(value, expected, "{source}");
        assert_eq!(
            literal_span,
            span(0, u32::try_from(source.len()).unwrap()),
            "{source}"
        );
    }
}

#[test]
fn decimal_literals_that_overflow_report_e0007() {
    let huge = format!("{}.0", "9".repeat(400));
    let cases = ["1.0e400", "1.0e309", huge.as_str()];
    for source in cases {
        let output = lex_direct(source);
        assert_eq!(body(&output).len(), 1, "{source}");
        let len = u32::try_from(source.len()).unwrap();
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::NumberOutOfRange),
            "{source}"
        );
        assert_eq!(output.tokens[0].span, span(0, len), "{source}");
        assert_eq!(diag_spans(&output), vec![("E0007", 0, len)], "{source}");
    }
}

#[test]
fn text_literals_decode_simple_and_unicode_escapes() {
    let cases = [
        ("\"\"", ""),
        ("\"hello\"", "hello"),
        ("\"héllo 世界 🍣\"", "héllo 世界 🍣"),
        ("\"a\\nb\"", "a\nb"),
        ("\"\\r\\t\\0\"", "\r\t\0"),
        ("\"\\\\\"", "\\"),
        ("\"\\\"\"", "\""),
        ("\"\\u{41}\"", "A"),
        ("\"\\u{0}\"", "\0"),
        ("\"\\u{1F600}\"", "😀"),
        ("\"\\u{10FFFF}\"", "\u{10ffff}"),
        ("\"\\u{D7FF}\"", "\u{d7ff}"),
        ("\"\\u{E000}\"", "\u{e000}"),
        ("\"\\u{00E9}\"", "é"),
        ("\"\\u{000041}\"", "A"),
        ("\"\\u{1f600}\"", "😀"),
        ("\"\\u{000000}\"", "\0"),
        ("\"a\\u{42}\\n\"", "aB\n"),
        ("\"line one\twith tab\"", "line one\twith tab"),
    ];
    for (source, expected) in cases {
        let (value, literal_span) = parse_single_text(source);
        assert_eq!(value, expected, "{source}");
        assert_eq!(
            literal_span,
            span(0, u32::try_from(source.len()).unwrap()),
            "{source}"
        );
    }
}

#[test]
fn invalid_escapes_point_at_the_escape_but_the_token_spans_the_literal() {
    // (source, escape start, escape end)
    let cases = [
        ("\"\\q\"", 1, 3),
        ("\"\\x41\"", 1, 3),
        ("\"\\u\"", 1, 3),
        ("\"\\u{}\"", 1, 5),
        ("\"\\u{D800}\"", 1, 9),
        ("\"\\u{DFFF}\"", 1, 9),
        ("\"\\u{110000}\"", 1, 11),
        ("\"\\u{1234567}\"", 1, 12),
        ("\"\\u{ZZ}\"", 1, 7),
        ("\"\\u{12\"", 1, 6),
        ("\"a\\q\"", 2, 4),
    ];
    for (source, escape_start, escape_end) in cases {
        let output = lex_direct(source);
        assert_eq!(body(&output).len(), 1, "{source}");
        let len = u32::try_from(source.len()).unwrap();
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::InvalidEscape),
            "{source}"
        );
        assert_eq!(output.tokens[0].span, span(0, len), "{source}");
        assert_eq!(
            diag_spans(&output),
            vec![("E0005", escape_start, escape_end)],
            "{source}"
        );
        assert_eq!(output.tokens[1].span, span(len, len), "{source}");
        let diagnostic = &output.diagnostics.as_slice()[0];
        assert!(
            diagnostic
                .notes
                .iter()
                .any(|note| note.contains("valid escapes")),
            "{source}"
        );
    }
}

#[test]
fn multiple_invalid_escapes_produce_multiple_diagnostics_for_one_token() {
    let source = "\"\\q\\z\"";
    let output = lex_direct(source);
    assert_eq!(body(&output).len(), 1);
    assert_eq!(
        output.tokens[0].kind,
        TokenKind::Error(LexErrorKind::InvalidEscape)
    );
    assert_eq!(output.tokens[0].span, span(0, 6));
    assert_eq!(diag_spans(&output), vec![("E0005", 1, 3), ("E0005", 3, 5)]);
}

#[test]
fn unterminated_text_literals_stop_at_line_breaks_and_eof() {
    let eof = lex_direct("\"abc");
    assert_eq!(body(&eof).len(), 1);
    assert_eq!(
        eof.tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedTextLiteral)
    );
    assert_eq!(eof.tokens[0].span, span(0, 4));
    assert_eq!(diag_spans(&eof), vec![("E0004", 0, 4)]);
    assert_eq!(eof.tokens[1].span, span(4, 4));

    let newline = lex_direct("\"abc\nnext");
    let tokens = body(&newline);
    assert_eq!(tokens.len(), 2);
    assert_eq!(
        tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedTextLiteral)
    );
    assert_eq!(tokens[0].span, span(0, 4));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(5, 9));
    assert_eq!(diag_spans(&newline), vec![("E0004", 0, 4)]);

    let crlf = lex_direct("\"abc\r\nnext");
    let tokens = body(&crlf);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].span, span(0, 4));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(6, 10));
    assert_eq!(diag_spans(&crlf), vec![("E0004", 0, 4)]);

    // A backslash does not escape a line break or EOF.
    let trailing_backslash = lex_direct("\"abc\\");
    assert_eq!(body(&trailing_backslash).len(), 1);
    assert_eq!(
        trailing_backslash.tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedTextLiteral)
    );
    assert_eq!(trailing_backslash.tokens[0].span, span(0, 5));
    assert_eq!(diag_spans(&trailing_backslash), vec![("E0004", 0, 5)]);

    let backslash_newline = lex_direct("\"a\\\nb");
    let tokens = body(&backslash_newline);
    assert_eq!(tokens.len(), 2);
    assert_eq!(
        tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedTextLiteral)
    );
    assert_eq!(tokens[0].span, span(0, 3));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(4, 5));
    assert_eq!(diag_spans(&backslash_newline), vec![("E0004", 0, 3)]);

    // An earlier invalid escape is still reported after the unterminated error.
    let invalid_then_unterminated = lex_direct("\"\\q");
    assert_eq!(body(&invalid_then_unterminated).len(), 1);
    assert_eq!(
        invalid_then_unterminated.tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedTextLiteral)
    );
    assert_eq!(invalid_then_unterminated.tokens[0].span, span(0, 3));
    assert_eq!(
        diag_spans(&invalid_then_unterminated),
        vec![("E0004", 0, 3), ("E0005", 1, 3)]
    );

    // A bare CR also terminates the literal line, leaving later tokens intact.
    let bare_cr = lex_direct("\"a\rb\"");
    let tokens = body(&bare_cr);
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0].span, span(0, 2));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(3, 4));
    assert_eq!(tokens[2].span, span(4, 5));
    assert_eq!(diag_spans(&bare_cr), vec![("E0004", 0, 2), ("E0004", 4, 5)]);
}

#[test]
fn text_literal_errors_recover_to_later_tokens() {
    let output = lex_direct("\"\\q\" show");
    let tokens = body(&output);
    assert_eq!(tokens.len(), 2);
    assert_eq!(
        tokens[0].kind,
        TokenKind::Error(LexErrorKind::InvalidEscape)
    );
    assert_eq!(tokens[0].span, span(0, 4));
    assert_eq!(tokens[1].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(tokens[1].span, span(5, 9));
    assert_eq!(diag_spans(&output), vec![("E0005", 1, 3)]);
}

#[test]
fn line_comments_end_only_at_lf_or_eof() {
    let simple = lex_direct("# hello\nshow\n");
    assert!(simple.diagnostics.is_empty());
    assert_eq!(body(&simple).len(), 1);
    assert_eq!(simple.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(simple.tokens[0].span, span(8, 12));
    assert_eq!(simple.tokens[1].span, span(13, 13));

    let crlf = lex_direct("# hello\r\nshow");
    assert!(crlf.diagnostics.is_empty());
    assert_eq!(body(&crlf).len(), 1);
    assert_eq!(crlf.tokens[0].span, span(9, 13));

    let eof_only = lex_direct("# only comment");
    assert!(eof_only.diagnostics.is_empty());
    assert!(body(&eof_only).is_empty());
    assert_eq!(eof_only.tokens[0].span, span(14, 14));

    let trailing = lex_direct("show # trailing\nnext");
    assert!(trailing.diagnostics.is_empty());
    let tokens = body(&trailing);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(tokens[0].span, span(0, 4));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(16, 20));

    let bare_cr = lex_direct("# a\rb\nshow");
    assert!(bare_cr.diagnostics.is_empty());
    assert_eq!(body(&bare_cr).len(), 1);
    assert_eq!(bare_cr.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(bare_cr.tokens[0].span, span(6, 10));

    let adjacent = lex_direct("x#comment\ny");
    assert!(adjacent.diagnostics.is_empty());
    let tokens = body(&adjacent);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].span, span(0, 1));
    assert_eq!(tokens[1].span, span(10, 11));
}

#[test]
fn block_comments_are_non_nesting_and_do_not_produce_tokens() {
    let simple = lex_direct("#* block *#");
    assert!(simple.diagnostics.is_empty());
    assert!(body(&simple).is_empty());
    assert_eq!(simple.tokens[0].span, span(11, 11));

    let adjacent = lex_direct("a#* comment *#b");
    assert!(adjacent.diagnostics.is_empty());
    let tokens = body(&adjacent);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].kind, TokenKind::Identifier);
    assert_eq!(tokens[0].span, span(0, 1));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(14, 15));

    let multiline = lex_direct("#* line one\nline two *#\nshow");
    assert!(multiline.diagnostics.is_empty());
    assert_eq!(body(&multiline).len(), 1);
    assert_eq!(multiline.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(multiline.tokens[0].span, span(24, 28));

    let empty = lex_direct("#**#");
    assert!(empty.diagnostics.is_empty());
    assert!(body(&empty).is_empty());

    let noisy_source = "#* # ## * \" \\ *#x";
    let noisy = lex_direct(noisy_source);
    assert!(noisy.diagnostics.is_empty());
    let tokens = body(&noisy);
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, TokenKind::Identifier);
    let x_start = u32::try_from(noisy_source.find('x').unwrap()).unwrap();
    assert_eq!(tokens[0].span, span(x_start, x_start + 1));

    let nested_marker_ignored = lex_direct("#* #* block *#");
    assert!(nested_marker_ignored.diagnostics.is_empty());
    assert!(body(&nested_marker_ignored).is_empty());

    // The first `*#` closes the comment; the second `*#` is not a comment.
    let non_nesting_source = "#* outer #* inner *# tail *# after";
    let non_nesting = lex_direct(non_nesting_source);
    let tokens = body(&non_nesting);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].kind, TokenKind::Identifier);
    let tail_start = u32::try_from(non_nesting_source.find("tail").unwrap()).unwrap();
    assert_eq!(tokens[0].span, span(tail_start, tail_start + 4));
    let star_start = u32::try_from(non_nesting_source.rfind("*#").unwrap()).unwrap();
    assert_eq!(
        tokens[1].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(tokens[1].span, span(star_start, star_start + 1));
    assert_eq!(
        diag_spans(&non_nesting),
        vec![("E0001", star_start, star_start + 1)]
    );
}

#[test]
fn unterminated_block_comments_report_e0003_at_the_opening() {
    let source = "#* abc";
    let output = lex_direct(source);
    assert_eq!(body(&output).len(), 1);
    assert_eq!(
        output.tokens[0].kind,
        TokenKind::Error(LexErrorKind::UnterminatedBlockComment)
    );
    assert_eq!(output.tokens[0].span, span(0, 6));
    assert_eq!(diag_spans(&output), vec![("E0003", 0, 2)]);
    assert_eq!(output.tokens[1].span, span(6, 6));

    let bare = lex_direct("#*");
    assert_eq!(body(&bare).len(), 1);
    assert_eq!(bare.tokens[0].span, span(0, 2));
    assert_eq!(diag_spans(&bare), vec![("E0003", 0, 2)]);

    let multiline = lex_direct("#* line1\nline2\n");
    assert_eq!(body(&multiline).len(), 1);
    assert_eq!(multiline.tokens[0].span, span(0, 15));
    assert_eq!(diag_spans(&multiline), vec![("E0003", 0, 2)]);
    assert_eq!(multiline.tokens[1].span, span(15, 15));
}

#[test]
fn comment_markers_inside_comments_do_not_open_new_comments() {
    let line = lex_direct("# #* not a block\nshow");
    assert!(line.diagnostics.is_empty());
    assert_eq!(body(&line).len(), 1);
    assert_eq!(line.tokens[0].kind, TokenKind::Keyword(Keyword::Show));

    let block = lex_direct("#* ## not a doc *#show");
    assert!(block.diagnostics.is_empty());
    assert!(block.doc_comments.is_empty());
    assert_eq!(body(&block).len(), 1);
    assert_eq!(block.tokens[0].kind, TokenKind::Keyword(Keyword::Show));
}

#[test]
fn documentation_comments_are_collected_per_line_without_tokens() {
    let output = lex_direct("## first\n## second\n");
    assert!(output.diagnostics.is_empty());
    assert!(body(&output).is_empty());
    assert_eq!(output.tokens[0].span, span(19, 19));
    assert_eq!(output.doc_comments.len(), 2);
    assert_eq!(output.doc_comments[0].text, " first");
    assert_eq!(output.doc_comments[0].span, span(0, 8));
    assert_eq!(output.doc_comments[1].text, " second");
    assert_eq!(output.doc_comments[1].span, span(9, 18));

    let crlf = lex_direct("## one\r\n## two\r\n");
    assert!(crlf.diagnostics.is_empty());
    assert!(body(&crlf).is_empty());
    assert_eq!(crlf.tokens[0].span, span(16, 16));
    assert_eq!(crlf.doc_comments.len(), 2);
    assert_eq!(crlf.doc_comments[0].text, " one");
    assert_eq!(crlf.doc_comments[0].span, span(0, 6));
    assert_eq!(crlf.doc_comments[1].text, " two");
    assert_eq!(crlf.doc_comments[1].span, span(8, 14));

    let empty_lf = lex_direct("##\n");
    assert_eq!(empty_lf.doc_comments.len(), 1);
    assert_eq!(empty_lf.doc_comments[0].text, "");
    assert_eq!(empty_lf.doc_comments[0].span, span(0, 2));
    assert_eq!(empty_lf.tokens[0].span, span(3, 3));

    let empty_crlf = lex_direct("##\r\n");
    assert_eq!(empty_crlf.doc_comments.len(), 1);
    assert_eq!(empty_crlf.doc_comments[0].text, "");
    assert_eq!(empty_crlf.doc_comments[0].span, span(0, 2));
    assert_eq!(empty_crlf.tokens[0].span, span(4, 4));

    let eof = lex_direct("## last");
    assert_eq!(eof.doc_comments.len(), 1);
    assert_eq!(eof.doc_comments[0].text, " last");
    assert_eq!(eof.doc_comments[0].span, span(0, 7));
    assert_eq!(eof.tokens[0].span, span(7, 7));

    let spaced = lex_direct("##  spaced  ");
    assert_eq!(spaced.doc_comments.len(), 1);
    assert_eq!(spaced.doc_comments[0].text, "  spaced  ");
    assert_eq!(spaced.doc_comments[0].span, span(0, 12));

    let extra_hash = lex_direct("### heading");
    assert_eq!(extra_hash.doc_comments.len(), 1);
    assert_eq!(extra_hash.doc_comments[0].text, "# heading");
    assert_eq!(extra_hash.doc_comments[0].span, span(0, 11));

    let bare_cr = lex_direct("## a\rb\n");
    assert_eq!(bare_cr.doc_comments.len(), 1);
    assert_eq!(bare_cr.doc_comments[0].text, " a\rb");
    assert_eq!(bare_cr.doc_comments[0].span, span(0, 6));

    let trailing_cr_at_eof = lex_direct("## a\r");
    assert_eq!(trailing_cr_at_eof.doc_comments.len(), 1);
    assert_eq!(trailing_cr_at_eof.doc_comments[0].text, " a");
    assert_eq!(trailing_cr_at_eof.doc_comments[0].span, span(0, 4));
    assert_eq!(trailing_cr_at_eof.tokens[0].span, span(5, 5));
}

#[test]
fn doc_comments_mix_with_code_and_other_comments() {
    let output = lex_direct("show\n## doc\nx\n");
    assert!(output.diagnostics.is_empty());
    let tokens = body(&output);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].kind, TokenKind::Keyword(Keyword::Show));
    assert_eq!(tokens[0].span, span(0, 4));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(12, 13));
    assert_eq!(output.doc_comments.len(), 1);
    assert_eq!(output.doc_comments[0].text, " doc");
    assert_eq!(output.doc_comments[0].span, span(5, 11));

    let mixed = lex_direct("# not doc\n## yes\n#* block *#\n## also\n");
    assert!(mixed.diagnostics.is_empty());
    assert_eq!(mixed.doc_comments.len(), 2);
    assert_eq!(mixed.doc_comments[0].text, " yes");
    assert_eq!(mixed.doc_comments[1].text, " also");
}

#[test]
fn invalid_punctuation_characters_report_e0001_with_keyword_hints() {
    let cases = [
        ('+', "plus"),
        ('-', "minus"),
        ('*', "multiplied by"),
        ('/', "divided by"),
        ('%', "modulo"),
        ('<', "is less than"),
        ('>', "is greater than"),
        ('!', "not"),
        ('&', "bitwise and"),
        ('|', "bitwise or"),
        ('^', "bitwise exclusive or"),
        ('~', "bitwise not"),
        (';', "whitespace"),
        ('{', "end"),
        ('}', "end"),
        ('\'', "double quotes"),
        ('`', "backtick"),
        ('?', "`?`"),
        ('@', "`@`"),
        ('$', "`$`"),
    ];
    for (character, hint_fragment) in cases {
        let source = character.to_string();
        let output = lex_direct(&source);
        assert_eq!(body(&output).len(), 1, "{character}");
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::InvalidCharacter),
            "{character}"
        );
        assert_eq!(output.tokens[0].span, span(0, 1), "{character}");
        assert_eq!(diag_spans(&output), vec![("E0001", 0, 1)], "{character}");
        let diagnostic = &output.diagnostics.as_slice()[0];
        assert_eq!(diagnostic.severity, Severity::Error);
        assert!(
            diagnostic.message.contains(&format!("`{character}`")),
            "{character}: {}",
            diagnostic.message
        );
        let note = diagnostic
            .notes
            .first()
            .unwrap_or_else(|| panic!("missing hint for {character}"));
        assert!(note.contains(hint_fragment), "{character}: {note}");
    }
}

#[test]
fn non_ascii_and_control_characters_outside_text_are_errors() {
    let accented = lex_direct("é");
    assert_eq!(accented.tokens[0].span, span(0, 2));
    assert_eq!(
        accented.tokens[0].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(diag_spans(&accented), vec![("E0001", 0, 2)]);
    assert!(accented.diagnostics.as_slice()[0].notes.is_empty());

    let greek = lex_direct("λx");
    let tokens = body(&greek);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].span, span(0, 2));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(2, 3));
    assert_eq!(diag_spans(&greek), vec![("E0001", 0, 2)]);

    let cjk = lex_direct("世界");
    assert_eq!(diag_spans(&cjk), vec![("E0001", 0, 3), ("E0001", 3, 6)]);
    assert_eq!(cjk.tokens[0].span, span(0, 3));
    assert_eq!(cjk.tokens[1].span, span(3, 6));
    assert_eq!(cjk.tokens[2].span, span(6, 6));

    let emoji = lex_direct("🍣");
    assert_eq!(emoji.tokens[0].span, span(0, 4));
    assert_eq!(diag_spans(&emoji), vec![("E0001", 0, 4)]);

    let identifier_tail = lex_direct("aé");
    let tokens = body(&identifier_tail);
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].kind, TokenKind::Identifier);
    assert_eq!(tokens[0].span, span(0, 1));
    assert_eq!(diag_spans(&identifier_tail), vec![("E0001", 1, 3)]);

    for source in ["\u{a0}", "\u{c}", "\u{b}", "\0", "\u{7f}"] {
        let output = lex_direct(source);
        assert_eq!(body(&output).len(), 1, "{source:?}");
        assert_eq!(
            output.tokens[0].kind,
            TokenKind::Error(LexErrorKind::InvalidCharacter),
            "{source:?}"
        );
        assert_eq!(
            output.tokens[0].span,
            span(0, u32::try_from(source.len()).unwrap()),
            "{source:?}"
        );
        assert_eq!(output.diagnostics.len(), 1, "{source:?}");
        assert!(
            output.diagnostics.as_slice()[0].notes.is_empty(),
            "{source:?}"
        );
    }

    let embedded_bom = lex_direct("a\u{feff}b");
    let tokens = body(&embedded_bom);
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0].span, span(0, 1));
    assert_eq!(
        tokens[1].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(tokens[1].span, span(1, 4));
    assert_eq!(tokens[2].kind, TokenKind::Identifier);
    assert_eq!(tokens[2].span, span(4, 5));
    assert_eq!(diag_spans(&embedded_bom), vec![("E0001", 1, 4)]);
}

#[test]
fn errors_are_reported_in_source_order_and_scanning_recovers() {
    let source = "remember x = 1 + 2 @ _ 0x \"ok\" 3.5";
    let output = lex_direct(source);
    let tokens = body(&output);
    assert_eq!(tokens.len(), 11);

    assert_eq!(tokens[0].kind, TokenKind::Keyword(Keyword::Remember));
    assert_eq!(tokens[0].span, span(0, 8));
    assert_eq!(tokens[1].kind, TokenKind::Identifier);
    assert_eq!(tokens[1].span, span(9, 10));
    assert_eq!(tokens[2].kind, TokenKind::Punctuation(Punctuation::Equals));
    assert_eq!(tokens[2].span, span(11, 12));
    assert_eq!(tokens[3].kind, TokenKind::IntegerLiteral(1));
    assert_eq!(tokens[3].span, span(13, 14));
    assert_eq!(
        tokens[4].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(tokens[4].span, span(15, 16));
    assert_eq!(tokens[5].kind, TokenKind::IntegerLiteral(2));
    assert_eq!(tokens[5].span, span(17, 18));
    assert_eq!(
        tokens[6].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(tokens[6].span, span(19, 20));
    assert_eq!(
        tokens[7].kind,
        TokenKind::Error(LexErrorKind::InvalidIdentifier)
    );
    assert_eq!(tokens[7].span, span(21, 22));
    assert_eq!(
        tokens[8].kind,
        TokenKind::Error(LexErrorKind::MalformedNumber)
    );
    assert_eq!(tokens[8].span, span(23, 25));
    assert_eq!(tokens[9].kind, TokenKind::TextLiteral("ok".to_owned()));
    assert_eq!(tokens[9].span, span(26, 30));
    assert_eq!(tokens[10].kind, TokenKind::DecimalLiteral(3.5));
    assert_eq!(tokens[10].span, span(31, 34));

    assert_eq!(
        diag_spans(&output),
        vec![
            ("E0001", 15, 16),
            ("E0001", 19, 20),
            ("E0002", 21, 22),
            ("E0006", 23, 25),
        ]
    );
    assert_eq!(output.tokens.last().unwrap().span, span(34, 34));
}

#[test]
fn number_followed_by_invalid_character_recovers_to_both_tokens() {
    let output = lex_direct("1+2");
    let tokens = body(&output);
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0].kind, TokenKind::IntegerLiteral(1));
    assert_eq!(
        tokens[1].kind,
        TokenKind::Error(LexErrorKind::InvalidCharacter)
    );
    assert_eq!(tokens[1].span, span(1, 2));
    assert_eq!(tokens[2].kind, TokenKind::IntegerLiteral(2));
    assert_eq!(tokens[2].span, span(2, 3));
    assert_eq!(diag_spans(&output), vec![("E0001", 1, 2)]);
    assert!(output.diagnostics.as_slice()[0].notes[0].contains("plus"));
}

#[test]
fn diagnostics_render_with_exact_lexical_spans() {
    let mut map = SourceMap::new();
    let source = "1 + 2\n";
    let file = map.add_file("sample.sushi", source).expect("valid UTF-8");
    let output = lex_file(&map, file).expect("registered file");
    let rendered = HumanRenderer::new(&map).render_all(output.diagnostics.iter());
    let expected = concat!(
        "error[E0001]: invalid character `+`\n",
        " --> sample.sushi:1:3\n",
        "  |\n",
        "1 | 1 + 2\n",
        "  |   ^ not valid in Sushi source\n",
        "  = note: write `plus`\n",
    );
    assert_eq!(rendered, expected);
    assert_eq!(
        output.diagnostics.as_slice()[0].primary.span,
        Span::new(file, 2, 3)
    );

    let mut map = SourceMap::new();
    let source = "\"bad\\q\"\n";
    let file = map.add_file("escape.sushi", source).expect("valid UTF-8");
    let output = lex_file(&map, file).expect("registered file");
    let rendered = HumanRenderer::new(&map).render_all(output.diagnostics.iter());
    let expected = concat!(
        "error[E0005]: invalid escape sequence in text literal\n",
        " --> escape.sushi:1:5\n",
        "  |\n",
        "1 | \"bad\\q\"\n",
        "  |     ^^ invalid escape sequence\n",
        "  = note: valid escapes are `\\\\`, `\\\"`, `\\n`, `\\r`, `\\t`, `\\0` and `\\u{H...}` with 1 to 6 hex digits\n",
    );
    assert_eq!(rendered, expected);
    assert_eq!(
        output.diagnostics.as_slice()[0].primary.span,
        Span::new(file, 4, 6)
    );
}

#[test]
fn diagnostic_codes_match_error_kinds() {
    assert_eq!(
        LexErrorKind::InvalidCharacter.code(),
        codes::INVALID_CHARACTER
    );
    assert_eq!(
        LexErrorKind::InvalidIdentifier.code(),
        codes::INVALID_IDENTIFIER
    );
    assert_eq!(
        LexErrorKind::UnterminatedBlockComment.code(),
        codes::UNTERMINATED_BLOCK_COMMENT
    );
    assert_eq!(
        LexErrorKind::UnterminatedTextLiteral.code(),
        codes::UNTERMINATED_TEXT_LITERAL
    );
    assert_eq!(LexErrorKind::InvalidEscape.code(), codes::INVALID_ESCAPE);
    assert_eq!(
        LexErrorKind::MalformedNumber.code(),
        codes::MALFORMED_NUMBER
    );
    assert_eq!(
        LexErrorKind::NumberOutOfRange.code(),
        codes::NUMBER_OUT_OF_RANGE
    );
}

#[test]
fn lexing_is_deterministic_and_handles_large_inputs() {
    let mut source = String::new();
    for index in 0..5_000 {
        source.push_str("remember value = 1.5\n");
        if index % 100 == 0 {
            source.push_str("#* block comment *#\n## doc line\n");
        }
    }
    let first = lex_direct(&source);
    let second = lex_direct(&source);
    assert_eq!(first, second);
    assert!(!first.diagnostics.has_errors());
    assert_eq!(
        first.tokens.last().unwrap().span.start(),
        source.len() as u32
    );

    let long_comment = format!("#* {} *#", "x".repeat(100_000));
    let output = lex_direct(&long_comment);
    assert!(output.diagnostics.is_empty());
    assert!(body(&output).is_empty());
    assert_eq!(
        output.tokens[0].span.start(),
        u32::try_from(long_comment.len()).unwrap()
    );

    let long_string = format!("\"{}\"", "é".repeat(10_000));
    let (value, literal_span) = parse_single_text(&long_string);
    assert_eq!(value.chars().count(), 10_000);
    assert_eq!(
        literal_span,
        span(0, u32::try_from(long_string.len()).unwrap())
    );
}

fn collect_sushi_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("cannot read entry: {error}"));
        let path = entry.path();
        if path.is_dir() {
            collect_sushi_files(&path, files);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("sushi") {
            files.push(path);
        }
    }
}

#[test]
fn every_example_file_lexes_without_lexical_errors() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let examples = root.join("examples");
    let mut files = Vec::new();
    collect_sushi_files(&examples, &mut files);
    files.sort();
    assert!(
        files.len() >= 36,
        "expected at least 36 example files, found {}",
        files.len()
    );

    let mut map = SourceMap::new();
    let mut registered = Vec::new();
    for path in &files {
        let bytes = fs::read(path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let id = map
            .add_file(path.clone(), bytes)
            .unwrap_or_else(|error| panic!("cannot add {}: {error}", path.display()));
        registered.push((path.clone(), id));
    }

    for (path, id) in registered {
        let output = lex_file(&map, id).expect("registered file must exist");
        assert!(
            output.diagnostics.is_empty(),
            "{} produced lexical diagnostics: {:#?}",
            path.display(),
            output.diagnostics.as_slice()
        );
        assert!(
            output
                .tokens
                .last()
                .is_some_and(|token| token.kind.is_eof()),
            "{} must end with EOF",
            path.display()
        );
        assert!(
            output.tokens.iter().all(|token| !token.kind.is_error()),
            "{} produced an error token",
            path.display()
        );
    }
}
