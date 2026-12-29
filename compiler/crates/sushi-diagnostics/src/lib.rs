#![forbid(unsafe_code)]
//! Structured diagnostics and plain-text rendering for the Sushi compiler.
//!
//! Diagnostics are plain data: an error code, a message, a primary span,
//! optional secondary spans, notes and optional replacement suggestions. The
//! same structures are intended to feed the command-line renderer, future JSON
//! output, the language server and documentation tests.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::ops::Range;

use sushi_source::{FileId, SourceFile, SourceMap, Span};

/// Stable diagnostic code registry.
///
/// Codes are assigned in order of introduction and are never reused. The
/// ranges are: `E0001`–`E0099` for lexical errors and `E0100`–`E0199` for
/// parser syntax errors in `sushi-syntax`.
pub mod codes {
    use super::DiagnosticCode;

    /// A character outside Sushi's token set.
    pub const INVALID_CHARACTER: DiagnosticCode = DiagnosticCode::new("E0001");
    /// An invalid standalone identifier such as `_`.
    pub const INVALID_IDENTIFIER: DiagnosticCode = DiagnosticCode::new("E0002");
    /// A `#*` block comment that reaches EOF without `*#`.
    pub const UNTERMINATED_BLOCK_COMMENT: DiagnosticCode = DiagnosticCode::new("E0003");
    /// A text literal without a closing double quote before a line break or EOF.
    pub const UNTERMINATED_TEXT_LITERAL: DiagnosticCode = DiagnosticCode::new("E0004");
    /// An invalid escape sequence inside a text literal.
    pub const INVALID_ESCAPE: DiagnosticCode = DiagnosticCode::new("E0005");
    /// A malformed integer or decimal literal.
    pub const MALFORMED_NUMBER: DiagnosticCode = DiagnosticCode::new("E0006");
    /// An integer or decimal literal outside the representable range.
    pub const NUMBER_OUT_OF_RANGE: DiagnosticCode = DiagnosticCode::new("E0007");

    /// A required token was missing.
    pub const EXPECTED_TOKEN: DiagnosticCode = DiagnosticCode::new("E0100");
    /// An identifier was required.
    pub const EXPECTED_IDENTIFIER: DiagnosticCode = DiagnosticCode::new("E0101");
    /// A type was required.
    pub const EXPECTED_TYPE: DiagnosticCode = DiagnosticCode::new("E0102");
    /// A token appeared where a declaration or other construct was required.
    pub const UNEXPECTED_TOKEN: DiagnosticCode = DiagnosticCode::new("E0103");
    /// A block reached EOF or the next declaration without a closing `end`.
    pub const MISSING_END: DiagnosticCode = DiagnosticCode::new("E0104");
    /// An expression was required where none could be parsed.
    pub const EXPECTED_EXPRESSION: DiagnosticCode = DiagnosticCode::new("E0105");
    /// Syntax nesting (types, expressions, patterns or statements) exceeded
    /// the parser's nesting-depth limit.
    pub const NESTING_TOO_DEEP: DiagnosticCode = DiagnosticCode::new("E0106");
    /// A pattern was required where none could be parsed.
    pub const EXPECTED_PATTERN: DiagnosticCode = DiagnosticCode::new("E0107");
    /// A place expression was required where none could be parsed.
    pub const EXPECTED_PLACE: DiagnosticCode = DiagnosticCode::new("E0108");

    /// A referenced name was not found in scope.
    pub const UNDEFINED_NAME: DiagnosticCode = DiagnosticCode::new("E0200");
    /// A declaration or binding duplicated an existing name.
    pub const DUPLICATE_DEFINITION: DiagnosticCode = DiagnosticCode::new("E0201");
    /// A type name was not found or was used with the wrong arguments.
    pub const UNKNOWN_TYPE: DiagnosticCode = DiagnosticCode::new("E0202");
    /// A private declaration was accessed through an import.
    pub const PRIVATE_ACCESS: DiagnosticCode = DiagnosticCode::new("E0203");
    /// An imported module was not available.
    pub const UNKNOWN_MODULE: DiagnosticCode = DiagnosticCode::new("E0204");
    /// An import cycle was detected.
    pub const CYCLIC_IMPORT: DiagnosticCode = DiagnosticCode::new("E0205");

