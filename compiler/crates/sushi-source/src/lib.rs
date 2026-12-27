#![forbid(unsafe_code)]
//! Source storage for the Sushi compiler.
//!
//! The source manager owns validated UTF-8 files, assigns each file a stable
//! [`FileId`], and converts byte offsets into human-readable line and column
//! positions. Spans are byte ranges tagged with the file they belong to.
//!
//! A leading UTF-8 byte-order mark is stripped before a file is stored, so
//! offsets always refer to the text the compiler actually processes. A line
//! break is LF; a CR immediately before LF is treated as part of the line
//! ending for display purposes.

use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Identifier of a file registered in a [`SourceMap`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FileId(u32);

impl FileId {
    /// Creates a file identifier from its raw integer representation.
    ///
    /// Raw identifiers are useful for serialized compiler data. A raw id may
    /// not refer to a file in a particular [`SourceMap`]; lookups return
    /// `None` in that case.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the raw integer representation.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// Returns the identifier as a zero-based index.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A half-open byte range `[start, end)` within one source file.
///
/// Constructing a span never panics: if `end < start`, the span is normalised
/// to an empty span at `start`. Offsets are clamped to the file length when
/// they are resolved against a [`SourceFile`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct Span {
    file: FileId,
    start: u32,
    end: u32,
}

impl Span {
    /// Creates a span covering `start..end` in `file`.
    #[must_use]
    pub const fn new(file: FileId, start: u32, end: u32) -> Self {
        let end = if end < start { start } else { end };
        Self { file, start, end }
    }

    /// Creates an empty span at `offset` in `file`.
    #[must_use]
    pub const fn empty(file: FileId, offset: u32) -> Self {
        Self {
            file,
            start: offset,
            end: offset,
        }
    }

    /// Returns the file containing this span.
    #[must_use]
    pub const fn file(self) -> FileId {
        self.file
    }

    /// Returns the inclusive start byte offset.
    #[must_use]
    pub const fn start(self) -> u32 {
        self.start
    }

    /// Returns the exclusive end byte offset.
    #[must_use]
    pub const fn end(self) -> u32 {
        self.end
    }

    /// Returns the span length in bytes.
    #[must_use]
    pub const fn len(self) -> u32 {
        self.end - self.start
    }

    /// Returns whether the span is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }

    /// Returns whether `offset` falls inside the half-open span.
    #[must_use]
    pub const fn contains(self, offset: u32) -> bool {
        self.start <= offset && offset < self.end
    }

    /// Returns the smallest span covering both inputs, if they share a file.
    #[must_use]
    pub fn join(self, other: Self) -> Option<Self> {
        if self.file != other.file {
            return None;
        }
        Some(Self::new(
            self.file,
            self.start.min(other.start),
            self.end.max(other.end),
        ))
    }
}

/// A one-based line and character-column position.
///
/// Columns count Unicode scalar values, not bytes, and tabs count as one
/// scalar value here. Renderers handle tab display separately.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct LineCol {
    /// One-based line number.
    pub line: usize,
    /// One-based column measured in Unicode scalar values.
    pub column: usize,
}

impl fmt::Display for LineCol {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

/// Error returned while adding a file to a [`SourceMap`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceError {
    /// The file contents are not valid UTF-8.
    InvalidUtf8 {
        /// Path supplied by the caller.
        path: PathBuf,
        /// Byte offset of the first invalid byte sequence.
        valid_up_to: usize,
    },
    /// The file is larger than the byte-offset range supported by [`Span`].
    FileTooLarge {
        /// Path supplied by the caller.
        path: PathBuf,
        /// Size of the file in bytes.
        len: usize,
    },
    /// The source map already holds the maximum number of files.
    TooManyFiles,
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 { path, valid_up_to } => write!(
                formatter,
                "{}: invalid UTF-8 starting at byte {valid_up_to}",
                path.display()
            ),
            Self::FileTooLarge { path, len } => write!(
                formatter,
                "{}: source file is too large ({len} bytes exceeds the span limit)",
                path.display()
            ),
            Self::TooManyFiles => formatter.write_str("too many source files"),
        }
    }
}

impl std::error::Error for SourceError {}

/// One validated source file and its line table.
#[derive(Clone, Debug)]
pub struct SourceFile {
    id: FileId,
    path: PathBuf,
    text: String,
    /// Byte offsets at which each line starts. Always contains `0`.
    line_starts: Vec<u32>,
}

impl SourceFile {
    /// Returns this file's identifier.
    #[must_use]
    pub const fn id(&self) -> FileId {
        self.id
    }

    /// Returns the path used when the file was added.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the stored source text (without a leading BOM).
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the file length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Returns whether the file is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Returns the number of lines in the file.
    ///
    /// An empty file has one empty line, and a file ending in LF has a final
    /// empty line after the terminator.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Returns the byte offset where `line` (zero-based) starts.
    #[must_use]
    pub fn line_start(&self, line: usize) -> Option<u32> {
        self.line_starts.get(line).copied()
    }

