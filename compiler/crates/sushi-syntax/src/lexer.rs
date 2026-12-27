//! Total, non-panicking lexer for Sushi source text.

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_source::{FileId, SourceMap, Span};

use crate::token::{DocComment, Keyword, LexErrorKind, Punctuation, Token, TokenKind};

/// The output of lexing one file.
#[derive(Clone, Debug, PartialEq)]
pub struct LexOutput {
    /// Tokens in source order. The final token is always [`TokenKind::Eof`].
    pub tokens: Vec<Token>,
    /// Every lexical error, in source order.
    pub diagnostics: DiagnosticBag,
    /// Documentation comments (`##`) in source order. They produce no tokens.
    pub doc_comments: Vec<DocComment>,
}

/// Lexes source text that belongs to `file`.
///
/// The caller normally passes the text of a file stored in a [`SourceMap`],
/// which has already stripped a leading UTF-8 BOM. For convenience a leading
/// U+FEFF BOM in `source` is skipped here too, with token offsets still
/// referring to byte positions in `source`.
///
/// Lexing is total: every input produces a token stream ending in
/// [`TokenKind::Eof`], and lexical errors become [`TokenKind::Error`] tokens
/// plus diagnostics rather than panics.
#[must_use]
pub fn lex(source: &str, file: FileId) -> LexOutput {
    let start = if source.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    Lexer::new(source, file, start).run()
}

/// Lexes a file already registered in `sources`.
///
/// Returns `None` if `file` is not present in `sources`.
#[must_use]
pub fn lex_file(sources: &SourceMap, file: FileId) -> Option<LexOutput> {
    let text = sources.text(file)?;
    Some(lex(text, file))
}

