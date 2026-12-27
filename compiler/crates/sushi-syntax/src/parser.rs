//! Recursive-descent parser for Sushi declarations, types and statements
//! (milestone 2.3).
//!
//! The parser consumes the token stream from the lexer and produces an
//! [`ast::Module`] plus diagnostics. It parses top-level declarations, generic
//! parameters and bounds, parameters and receivers, contract and implementation
//! headers, external declarations, the complete type grammar and structured
//! statement blocks (including `when`, `repeat`, `inspect`, `attempt`,
//! `within scratch region` and `unsafe`).
//!
//! Expressions and patterns inside statements, constant initialisers and
//! `array ... with` expressions are captured as exact byte spans, not parsed;
//! expression and pattern syntax arrive in milestone 2.4. This boundary is
//! deliberate: declarations, types and statement structure can be exercised
//! and tested without pretending that expression or pattern grammar has been
//! validated.

use sushi_diagnostics::{Diagnostic, DiagnosticBag, DiagnosticCode, Label, codes};
use sushi_source::{FileId, SourceMap, Span};

use crate::ast::{
    AttemptStatement, Block, CaseDeclaration, CaseField, ChoiceDeclaration, ConstantDeclaration,
    ContractDeclaration, ContractType, Declaration, DeclarationKind, DeferredExpression,
    DeferredPattern, ExternalDeclaration, FieldDeclaration, FunctionDeclaration, GenericParameters,
    Identifier, ImplementationDeclaration, ImportDeclaration, InspectCase, InspectStatement,
    MethodDefinition, MethodParameter, MethodSignature, Module, NodeId, Parameter, QualifiedName,
    ReceiverMode, ReceiverParameter, RememberStatement, RepeatClause, RepeatStatement,
    SetStatement, Statement, StatementKind, StoreStatement, StructureDeclaration, TextLiteral,
    Type, TypeKind, TypeParameter, Visibility, WhenBranch, WhenStatement,
};
use crate::lexer::{LexOutput, lex};
use crate::token::{DocComment, Keyword, Punctuation, Token, TokenKind};

/// Maximum nesting depth for recursive type syntax and deferred patterns.
///
/// Both the AST parser and the deferred-expression/pattern scanners apply this
/// limit so adversarial nesting produces a diagnostic instead of exhausting the
/// stack. `E0106` reports the limit during AST parsing; deferred scans simply
/// stop at the limit and let later parsing report any leftover tokens.
const MAX_TYPE_DEPTH: u32 = 64;

/// Maximum nesting depth for block-bearing statements.
///
/// Exceeding the limit reports `E0106` and skips the whole over-deep construct
/// without recursing, leaving the parser able to continue with the enclosing
/// blocks.
const MAX_STATEMENT_DEPTH: u32 = 64;

/// The result of parsing one source file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseOutput {
    /// The untyped module AST. It may be partial when diagnostics are present.
    pub module: Module,
    /// Lexical and syntax diagnostics, sorted by source position.
    pub diagnostics: DiagnosticBag,
}

/// Parses Sushi source text belonging to `file`.
///
/// The source is lexed first; lexical diagnostics are included in the returned
/// [`ParseOutput`] alongside syntax diagnostics. Malformed input does not
/// panic: type nesting is bounded (reported as `E0106` when exceeded) and the
/// parser recovers at declaration and member boundaries to report multiple
/// errors where it safely can. Function/method bodies, constant initialisers
/// and array-length expressions are captured as raw spans, not validated.
#[must_use]
pub fn parse(source: &str, file: FileId) -> ParseOutput {
    let lexed = lex(source, file);
    parse_lexed(source, file, lexed)
}

/// Parses a file already registered in `sources`.
///
/// Returns `None` if `file` is not present in `sources`.
#[must_use]
pub fn parse_file(sources: &SourceMap, file: FileId) -> Option<ParseOutput> {
    let source = sources.text(file)?;
    Some(parse(source, file))
}

fn parse_lexed(source: &str, file: FileId, lexed: LexOutput) -> ParseOutput {
    let mut parser = Parser::new(source, file, lexed);
    parser.parse_module()
}

/// Context flags threaded through type parsing.
#[derive(Copy, Clone, Debug, Default)]
struct TypeContext {
    /// Stop a deferred array-length expression at `or` (the success type of
    /// `result of T or E` ends at the result's separator).
    stop_array_length_at_or: bool,
}

/// Context flags for deferred expression token capture.
#[derive(Copy, Clone, Debug, Default)]
struct ExprStops {
    /// Stop at the start of the next top-level declaration (constant values).
    stop_at_declaration: bool,
    /// Apply delimiters that end an `array of T with <expression>` length.
    array_length: bool,
    /// Stop an array-length expression at `or`.
    stop_array_length_at_or: bool,
}

impl ExprStops {
    fn array_length(stop_at_or: bool) -> Self {
        Self {
            stop_at_declaration: false,
            array_length: true,
            stop_array_length_at_or: stop_at_or,
        }
    }

    fn constant_initializer() -> Self {
        Self {
            stop_at_declaration: true,
            array_length: false,
            stop_array_length_at_or: false,
        }
    }

    fn statement_expression() -> Self {
        Self {
            stop_at_declaration: true,
            array_length: false,
            stop_array_length_at_or: false,
        }
    }
}

fn is_top_level_starter(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Keyword(
            Keyword::Public
                | Keyword::Private
                | Keyword::Define
                | Keyword::Implement
                | Keyword::Constant
                | Keyword::Use
                | Keyword::External
        )
    )
}

/// Returns whether `kind` can begin an expression. Statements use this to
/// decide whether `give back` has a value and to recognise expression
/// statements without parsing the expression during milestone 2.3.
fn starts_expression(kind: &TokenKind) -> bool {
    match kind {
        TokenKind::Identifier
        | TokenKind::IntegerLiteral(_)
        | TokenKind::DecimalLiteral(_)
        | TokenKind::TextLiteral(_) => true,
        TokenKind::Punctuation(Punctuation::OpenParen | Punctuation::OpenBracket) => true,
        TokenKind::Keyword(keyword) => matches!(
            keyword,
            Keyword::True
                | Keyword::False
                | Keyword::Nothing
                | Keyword::None
                | Keyword::This
                | Keyword::Null
                | Keyword::Address
                | Keyword::Load
                | Keyword::Some
                | Keyword::Success
                | Keyword::Failure
                | Keyword::Box
                | Keyword::Unbox
                | Keyword::Taking
                | Keyword::Minus
                | Keyword::Not
                | Keyword::Bitwise
                | Keyword::Convert
        ),
        _ => false,
    }
}

/// A delimiter group tracked while scanning a deferred expression.
#[derive(Copy, Clone, Debug)]
struct Group {
    close: Punctuation,
    can_close: bool,
}

/// Lightweight token scanner used for deferred expression regions, matching
/// block ends and skipping types in closure headers. It never emits diagnostics
/// and never constructs AST nodes.
struct TokenScanner<'a> {
    tokens: &'a [Token],
    pos: usize,
    type_depth: u32,
    pattern_depth: u32,
}

impl<'a> TokenScanner<'a> {
    fn new(tokens: &'a [Token], pos: usize) -> Self {
        Self {
            tokens,
            pos: pos.min(tokens.len().saturating_sub(1)),
            type_depth: 0,
            pattern_depth: 0,
        }
    }