    /// Returns the byte range of `line`'s content without its line ending.
    #[must_use]
    pub fn line_bounds(&self, line: usize) -> Option<Range<usize>> {
        let start = usize::try_from(*self.line_starts.get(line)?).ok()?;
        let raw_end = match self.line_starts.get(line + 1) {
            Some(next) => usize::try_from(*next).ok()?,
            None => self.text.len(),
        };
        let bytes = self.text.as_bytes();
        let mut end = raw_end;
        if end > start && bytes.get(end - 1) == Some(&b'\n') {
            end -= 1;
        }
        // A CR immediately before LF is part of a CRLF line ending. A CR at
        // the end of the final line is also hidden from display snippets so
        // that rendering cannot emit a bare carriage return.
        if end > start && bytes.get(end - 1) == Some(&b'\r') {
            end -= 1;
        }
        Some(start..end)
    }

    /// Returns the text of `line` (zero-based) without its line ending.
    #[must_use]
    pub fn line_text(&self, line: usize) -> Option<&str> {
        let bounds = self.line_bounds(line)?;
        self.text.get(bounds)
    }

    /// Returns the span covering `line`'s content without its line ending.
    #[must_use]
    pub fn line_span(&self, line: usize) -> Option<Span> {
        let bounds = self.line_bounds(line)?;
        let start = u32::try_from(bounds.start).ok()?;
        let end = u32::try_from(bounds.end).ok()?;
        Some(Span::new(self.id, start, end))
    }

    /// Returns the zero-based line containing `offset`.
    ///
    /// Offsets beyond the end of the file are clamped to the file length.
    #[must_use]
    pub fn line_index(&self, offset: u32) -> usize {
        let offset = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.text.len());
        let next_line = self
            .line_starts
            .partition_point(|&start| (start as usize) <= offset);
        next_line.saturating_sub(1)
    }

    /// Converts a byte offset into a one-based line and column.
    ///
    /// Offsets beyond the end of the file are clamped to the file length. An
    /// offset inside a multi-byte character is rounded down to that
    /// character's boundary.
    #[must_use]
    pub fn line_col(&self, offset: u32) -> LineCol {
        let offset = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.text.len());
        let line_index = self.line_index(offset as u32);
        let line_start = self
            .line_starts
            .get(line_index)
            .copied()
            .map_or(0, |start| start as usize);
        let boundary = floor_char_boundary(&self.text, offset);
        let column = self
            .text
            .get(line_start..boundary)
            .map_or(0, |prefix| prefix.chars().count())
            + 1;
        LineCol {
            line: line_index + 1,
            column,
        }
    }
}

/// A collection of source files and their line tables.
#[derive(Clone, Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
}

impl SourceMap {
    /// Creates an empty source map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates and adds a source file.
    ///
    /// `bytes` may be any UTF-8 text. A leading U+FEFF BOM is removed from the
    /// stored text. The returned [`FileId`] is stable for the lifetime of the
    /// map.
    pub fn add_file<P, B>(&mut self, path: P, bytes: B) -> Result<FileId, SourceError>
    where
        P: Into<PathBuf>,
        B: AsRef<[u8]>,
    {
        let path = path.into();
        let bytes = bytes.as_ref();
        let decoded = std::str::from_utf8(bytes).map_err(|error| SourceError::InvalidUtf8 {
            path: path.clone(),
            valid_up_to: error.valid_up_to(),
        })?;
        let text = decoded.strip_prefix('\u{feff}').unwrap_or(decoded);
        if text.len() > u32::MAX as usize {
            return Err(SourceError::FileTooLarge {
                path,
                len: text.len(),
            });
        }
        let raw_id = u32::try_from(self.files.len()).map_err(|_| SourceError::TooManyFiles)?;
        let id = FileId(raw_id);
        let line_starts = compute_line_starts(text);
        self.files.push(SourceFile {
            id,
            path,
            text: text.to_owned(),
            line_starts,
        });
        Ok(id)
    }

    /// Returns the number of files in the map.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Returns whether the map contains no files.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Looks up a file by identifier.
    #[must_use]
    pub fn file(&self, id: FileId) -> Option<&SourceFile> {
        usize::try_from(id.raw())
            .ok()
            .and_then(|index| self.files.get(index))
    }

    /// Looks up a file's text by identifier.
    #[must_use]
    pub fn text(&self, id: FileId) -> Option<&str> {
        self.file(id).map(SourceFile::text)
    }

    /// Looks up a file's path by identifier.
    #[must_use]
    pub fn path(&self, id: FileId) -> Option<&Path> {
        self.file(id).map(SourceFile::path)
    }

    /// Iterates over all files in registration order.
    pub fn files(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }

    /// Converts a byte offset in `file` into a one-based line and column.
    #[must_use]
    pub fn line_col(&self, file: FileId, offset: u32) -> Option<LineCol> {
        self.file(file).map(|source| source.line_col(offset))
    }
}

fn compute_line_starts(text: &str) -> Vec<u32> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            // `add_file` rejects files larger than u32::MAX bytes, so
            // `index + 1` is always representable and at most `u32::MAX`.
            starts.push((index + 1) as u32);
        }
    }
    starts
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}