struct Lexer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    file: FileId,
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: DiagnosticBag,
    doc_comments: Vec<DocComment>,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str, file: FileId, start: usize) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            file,
            pos: start,
            tokens: Vec::new(),
            diagnostics: DiagnosticBag::new(),
            doc_comments: Vec::new(),
        }
    }

    fn run(mut self) -> LexOutput {
        loop {
            self.skip_whitespace();
            if self.pos >= self.bytes.len() {
                let eof = self.span(self.bytes.len(), self.bytes.len());
                self.tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: eof,
                });
                break;
            }

            let byte = self.bytes[self.pos];
            if byte == b'#' {
                if let Some(token) = self.scan_hash() {
                    self.tokens.push(token);
                }
                continue;
            }

            let token = match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.scan_identifier(),
                b'0'..=b'9' => self.scan_number(),
                b'.' => {
                    if matches!(self.bytes.get(self.pos + 1), Some(b'0'..=b'9')) {
                        self.scan_number()
                    } else {
                        self.scan_punctuation(Punctuation::Dot)
                    }
                }
                b'(' => self.scan_punctuation(Punctuation::OpenParen),
                b')' => self.scan_punctuation(Punctuation::CloseParen),
                b'[' => self.scan_punctuation(Punctuation::OpenBracket),
                b']' => self.scan_punctuation(Punctuation::CloseBracket),
                b',' => self.scan_punctuation(Punctuation::Comma),
                b'=' => self.scan_punctuation(Punctuation::Equals),
                b':' => self.scan_punctuation(Punctuation::Colon),
                b'"' => self.scan_text(),
                _ => self.scan_invalid_character(),
            };
            self.tokens.push(token);
        }

        LexOutput {
            tokens: self.tokens,
            diagnostics: self.diagnostics,
            doc_comments: self.doc_comments,
        }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn span(&self, start: usize, end: usize) -> Span {
        let start = u32::try_from(start).unwrap_or(u32::MAX);
        let end = u32::try_from(end).unwrap_or(u32::MAX);
        Span::new(self.file, start, end)
    }

    fn slice(&self, start: usize, end: usize) -> &'a str {
        self.source.get(start..end).unwrap_or("")
    }

    fn byte(&self, index: usize) -> Option<u8> {
        self.bytes.get(index).copied()
    }

    fn char_at(&self, index: usize) -> Option<char> {
        self.source.get(index..)?.chars().next()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.byte(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn scan_identifier(&mut self) -> Token {
        let start = self.pos;
        while matches!(
            self.byte(self.pos),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
        ) {
            self.pos += 1;
        }
        let end = self.pos;
        let span = self.span(start, end);
        let text = self.slice(start, end);

        if text == "_" {
            self.diagnostics.push(Diagnostic::error(
                codes::INVALID_IDENTIFIER,
                "invalid identifier `_`",
                Label::new(span, "`_` cannot be used as an identifier"),
            ));
            return Token {
                kind: TokenKind::Error(LexErrorKind::InvalidIdentifier),
                span,
            };
        }

        let kind = match Keyword::from_word(text) {
            Some(keyword) => TokenKind::Keyword(keyword),
            None => TokenKind::Identifier,
        };
        Token { kind, span }
    }

    fn scan_number(&mut self) -> Token {
        let start = self.pos;
        let starts_with_dot = self.byte(start) == Some(b'.');
        let is_hex = !starts_with_dot
            && self.byte(start) == Some(b'0')
            && matches!(self.byte(start + 1), Some(b'x' | b'X'));

        while let Some(byte) = self.byte(self.pos) {
            match byte {
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'_' | b'.' => self.pos += 1,
                b'+' | b'-'
                    if !is_hex
                        && self.pos > start
                        && matches!(self.byte(self.pos - 1), Some(b'e' | b'E')) =>
                {
                    self.pos += 1;
                }
                _ => break,
            }
        }

        let end = self.pos;
        let span = self.span(start, end);
        let text = self.slice(start, end);
        match classify_number(text) {
            NumberOutcome::Integer(value) => Token {
                kind: TokenKind::IntegerLiteral(value),
                span,
            },
            NumberOutcome::Decimal(value) => Token {
                kind: TokenKind::DecimalLiteral(value),
                span,
            },
            NumberOutcome::Malformed => {
                self.diagnostics.push(Diagnostic::error(
                    codes::MALFORMED_NUMBER,
                    "malformed number literal",
                    Label::new(span, "not a valid number literal"),
                ));
                Token {
                    kind: TokenKind::Error(LexErrorKind::MalformedNumber),
                    span,
                }
            }
            NumberOutcome::OutOfRange => {
                self.diagnostics.push(Diagnostic::error(
                    codes::NUMBER_OUT_OF_RANGE,
                    "number literal is out of range",
                    Label::new(span, "does not fit in the supported numeric range"),
                ));
                Token {
                    kind: TokenKind::Error(LexErrorKind::NumberOutOfRange),
                    span,
                }
            }
        }
    }

    fn scan_text(&mut self) -> Token {
        let start = self.pos;
        self.pos += 1; // opening quote
        let mut value = String::new();
        let mut invalid_escapes: Vec<(usize, usize)> = Vec::new();

        loop {
            let Some(ch) = self.char_at(self.pos) else {
                self.finish_unterminated_text(start, self.pos, &invalid_escapes);
                return Token {
                    kind: TokenKind::Error(LexErrorKind::UnterminatedTextLiteral),
                    span: self.span(start, self.pos),
                };
            };

            match ch {
                '"' => {
                    self.pos += 1;
                    let end = self.pos;
                    if invalid_escapes.is_empty() {
                        return Token {
                            kind: TokenKind::TextLiteral(value),
                            span: self.span(start, end),
                        };
                    }
                    for &(escape_start, escape_end) in &invalid_escapes {
                        self.push_invalid_escape(escape_start, escape_end);
                    }
                    return Token {
                        kind: TokenKind::Error(LexErrorKind::InvalidEscape),
                        span: self.span(start, end),
                    };
                }
                '\n' | '\r' => {
                    self.finish_unterminated_text(start, self.pos, &invalid_escapes);
                    return Token {
                        kind: TokenKind::Error(LexErrorKind::UnterminatedTextLiteral),
                        span: self.span(start, self.pos),
                    };
                }
                '\\' => {
                    let escape_start = self.pos;
                    self.pos += 1;
                    let Some(escaped) = self.char_at(self.pos) else {
                        self.finish_unterminated_text(start, self.pos, &invalid_escapes);
                        return Token {
                            kind: TokenKind::Error(LexErrorKind::UnterminatedTextLiteral),
                            span: self.span(start, self.pos),
                        };
                    };
                    match escaped {
                        '\n' | '\r' => {
                            self.finish_unterminated_text(start, self.pos, &invalid_escapes);
                            return Token {
                                kind: TokenKind::Error(LexErrorKind::UnterminatedTextLiteral),
                                span: self.span(start, self.pos),
                            };
                        }
                        '\\' => {
                            value.push('\\');
                            self.pos += 1;
                        }
                        '"' => {
                            value.push('"');
                            self.pos += 1;
                        }
                        'n' => {
                            value.push('\n');
                            self.pos += 1;
                        }
                        'r' => {
                            value.push('\r');
                            self.pos += 1;
                        }
                        't' => {
                            value.push('\t');
                            self.pos += 1;
                        }
                        '0' => {
                            value.push('\0');
                            self.pos += 1;
                        }
                        'u' => {
                            self.pos += 1;
                            match self.scan_unicode_escape(escape_start) {
                                Ok(decoded) => value.push(decoded),
                                Err((invalid_start, invalid_end)) => {
                                    invalid_escapes.push((invalid_start, invalid_end));
                                }
                            }
                        }
                        other => {
                            let escape_end = self.pos + other.len_utf8();
                            invalid_escapes.push((escape_start, escape_end));
                            self.pos = escape_end;
                        }
                    }
                }
                other => {
                    value.push(other);
                    self.pos += other.len_utf8();
                }
            }
        }
    }

    /// Scans the body of a `\u{...}` escape after the `u`.
    ///
    /// Returns the decoded scalar on success, or the byte range of the invalid
    /// escape. The parser position always advances past the escape or up to
    /// the next character that belongs to the surrounding text literal.
    fn scan_unicode_escape(&mut self, escape_start: usize) -> Result<char, (usize, usize)> {
        if self.char_at(self.pos) != Some('{') {
            return Err((escape_start, self.pos));
        }
        self.pos += 1; // `{`
        let mut all_hex = true;
        let mut digit_count = 0_usize;
        let mut value: u32 = 0;

        loop {
            match self.char_at(self.pos) {
                Some('}') => {
                    self.pos += 1;
                    if all_hex && (1..=6).contains(&digit_count) {
                        if let Some(decoded) = char::from_u32(value) {
                            return Ok(decoded);
                        }
                    }
                    return Err((escape_start, self.pos));
                }
                Some('"' | '\n' | '\r') | None => {
                    return Err((escape_start, self.pos));
                }
                Some(ch) => {
                    let next = self.pos + ch.len_utf8();
                    if let Some(digit) = ch.to_digit(16) {
                        digit_count += 1;
                        if digit_count <= 6 {
                            value = value.saturating_mul(16).saturating_add(digit);
                        }
                    } else {
                        all_hex = false;
                    }
                    self.pos = next;
                }
            }
        }
    }

    fn finish_unterminated_text(
        &mut self,
        start: usize,
        end: usize,
        invalid_escapes: &[(usize, usize)],
    ) {
        self.diagnostics.push(Diagnostic::error(
            codes::UNTERMINATED_TEXT_LITERAL,
            "unterminated text literal",
            Label::new(self.span(start, end), "text literal is not closed"),
        ));
        for &(escape_start, escape_end) in invalid_escapes {
            self.push_invalid_escape(escape_start, escape_end);
        }
    }

    fn push_invalid_escape(&mut self, start: usize, end: usize) {
        self.diagnostics.push(
            Diagnostic::error(
                codes::INVALID_ESCAPE,
                "invalid escape sequence in text literal",
                Label::new(self.span(start, end), "invalid escape sequence"),
            )
            .with_note(
                r#"valid escapes are `\\`, `\"`, `\n`, `\r`, `\t`, `\0` and `\u{H...}` with 1 to 6 hex digits"#,
            ),
        );
    }

    fn scan_hash(&mut self) -> Option<Token> {
        match self.byte(self.pos + 1) {
            Some(b'*') => self.scan_block_comment(),
            Some(b'#') => {
                self.scan_doc_comment();
                None
            }
            _ => {
                self.scan_line_comment();
                None
            }
        }
    }

    fn scan_line_comment(&mut self) {
        let newline = self.find_newline(self.pos);
        self.pos = if newline < self.len() {
            newline + 1
        } else {
            newline
        };
    }

    fn scan_doc_comment(&mut self) {
        let start = self.pos;
        let content_start = start + 2;
        let newline = self.find_newline(content_start);
        let mut end = newline;
        if end > content_start && self.byte(end - 1) == Some(b'\r') {
            end -= 1;
        }
        let text = self.slice(content_start, end).to_owned();
        self.doc_comments.push(DocComment {
            span: self.span(start, end),
            text,
        });
        self.pos = if newline < self.len() {
            newline + 1
        } else {
            newline
        };
    }

    fn find_newline(&self, from: usize) -> usize {
        let mut index = from;
        while index < self.len() {
            if self.bytes[index] == b'\n' {
                return index;
            }
            index += 1;
        }
        self.len()
    }

    fn scan_block_comment(&mut self) -> Option<Token> {
        let start = self.pos;
        self.pos += 2; // `#*`
        let mut closed = false;
        while self.pos < self.len() {
            if self.byte(self.pos) == Some(b'*') && self.byte(self.pos + 1) == Some(b'#') {
                self.pos += 2;
                closed = true;
                break;
            }
            self.pos += 1;
        }

        if closed {
            return None;
        }

        let opening = self.span(start, start + 2);
        self.diagnostics.push(Diagnostic::error(
            codes::UNTERMINATED_BLOCK_COMMENT,
            "unterminated block comment",
            Label::new(
                opening,
                "block comment starts here and is never closed with `*#`",
            ),
        ));
        Some(Token {
            kind: TokenKind::Error(LexErrorKind::UnterminatedBlockComment),
            span: self.span(start, self.len()),
        })
    }

    fn scan_punctuation(&mut self, punctuation: Punctuation) -> Token {
        let start = self.pos;
        self.pos += 1;
        Token {
            kind: TokenKind::Punctuation(punctuation),
            span: self.span(start, self.pos),
        }
    }

    fn scan_invalid_character(&mut self) -> Token {
        let start = self.pos;
        let Some(ch) = self.char_at(start) else {
            // Defensive fallback: the position should always be on a char
            // boundary below the end of a valid UTF-8 string.
            self.pos = self.len();
            let span = self.span(start, self.pos);
            self.diagnostics.push(Diagnostic::error(
                codes::INVALID_CHARACTER,
                "invalid character",
                Label::new(span, "not valid in Sushi source"),
            ));
            return Token {
                kind: TokenKind::Error(LexErrorKind::InvalidCharacter),
                span,
            };
        };

        let end = start + ch.len_utf8();
        self.pos = end;
        let span = self.span(start, end);
        let escaped: String = if ch.is_ascii_graphic() {
            ch.to_string()
        } else {
            ch.escape_default().collect()
        };
        let mut diagnostic = Diagnostic::error(
            codes::INVALID_CHARACTER,
            format!("invalid character `{escaped}`"),
            Label::new(span, "not valid in Sushi source"),
        );
        if let Some(note) = invalid_character_hint(ch) {
            diagnostic = diagnostic.with_note(note);
        }
        self.diagnostics.push(diagnostic);
        Token {
            kind: TokenKind::Error(LexErrorKind::InvalidCharacter),
            span,
        }
    }
}

fn invalid_character_hint(ch: char) -> Option<&'static str> {
    match ch {
        '+' => Some("write `plus`"),
        '-' => Some("write `minus`"),
        '*' => Some("write `multiplied by`"),
        '/' => Some("write `divided by`"),
        '%' => Some("write `modulo`"),
        '<' => Some("write `is less than`"),
        '>' => Some("write `is greater than`"),
        '!' => Some("write `not`"),
        '&' => Some("write `bitwise and`"),
        '|' => Some("write `bitwise or`"),
        '^' => Some("write `bitwise exclusive or`"),
        '~' => Some("write `bitwise not`"),
        ';' => Some("Sushi separates statements with whitespace, not `;`"),
        '{' | '}' => Some("Sushi blocks are closed with `end`"),
        '\'' => Some("Sushi text literals use double quotes"),
        '`' => Some("Sushi has no backtick syntax"),
        '?' => Some("Sushi has no `?` operator"),
        '@' => Some("Sushi has no `@` syntax"),
        '$' => Some("Sushi has no `$` syntax"),
        _ => None,
    }
}

