//! Token kinds and spans produced by the Sushi lexer.

use sushi_diagnostics::{DiagnosticCode, codes};
use sushi_source::Span;

/// A reserved word of Sushi 0.1.
///
/// Multi-word constructs such as `give back` or `is not equal to` are not
/// single tokens: the lexer emits each word as its own keyword token and the
/// parser recognises the phrases. The contextual word `number` is not a
/// keyword and lexes as an [`TokenKind::Identifier`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Keyword {
    /// `Self`
    SelfType,
    /// `address`
    Address,
    /// `and`
    And,
    /// `array`
    Array,
    /// `as`
    As,
    /// `at`
    At,
    /// `attempt`
    Attempt,
    /// `back`
    Back,
    /// `bitwise`
    Bitwise,
    /// `borrowed`
    Borrowed,
    /// `box`
    Box,
    /// `by`
    By,
    /// `byte`
    Byte,
    /// `case`
    Case,
    /// `changing`
    Changing,
    /// `choice`
    Choice,
    /// `constant`
    Constant,
    /// `continue`
    Continue,
    /// `contract`
    Contract,
    /// `convert`
    Convert,
    /// `decimal`
    Decimal,
    /// `define`
    Define,
    /// `divided`
    Divided,
    /// `each`
    Each,
    /// `end`
    End,
    /// `equal`
    Equal,
    /// `exclusive`
    Exclusive,
    /// `external`
    External,
    /// `failure`
    Failure,
    /// `false`
    False,
    /// `following`
    Following,
    /// `for`
    For,
    /// `from`
    From,
    /// `function`
    Function,
    /// `give`
    Give,
    /// `giving`
    Giving,
    /// `greater`
    Greater,
    /// `guarded`
    Guarded,
    /// `implement`
    Implement,
    /// `in`
    In,
    /// `inspect`
    Inspect,
    /// `into`
    Into,
    /// `is`
    Is,
    /// `joined`
    Joined,
    /// `least`
    Least,
    /// `left`
    Left,
    /// `less`
    Less,
    /// `list`
    List,
    /// `load`
    Load,
    /// `map`
    Map,
    /// `minus`
    Minus,
    /// `module`
    Module,
    /// `modulo`
    Modulo,
    /// `most`
    Most,
    /// `moving`
    Moving,
    /// `multiplied`
    Multiplied,
    /// `natural`
    Natural,
    /// `none`
    None,
    /// `not`
    Not,
    /// `nothing`
    Nothing,
    /// `null`
    Null,
    /// `of`
    Of,
    /// `option`
    Option,
    /// `or`
    Or,
    /// `otherwise`
    Otherwise,
    /// `owning`
    Owning,
    /// `plus`
    Plus,
    /// `pointer`
    Pointer,
    /// `private`
    Private,
    /// `public`
    Public,
    /// `raw`
    Raw,
    /// `region`
    Region,
    /// `remember`
    Remember,
    /// `repeat`
    Repeat,
    /// `repeating`
    Repeating,
    /// `result`
    Result,
    /// `right`
    Right,
    /// `scratch`
    Scratch,
    /// `set`
    Set,
    /// `shared`
    Shared,
    /// `shifted`
    Shifted,
    /// `show`
    Show,
    /// `small`
    Small,
    /// `some`
    Some,
    /// `stop`
    Stop,
    /// `store`
    Store,
    /// `structure`
    Structure,
    /// `success`
    Success,
    /// `taking`
    Taking,
    /// `text`
    Text,
    /// `than`
    Than,
    /// `this`
    This,
    /// `to`
    To,
    /// `true`
    True,
    /// `truth`
    Truth,
    /// `unbox`
    Unbox,
    /// `unsafe`
    Unsafe,
    /// `use`
    Use,
    /// `when`
    When,
    /// `while`
    While,
    /// `whole`
    Whole,
    /// `with`
    With,
    /// `within`
    Within,
}

