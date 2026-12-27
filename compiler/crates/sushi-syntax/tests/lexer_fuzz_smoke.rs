use sushi_diagnostics::Severity;
use sushi_source::{FileId, SourceError, SourceMap, Span};
use sushi_syntax::{LexOutput, TokenKind, lex, lex_file};

const FILE: FileId = FileId::from_raw(0);

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        let bound_u64 = u64::try_from(bound).unwrap_or(u64::MAX);
        usize::try_from(self.next_u64() % bound_u64).unwrap_or(0)
    }
}

fn check_invariants(source: &str, file: FileId, output: &LexOutput) {
    let len = u32::try_from(source.len()).expect("test inputs are small");
    assert!(!output.tokens.is_empty(), "token stream has EOF");
    let eof = output.tokens.last().expect("EOF exists");
    assert_eq!(eof.kind, TokenKind::Eof);
    assert_eq!(eof.span, Span::empty(file, len));

    let mut previous_end = 0_u32;
    for token in &output.tokens {
        assert_eq!(token.span.file(), file);
        let start = token.span.start();
        let end = token.span.end();
        assert!(
            start >= previous_end,
            "token spans must be ordered and non-overlapping: {:?} after {previous_end}",
            token
        );
        assert!(
            start <= end && end <= len,
            "token span in bounds: {token:?}"
        );
        assert!(
            source.is_char_boundary(start as usize) && source.is_char_boundary(end as usize),
            "token span on char boundaries: {token:?}"
        );
        if token.kind.is_eof() {
            assert_eq!(start, len);
            assert_eq!(end, len);
        } else {
            assert!(end > start, "non-EOF token is non-empty: {token:?}");
        }
        previous_end = end;
    }

    let mut previous_diagnostic_start = 0_u32;
    for diagnostic in output.diagnostics.iter() {
        assert_eq!(diagnostic.severity, Severity::Error);
        let span = diagnostic.primary.span;
        assert_eq!(span.file(), file);
        assert!(span.start() <= span.end() && span.end() <= len);
        assert!(
            source.is_char_boundary(span.start() as usize)
                && source.is_char_boundary(span.end() as usize)
        );
        assert!(
            span.start() >= previous_diagnostic_start,
            "diagnostics must be in source order: {span:?} after {previous_diagnostic_start}"
        );
        previous_diagnostic_start = span.start();

        let contained = output.tokens.iter().any(|token| {
            matches!(token.kind, TokenKind::Error(_))
                && token.span.start() <= span.start()
                && span.end() <= token.span.end()
        });
        assert!(
            contained,
            "diagnostic at {span:?} must be covered by an Error token"
        );
    }

    for token in &output.tokens {
        if matches!(token.kind, TokenKind::Error(_)) {
            let has_diagnostic = output.diagnostics.iter().any(|diagnostic| {
                token.span.start() <= diagnostic.primary.span.start()
                    && diagnostic.primary.span.end() <= token.span.end()
            });
            assert!(
                has_diagnostic,
                "Error token at {:?} must have a diagnostic",
                token.span
            );
        }
    }

    let mut previous_doc_end = 0_u32;
    for doc in &output.doc_comments {
        assert_eq!(doc.span.file(), file);
        let start = doc.span.start();
        let end = doc.span.end();
        assert!(start >= previous_doc_end, "doc spans are ordered");
        assert!(start <= end && end <= len);
        assert!(source.is_char_boundary(start as usize) && source.is_char_boundary(end as usize));
        let slice = source
            .get(start as usize..end as usize)
            .expect("doc span is a valid slice");
        assert!(slice.starts_with("##"));
        assert_eq!(&slice[2..], doc.text);
        assert!(!doc.text.contains('\n'));
        assert!(!doc.text.ends_with('\r'));
        for token in &output.tokens {
            let overlaps = token.span.start() < end && start < token.span.end();
            assert!(
                !overlaps,
                "doc span {start}..{end} overlaps token {:?}",
                token.span
            );
        }
        previous_doc_end = end;
    }
}

#[test]
fn fuzz_smoke_random_unicode_text_preserves_invariants() {
    let alphabet: Vec<char> = "abcXYZ_019 \t\r\n#*\"\\u{}eE+-.,:=()[]@$;?éλ世🍣\0\u{feff}\u{a0}"
        .chars()
        .collect();
    assert!(!alphabet.is_empty());
    let mut rng = Rng::new(0x5A11_5EED);
    for case in 0..1_500 {
        let length = rng.below(80);
        let mut source = String::new();
        for _ in 0..length {
            let index = rng.below(alphabet.len());
            source.push(alphabet[index]);
        }
        let output = lex(&source, FILE);
        check_invariants(&source, FILE, &output);
        let again = lex(&source, FILE);
        assert_eq!(output, again, "case {case} must be deterministic");
    }
}

#[test]
fn fuzz_smoke_every_ascii_character_is_total() {
    for byte in 0_u8..=127 {
        let source = char::from(byte).to_string();
        let output = lex(&source, FILE);
        check_invariants(&source, FILE, &output);
    }
}

#[test]
fn fuzz_smoke_structured_token_soup_preserves_invariants() {
    let snippets = [
        "remember ",
        "x",
        "_",
        "number",
        "when",
        "=",
        "1_000",
        "0xFF",
        "1.5e-2",
        "1e3",
        "1__0",
        "0x",
        "\"ok\"",
        "\"\\u{D800}\"",
        "\"\\q",
        "\"unterminated\n",
        "\"a\\u{41}\\n\"",
        "#* comm *#",
        "#* open",
        "## doc\n",
        "##\r\n",
        "# line\r\n",
        "(",
        ")",
        "[",
        "]",
        ",",
        ".",
        ":",
        "+",
        "...",
        "é",
        "🍣",
        " ",
        "\r\n",
        "\t",
        "\u{feff}",
    ];
    let mut rng = Rng::new(0xC0DE_5A11);
    for case in 0..1_000 {
        let count = rng.below(30);
        let mut source = String::new();
        for _ in 0..count {
            let index = rng.below(snippets.len());
            source.push_str(snippets[index]);
        }
        let output = lex(&source, FILE);
        check_invariants(&source, FILE, &output);
        let again = lex(&source, FILE);
        assert_eq!(output, again, "case {case} must be deterministic");
    }
}

#[test]
fn fuzz_smoke_arbitrary_bytes_through_source_map() {
    let mut rng = Rng::new(0xB17E_5EED);
    let mut accepted = 0_usize;
    let mut rejected = 0_usize;
    for _ in 0..2_000 {
        let length = rng.below(64);
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            let byte = u8::try_from(rng.next_u64() & 0xFF).unwrap_or(0);
            bytes.push(byte);
        }
        let mut map = SourceMap::new();
        match map.add_file("fuzz.sushi", &bytes) {
            Ok(file) => {
                accepted += 1;
                let text = map.text(file).expect("registered file has text").to_owned();
                let output = lex_file(&map, file).expect("registered file lexes");
                check_invariants(&text, file, &output);
                let direct = lex(&text, file);
                assert_eq!(output, direct);
            }
            Err(error) => {
                rejected += 1;
                assert!(
                    matches!(error, SourceError::InvalidUtf8 { .. }),
                    "unexpected add_file error: {error:?}"
                );
            }
        }
    }
    assert!(accepted > 0, "fuzz corpus should include valid UTF-8");
    assert!(rejected > 0, "fuzz corpus should include invalid UTF-8");
}
