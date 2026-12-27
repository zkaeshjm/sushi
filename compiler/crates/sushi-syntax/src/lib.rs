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
//! Milestone 2.2 adds the untyped AST and a recursive-descent parser for
//! top-level declarations, signatures and the complete type grammar. Type
//! nesting is bounded so adversarial input produces a diagnostic rather than
//! exhausting the stack. Function and method bodies, constant initialisers and
//! `array ... with <expression>` lengths are captured as raw source spans;
//! statement and expression parsing arrive in milestones 2.3 and 2.4.

pub mod ast;
mod lexer;
mod parser;
mod token;

pub use ast::{
    Block, CaseDeclaration, CaseField, ChoiceDeclaration, ConstantDeclaration, ContractDeclaration,
    ContractType, Declaration, DeclarationKind, DeferredExpression, ExternalDeclaration,
    FieldDeclaration, FunctionDeclaration, GenericParameters, Identifier,
    ImplementationDeclaration, ImportDeclaration, MethodDefinition, MethodParameter,
    MethodSignature, Module, NodeId, Parameter, QualifiedName, ReceiverMode, ReceiverParameter,
    StructureDeclaration, TextLiteral, Type, TypeKind, TypeParameter, Visibility,
};
pub use lexer::{LexOutput, lex, lex_file};
pub use parser::{ParseOutput, parse, parse_file};
pub use token::{DocComment, Keyword, LexErrorKind, Punctuation, Token, TokenKind};