impl Keyword {
    /// All reserved words, including `Self`, in alphabetical order.
    ///
    /// `number` is deliberately absent: it is contextual, not reserved.
    pub const ALL: [Self; 103] = [
        Self::SelfType,
        Self::Address,
        Self::And,
        Self::Array,
        Self::As,
        Self::At,
        Self::Attempt,
        Self::Back,
        Self::Bitwise,
        Self::Borrowed,
        Self::Box,
        Self::By,
        Self::Byte,
        Self::Case,
        Self::Changing,
        Self::Choice,
        Self::Constant,
        Self::Continue,
        Self::Contract,
        Self::Convert,
        Self::Decimal,
        Self::Define,
        Self::Divided,
        Self::Each,
        Self::End,
        Self::Equal,
        Self::Exclusive,
        Self::External,
        Self::Failure,
        Self::False,
        Self::Following,
        Self::For,
        Self::From,
        Self::Function,
        Self::Give,
        Self::Giving,
        Self::Greater,
        Self::Guarded,
        Self::Implement,
        Self::In,
        Self::Inspect,
        Self::Into,
        Self::Is,
        Self::Joined,
        Self::Least,
        Self::Left,
        Self::Less,
        Self::List,
        Self::Load,
        Self::Map,
        Self::Minus,
        Self::Module,
        Self::Modulo,
        Self::Most,
        Self::Moving,
        Self::Multiplied,
        Self::Natural,
        Self::None,
        Self::Not,
        Self::Nothing,
        Self::Null,
        Self::Of,
        Self::Option,
        Self::Or,
        Self::Otherwise,
        Self::Owning,
        Self::Plus,
        Self::Pointer,
        Self::Private,
        Self::Public,
        Self::Raw,
        Self::Region,
        Self::Remember,
        Self::Repeat,
        Self::Repeating,
        Self::Result,
        Self::Right,
        Self::Scratch,
        Self::Set,
        Self::Shared,
        Self::Shifted,
        Self::Show,
        Self::Small,
        Self::Some,
        Self::Stop,
        Self::Store,
        Self::Structure,
        Self::Success,
        Self::Taking,
        Self::Text,
        Self::Than,
        Self::This,
        Self::To,
        Self::True,
        Self::Truth,
        Self::Unbox,
        Self::Unsafe,
        Self::Use,
        Self::When,
        Self::While,
        Self::Whole,
        Self::With,
        Self::Within,
    ];

