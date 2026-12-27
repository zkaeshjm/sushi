#![forbid(unsafe_code)]
//! Lexing and parsing for the Sushi compiler.
//!
//! The lexer turns validated UTF-8 source text into a complete token stream
//! with exact byte spans. Whitespace and comments are insignificant and
//! produce no tokens; documentation comments are collected separately.
//! Lexical errors never abort lexing: each malformed lexeme becomes an error
//! token, every error carries a diagnostic with a stable code from
//! [`sushi_diagnostics::codes`], and scanning resumes at the next plausible
//! token boundary.
//!
//! Milestone 2.4 completes the untyped frontend: the recursive-descent parser
//! covers declarations, types, statements, expressions with explicit
//! precedence and associativity, places and the full pattern grammar. Type,
//! expression, pattern and statement nesting is bounded so adversarial input
//! produces an `E0106` diagnostic rather than exhausting the stack. The debug
//! printer emits canonical parseable source for the entire AST.

pub mod ast;
mod debug_printer;
mod lexer;
mod parser;
mod token;

pub use ast::{
    Argument, AttemptStatement, BinaryOperator, Block, CaseDeclaration, CaseField,
    ChoiceDeclaration, ClosureBody, ClosureExpression, ClosureParameter, CollectionEntry,
    ConstantDeclaration, ContractDeclaration, ContractType, DecimalValue, Declaration,
    DeclarationKind, Expression, ExpressionKind, ExternalDeclaration, FieldDeclaration,
    FunctionDeclaration, GenericParameters, Identifier, ImplementationDeclaration,
    ImportDeclaration, InspectCase, InspectStatement, Literal, MethodDefinition, MethodParameter,
    MethodSignature, Module, NodeId, Parameter, Pattern, PatternKind, PatternLiteral, Place,
    PlaceKind, QualifiedName, ReceiverMode, ReceiverParameter, RememberStatement, RepeatClause,
    RepeatStatement, SetStatement, Statement, StatementKind, StoreStatement, StructureDeclaration,
    TextLiteral, Type, TypeKind, TypeParameter, UnaryOperator, Visibility, WhenBranch,
    WhenStatement,
};
pub use debug_printer::debug_print;
pub use lexer::{LexOutput, lex, lex_file};
pub use parser::{ParseOutput, parse, parse_file};
pub use token::{DocComment, Keyword, LexErrorKind, Punctuation, Token, TokenKind};