enum NumberOutcome {
    Integer(u64),
    Decimal(f64),
    Malformed,
    OutOfRange,
}

fn classify_number(text: &str) -> NumberOutcome {
    let bytes = text.as_bytes();
    if bytes.starts_with(b"0x") || bytes.starts_with(b"0X") {
        let body = &bytes[2..];
        if !valid_digit_run(body, |byte| byte.is_ascii_hexdigit()) {
            return NumberOutcome::Malformed;
        }
        let cleaned: String = text[2..].chars().filter(|&ch| ch != '_').collect();
        return match u64::from_str_radix(&cleaned, 16) {
            Ok(value) => NumberOutcome::Integer(value),
            Err(_) => NumberOutcome::OutOfRange,
        };
    }

    if bytes.first() == Some(&b'.') {
        return NumberOutcome::Malformed;
    }

    let exponent_index = bytes.iter().position(|&byte| byte == b'e' || byte == b'E');
    let (mantissa, exponent) = match exponent_index {
        Some(index) => (&bytes[..index], Some(&bytes[index + 1..])),
        None => (bytes, None),
    };

    if let Some(exponent_bytes) = exponent {
        let digits = match exponent_bytes.first() {
            Some(b'+' | b'-') => &exponent_bytes[1..],
            _ => exponent_bytes,
        };
        if !valid_digit_run(digits, |byte| byte.is_ascii_digit()) {
            return NumberOutcome::Malformed;
        }
    }

    let dot_count = mantissa.iter().filter(|&&byte| byte == b'.').count();
    match dot_count {
        0 => {
            if exponent.is_some() {
                // Decimal literals require a decimal point: `1e3` is malformed.
                return NumberOutcome::Malformed;
            }
            if !valid_digit_run(mantissa, |byte| byte.is_ascii_digit()) {
                return NumberOutcome::Malformed;
            }
            let cleaned: String = text.chars().filter(|&ch| ch != '_').collect();
            match cleaned.parse::<u64>() {
                Ok(value) => NumberOutcome::Integer(value),
                Err(_) => NumberOutcome::OutOfRange,
            }
        }
        1 => {
            let Some(dot) = mantissa.iter().position(|&byte| byte == b'.') else {
                return NumberOutcome::Malformed;
            };
            let (integer_part, fraction_with_dot) = mantissa.split_at(dot);
            let fraction_part = &fraction_with_dot[1..];
            if !valid_digit_run(integer_part, |byte| byte.is_ascii_digit())
                || !valid_digit_run(fraction_part, |byte| byte.is_ascii_digit())
            {
                return NumberOutcome::Malformed;
            }
            let cleaned: String = text.chars().filter(|&ch| ch != '_').collect();
            match cleaned.parse::<f64>() {
                Ok(value) if value.is_finite() => NumberOutcome::Decimal(value),
                Ok(_) => NumberOutcome::OutOfRange,
                Err(_) => NumberOutcome::Malformed,
            }
        }
        _ => NumberOutcome::Malformed,
    }
}

fn valid_digit_run(bytes: &[u8], is_digit: impl Fn(u8) -> bool) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let mut previous_underscore = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if is_digit(byte) {
            previous_underscore = false;
        } else if byte == b'_' {
            if index == 0 || previous_underscore {
                return false;
            }
            previous_underscore = true;
        } else {
            return false;
        }
    }
    !previous_underscore
}