    /// Returns the keyword for an exact, case-sensitive spelling.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "Self" => Self::SelfType,
            "address" => Self::Address,
            "and" => Self::And,
            "array" => Self::Array,
            "as" => Self::As,
            "at" => Self::At,
            "attempt" => Self::Attempt,
            "back" => Self::Back,
            "bitwise" => Self::Bitwise,
            "borrowed" => Self::Borrowed,
            "box" => Self::Box,
            "by" => Self::By,
            "byte" => Self::Byte,
            "case" => Self::Case,
            "changing" => Self::Changing,
            "choice" => Self::Choice,
            "constant" => Self::Constant,
            "continue" => Self::Continue,
            "contract" => Self::Contract,
            "convert" => Self::Convert,
            "decimal" => Self::Decimal,
            "define" => Self::Define,
            "divided" => Self::Divided,
            "each" => Self::Each,
            "end" => Self::End,
            "equal" => Self::Equal,
            "exclusive" => Self::Exclusive,
            "external" => Self::External,
            "failure" => Self::Failure,
            "false" => Self::False,
            "following" => Self::Following,
            "for" => Self::For,
            "from" => Self::From,
            "function" => Self::Function,
            "give" => Self::Give,
            "giving" => Self::Giving,
            "greater" => Self::Greater,
            "guarded" => Self::Guarded,
            "implement" => Self::Implement,
            "in" => Self::In,
            "inspect" => Self::Inspect,
            "into" => Self::Into,
            "is" => Self::Is,
            "joined" => Self::Joined,
            "least" => Self::Least,
            "left" => Self::Left,
            "less" => Self::Less,
            "list" => Self::List,
            "load" => Self::Load,
            "map" => Self::Map,
            "minus" => Self::Minus,
            "module" => Self::Module,
            "modulo" => Self::Modulo,
            "most" => Self::Most,
            "moving" => Self::Moving,
            "multiplied" => Self::Multiplied,
            "natural" => Self::Natural,
            "none" => Self::None,
            "not" => Self::Not,
            "nothing" => Self::Nothing,
            "null" => Self::Null,
            "of" => Self::Of,
            "option" => Self::Option,
            "or" => Self::Or,
            "otherwise" => Self::Otherwise,
            "owning" => Self::Owning,
            "plus" => Self::Plus,
            "pointer" => Self::Pointer,
            "private" => Self::Private,
            "public" => Self::Public,
            "raw" => Self::Raw,
            "region" => Self::Region,
            "remember" => Self::Remember,
            "repeat" => Self::Repeat,
            "repeating" => Self::Repeating,
            "result" => Self::Result,
            "right" => Self::Right,
            "scratch" => Self::Scratch,
            "set" => Self::Set,
            "shared" => Self::Shared,
            "shifted" => Self::Shifted,
            "show" => Self::Show,
            "small" => Self::Small,
            "some" => Self::Some,
            "stop" => Self::Stop,
            "store" => Self::Store,
            "structure" => Self::Structure,
            "success" => Self::Success,
            "taking" => Self::Taking,
            "text" => Self::Text,
            "than" => Self::Than,
            "this" => Self::This,
            "to" => Self::To,
            "true" => Self::True,
            "truth" => Self::Truth,
            "unbox" => Self::Unbox,
            "unsafe" => Self::Unsafe,
            "use" => Self::Use,
            "when" => Self::When,
            "while" => Self::While,
            "whole" => Self::Whole,
            "with" => Self::With,
            "within" => Self::Within,
            _ => return None,
        })
    }

    /// Returns the exact source spelling of the keyword.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SelfType => "Self",
            Self::Address => "address",
            Self::And => "and",
            Self::Array => "array",
            Self::As => "as",
            Self::At => "at",
            Self::Attempt => "attempt",
            Self::Back => "back",
            Self::Bitwise => "bitwise",
            Self::Borrowed => "borrowed",
            Self::Box => "box",
            Self::By => "by",
            Self::Byte => "byte",
            Self::Case => "case",
            Self::Changing => "changing",
            Self::Choice => "choice",
            Self::Constant => "constant",
            Self::Continue => "continue",
            Self::Contract => "contract",
            Self::Convert => "convert",
            Self::Decimal => "decimal",
            Self::Define => "define",
            Self::Divided => "divided",
            Self::Each => "each",
            Self::End => "end",
            Self::Equal => "equal",
            Self::Exclusive => "exclusive",
            Self::External => "external",
            Self::Failure => "failure",
            Self::False => "false",
            Self::Following => "following",
            Self::For => "for",
            Self::From => "from",
            Self::Function => "function",
            Self::Give => "give",
            Self::Giving => "giving",
            Self::Greater => "greater",
            Self::Guarded => "guarded",
            Self::Implement => "implement",
            Self::In => "in",
            Self::Inspect => "inspect",
            Self::Into => "into",
            Self::Is => "is",
            Self::Joined => "joined",
            Self::Least => "least",
            Self::Left => "left",
            Self::Less => "less",
            Self::List => "list",
            Self::Load => "load",
            Self::Map => "map",
            Self::Minus => "minus",
            Self::Module => "module",
            Self::Modulo => "modulo",
            Self::Most => "most",
            Self::Moving => "moving",
            Self::Multiplied => "multiplied",
            Self::Natural => "natural",
            Self::None => "none",
            Self::Not => "not",
            Self::Nothing => "nothing",
            Self::Null => "null",
            Self::Of => "of",
            Self::Option => "option",
            Self::Or => "or",
            Self::Otherwise => "otherwise",
            Self::Owning => "owning",
            Self::Plus => "plus",
            Self::Pointer => "pointer",
            Self::Private => "private",
            Self::Public => "public",
            Self::Raw => "raw",
            Self::Region => "region",
            Self::Remember => "remember",
            Self::Repeat => "repeat",
            Self::Repeating => "repeating",
            Self::Result => "result",
            Self::Right => "right",
            Self::Scratch => "scratch",
            Self::Set => "set",
            Self::Shared => "shared",
            Self::Shifted => "shifted",
            Self::Show => "show",
            Self::Small => "small",
            Self::Some => "some",
            Self::Stop => "stop",
            Self::Store => "store",
            Self::Structure => "structure",
            Self::Success => "success",
            Self::Taking => "taking",
            Self::Text => "text",
            Self::Than => "than",
            Self::This => "this",
            Self::To => "to",
            Self::True => "true",
            Self::Truth => "truth",
            Self::Unbox => "unbox",
            Self::Unsafe => "unsafe",
            Self::Use => "use",
            Self::When => "when",
            Self::While => "while",
            Self::Whole => "whole",
            Self::With => "with",
            Self::Within => "within",
        }
    }
}