    /// Two types were required to be equal but were not.
    pub const TYPE_MISMATCH: DiagnosticCode = DiagnosticCode::new("E0300");
    /// A field or case was not found on a structure or choice.
    pub const UNKNOWN_FIELD: DiagnosticCode = DiagnosticCode::new("E0301");
    /// A choice case was not found or had the wrong payload shape.
    pub const UNKNOWN_CASE: DiagnosticCode = DiagnosticCode::new("E0302");
    /// A call supplied too few or too many arguments.
    pub const WRONG_ARGUMENT_COUNT: DiagnosticCode = DiagnosticCode::new("E0303");
    /// No method matched the receiver and method name.
    pub const UNKNOWN_METHOD: DiagnosticCode = DiagnosticCode::new("E0304");
    /// A generic type argument did not satisfy a contract bound.
    pub const BOUND_NOT_SATISFIED: DiagnosticCode = DiagnosticCode::new("E0305");
    /// A type variable could not be resolved.
    pub const UNRESOLVED_TYPE_VARIABLE: DiagnosticCode = DiagnosticCode::new("E0306");
    /// An inspect statement was not exhaustive.
    pub const NON_EXHAUSTIVE_PATTERN: DiagnosticCode = DiagnosticCode::new("E0307");
    /// An inspect case was unreachable.
    pub const UNREACHABLE_PATTERN: DiagnosticCode = DiagnosticCode::new("E0308");
    /// An operator was not defined for the operand types.
    pub const INVALID_OPERATOR: DiagnosticCode = DiagnosticCode::new("E0309");
    /// A convert expression used an unsupported conversion.
    pub const INVALID_CONVERSION: DiagnosticCode = DiagnosticCode::new("E0310");
    /// A condition expression did not have type truth.
    pub const INVALID_CONDITION: DiagnosticCode = DiagnosticCode::new("E0311");
    /// A function path did not return a value on all paths.
    pub const MISSING_RETURN: DiagnosticCode = DiagnosticCode::new("E0312");
    /// A called expression did not have a callable type.
    pub const NOT_CALLABLE: DiagnosticCode = DiagnosticCode::new("E0313");
    /// Named/positional argument usage was invalid.
    pub const INVALID_ARGUMENT: DiagnosticCode = DiagnosticCode::new("E0314");
    /// A recursive type was ill-formed.
    pub const INVALID_RECURSIVE_TYPE: DiagnosticCode = DiagnosticCode::new("E0315");
    /// A value flowed into an owning context while borrowed or behind a view.
    pub const INVALID_MOVE: DiagnosticCode = DiagnosticCode::new("E0316");
    /// An expression in a constant/array-length position was not constant or valid.
    pub const INVALID_CONSTANT: DiagnosticCode = DiagnosticCode::new("E0317");
    /// A concrete generic instantiation was ill-formed or unavailable natively.
    pub const INVALID_INSTANTIATION: DiagnosticCode = DiagnosticCode::new("E0318");
    /// A generic instantiation chain expanded without converging.
    pub const EXPANDING_INSTANTIATION: DiagnosticCode = DiagnosticCode::new("E0319");
    /// A closure capture type has no concrete native environment layout.
    pub const UNSUPPORTED_CLOSURE_ENVIRONMENT: DiagnosticCode = DiagnosticCode::new("E0320");