    fn current(&self) -> &'a Token {
        &self.tokens[self.pos.min(self.tokens.len().saturating_sub(1))]
    }

    fn token(&self, offset: usize) -> &'a Token {
        let index = self
            .pos
            .saturating_add(offset)
            .min(self.tokens.len().saturating_sub(1));
        &self.tokens[index]
    }

    fn kind(&self) -> &'a TokenKind {
        &self.current().kind
    }

    fn keyword(&self) -> Option<Keyword> {
        match self.kind() {
            TokenKind::Keyword(keyword) => Some(*keyword),
            _ => None,
        }
    }

    fn keyword_at(&self, offset: usize) -> Option<Keyword> {
        match &self.token(offset).kind {
            TokenKind::Keyword(keyword) => Some(*keyword),
            _ => None,
        }
    }

    fn punct(&self) -> Option<Punctuation> {
        match self.kind() {
            TokenKind::Punctuation(punctuation) => Some(*punctuation),
            _ => None,
        }
    }

    fn at_eof(&self) -> bool {
        matches!(self.kind(), TokenKind::Eof)
    }

    fn at_keyword(&self, keyword: Keyword) -> bool {
        self.keyword() == Some(keyword)
    }

    fn at_punct(&self, punctuation: Punctuation) -> bool {
        self.punct() == Some(punctuation)
    }

    fn is_identifier(&self) -> bool {
        matches!(self.kind(), TokenKind::Identifier)
    }

    fn advance(&mut self) {
        if !self.at_eof() {
            self.pos += 1;
        }
    }

    fn eat_keyword(&mut self, keyword: Keyword) -> bool {
        if self.at_keyword(keyword) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn eat_punct(&mut self, punctuation: Punctuation) -> bool {
        if self.at_punct(punctuation) {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Scans one type without building an AST. Returns whether any token was
    /// consumed. Scans deeper than [`MAX_TYPE_DEPTH`] stop without consuming.
    fn skip_type(&mut self, context: TypeContext) -> bool {
        if self.type_depth >= MAX_TYPE_DEPTH {
            return false;
        }
        let start = self.pos;
        self.type_depth += 1;
        self.skip_type_inner(context);
        self.type_depth -= 1;
        self.pos > start
    }

    fn skip_type_inner(&mut self, context: TypeContext) {
        while let Some(Keyword::Borrowed | Keyword::Changing | Keyword::Shared) = self.keyword() {
            self.advance();
        }

        if let Some(keyword) = self.keyword() {
            match keyword {
                Keyword::Whole | Keyword::Natural => {
                    self.advance();
                    if self.is_identifier() {
                        self.advance();
                    }
                }
                Keyword::Small => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Whole);
                    if self.is_identifier() {
                        self.advance();
                    }
                }
                Keyword::Byte
                | Keyword::Decimal
                | Keyword::Truth
                | Keyword::Text
                | Keyword::Nothing
                | Keyword::SelfType => {
                    self.advance();
                }
                Keyword::Option | Keyword::List | Keyword::Box => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Of);
                    let _ = self.skip_type(context);
                }
                Keyword::Result => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Of);
                    let _ = self.skip_type(TypeContext {
                        stop_array_length_at_or: true,
                    });
                    let _ = self.eat_keyword(Keyword::Or);
                    let _ = self.skip_type(context);
                }
                Keyword::Map => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::From);
                    let _ = self.skip_type(context);
                    let _ = self.eat_keyword(Keyword::To);
                    let _ = self.skip_type(context);
                }
                Keyword::Array => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Of);
                    let _ = self.skip_type(context);
                    if self.eat_keyword(Keyword::With) {
                        let _ = self.skip_expression(ExprStops::array_length(
                            context.stop_array_length_at_or,
                        ));
                    }
                }
                Keyword::Function => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::From);
                    if self.eat_punct(Punctuation::OpenParen) {
                        if !self.at_punct(Punctuation::CloseParen) {
                            loop {
                                let before = self.pos;
                                let _ = self.skip_type(context);
                                if self.pos == before {
                                    break;
                                }
                                if !self.eat_punct(Punctuation::Comma) {
                                    break;
                                }
                            }
                        }
                        let _ = self.eat_punct(Punctuation::CloseParen);
                    }
                    let _ = self.eat_keyword(Keyword::To);
                    let _ = self.skip_type(context);
                }
                Keyword::Raw => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Pointer);
                    let _ = self.eat_keyword(Keyword::To);
                    let _ = self.skip_type(context);
                }
                _ => {}
            }
            return;
        }

        if self.is_identifier() {
            self.advance();
            while self.eat_punct(Punctuation::Dot) {
                if self.is_identifier() {
                    self.advance();
                } else {
                    break;
                }
            }
            if self.eat_keyword(Keyword::Of) {
                let _ = self.skip_type(context);
                while self.eat_punct(Punctuation::Comma) {
                    let before = self.pos;
                    let _ = self.skip_type(context);
                    if self.pos == before {
                        break;
                    }
                }
            }
        }
    }

    /// Scans one expression without building an AST. Returns whether any token
    /// was consumed. The scan stops at the configured delimiters, at EOF, or
    /// when the next token cannot continue an expression.
    fn skip_expression(&mut self, stops: ExprStops) -> bool {
        let start = self.pos;
        let mut expect_operand = true;
        let mut groups: Vec<Group> = Vec::new();
        let mut pending_converts: u32 = 0;
        let mut pending_loads: u32 = 0;

        loop {
            if self.at_eof() {
                break;
            }
            if stops.stop_at_declaration && is_top_level_starter(self.kind()) {
                break;
            }
            if groups.is_empty() && self.at_expression_stop(stops) {
                break;
            }

            let next = if expect_operand {
                self.scan_operand(
                    &mut groups,
                    &mut pending_converts,
                    &mut pending_loads,
                    stops,
                )
            } else {
                self.scan_after_operand(
                    &mut groups,
                    &mut pending_converts,
                    &mut pending_loads,
                    stops,
                )
            };
            match next {
                Some(value) => expect_operand = value,
                None => break,
            }
        }

        self.pos > start
    }

    /// Scans one pattern without building an AST. Returns whether any token was
    /// consumed. Scans deeper than [`MAX_TYPE_DEPTH`] stop without consuming.
    fn skip_pattern(&mut self) -> bool {
        if self.pattern_depth >= MAX_TYPE_DEPTH {
            return false;
        }
        let start = self.pos;
        self.pattern_depth += 1;
        self.skip_pattern_inner();
        self.pattern_depth -= 1;
        self.pos > start
    }

    fn skip_pattern_inner(&mut self) {
        if let Some(keyword) = self.keyword() {
            match keyword {
                Keyword::Box | Keyword::Some | Keyword::Success | Keyword::Failure => {
                    self.advance();
                    if self.eat_punct(Punctuation::OpenParen) {
                        self.skip_pattern_list();
                        let _ = self.eat_punct(Punctuation::CloseParen);
                    }
                    return;
                }
                Keyword::None | Keyword::True | Keyword::False => {
                    self.advance();
                    return;
                }
                Keyword::Minus => {
                    self.advance();
                    if matches!(
                        self.kind(),
                        TokenKind::IntegerLiteral(_) | TokenKind::DecimalLiteral(_)
                    ) {
                        self.advance();
                    }
                    return;
                }
                _ => {}
            }
        }

        if matches!(
            self.kind(),
            TokenKind::IntegerLiteral(_)
                | TokenKind::DecimalLiteral(_)
                | TokenKind::TextLiteral(_)
        ) {
            self.advance();
            return;
        }

        if self.is_identifier() {
            self.advance();
            while self.eat_punct(Punctuation::Dot) {
                if self.is_identifier() {
                    self.advance();
                } else {
                    break;
                }
            }
            if self.eat_punct(Punctuation::OpenParen) {
                self.skip_pattern_list();
                let _ = self.eat_punct(Punctuation::CloseParen);
            }
        }
    }

    fn skip_pattern_list(&mut self) {
        if self.at_punct(Punctuation::CloseParen) || self.at_eof() {
            return;
        }
        let _ = self.skip_pattern();
        while self.eat_punct(Punctuation::Comma) {
            let before = self.pos;
            let _ = self.skip_pattern();
            if self.pos == before {
                break;
            }
        }
    }

    fn at_expression_stop(&self, stops: ExprStops) -> bool {
        if !stops.array_length {
            return false;
        }
        if stops.stop_array_length_at_or && self.at_keyword(Keyword::Or) {
            return true;
        }
        if self.at_keyword(Keyword::And) && self.and_starts_parameter_ahead() {
            return true;
        }
        matches!(
            self.punct(),
            Some(
                Punctuation::Comma
                    | Punctuation::CloseParen
                    | Punctuation::CloseBracket
                    | Punctuation::Colon
                    | Punctuation::Equals
            )
        )
    }

    fn and_starts_parameter_ahead(&self) -> bool {
        let value_parameter = matches!(self.token(1).kind, TokenKind::Identifier)
            && matches!(self.keyword_at(2), Some(Keyword::As));
        let receiver = matches!(
            self.keyword_at(1),
            Some(Keyword::Changing | Keyword::Owning)
        ) && matches!(self.keyword_at(2), Some(Keyword::This));
        value_parameter || receiver
    }
}