impl std::fmt::Display for Keyword {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Punctuation tokens. `#` introduces a comment and is never a token.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Punctuation {
    /// `(`
    OpenParen,
    /// `)`
    CloseParen,
    /// `[`
    OpenBracket,
    /// `]`
    CloseBracket,
    /// `,`
    Comma,
    /// `.`
    Dot,
    /// `=`
    Equals,
    /// `:`
    Colon,
}

impl Punctuation {
    /// All punctuation tokens.
    pub const ALL: [Self; 8] = [
        Self::OpenParen,
        Self::CloseParen,
        Self::OpenBracket,
        Self::CloseBracket,
        Self::Comma,
        Self::Dot,
        Self::Equals,
        Self::Colon,
    ];

    /// Returns the source spelling of the punctuation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenParen => "(",
            Self::CloseParen => ")",
            Self::OpenBracket => "[",
            Self::CloseBracket => "]",
            Self::Comma => ",",
            Self::Dot => ".",
            Self::Equals => "=",
            Self::Colon => ":",
        }
    }

    /// Returns the punctuation for a source spelling.
    #[must_use]
    pub fn from_spelling(spelling: &str) -> Option<Self> {
        Some(match spelling {
            "(" => Self::OpenParen,
            ")" => Self::CloseParen,
            "[" => Self::OpenBracket,
            "]" => Self::CloseBracket,
            "," => Self::Comma,
            "." => Self::Dot,
            "=" => Self::Equals,
            ":" => Self::Colon,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Punctuation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The category of a lexical error token.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum LexErrorKind {
    /// A character outside Sushi's token set.
    InvalidCharacter,
    /// An invalid standalone identifier such as `_`.
    InvalidIdentifier,
    /// A `#*` block comment that reaches EOF without `*#`.
    UnterminatedBlockComment,
    /// A text literal without a closing double quote before a line break or EOF.
    UnterminatedTextLiteral,
    /// An invalid escape sequence inside a text literal.
    InvalidEscape,
    /// A malformed integer or decimal literal.
    MalformedNumber,
    /// An integer or decimal literal outside the representable range.
    NumberOutOfRange,
}

impl LexErrorKind {
    /// Returns the stable diagnostic code for this error.
    #[must_use]
    pub const fn code(self) -> DiagnosticCode {
        match self {
            Self::InvalidCharacter => codes::INVALID_CHARACTER,
            Self::InvalidIdentifier => codes::INVALID_IDENTIFIER,
            Self::UnterminatedBlockComment => codes::UNTERMINATED_BLOCK_COMMENT,
            Self::UnterminatedTextLiteral => codes::UNTERMINATED_TEXT_LITERAL,
            Self::InvalidEscape => codes::INVALID_ESCAPE,
            Self::MalformedNumber => codes::MALFORMED_NUMBER,
            Self::NumberOutOfRange => codes::NUMBER_OUT_OF_RANGE,
        }
    }
}

/// The kind and payload of one Sushi lexical token.
///
/// Identifiers do not carry their spelling: it is the slice of the source text
/// covered by the token's [`Span`].
#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    /// An ordinary identifier or contextual word (`number`).
    Identifier,
    /// A reserved word.
    Keyword(Keyword),
    /// A non-negative decimal or hexadecimal integer that fits in `u64`.
    IntegerLiteral(u64),
    /// A decimal literal that fits in a finite IEEE-754 binary64 value.
    DecimalLiteral(f64),
    /// A decoded text literal.
    TextLiteral(String),
    /// A punctuation token.
    Punctuation(Punctuation),
    /// A lexical error. A matching diagnostic is always recorded.
    Error(LexErrorKind),
    /// The end of the file. Always the final token, with an empty span.
    Eof,
}

impl TokenKind {
    /// Returns whether this is the end-of-file token.
    #[must_use]
    pub const fn is_eof(&self) -> bool {
        matches!(self, Self::Eof)
    }

    /// Returns whether this is an error token.
    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

/// One token paired with its source span.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    /// The token category and payload.
    pub kind: TokenKind,
    /// The half-open byte range in the source file.
    pub span: Span,
}

/// One `##` documentation-comment line.
///
/// `text` is everything after the leading `##`, excluding a trailing CR/LF line
/// ending. The span starts at the first `#` and also excludes the line ending.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocComment {
    /// The source range of `##` and the doc text on its line.
    pub span: Span,
    /// The doc text following `##`.
    pub text: String,
}