    /// A place was used after its value was moved.
    pub const USE_AFTER_MOVE: DiagnosticCode = DiagnosticCode::new("E0400");
    /// A place was read before initialization.
    pub const USE_OF_UNINITIALIZED: DiagnosticCode = DiagnosticCode::new("E0401");
    /// A write targeted an immutable place or view.
    pub const MUTATE_IMMUTABLE: DiagnosticCode = DiagnosticCode::new("E0402");
    /// A borrow conflicted with another live borrow or use.
    pub const BORROW_CONFLICT: DiagnosticCode = DiagnosticCode::new("E0403");
    /// A value was moved out of borrowed storage.
    pub const MOVE_OUT_OF_BORROW: DiagnosticCode = DiagnosticCode::new("E0404");
    /// A borrowed view escaped an invalid position.
    pub const INVALID_BORROW_ESCAPE: DiagnosticCode = DiagnosticCode::new("E0405");
    /// A value was transferred across a thread/channel boundary while not Sendable.
    pub const NOT_SENDABLE: DiagnosticCode = DiagnosticCode::new("E0406");
    /// A scratch-region value escaped its region.
    pub const REGION_ESCAPE: DiagnosticCode = DiagnosticCode::new("E0407");
    /// A loop control statement appeared outside a loop.
    pub const LOOP_CONTROL_OUTSIDE_LOOP: DiagnosticCode = DiagnosticCode::new("E0408");
    /// A binding was left uninitialized on some path.
    pub const UNINITIALIZED_BINDING: DiagnosticCode = DiagnosticCode::new("E0409");
    /// A place was used after its value was destroyed by a drop.
    pub const USE_AFTER_DESTRUCTION: DiagnosticCode = DiagnosticCode::new("E0410");
}

/// A stable diagnostic code such as `E0308`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct DiagnosticCode(&'static str);

impl DiagnosticCode {
    /// Creates a diagnostic code from a static string.
    #[must_use]
    pub const fn new(code: &'static str) -> Self {
        Self(code)
    }

    /// Returns the code as a string slice.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl From<&'static str> for DiagnosticCode {
    fn from(code: &'static str) -> Self {
        Self::new(code)
    }
}

/// Severity of a top-level diagnostic.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum Severity {
    /// The program is rejected.
    Error,
    /// The program is accepted, but something looks suspicious.
    Warning,
}

impl Severity {
    /// Returns the lowercase word used in rendered output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A source span with an optional label shown next to its marker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Label {
    /// The highlighted source range.
    pub span: Span,
    /// Text shown beside the marker; may be empty.
    pub message: String,
}

impl Label {
    /// Creates a label with explanatory text.
    #[must_use]
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }

    /// Creates a label without explanatory text.
    #[must_use]
    pub fn bare(span: Span) -> Self {
        Self {
            span,
            message: String::new(),
        }
    }
}

/// How confidently a replacement suggestion can be applied automatically.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum Applicability {
    /// The replacement is safe to apply without human review.
    MachineApplicable,
    /// The replacement is likely correct but needs review.
    MaybeIncorrect,
    /// The replacement only sketches the intended change.
    Manual,
}

impl Applicability {
    /// Returns the phrase used in rendered output.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::MachineApplicable => "machine-applicable",
            Self::MaybeIncorrect => "maybe incorrect",
            Self::Manual => "manual",
        }
    }
}

/// A proposed replacement for a source span.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suggestion {
    /// Range to replace.
    pub span: Span,
    /// Replacement text.
    pub replacement: String,
    /// Explanation shown to the user.
    pub message: String,
    /// Confidence in the replacement.
    pub applicability: Applicability,
}

impl Suggestion {
    /// Creates a suggestion. The default applicability is [`Applicability::MaybeIncorrect`].
    #[must_use]
    pub fn new(span: Span, replacement: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            span,
            replacement: replacement.into(),
            message: message.into(),
            applicability: Applicability::MaybeIncorrect,
        }
    }

    /// Sets the applicability of this suggestion.
    #[must_use]
    pub fn with_applicability(mut self, applicability: Applicability) -> Self {
        self.applicability = applicability;
        self
    }

    /// Marks this suggestion as safe to apply automatically.
    #[must_use]
    pub fn machine_applicable(self) -> Self {
        self.with_applicability(Applicability::MachineApplicable)
    }
}