impl TokenScanner<'_> {
    /// Consumes one operand or prefix construct. Returns the next value of the
    /// scanner's `expect_operand` state, or `None` when the expression ends.
    fn scan_operand(
        &mut self,
        groups: &mut Vec<Group>,
        pending_converts: &mut u32,
        pending_loads: &mut u32,
        stops: ExprStops,
    ) -> Option<bool> {
        if let Some(punct) = self.punct() {
            return match punct {
                Punctuation::OpenParen | Punctuation::OpenBracket => {
                    let close = if punct == Punctuation::OpenParen {
                        Punctuation::CloseParen
                    } else {
                        Punctuation::CloseBracket
                    };
                    groups.push(Group {
                        close,
                        can_close: true,
                    });
                    self.advance();
                    Some(true)
                }
                Punctuation::CloseParen | Punctuation::CloseBracket => {
                    if groups
                        .last()
                        .is_some_and(|group| group.close == punct && group.can_close)
                    {
                        groups.pop();
                        self.advance();
                        Some(false)
                    } else {
                        None
                    }
                }
                _ => None,
            };
        }

        if let Some(keyword) = self.keyword() {
            match keyword {
                Keyword::Not | Keyword::Minus => {
                    self.advance();
                    return Some(true);
                }
                Keyword::Bitwise => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Not);
                    return Some(true);
                }
                Keyword::Convert => {
                    self.advance();
                    *pending_converts = pending_converts.saturating_add(1);
                    return Some(true);
                }
                Keyword::Load => {
                    self.advance();
                    *pending_loads = pending_loads.saturating_add(1);
                    return Some(true);
                }
                Keyword::Address => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Of);
                    return Some(true);
                }
                Keyword::Null => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Pointer);
                    let _ = self.eat_keyword(Keyword::To);
                    let _ = self.skip_type(TypeContext {
                        stop_array_length_at_or: stops.stop_array_length_at_or,
                    });
                    return Some(false);
                }
                Keyword::Some
                | Keyword::Success
                | Keyword::Failure
                | Keyword::Box
                | Keyword::Unbox => {
                    self.advance();
                    return Some(true);
                }
                Keyword::True
                | Keyword::False
                | Keyword::Nothing
                | Keyword::None
                | Keyword::This => {
                    self.advance();
                    return Some(false);
                }
                Keyword::Taking => {
                    self.advance();
                    let mut block_body = true;
                    loop {
                        if self.at_eof() {
                            break;
                        }
                        if self.eat_keyword(Keyword::Giving) {
                            block_body = false;
                            break;
                        }
                        if self.is_identifier() {
                            self.advance();
                            if self.eat_keyword(Keyword::As) {
                                let _ = self.skip_type(TypeContext::default());
                            }
                            if self.eat_keyword(Keyword::And) {
                                continue;
                            }
                            if self.eat_keyword(Keyword::Giving) {
                                block_body = false;
                            }
                            break;
                        }
                        break;
                    }
                    if block_body {
                        let scan = scan_block_contents(self.tokens, self.pos);
                        self.pos = match scan.end_pos {
                            Some(index) => index + 1,
                            None => scan.stop_pos,
                        };
                        return Some(false);
                    }
                    return Some(true);
                }
                _ => {}
            }
        }

        if self.is_identifier()
            || matches!(
                self.kind(),
                TokenKind::IntegerLiteral(_)
                    | TokenKind::DecimalLiteral(_)
                    | TokenKind::TextLiteral(_)
            )
        {
            self.advance();
            return Some(false);
        }

        None
    }

    /// Consumes one postfix or binary continuation after an operand. Returns
    /// the next `expect_operand` state, or `None` when the expression ends.
    fn scan_after_operand(
        &mut self,
        groups: &mut Vec<Group>,
        pending_converts: &mut u32,
        pending_loads: &mut u32,
        stops: ExprStops,
    ) -> Option<bool> {
        if let Some(punct) = self.punct() {
            return match punct {
                Punctuation::OpenParen | Punctuation::OpenBracket => {
                    let close = if punct == Punctuation::OpenParen {
                        Punctuation::CloseParen
                    } else {
                        Punctuation::CloseBracket
                    };
                    groups.push(Group {
                        close,
                        can_close: true,
                    });
                    self.advance();
                    Some(true)
                }
                Punctuation::Dot => {
                    self.advance();
                    if self.is_identifier() {
                        self.advance();
                    }
                    Some(false)
                }
                Punctuation::Comma if !groups.is_empty() => {
                    self.advance();
                    if let Some(group) = groups.last_mut() {
                        group.can_close = true;
                    }
                    Some(true)
                }
                Punctuation::Colon if !groups.is_empty() => {
                    self.advance();
                    Some(true)
                }
                Punctuation::Equals
                    if groups
                        .last()
                        .is_some_and(|group| group.close == Punctuation::CloseParen) =>
                {
                    self.advance();
                    Some(true)
                }
                Punctuation::CloseParen | Punctuation::CloseBracket => {
                    if groups.last().is_some_and(|group| group.close == punct) {
                        groups.pop();
                        self.advance();
                        Some(false)
                    } else {
                        None
                    }
                }
                _ => None,
            };
        }

        if let Some(keyword) = self.keyword() {
            match keyword {
                Keyword::Or | Keyword::And | Keyword::Plus | Keyword::Minus | Keyword::Modulo => {
                    self.advance();
                    return Some(true);
                }
                Keyword::Joined => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::With);
                    return Some(true);
                }
                Keyword::Multiplied | Keyword::Divided => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::By);
                    return Some(true);
                }
                Keyword::Shifted => {
                    self.advance();
                    if matches!(self.keyword(), Some(Keyword::Left | Keyword::Right)) {
                        self.advance();
                    }
                    let _ = self.eat_keyword(Keyword::By);
                    return Some(true);
                }
                Keyword::Bitwise => {
                    self.advance();
                    if !self.eat_keyword(Keyword::And)
                        && !self.eat_keyword(Keyword::Or)
                        && self.eat_keyword(Keyword::Exclusive)
                    {
                        let _ = self.eat_keyword(Keyword::Or);
                    }
                    return Some(true);
                }
                Keyword::Is => {
                    self.advance();
                    let _ = self.eat_keyword(Keyword::Not);
                    match self.keyword() {
                        Some(Keyword::Equal) => {
                            self.advance();
                            let _ = self.eat_keyword(Keyword::To);
                        }
                        Some(Keyword::Less | Keyword::Greater) => {
                            self.advance();
                            let _ = self.eat_keyword(Keyword::Than);
                        }
                        Some(Keyword::At) => {
                            self.advance();
                            if matches!(self.keyword(), Some(Keyword::Most | Keyword::Least)) {
                                self.advance();
                            }
                        }
                        _ => {}
                    }
                    return Some(true);
                }
                Keyword::To if *pending_converts > 0 => {
                    self.advance();
                    let _ = self.skip_type(TypeContext {
                        stop_array_length_at_or: stops.stop_array_length_at_or,
                    });
                    *pending_converts -= 1;
                    return Some(false);
                }
                Keyword::As if *pending_loads > 0 => {
                    self.advance();
                    let _ = self.skip_type(TypeContext {
                        stop_array_length_at_or: stops.stop_array_length_at_or,
                    });
                    *pending_loads -= 1;
                    return Some(false);
                }
                _ => {}
            }
        }

        None
    }
}

/// Result of locating the end of a block's raw token contents.
struct BlockScan {
    /// Index of the first token not part of the block: the matching `end`,
    /// the next declaration starter, or EOF.
    stop_pos: usize,
    /// Index of the matching `end` token when one was found.
    end_pos: Option<usize>,
}

/// Scans raw block contents starting at `start` until the matching `end` token
/// at depth zero, EOF, or a top-level declaration starter (a sign that the
/// block's `end` is missing). The matching `end` token itself is not consumed.
fn scan_block_contents(tokens: &[Token], start: usize) -> BlockScan {
    let mut scanner = TokenScanner::new(tokens, start);
    let mut depth: u32 = 0;
    loop {
        let kind = scanner.kind();
        if matches!(kind, TokenKind::Eof) {
            return BlockScan {
                stop_pos: scanner.pos,
                end_pos: None,
            };
        }
        if is_top_level_starter(kind) {
            return BlockScan {
                stop_pos: scanner.pos,
                end_pos: None,
            };
        }
        if matches!(kind, TokenKind::Keyword(Keyword::End)) {
            if depth == 0 {
                return BlockScan {
                    stop_pos: scanner.pos,
                    end_pos: Some(scanner.pos),
                };
            }
            depth -= 1;
            scanner.advance();
            continue;
        }
        if let TokenKind::Keyword(keyword) = kind {
            match keyword {
                Keyword::When => {
                    let after_otherwise = scanner.pos > 0
                        && matches!(
                            tokens[scanner.pos - 1].kind,
                            TokenKind::Keyword(Keyword::Otherwise)
                        );
                    if !after_otherwise {
                        depth += 1;
                    }
                }
                Keyword::Repeat
                | Keyword::Inspect
                | Keyword::Attempt
                | Keyword::Within
                | Keyword::Unsafe => depth += 1,
                Keyword::Taking if closure_is_block_body(tokens, scanner.pos) => depth += 1,
                _ => {}
            }
        }
        scanner.advance();
    }
}

/// Returns whether the `taking` closure at `taking_index` has a block body
/// (closed by `end`) rather than a single-expression `giving` body.
fn closure_is_block_body(tokens: &[Token], taking_index: usize) -> bool {
    let mut scanner = TokenScanner::new(tokens, taking_index.saturating_add(1));
    loop {
        if scanner.at_eof() {
            return true;
        }
        if scanner.eat_keyword(Keyword::Giving) {
            return false;
        }
        if scanner.is_identifier() {
            scanner.advance();
            if scanner.eat_keyword(Keyword::As) {
                let _ = scanner.skip_type(TypeContext::default());
            }
            if scanner.eat_keyword(Keyword::And) {
                continue;
            }
            if scanner.eat_keyword(Keyword::Giving) {
                return false;
            }
            return true;
        }
        return true;
    }
}