/// A complete compiler diagnostic.
///
/// Every diagnostic carries a code and a primary label, matching the compiler
/// architecture requirement that errors have a code, message and primary span.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// Stable diagnostic code.
    pub code: DiagnosticCode,
    /// Error or warning.
    pub severity: Severity,
    /// Short summary of the problem.
    pub message: String,
    /// The primary location and label.
    pub primary: Label,
    /// Additional locations and labels.
    pub secondary: Vec<Label>,
    /// Free-form notes shown after the source snippets.
    pub notes: Vec<String>,
    /// Proposed source replacements.
    pub suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    /// Creates an error diagnostic.
    #[must_use]
    pub fn error(
        code: impl Into<DiagnosticCode>,
        message: impl Into<String>,
        primary: Label,
    ) -> Self {
        Self::new(Severity::Error, code, message, primary)
    }

    /// Creates a warning diagnostic.
    #[must_use]
    pub fn warning(
        code: impl Into<DiagnosticCode>,
        message: impl Into<String>,
        primary: Label,
    ) -> Self {
        Self::new(Severity::Warning, code, message, primary)
    }

    fn new(
        severity: Severity,
        code: impl Into<DiagnosticCode>,
        message: impl Into<String>,
        primary: Label,
    ) -> Self {
        Self {
            code: code.into(),
            severity,
            message: message.into(),
            primary,
            secondary: Vec::new(),
            notes: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    /// Adds a secondary label.
    #[must_use]
    pub fn with_secondary(mut self, label: Label) -> Self {
        self.secondary.push(label);
        self
    }

    /// Adds a note.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Adds a replacement suggestion.
    #[must_use]
    pub fn with_suggestion(mut self, suggestion: Suggestion) -> Self {
        self.suggestions.push(suggestion);
        self
    }

    /// Iterates over the primary label followed by all secondary labels.
    pub fn labels(&self) -> impl Iterator<Item = &Label> {
        std::iter::once(&self.primary).chain(self.secondary.iter())
    }
}

/// An ordered collection of diagnostics produced by a compiler phase.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticBag {
    diagnostics: Vec<Diagnostic>,
}

impl DiagnosticBag {
    /// Creates an empty bag.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            diagnostics: Vec::new(),
        }
    }

    /// Adds a diagnostic.
    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// Adds all diagnostics from an iterator.
    pub fn extend<I>(&mut self, diagnostics: I)
    where
        I: IntoIterator<Item = Diagnostic>,
    {
        self.diagnostics.extend(diagnostics);
    }

    /// Returns the number of diagnostics.
    #[must_use]
    pub fn len(&self) -> usize {
        self.diagnostics.len()
    }

    /// Returns whether the bag is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Returns the diagnostics as a slice.
    #[must_use]
    pub fn as_slice(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Iterates over diagnostics in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter()
    }

    /// Returns the number of error diagnostics.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .count()
    }

    /// Returns the number of warning diagnostics.
    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Warning)
            .count()
    }

    /// Returns whether the bag contains at least one error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    /// Consumes the bag and returns its diagnostics.
    #[must_use]
    pub fn into_vec(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    /// Renders every diagnostic using [`HumanRenderer`].
    #[must_use]
    pub fn render(&self, sources: &SourceMap) -> String {
        HumanRenderer::new(sources).render_all(self.iter())
    }
}

/// Plain-text diagnostic renderer.
///
/// The renderer emits stable UTF-8 text without ANSI colours: a header, a
/// source snippet with `^` markers for the primary label and `-` markers for
/// secondary labels, then notes and suggestions. Line numbers include a gutter
/// so source lines and markers stay aligned. Snippets are omitted when their
/// file is not present in the [`SourceMap`].
///
/// Marker alignment counts Unicode scalar values and preserves tabs. East
/// Asian wide characters are not width-adjusted in this skeleton.
pub struct HumanRenderer<'a> {
    sources: &'a SourceMap,
}

impl<'a> HumanRenderer<'a> {
    /// Creates a renderer over `sources`.
    #[must_use]
    pub const fn new(sources: &'a SourceMap) -> Self {
        Self { sources }
    }

    /// Renders a single diagnostic.
    ///
    /// The returned string ends with a newline.
    #[must_use]
    pub fn render(&self, diagnostic: &Diagnostic) -> String {
        let mut output = String::new();
        let _ = writeln!(
            output,
            "{}[{}]: {}",
            diagnostic.severity.as_str(),
            diagnostic.code,
            diagnostic.message
        );

        let mut groups: Vec<(FileId, Vec<Entry<'_>>)> = Vec::new();
        groups.push((
            diagnostic.primary.span.file(),
            vec![Entry {
                label: &diagnostic.primary,
                role: LabelRole::Primary,
            }],
        ));
        for label in &diagnostic.secondary {
            let file = label.span.file();
            if let Some((_, entries)) = groups
                .iter_mut()
                .find(|(group_file, _)| *group_file == file)
            {
                entries.push(Entry {
                    label,
                    role: LabelRole::Secondary,
                });
            } else {
                groups.push((
                    file,
                    vec![Entry {
                        label,
                        role: LabelRole::Secondary,
                    }],
                ));
            }
        }

        let mut note_width = None;
        for (file, entries) in &groups {
            if let Some(width) = self.render_group(&mut output, *file, entries) {
                if note_width.is_none() {
                    note_width = Some(width);
                }
            }
        }

        let note_width = note_width.unwrap_or(1);
        for note in &diagnostic.notes {
            render_note(&mut output, note_width, note);
        }
        for suggestion in &diagnostic.suggestions {
            self.render_suggestion(&mut output, suggestion);
        }
        output
    }

    /// Renders multiple diagnostics, separated by one blank line.
    #[must_use]
    pub fn render_all<'d, I>(&self, diagnostics: I) -> String
    where
        I: IntoIterator<Item = &'d Diagnostic>,
    {
        let mut output = String::new();
        for (index, diagnostic) in diagnostics.into_iter().enumerate() {
            if index > 0 {
                output.push('\n');
            }
            output.push_str(&self.render(diagnostic));
        }
        output
    }

    /// Renders one source file's snippet group. Returns the gutter width used.
    fn render_group(
        &self,
        output: &mut String,
        file_id: FileId,
        entries: &[Entry<'_>],
    ) -> Option<usize> {
        let file = self.sources.file(file_id)?;
        let mut marker_lines: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (entry_index, entry) in entries.iter().enumerate() {
            let (first_line, last_line) = touched_lines(file, entry.label.span);
            for line in first_line..=last_line {
                marker_lines.entry(line).or_default().push(entry_index);
            }
        }

        let max_line = marker_lines.keys().next_back().map_or(1, |&line| line + 1);
        let width = decimal_digits(max_line);
        let anchor = entries.first()?.label.span;
        let location = file.line_col(anchor.start());
        let _ = writeln!(
            output,
            "{}--> {}:{}:{}",
            " ".repeat(width),
            file.path().display(),
            location.line,
            location.column
        );
        let _ = writeln!(output, "{} |", " ".repeat(width));

        for (&line_index, entry_indexes) in &marker_lines {
            let line_text = file.line_text(line_index).unwrap_or("");
            let line_number = line_index + 1;
            if line_text.is_empty() {
                let _ = writeln!(output, "{line_number:>width$} |");
            } else {
                let _ = writeln!(output, "{line_number:>width$} | {line_text}");
            }

            let bounds = file.line_bounds(line_index).unwrap_or(0..0);
            let mut ordered = entry_indexes.clone();
            ordered.sort_by_key(|&index| {
                let entry = &entries[index];
                let role_order = match entry.role {
                    LabelRole::Primary => 0,
                    LabelRole::Secondary => 1,
                };
                (role_order, entry.label.span.start())
            });

            for entry_index in ordered {
                let entry = &entries[entry_index];
                let (first_line, _) = touched_lines(file, entry.label.span);
                render_marker(
                    output,
                    line_text,
                    &bounds,
                    entry,
                    line_index == first_line,
                    width,
                );
            }
        }

        Some(width)
    }

    fn render_suggestion(&self, output: &mut String, suggestion: &Suggestion) {
        let message = if suggestion.message.is_empty() {
            "suggested replacement"
        } else {
            suggestion.message.as_str()
        };
        let _ = writeln!(
            output,
            "help: {} ({})",
            message,
            suggestion.applicability.description()
        );
        if let Some(file) = self.sources.file(suggestion.span.file()) {
            let location = file.line_col(suggestion.span.start());
            let _ = writeln!(
                output,
                "  at {}:{}:{}",
                file.path().display(),
                location.line,
                location.column
            );
        }
        let _ = writeln!(
            output,
            "  replace with `{}`",
            escape_replacement(&suggestion.replacement)
        );
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum LabelRole {
    Primary,
    Secondary,
}

struct Entry<'a> {
    label: &'a Label,
    role: LabelRole,
}

fn render_note(output: &mut String, width: usize, note: &str) {
    let mut lines = note.split('\n');
    let first = lines.next().unwrap_or("");
    let _ = writeln!(output, "{} = note: {}", " ".repeat(width), first);
    for continuation in lines {
        let _ = writeln!(output, "{}   {}", " ".repeat(width), continuation);
    }
}

fn render_marker(
    output: &mut String,
    line_text: &str,
    bounds: &Range<usize>,
    entry: &Entry<'_>,
    show_message: bool,
    width: usize,
) {
    let span = entry.label.span;
    let line_start = u32::try_from(bounds.start).unwrap_or(u32::MAX);
    let line_end = u32::try_from(bounds.end).unwrap_or(u32::MAX);

    let (mark_start, mark_end) = if span.is_empty() {
        let point = span.start().clamp(line_start, line_end);
        (point, point)
    } else {
        let overlap_start = span.start().max(line_start);
        let overlap_end = span.end().min(line_end);
        if overlap_end > overlap_start {
            (overlap_start, overlap_end)
        } else {
            let point = overlap_start.clamp(line_start, line_end);
            (point, point)
        }
    };

    let raw_start = usize::try_from(mark_start.saturating_sub(line_start))
        .unwrap_or(0)
        .min(line_text.len());
    let raw_end = usize::try_from(mark_end.saturating_sub(line_start))
        .unwrap_or(0)
        .min(line_text.len());
    let relative_start = floor_char_boundary(line_text, raw_start);
    let relative_end = floor_char_boundary(line_text, raw_end.max(relative_start));
    let prefix = line_text.get(..relative_start).unwrap_or("");
    let indent: String = prefix
        .chars()
        .map(|character| if character == '\t' { '\t' } else { ' ' })
        .collect();
    let marker_count = line_text
        .get(relative_start..relative_end)
        .map_or(1, |text| text.chars().count().max(1));
    let marker_character = match entry.role {
        LabelRole::Primary => '^',
        LabelRole::Secondary => '-',
    };
    let markers = marker_character.to_string().repeat(marker_count);
    let message = if show_message && !entry.label.message.is_empty() {
        format!(" {}", entry.label.message)
    } else {
        String::new()
    };
    let _ = writeln!(
        output,
        "{:>width$} | {indent}{markers}{message}",
        "",
        width = width
    );
}

fn touched_lines(file: &SourceFile, span: Span) -> (usize, usize) {
    let file_len = u32::try_from(file.len()).unwrap_or(u32::MAX);
    let start = span.start().min(file_len);
    let end = span.end().min(file_len);
    let first = file.line_index(start);
    if span.is_empty() || end <= start {
        return (first, first);
    }
    let last = file.line_index(end - 1);
    (first.min(last), first.max(last))
}

fn decimal_digits(mut value: usize) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn escape_replacement(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '`' => escaped.push_str("\\`"),
            other => escaped.push(other),
        }
    }
    escaped
}