struct Parser<'a> {
    source: &'a str,
    file: FileId,
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: DiagnosticBag,
    doc_comments: Vec<DocComment>,
    next_doc: usize,
    next_id: u32,
    type_depth: u32,
    statement_depth: u32,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, file: FileId, lexed: LexOutput) -> Self {
        Self {
            source,
            file,
            tokens: lexed.tokens,
            pos: 0,
            diagnostics: lexed.diagnostics,
            doc_comments: lexed.doc_comments,
            next_doc: 0,
            next_id: 0,
            type_depth: 0,
            statement_depth: 0,
        }
    }

    fn parse_module(&mut self) -> ParseOutput {
        let module_id = self.node_id();
        let module_span = Span::new(
            self.file,
            0,
            u32::try_from(self.source.len()).unwrap_or(u32::MAX),
        );
        let mut declarations = Vec::new();

        loop {
            while matches!(self.kind(), TokenKind::Error(_)) {
                self.advance();
            }
            if self.at_eof() {
                break;
            }
            if self.at_top_level_starter() {
                let docs = self.take_docs_before(self.current().span.start());
                let before = self.pos;
                match self.parse_declaration() {
                    Some(mut declaration) => {
                        declaration.docs = docs;
                        declarations.push(declaration);
                    }
                    None => self.recover_top_level(),
                }
                if self.pos == before {
                    self.advance();
                }
            } else {
                let span = self.current().span;
                let found = self.describe_current();
                self.emit(
                    codes::UNEXPECTED_TOKEN,
                    format!("expected a declaration, found {found}"),
                    span,
                    "expected a declaration",
                );
                self.recover_top_level();
            }
        }

        let mut diagnostics = std::mem::take(&mut self.diagnostics).into_vec();
        diagnostics.sort_by_key(|diagnostic| {
            (
                diagnostic.primary.span.file().raw(),
                diagnostic.primary.span.start(),
            )
        });
        let mut bag = DiagnosticBag::new();
        bag.extend(diagnostics);

        ParseOutput {
            module: Module {
                id: module_id,
                span: module_span,
                declarations,
            },
            diagnostics: bag,
        }
    }

    fn node_id(&mut self) -> NodeId {
        let id = NodeId::from_raw(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    fn current(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn kind(&self) -> &TokenKind {
        &self.current().kind
    }

    fn peek_keyword(&self, offset: usize) -> Option<Keyword> {
        let index = self
            .pos
            .saturating_add(offset)
            .min(self.tokens.len().saturating_sub(1));
        match &self.tokens[index].kind {
            TokenKind::Keyword(keyword) => Some(*keyword),
            _ => None,
        }
    }

    fn keyword(&self) -> Option<Keyword> {
        match self.kind() {
            TokenKind::Keyword(keyword) => Some(*keyword),
            _ => None,
        }
    }

    fn at_keyword(&self, keyword: Keyword) -> bool {
        self.keyword() == Some(keyword)
    }

    fn at_punct(&self, punctuation: Punctuation) -> bool {
        matches!(self.kind(), TokenKind::Punctuation(actual) if *actual == punctuation)
    }

    fn is_identifier(&self) -> bool {
        matches!(self.kind(), TokenKind::Identifier)
    }

    fn at_eof(&self) -> bool {
        matches!(self.kind(), TokenKind::Eof)
    }

    fn at_top_level_starter(&self) -> bool {
        is_top_level_starter(self.kind())
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if !token.kind.is_eof() {
            self.pos += 1;
        }
        token
    }

    fn eat_keyword(&mut self, keyword: Keyword) -> Option<Span> {
        if self.at_keyword(keyword) {
            Some(self.advance().span)
        } else {
            None
        }
    }

    fn eat_punct(&mut self, punctuation: Punctuation) -> Option<Span> {
        if self.at_punct(punctuation) {
            Some(self.advance().span)
        } else {
            None
        }
    }

    fn prev_end(&self) -> u32 {
        if self.pos == 0 {
            0
        } else {
            self.tokens[self.pos - 1].span.end()
        }
    }

    fn span_from(&self, start: u32) -> Span {
        Span::new(self.file, start, self.prev_end().max(start))
    }

    fn token_text(&self, span: Span) -> &str {
        let start = usize::try_from(span.start()).unwrap_or(usize::MAX);
        let end = usize::try_from(span.end()).unwrap_or(usize::MAX);
        self.source.get(start..end).unwrap_or("")
    }

    fn describe_token(&self, token: &Token) -> String {
        match &token.kind {
            TokenKind::Eof => "end of file".to_owned(),
            TokenKind::Identifier => {
                format!("identifier `{}`", self.token_text(token.span))
            }
            TokenKind::Keyword(keyword) => format!("`{}`", keyword.as_str()),
            TokenKind::IntegerLiteral(value) => format!("integer literal `{value}`"),
            TokenKind::DecimalLiteral(value) => format!("decimal literal `{value}`"),
            TokenKind::TextLiteral(_) => "a text literal".to_owned(),
            TokenKind::Punctuation(punctuation) => format!("`{}`", punctuation.as_str()),
            TokenKind::Error(_) => "a lexical error".to_owned(),
        }
    }

    fn describe_current(&self) -> String {
        self.describe_token(self.current())
    }

    fn emit(
        &mut self,
        code: DiagnosticCode,
        message: String,
        span: Span,
        label: impl Into<String>,
    ) {
        self.diagnostics
            .push(Diagnostic::error(code, message, Label::new(span, label)));
    }

    fn expect_keyword(&mut self, keyword: Keyword) -> Option<Span> {
        if let Some(span) = self.eat_keyword(keyword) {
            return Some(span);
        }
        let span = self.current().span;
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_TOKEN,
            format!("expected `{}`, found {found}", keyword.as_str()),
            span,
            format!("expected `{}`", keyword.as_str()),
        );
        None
    }

    fn expect_punct(&mut self, punctuation: Punctuation) -> Option<Span> {
        if let Some(span) = self.eat_punct(punctuation) {
            return Some(span);
        }
        let span = self.current().span;
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_TOKEN,
            format!("expected `{}`, found {found}", punctuation.as_str()),
            span,
            format!("expected `{}`", punctuation.as_str()),
        );
        None
    }

    fn expect_identifier(&mut self) -> Option<Identifier> {
        if self.is_identifier() {
            let token = self.advance();
            let name = self.token_text(token.span).to_owned();
            let id = self.node_id();
            return Some(Identifier {
                id,
                span: token.span,
                name,
            });
        }
        let span = self.current().span;
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_IDENTIFIER,
            format!("expected an identifier, found {found}"),
            span,
            "expected an identifier",
        );
        None
    }

    fn expect_text_literal(&mut self) -> Option<TextLiteral> {
        if let TokenKind::TextLiteral(value) = self.kind() {
            let value = value.clone();
            let token = self.advance();
            let id = self.node_id();
            return Some(TextLiteral {
                id,
                span: token.span,
                value,
            });
        }
        let span = self.current().span;
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_TOKEN,
            format!("expected a text literal, found {found}"),
            span,
            "expected a text literal",
        );
        None
    }

    fn expect_contextual_number(&mut self) -> bool {
        let is_number = self.is_identifier() && self.token_text(self.current().span) == "number";
        if is_number {
            self.advance();
            return true;
        }
        let span = self.current().span;
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_TOKEN,
            format!("expected `number`, found {found}"),
            span,
            "expected `number`",
        );
        false
    }

    fn missing_end(&mut self, opener: Span) {
        let span = self.current().span;
        let diagnostic = Diagnostic::error(
            codes::MISSING_END,
            "expected `end` to close this block",
            Label::new(span, "expected `end` here"),
        )
        .with_secondary(Label::new(opener, "this block is not closed"));
        self.diagnostics.push(diagnostic);
    }

    fn emit_required_member(&mut self, span: Span, message: &str, label: &str) {
        self.emit(
            codes::EXPECTED_TOKEN,
            message.to_owned(),
            span,
            label.to_owned(),
        );
    }

    fn take_docs_before(&mut self, offset: u32) -> Vec<DocComment> {
        let mut docs = Vec::new();
        while self.next_doc < self.doc_comments.len() {
            let doc = &self.doc_comments[self.next_doc];
            if doc.span.start() >= offset {
                break;
            }
            docs.push(doc.clone());
            self.next_doc += 1;
        }
        docs
    }

    fn recover_top_level(&mut self) {
        while !self.at_eof() && !self.at_top_level_starter() {
            self.advance();
        }
    }

    fn recover_to_field(&mut self) {
        loop {
            if self.at_eof() || self.at_keyword(Keyword::End) || self.at_top_level_starter() {
                break;
            }
            if self.is_identifier() && self.peek_keyword(1) == Some(Keyword::Is) {
                break;
            }
            self.advance();
        }
    }

    fn recover_to_choice_case(&mut self) {
        loop {
            if self.at_eof()
                || self.at_keyword(Keyword::Case)
                || self.at_keyword(Keyword::End)
                || self.at_top_level_starter()
            {
                break;
            }
            self.advance();
        }
    }

    fn recover_to_method_boundary(&mut self) {
        loop {
            if self.at_eof()
                || self.at_keyword(Keyword::End)
                || self.at_keyword(Keyword::Define)
                || self.at_top_level_starter()
            {
                break;
            }
            self.advance();
        }
    }

    fn parse_declaration(&mut self) -> Option<Declaration> {
        let id = self.node_id();
        let start = self.current().span.start();
        let visibility = if self.eat_keyword(Keyword::Public).is_some() {
            Some(Visibility::Public)
        } else if self.eat_keyword(Keyword::Private).is_some() {
            Some(Visibility::Private)
        } else {
            None
        };

        let kind = match self.keyword() {
            Some(Keyword::Define) => {
                let opener = self.current().span;
                self.advance();
                self.parse_define(opener)?
            }
            Some(Keyword::Implement) => {
                let opener = self.current().span;
                self.advance();
                self.parse_implementation(opener)?
            }
            Some(Keyword::Constant) => {
                self.advance();
                self.parse_constant()?
            }
            Some(Keyword::Use) => {
                self.advance();
                self.parse_import()?
            }
            Some(Keyword::External) => {
                self.advance();
                self.parse_external()?
            }
            _ => {
                let span = self.current().span;
                let found = self.describe_current();
                self.emit(
                    codes::UNEXPECTED_TOKEN,
                    format!("expected a declaration, found {found}"),
                    span,
                    "expected a declaration",
                );
                self.recover_top_level();
                return None;
            }
        };

        let span = self.span_from(start);
        Some(Declaration {
            id,
            span,
            docs: Vec::new(),
            visibility,
            kind,
        })
    }

    fn parse_define(&mut self, opener: Span) -> Option<DeclarationKind> {
        match self.keyword() {
            Some(Keyword::Structure) => {
                self.advance();
                self.parse_structure(opener).map(DeclarationKind::Structure)
            }
            Some(Keyword::Choice) => {
                self.advance();
                self.parse_choice(opener).map(DeclarationKind::Choice)
            }
            Some(Keyword::Contract) => {
                self.advance();
                self.parse_contract(opener).map(DeclarationKind::Contract)
            }
            _ => self.parse_function(opener).map(DeclarationKind::Function),
        }
    }

    fn parse_function(&mut self, opener: Span) -> Option<FunctionDeclaration> {
        let name = self.expect_identifier()?;
        let generic_parameters = if self.at_keyword(Keyword::Of) {
            Some(self.parse_generic_parameters()?)
        } else {
            None
        };
        let parameters = if self.at_keyword(Keyword::With) {
            self.parse_parameter_clause()?
        } else {
            Vec::new()
        };
        self.expect_keyword(Keyword::Giving)?;
        let result = self.parse_type(TypeContext::default())?;
        let body = self.parse_block(opener);
        Some(FunctionDeclaration {
            name,
            generic_parameters,
            parameters,
            result,
            body,
        })
    }

    fn parse_structure(&mut self, opener: Span) -> Option<StructureDeclaration> {
        let name = self.expect_identifier()?;
        let generic_parameters = if self.at_keyword(Keyword::Of) {
            Some(self.parse_generic_parameters()?)
        } else {
            None
        };
        let mut fields = Vec::new();
        let mut closed = false;
        let mut close_span = None;

        loop {
            if self.at_eof() {
                break;
            }
            if let Some(span) = self.eat_keyword(Keyword::End) {
                closed = true;
                close_span = Some(span);
                break;
            }
            if self.at_top_level_starter() {
                break;
            }

            let field_id = self.node_id();
            let field_start = self.current().span.start();
            let Some(field_name) = self.expect_identifier() else {
                self.recover_to_field();
                continue;
            };
            if self.expect_keyword(Keyword::Is).is_none() {
                self.recover_to_field();
                continue;
            }
            let Some(field_type) = self.parse_type(TypeContext::default()) else {
                self.recover_to_field();
                continue;
            };
            let span = self.span_from(field_start);
            fields.push(FieldDeclaration {
                id: field_id,
                span,
                name: field_name,
                ty: field_type,
            });
        }

        if !closed {
            self.missing_end(opener);
        }
        if fields.is_empty() {
            let span = close_span.unwrap_or(self.current().span);
            self.emit_required_member(
                span,
                "a structure must declare at least one field",
                "expected a field declaration",
            );
        }
        Some(StructureDeclaration {
            name,
            generic_parameters,
            fields,
        })
    }

    fn parse_choice(&mut self, opener: Span) -> Option<ChoiceDeclaration> {
        let name = self.expect_identifier()?;
        let generic_parameters = if self.at_keyword(Keyword::Of) {
            Some(self.parse_generic_parameters()?)
        } else {
            None
        };
        let mut cases = Vec::new();
        let mut closed = false;
        let mut close_span = None;

        loop {
            if self.at_eof() {
                break;
            }
            if self.at_keyword(Keyword::Case) {
                let before = self.pos;
                match self.parse_case() {
                    Some(case) => cases.push(case),
                    None => self.recover_to_choice_case(),
                }
                if self.pos == before {
                    self.advance();
                }
                continue;
            }
            if let Some(span) = self.eat_keyword(Keyword::End) {
                closed = true;
                close_span = Some(span);
                break;
            }
            if self.at_top_level_starter() {
                break;
            }
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::EXPECTED_TOKEN,
                format!("expected `case` or `end`, found {found}"),
                span,
                "expected `case` or `end`",
            );
            self.recover_to_choice_case();
        }

        if !closed {
            self.missing_end(opener);
        }
        if cases.is_empty() {
            let span = close_span.unwrap_or(self.current().span);
            self.emit_required_member(
                span,
                "a choice must declare at least one case",
                "expected a case declaration",
            );
        }
        Some(ChoiceDeclaration {
            name,
            generic_parameters,
            cases,
        })
    }

    fn parse_case(&mut self) -> Option<CaseDeclaration> {
        let id = self.node_id();
        let start = self.current().span.start();
        self.expect_keyword(Keyword::Case)?;
        let name = self.expect_identifier()?;
        let mut fields = Vec::new();
        if self.eat_keyword(Keyword::With).is_some() {
            fields.push(self.parse_case_field()?);
            while self.eat_keyword(Keyword::And).is_some() {
                fields.push(self.parse_case_field()?);
            }
        }
        let span = self.span_from(start);
        Some(CaseDeclaration {
            id,
            span,
            name,
            fields,
        })
    }

    fn parse_case_field(&mut self) -> Option<CaseField> {
        let id = self.node_id();
        let start = self.current().span.start();
        let name = self.expect_identifier()?;
        self.expect_keyword(Keyword::As)?;
        let ty = self.parse_type(TypeContext::default())?;
        let span = self.span_from(start);
        Some(CaseField { id, span, name, ty })
    }

    fn parse_contract(&mut self, opener: Span) -> Option<ContractDeclaration> {
        let name = self.expect_identifier()?;
        let generic_parameters = if self.at_keyword(Keyword::Of) {
            Some(self.parse_generic_parameters()?)
        } else {
            None
        };
        let mut supercontracts = Vec::new();
        if self.eat_keyword(Keyword::Following).is_some() {
            supercontracts.push(self.parse_qualified_name()?);
            while self.eat_keyword(Keyword::And).is_some() {
                supercontracts.push(self.parse_qualified_name()?);
            }
        }

        let mut methods = Vec::new();
        let mut closed = false;
        let mut close_span = None;
        loop {
            if self.at_eof() {
                break;
            }
            if let Some(span) = self.eat_keyword(Keyword::End) {
                closed = true;
                close_span = Some(span);
                break;
            }
            if self.at_keyword(Keyword::Define) {
                match self.parse_method_signature() {
                    Some(method) => methods.push(method),
                    None => self.recover_to_method_boundary(),
                }
                continue;
            }
            if self.at_top_level_starter() {
                break;
            }
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::EXPECTED_TOKEN,
                format!("expected `define` or `end`, found {found}"),
                span,
                "expected `define` or `end`",
            );
            self.recover_to_method_boundary();
        }

        if !closed {
            self.missing_end(opener);
        }
        if methods.is_empty() {
            let span = close_span.unwrap_or(self.current().span);
            self.emit_required_member(
                span,
                "a contract must declare at least one method",
                "expected a method signature",
            );
        }
        Some(ContractDeclaration {
            name,
            generic_parameters,
            supercontracts,
            methods,
        })
    }

    fn parse_method_signature(&mut self) -> Option<MethodSignature> {
        let id = self.node_id();
        let start = self.current().span.start();
        self.expect_keyword(Keyword::Define)?;
        let name = self.expect_identifier()?;
        let parameters = if self.at_keyword(Keyword::With) {
            self.parse_method_parameter_clause()?
        } else {
            Vec::new()
        };
        self.expect_keyword(Keyword::Giving)?;
        let result = self.parse_type(TypeContext::default())?;
        let span = self.span_from(start);
        Some(MethodSignature {
            id,
            span,
            name,
            parameters,
            result,
        })
    }

    fn parse_implementation(&mut self, opener: Span) -> Option<DeclarationKind> {
        let contract = self.parse_contract_type()?;
        self.expect_keyword(Keyword::For)?;
        let target = self.parse_type(TypeContext::default())?;

        let mut methods = Vec::new();
        let mut closed = false;
        let mut close_span = None;
        loop {
            if self.at_eof() {
                break;
            }
            if let Some(span) = self.eat_keyword(Keyword::End) {
                closed = true;
                close_span = Some(span);
                break;
            }
            if self.at_keyword(Keyword::Define) {
                match self.parse_method_definition() {
                    Some(method) => methods.push(method),
                    None => self.recover_to_method_boundary(),
                }
                continue;
            }
            if self.at_top_level_starter() {
                break;
            }
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::EXPECTED_TOKEN,
                format!("expected `define` or `end`, found {found}"),
                span,
                "expected `define` or `end`",
            );
            self.recover_to_method_boundary();
        }

        if !closed {
            self.missing_end(opener);
        }
        if methods.is_empty() {
            let span = close_span.unwrap_or(self.current().span);
            self.emit_required_member(
                span,
                "an implementation must define at least one method",
                "expected a method definition",
            );
        }
        Some(DeclarationKind::Implementation(ImplementationDeclaration {
            contract,
            target,
            methods,
        }))
    }

    fn parse_method_definition(&mut self) -> Option<MethodDefinition> {
        let id = self.node_id();
        let start = self.current().span.start();
        let opener = self.current().span;
        self.expect_keyword(Keyword::Define)?;
        let name = self.expect_identifier()?;
        let parameters = if self.at_keyword(Keyword::With) {
            self.parse_method_parameter_clause()?
        } else {
            Vec::new()
        };
        self.expect_keyword(Keyword::Giving)?;
        let result = self.parse_type(TypeContext::default())?;
        let body = self.parse_block(opener);
        let span = self.span_from(start);
        Some(MethodDefinition {
            id,
            span,
            name,
            parameters,
            result,
            body,
        })
    }

    fn parse_contract_type(&mut self) -> Option<ContractType> {
        let id = self.node_id();
        let start = self.current().span.start();
        let name = self.parse_qualified_name()?;
        let mut arguments = Vec::new();
        if self.eat_keyword(Keyword::Of).is_some() {
            arguments.push(self.parse_type(TypeContext::default())?);
            while self.eat_punct(Punctuation::Comma).is_some() {
                arguments.push(self.parse_type(TypeContext::default())?);
            }
        }
        let span = self.span_from(start);
        Some(ContractType {
            id,
            span,
            name,
            arguments,
        })
    }

    fn parse_constant(&mut self) -> Option<DeclarationKind> {
        let name = self.expect_identifier()?;
        let ty = if self.eat_keyword(Keyword::As).is_some() {
            Some(self.parse_type(TypeContext::default())?)
        } else {
            None
        };
        self.expect_punct(Punctuation::Equals)?;
        let value = self.parse_deferred_expression(ExprStops::constant_initializer());
        Some(DeclarationKind::Constant(ConstantDeclaration {
            name,
            ty,
            value,
        }))
    }

    fn parse_import(&mut self) -> Option<DeclarationKind> {
        self.expect_keyword(Keyword::Module)?;
        let module = self.expect_identifier()?;
        let from_path = if self.eat_keyword(Keyword::From).is_some() {
            Some(self.expect_text_literal()?)
        } else {
            None
        };
        let alias = if self.eat_keyword(Keyword::As).is_some() {
            Some(self.expect_identifier()?)
        } else {
            None
        };
        Some(DeclarationKind::Import(ImportDeclaration {
            module,
            from_path,
            alias,
        }))
    }

    fn parse_external(&mut self) -> Option<DeclarationKind> {
        let symbol = self.expect_text_literal()?;
        self.expect_keyword(Keyword::Function)?;
        let name = self.expect_identifier()?;
        let parameters = if self.at_keyword(Keyword::With) {
            self.parse_parameter_clause()?
        } else {
            Vec::new()
        };
        self.expect_keyword(Keyword::Giving)?;
        let result = self.parse_type(TypeContext::default())?;
        Some(DeclarationKind::External(ExternalDeclaration {
            symbol,
            name,
            parameters,
            result,
        }))
    }

    fn parse_generic_parameters(&mut self) -> Option<GenericParameters> {
        let id = self.node_id();
        let start = self.current().span.start();
        self.expect_keyword(Keyword::Of)?;
        let mut parameters = vec![self.parse_type_parameter()?];
        while self.eat_punct(Punctuation::Comma).is_some() {
            parameters.push(self.parse_type_parameter()?);
        }
        let span = self.span_from(start);
        Some(GenericParameters {
            id,
            span,
            parameters,
        })
    }

    fn parse_type_parameter(&mut self) -> Option<TypeParameter> {
        let id = self.node_id();
        let start = self.current().span.start();
        let name = self.expect_identifier()?;
        let mut bounds = Vec::new();
        if self.eat_keyword(Keyword::Following).is_some() {
            bounds.push(self.parse_qualified_name()?);
            while self.eat_keyword(Keyword::And).is_some() {
                bounds.push(self.parse_qualified_name()?);
            }
        }
        let span = self.span_from(start);
        Some(TypeParameter {
            id,
            span,
            name,
            bounds,
        })
    }

    fn parse_qualified_name(&mut self) -> Option<QualifiedName> {
        let id = self.node_id();
        let start = self.current().span.start();
        let first = self.expect_identifier()?;
        let mut segments = vec![first];
        while self.eat_punct(Punctuation::Dot).is_some() {
            segments.push(self.expect_identifier()?);
        }
        let span = self.span_from(start);
        Some(QualifiedName { id, span, segments })
    }

    fn parse_parameter_clause(&mut self) -> Option<Vec<Parameter>> {
        self.expect_keyword(Keyword::With)?;
        let mut parameters = vec![self.parse_parameter()?];
        while self.eat_keyword(Keyword::And).is_some() {
            parameters.push(self.parse_parameter()?);
        }
        Some(parameters)
    }

    fn parse_parameter(&mut self) -> Option<Parameter> {
        let id = self.node_id();
        let start = self.current().span.start();
        let name = self.expect_identifier()?;
        self.expect_keyword(Keyword::As)?;
        let ty = self.parse_type(TypeContext::default())?;
        let span = self.span_from(start);
        Some(Parameter { id, span, name, ty })
    }

    fn parse_method_parameter_clause(&mut self) -> Option<Vec<MethodParameter>> {
        self.expect_keyword(Keyword::With)?;
        let mut parameters = vec![self.parse_method_parameter()?];
        while self.eat_keyword(Keyword::And).is_some() {
            parameters.push(self.parse_method_parameter()?);
        }
        Some(parameters)
    }

    fn parse_method_parameter(&mut self) -> Option<MethodParameter> {
        if let Some(mode) = match self.keyword() {
            Some(Keyword::Changing) => Some(ReceiverMode::Changing),
            Some(Keyword::Owning) => Some(ReceiverMode::Owning),
            _ => None,
        } {
            let id = self.node_id();
            let start = self.current().span.start();
            self.advance();
            self.expect_keyword(Keyword::This)?;
            let span = self.span_from(start);
            return Some(MethodParameter::Receiver(ReceiverParameter {
                id,
                span,
                mode,
            }));
        }
        Some(MethodParameter::Value(self.parse_parameter()?))
    }

    fn parse_type(&mut self, context: TypeContext) -> Option<Type> {
        if self.type_depth >= MAX_TYPE_DEPTH {
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::NESTING_TOO_DEEP,
                format!(
                    "type nesting exceeds the maximum depth of {MAX_TYPE_DEPTH}, found {found}"
                ),
                span,
                "type is nested too deeply",
            );
            return None;
        }
        self.type_depth += 1;
        let result = self.parse_type_inner(context);
        self.type_depth -= 1;
        result
    }

    fn parse_type_inner(&mut self, context: TypeContext) -> Option<Type> {
        let id = self.node_id();
        let start = self.current().span.start();

        let kind = if let Some(keyword) = self.keyword() {
            match keyword {
                Keyword::Borrowed => {
                    self.advance();
                    let inner = self.parse_type(context)?;
                    TypeKind::Borrowed(Box::new(inner))
                }
                Keyword::Changing => {
                    self.advance();
                    let inner = self.parse_type(context)?;
                    TypeKind::Changing(Box::new(inner))
                }
                Keyword::Shared => {
                    self.advance();
                    let inner = self.parse_type(context)?;
                    TypeKind::Shared(Box::new(inner))
                }
                Keyword::Whole => {
                    self.advance();
                    if !self.expect_contextual_number() {
                        return None;
                    }
                    TypeKind::WholeNumber
                }
                Keyword::Natural => {
                    self.advance();
                    if !self.expect_contextual_number() {
                        return None;
                    }
                    TypeKind::NaturalNumber
                }
                Keyword::Small => {
                    self.advance();
                    self.expect_keyword(Keyword::Whole)?;
                    if !self.expect_contextual_number() {
                        return None;
                    }
                    TypeKind::SmallWholeNumber
                }
                Keyword::Byte => {
                    self.advance();
                    TypeKind::Byte
                }
                Keyword::Decimal => {
                    self.advance();
                    TypeKind::Decimal
                }
                Keyword::Truth => {
                    self.advance();
                    TypeKind::Truth
                }
                Keyword::Text => {
                    self.advance();
                    TypeKind::Text
                }
                Keyword::Nothing => {
                    self.advance();
                    TypeKind::Nothing
                }
                Keyword::SelfType => {
                    self.advance();
                    TypeKind::SelfType
                }
                Keyword::Option => {
                    self.advance();
                    self.expect_keyword(Keyword::Of)?;
                    let inner = self.parse_type(context)?;
                    TypeKind::Option(Box::new(inner))
                }
                Keyword::List => {
                    self.advance();
                    self.expect_keyword(Keyword::Of)?;
                    let inner = self.parse_type(context)?;
                    TypeKind::List(Box::new(inner))
                }
                Keyword::Box => {
                    self.advance();
                    self.expect_keyword(Keyword::Of)?;
                    let inner = self.parse_type(context)?;
                    TypeKind::Boxed(Box::new(inner))
                }
                Keyword::Result => {
                    self.advance();
                    self.expect_keyword(Keyword::Of)?;
                    let success = self.parse_type(TypeContext {
                        stop_array_length_at_or: true,
                    })?;
                    self.expect_keyword(Keyword::Or)?;
                    let failure = self.parse_type(context)?;
                    TypeKind::Result {
                        success: Box::new(success),
                        failure: Box::new(failure),
                    }
                }
                Keyword::Map => {
                    self.advance();
                    self.expect_keyword(Keyword::From)?;
                    let key = self.parse_type(context)?;
                    self.expect_keyword(Keyword::To)?;
                    let value = self.parse_type(context)?;
                    TypeKind::Map {
                        key: Box::new(key),
                        value: Box::new(value),
                    }
                }
                Keyword::Array => {
                    self.advance();
                    self.expect_keyword(Keyword::Of)?;
                    let element = self.parse_type(context)?;
                    self.expect_keyword(Keyword::With)?;
                    let length = self.parse_deferred_expression(ExprStops::array_length(
                        context.stop_array_length_at_or,
                    ));
                    TypeKind::Array {
                        element: Box::new(element),
                        length,
                    }
                }
                Keyword::Function => {
                    self.advance();
                    self.expect_keyword(Keyword::From)?;
                    self.expect_punct(Punctuation::OpenParen)?;
                    let mut parameters = Vec::new();
                    if !self.at_punct(Punctuation::CloseParen) {
                        parameters.push(self.parse_type(context)?);
                        while self.eat_punct(Punctuation::Comma).is_some() {
                            parameters.push(self.parse_type(context)?);
                        }
                    }
                    self.expect_punct(Punctuation::CloseParen)?;
                    self.expect_keyword(Keyword::To)?;
                    let result = self.parse_type(context)?;
                    TypeKind::Function {
                        parameters,
                        result: Box::new(result),
                    }
                }
                Keyword::Raw => {
                    self.advance();
                    self.expect_keyword(Keyword::Pointer)?;
                    self.expect_keyword(Keyword::To)?;
                    let inner = self.parse_type(context)?;
                    TypeKind::RawPointer(Box::new(inner))
                }
                _ => {
                    let span = self.current().span;
                    let found = self.describe_current();
                    self.emit(
                        codes::EXPECTED_TYPE,
                        format!("expected a type, found {found}"),
                        span,
                        "expected a type",
                    );
                    return None;
                }
            }
        } else if self.is_identifier() {
            let name = self.parse_qualified_name()?;
            let mut arguments = Vec::new();
            if self.eat_keyword(Keyword::Of).is_some() {
                arguments.push(self.parse_type(context)?);
                while self.eat_punct(Punctuation::Comma).is_some() {
                    arguments.push(self.parse_type(context)?);
                }
            }
            TypeKind::Named { name, arguments }
        } else {
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::EXPECTED_TYPE,
                format!("expected a type, found {found}"),
                span,
                "expected a type",
            );
            return None;
        };

        let span = self.span_from(start);
        Some(Type { id, span, kind })
    }

    fn parse_deferred_expression(&mut self, stops: ExprStops) -> DeferredExpression {
        let id = self.node_id();
        let start_span = self.current().span;
        let (consumed, end_pos) = {
            let mut scanner = TokenScanner::new(&self.tokens, self.pos);
            let consumed = scanner.skip_expression(stops);
            (consumed, scanner.pos)
        };
        if consumed {
            let end_span = self.tokens[end_pos - 1].span;
            let span = start_span.join(end_span).unwrap_or(start_span);
            self.pos = end_pos;
            return DeferredExpression { id, span };
        }
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_EXPRESSION,
            format!("expected an expression, found {found}"),
            start_span,
            "expected an expression",
        );
        DeferredExpression {
            id,
            span: Span::empty(self.file, start_span.start()),
        }
    }

    fn parse_deferred_pattern(&mut self) -> DeferredPattern {
        let id = self.node_id();
        let start_span = self.current().span;
        let (consumed, end_pos) = {
            let mut scanner = TokenScanner::new(&self.tokens, self.pos);
            let consumed = scanner.skip_pattern();
            (consumed, scanner.pos)
        };
        if consumed {
            let end_span = self.tokens[end_pos - 1].span;
            let span = start_span.join(end_span).unwrap_or(start_span);
            self.pos = end_pos;
            return DeferredPattern { id, span };
        }
        let found = self.describe_current();
        self.emit(
            codes::EXPECTED_PATTERN,
            format!("expected a pattern, found {found}"),
            start_span,
            "expected a pattern",
        );
        DeferredPattern {
            id,
            span: Span::empty(self.file, start_span.start()),
        }
    }

    fn parse_statement_expression(&mut self) -> DeferredExpression {
        self.parse_deferred_expression(ExprStops::statement_expression())
    }

    fn empty_deferred_expression(&mut self) -> DeferredExpression {
        let id = self.node_id();
        let offset = self.current().span.start();
        DeferredExpression {
            id,
            span: Span::empty(self.file, offset),
        }
    }

    fn at_block_terminator(&self) -> bool {
        self.at_eof()
            || self.at_top_level_starter()
            || matches!(
                self.keyword(),
                Some(Keyword::End | Keyword::Otherwise | Keyword::Case)
            )
    }

    fn starts_statement(&self) -> bool {
        if starts_expression(self.kind()) {
            return true;
        }
        matches!(
            self.keyword(),
            Some(
                Keyword::Remember
                    | Keyword::Set
                    | Keyword::Show
                    | Keyword::Give
                    | Keyword::When
                    | Keyword::Repeat
                    | Keyword::Inspect
                    | Keyword::Attempt
                    | Keyword::Within
                    | Keyword::Unsafe
                    | Keyword::Stop
                    | Keyword::Continue
                    | Keyword::Store
            )
        )
    }

    fn recover_statement(&mut self) {
        if self.at_block_terminator() {
            return;
        }
        self.advance();
        while !self.at_block_terminator() && !self.starts_statement() {
            self.advance();
        }
    }

    /// Parses the statements of a block up to `end`, `otherwise`, `case`, a
    /// top-level declaration starter, or EOF. The terminator is not consumed.
    fn parse_block_content(&mut self) -> Block {
        let id = self.node_id();
        let start = self.current().span.start();
        let mut statements = Vec::new();
        loop {
            while matches!(self.kind(), TokenKind::Error(_)) {
                self.advance();
            }
            if self.at_block_terminator() {
                break;
            }
            match self.parse_statement() {
                Some(statement) => statements.push(statement),
                None => self.recover_statement(),
            }
        }
        let limit = self.current().span.start().max(start);
        let span = Span::new(self.file, start, limit);
        Block {
            id,
            span,
            statements,
            end_span: None,
        }
    }

    /// Parses a block that owns its closing `end` (function/method body, loop
    /// body, `within scratch region` and `unsafe`).
    fn parse_terminated_block(&mut self, opener: Span) -> Block {
        let mut block = self.parse_block_content();
        if let Some(end) = self.eat_keyword(Keyword::End) {
            block.end_span = Some(end);
            block.span = Span::new(self.file, block.span.start(), end.end());
        } else {
            self.missing_end(opener);
        }
        block
    }

    fn parse_block(&mut self, opener: Span) -> Block {
        self.parse_terminated_block(opener)
    }

    fn parse_statement(&mut self) -> Option<Statement> {
        let keyword = self.keyword();
        let block_statement = matches!(
            keyword,
            Some(
                Keyword::When
                    | Keyword::Repeat
                    | Keyword::Inspect
                    | Keyword::Attempt
                    | Keyword::Within
                    | Keyword::Unsafe
            )
        );
        if block_statement && self.statement_depth >= MAX_STATEMENT_DEPTH {
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::NESTING_TOO_DEEP,
                format!(
                    "statement nesting exceeds the maximum depth of {MAX_STATEMENT_DEPTH}, found {found}"
                ),
                span,
                "statement is nested too deeply",
            );
            self.skip_balanced_construct();
            return None;
        }

        let id = self.node_id();
        let start = self.current().span.start();
        let kind = match keyword {
            Some(Keyword::Remember) => {
                StatementKind::Remember(self.parse_remember_statement()?)
            }
            Some(Keyword::Set) => StatementKind::Set(self.parse_set_statement()),
            Some(Keyword::Show) => {
                self.advance();
                StatementKind::Show(self.parse_statement_expression())
            }
            Some(Keyword::Give) => {
                StatementKind::GiveBack(self.parse_give_back_statement())
            }
            Some(Keyword::When) => {
                self.statement_depth += 1;
                let statement = self.parse_when_statement();
                self.statement_depth -= 1;
                StatementKind::When(statement)
            }
            Some(Keyword::Repeat) => {
                self.statement_depth += 1;
                let statement = self.parse_repeat_statement();
                self.statement_depth -= 1;
                StatementKind::Repeat(statement?)
            }
            Some(Keyword::Inspect) => {
                self.statement_depth += 1;
                let statement = self.parse_inspect_statement();
                self.statement_depth -= 1;
                StatementKind::Inspect(statement)
            }
            Some(Keyword::Attempt) => {
                self.statement_depth += 1;
                let statement = self.parse_attempt_statement();
                self.statement_depth -= 1;
                StatementKind::Attempt(statement?)
            }
            Some(Keyword::Within) => {
                self.statement_depth += 1;
                let body = self.parse_within_statement();
                self.statement_depth -= 1;
                StatementKind::WithinScratch(body)
            }
            Some(Keyword::Unsafe) => {
                self.statement_depth += 1;
                let body = self.parse_unsafe_statement();
                self.statement_depth -= 1;
                StatementKind::Unsafe(body)
            }
            Some(Keyword::Stop) => {
                self.advance();
                self.expect_keyword(Keyword::Repeating);
                StatementKind::StopRepeating
            }
            Some(Keyword::Continue) => {
                self.advance();
                self.expect_keyword(Keyword::Repeating);
                StatementKind::ContinueRepeating
            }
            Some(Keyword::Store) => StatementKind::Store(self.parse_store_statement()?),
            _ if starts_expression(self.kind()) => {
                StatementKind::Expression(self.parse_statement_expression())
            }
            _ => {
                let span = self.current().span;
                let found = self.describe_current();
                self.emit(
                    codes::UNEXPECTED_TOKEN,
                    format!("expected a statement, found {found}"),
                    span,
                    "expected a statement",
                );
                return None;
            }
        };
        let span = self.span_from(start);
        Some(Statement { id, span, kind })
    }

    fn parse_remember_statement(&mut self) -> Option<RememberStatement> {
        self.expect_keyword(Keyword::Remember)?;
        let name = self.expect_identifier()?;
        let ty = if self.eat_keyword(Keyword::As).is_some() {
            Some(self.parse_type(TypeContext::default())?)
        } else {
            None
        };
        self.expect_punct(Punctuation::Equals);
        let value = self.parse_statement_expression();
        Some(RememberStatement { name, ty, value })
    }

    fn parse_set_statement(&mut self) -> SetStatement {
        self.expect_keyword(Keyword::Set);
        let target = self.parse_statement_expression();
        self.expect_keyword(Keyword::To);
        let value = self.parse_statement_expression();
        SetStatement { target, value }
    }

    fn parse_give_back_statement(&mut self) -> Option<DeferredExpression> {
        self.expect_keyword(Keyword::Give);
        self.expect_keyword(Keyword::Back);
        if starts_expression(self.kind()) {
            Some(self.parse_statement_expression())
        } else {
            None
        }
    }

    fn parse_when_statement(&mut self) -> WhenStatement {
        let opener = self.current().span;
        self.expect_keyword(Keyword::When);
        let first_condition = self.parse_statement_expression();
        let first_block = self.parse_block_content();
        let first_branch_id = self.node_id();
        let first_branch = WhenBranch {
            id: first_branch_id,
            span: Span::new(
                self.file,
                opener.start(),
                first_block.span.end().max(opener.start()),
            ),
            condition: first_condition,
            block: first_block,
        };
        let mut branches = vec![first_branch];
        let mut otherwise = None;

        loop {
            if !self.at_keyword(Keyword::Otherwise) {
                break;
            }
            let branch_start = self.current().span.start();
            self.advance();
            if self.at_keyword(Keyword::When) {
                self.advance();
                let condition = self.parse_statement_expression();
                let block = self.parse_block_content();
                let branch_id = self.node_id();
                let span = Span::new(
                    self.file,
                    branch_start,
                    block.span.end().max(branch_start),
                );
                branches.push(WhenBranch {
                    id: branch_id,
                    span,
                    condition,
                    block,
                });
            } else {
                otherwise = Some(self.parse_block_content());
                break;
            }
        }

        let end_span = if let Some(end) = self.eat_keyword(Keyword::End) {
            Some(end)
        } else {
            self.missing_end(opener);
            None
        };
        WhenStatement {
            branches,
            otherwise,
            end_span,
        }
    }

    fn parse_repeat_statement(&mut self) -> Option<RepeatStatement> {
        let opener = self.current().span;
        self.expect_keyword(Keyword::Repeat);
        let clause = if self.eat_keyword(Keyword::For).is_some() {
            self.expect_keyword(Keyword::Each);
            let changing = self.eat_keyword(Keyword::Changing).is_some();
            let variable = self.expect_identifier()?;
            if self.eat_keyword(Keyword::In).is_some() {
                let moving = self.eat_keyword(Keyword::Moving).is_some();
                let collection = self.parse_statement_expression();
                RepeatClause::ForEach {
                    changing,
                    variable,
                    moving,
                    collection,
                }
            } else if self.at_keyword(Keyword::From) {
                if changing {
                    let span = self.current().span;
                    self.emit(
                        codes::EXPECTED_TOKEN,
                        "expected `in` after a `changing` loop variable, found `from`".to_owned(),
                        span,
                        "expected `in`",
                    );
                }
                self.advance();
                let from = self.parse_statement_expression();
                self.expect_keyword(Keyword::To);
                let to = self.parse_statement_expression();
                RepeatClause::Range {
                    variable,
                    from,
                    to,
                }
            } else {
                let span = self.current().span;
                let found = self.describe_current();
                self.emit(
                    codes::EXPECTED_TOKEN,
                    format!("expected `from` or `in`, found {found}"),
                    span,
                    "expected `from` or `in`",
                );
                let collection = self.empty_deferred_expression();
                RepeatClause::ForEach {
                    changing,
                    variable,
                    moving: false,
                    collection,
                }
            }
        } else if self.eat_keyword(Keyword::While).is_some() {
            let condition = self.parse_statement_expression();
            RepeatClause::While { condition }
        } else {
            let span = self.current().span;
            let found = self.describe_current();
            self.emit(
                codes::EXPECTED_TOKEN,
                format!("expected `for` or `while`, found {found}"),
                span,
                "expected `for` or `while`",
            );
            let condition = self.empty_deferred_expression();
            RepeatClause::While { condition }
        };
        let body = self.parse_terminated_block(opener);
        Some(RepeatStatement { clause, body })
    }

    fn parse_inspect_statement(&mut self) -> InspectStatement {
        let opener = self.current().span;
        self.expect_keyword(Keyword::Inspect);
        let moving = self.eat_keyword(Keyword::Moving).is_some();
        let value = self.parse_statement_expression();
        let mut cases = Vec::new();
        while self.at_keyword(Keyword::Case) {
            let case_start = self.current().span.start();
            let case_id = self.node_id();
            self.advance();
            let pattern = self.parse_deferred_pattern();
            let block = self.parse_block_content();
            let span = Span::new(self.file, case_start, block.span.end().max(case_start));
            cases.push(InspectCase {
                id: case_id,
                span,
                pattern,
                block,
            });
        }
        let otherwise = if self.at_keyword(Keyword::Otherwise) {
            self.advance();
            Some(self.parse_block_content())
        } else {
            None
        };
        let end_span = if let Some(end) = self.eat_keyword(Keyword::End) {
            Some(end)
        } else {
            self.missing_end(opener);
            None
        };
        if cases.is_empty() {
            let span = end_span.unwrap_or_else(|| self.current().span);
            self.emit_required_member(
                span,
                "an inspect statement must have at least one case",
                "expected `case`",
            );
        }
        InspectStatement {
            moving,
            value,
            cases,
            otherwise,
            end_span,
        }
    }

    fn parse_attempt_statement(&mut self) -> Option<AttemptStatement> {
        let opener = self.current().span;
        self.expect_keyword(Keyword::Attempt);
        let value = self.parse_statement_expression();
        let binding = if self.eat_keyword(Keyword::As).is_some() {
            Some(self.expect_identifier()?)
        } else {
            None
        };
        self.expect_keyword(Keyword::Otherwise);
        let handler = self.expect_identifier()?;
        let otherwise = self.parse_block_content();
        let end_span = if let Some(end) = self.eat_keyword(Keyword::End) {
            Some(end)
        } else {
            self.missing_end(opener);
            None
        };
        Some(AttemptStatement {
            value,
            binding,
            handler,
            otherwise,
            end_span,
        })
    }

    fn parse_within_statement(&mut self) -> Block {
        let opener = self.current().span;
        self.expect_keyword(Keyword::Within);
        self.expect_keyword(Keyword::Scratch);
        self.expect_keyword(Keyword::Region);
        self.parse_terminated_block(opener)
    }

    fn parse_unsafe_statement(&mut self) -> Block {
        let opener = self.current().span;
        self.expect_keyword(Keyword::Unsafe);
        self.parse_terminated_block(opener)
    }

    fn parse_store_statement(&mut self) -> Option<StoreStatement> {
        self.expect_keyword(Keyword::Store);
        let value = self.parse_statement_expression();
        self.expect_keyword(Keyword::Into);
        let pointer = self.parse_statement_expression();
        self.expect_keyword(Keyword::As);
        let ty = self.parse_type(TypeContext::default())?;
        Some(StoreStatement {
            value,
            pointer,
            ty,
        })
    }

    /// Skips a block-bearing statement starting at its opener keyword, up to
    /// and including its matching `end`. Used at the statement nesting limit so
    /// adversarial nesting is rejected without unbounded recursion.
    fn skip_balanced_construct(&mut self) {
        let mut depth: u32 = 0;
        while !self.at_eof() {
            if depth == 0 && self.at_top_level_starter() {
                break;
            }
            let keyword = self.keyword();
            let after_otherwise = self.pos > 0
                && matches!(
                    self.tokens[self.pos - 1].kind,
                    TokenKind::Keyword(Keyword::Otherwise)
                );
            let closure_block = keyword == Some(Keyword::Taking)
                && closure_is_block_body(&self.tokens, self.pos);
            match keyword {
                Some(Keyword::When) if !after_otherwise => depth = depth.saturating_add(1),
                Some(
                    Keyword::Repeat
                    | Keyword::Inspect
                    | Keyword::Attempt
                    | Keyword::Within
                    | Keyword::Unsafe,
                ) => depth = depth.saturating_add(1),
                Some(Keyword::Taking) if closure_block => depth = depth.saturating_add(1),
                Some(Keyword::End) => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    self.advance();
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                _ => {}
            }
            self.advance();
        }
    }
}
