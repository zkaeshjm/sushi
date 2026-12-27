//! Untyped abstract syntax tree for Sushi declarations, types and statements.
//!
//! Milestone 2.3 covers top-level declarations, signatures, the full type
//! grammar and structured statement blocks. Expression positions (constant
//! initialisers, `array ... with <expression>`, statement headers and bodies)
//! and `inspect` case patterns are still represented by exact source spans;
//! milestone 2.4 replaces those deferred regions with expression and pattern
//! nodes.
//!
//! Every AST node carries a stable, per-parse [`NodeId`] and a [`Span`]. The AST
//! is immutable after parsing. Later phases such as name resolution attach
//! information through side tables keyed by [`NodeId`] instead of mutating
//! identifiers or expressions.

use sushi_source::Span;

use crate::token::DocComment;

/// A stable identifier for one AST node within a single parsed file.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// Creates a node identifier from its raw integer representation.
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
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One parsed Sushi source file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Module {
    /// Stable node identifier.
    pub id: NodeId,
    /// The whole file, from byte 0 to the end of the source text.
    pub span: Span,
    /// Top-level declarations in source order.
    pub declarations: Vec<Declaration>,
}

/// A top-level declaration together with its visibility and documentation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Declaration {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the optional visibility keyword through the end of the declaration.
    pub span: Span,
    /// Documentation-comment lines attached to this declaration.
    pub docs: Vec<DocComment>,
    /// The explicit visibility keyword, or `None` when the declaration relies on
    /// the default private visibility.
    pub visibility: Option<Visibility>,
    /// The declaration itself.
    pub kind: DeclarationKind,
}

/// Explicit visibility modifier.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum Visibility {
    /// `public`
    Public,
    /// `private`
    Private,
}

impl Visibility {
    /// Returns the source spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

/// The eight kinds of top-level declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeclarationKind {
    /// `define name ... giving T ... end`
    Function(FunctionDeclaration),
    /// `define structure Name ... end`
    Structure(StructureDeclaration),
    /// `define choice Name ... end`
    Choice(ChoiceDeclaration),
    /// `define contract Name ... end`
    Contract(ContractDeclaration),
    /// `implement Contract for Type ... end`
    Implementation(ImplementationDeclaration),
    /// `constant NAME [as T] = expression`
    Constant(ConstantDeclaration),
    /// `use module name [from "path"] [as alias]`
    Import(ImportDeclaration),
    /// `external "symbol" function name ...`
    External(ExternalDeclaration),
}

impl DeclarationKind {
    /// Returns a short human-readable name for the declaration kind.
    #[must_use]
    pub const fn describe(&self) -> &'static str {
        match self {
            Self::Function(_) => "function",
            Self::Structure(_) => "structure",
            Self::Choice(_) => "choice",
            Self::Contract(_) => "contract",
            Self::Implementation(_) => "implementation",
            Self::Constant(_) => "constant",
            Self::Import(_) => "import",
            Self::External(_) => "external function",
        }
    }
}

/// An identifier spelling plus its source location.
///
/// The `name` field preserves the exact source spelling. Later resolution
/// phases key side tables by [`Identifier::id`] rather than mutating this node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identifier {
    /// Stable node identifier.
    pub id: NodeId,
    /// The identifier token's span.
    pub span: Span,
    /// The exact source spelling of the identifier.
    pub name: String,
}

impl Identifier {
    /// Returns the identifier spelling.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.name
    }
}

/// A dotted name such as `geometry.Rectangle` or `synchronization.Lock`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualifiedName {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the first through the last segment.
    pub span: Span,
    /// One or more identifier segments.
    pub segments: Vec<Identifier>,
}

impl QualifiedName {
    /// Returns the final segment.
    #[must_use]
    pub fn last_segment(&self) -> Option<&Identifier> {
        self.segments.last()
    }
}

/// A literal `"..."` string in an import path or external symbol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextLiteral {
    /// Stable node identifier.
    pub id: NodeId,
    /// The text literal token's span, including quotes and escapes.
    pub span: Span,
    /// The decoded text value.
    pub value: String,
}

/// The optional `of T [following C and ...]` clause on a declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericParameters {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `of` through the last type parameter.
    pub span: Span,
    /// One or more type parameters.
    pub parameters: Vec<TypeParameter>,
}

/// One generic type parameter with optional contract bounds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypeParameter {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the name through the last bound.
    pub span: Span,
    /// The type parameter name.
    pub name: Identifier,
    /// Contract bounds following `following`, if any.
    pub bounds: Vec<QualifiedName>,
}

/// A function declaration including its (currently unparsed) body block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionDeclaration {
    /// The function name.
    pub name: Identifier,
    /// Generic parameters introduced with `of`.
    pub generic_parameters: Option<GenericParameters>,
    /// Parameters from the optional `with` clause.
    pub parameters: Vec<Parameter>,
    /// The return type after `giving`.
    pub result: Type,
    /// The body block.
    pub body: Block,
}

/// A value parameter `name as Type`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parameter {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the name through the type.
    pub span: Span,
    /// The parameter name.
    pub name: Identifier,
    /// The parameter type.
    pub ty: Type,
}

/// A method parameter, either a value parameter or an explicit receiver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MethodParameter {
    /// `name as Type`
    Value(Parameter),
    /// `changing this` or `owning this`
    Receiver(ReceiverParameter),
}

impl MethodParameter {
    /// Returns the node identifier of the wrapped parameter.
    #[must_use]
    pub fn id(&self) -> NodeId {
        match self {
            Self::Value(parameter) => parameter.id,
            Self::Receiver(receiver) => receiver.id,
        }
    }

    /// Returns the span of the wrapped parameter.
    #[must_use]
    pub fn span(&self) -> Span {
        match self {
            Self::Value(parameter) => parameter.span,
            Self::Receiver(receiver) => receiver.span,
        }
    }
}

/// An explicit method receiver `changing this` or `owning this`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiverParameter {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the receiver mode and `this`.
    pub span: Span,
    /// Receiver access mode.
    pub mode: ReceiverMode,
}

/// Access mode of an explicit method receiver.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ReceiverMode {
    /// `changing this`
    Changing,
    /// `owning this`
    Owning,
}

impl ReceiverMode {
    /// Returns the source spelling of the mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Changing => "changing",
            Self::Owning => "owning",
        }
    }
}

/// A structure declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructureDeclaration {
    /// The structure name.
    pub name: Identifier,
    /// Generic parameters introduced with `of`.
    pub generic_parameters: Option<GenericParameters>,
    /// Named fields, in declaration order.
    pub fields: Vec<FieldDeclaration>,
}

/// One structure field `name is Type`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldDeclaration {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the name through the type.
    pub span: Span,
    /// The field name.
    pub name: Identifier,
    /// The field type.
    pub ty: Type,
}

/// A choice declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChoiceDeclaration {
    /// The choice name.
    pub name: Identifier,
    /// Generic parameters introduced with `of`.
    pub generic_parameters: Option<GenericParameters>,
    /// Cases, in declaration order.
    pub cases: Vec<CaseDeclaration>,
}

/// One choice case `case name [with field as Type and ...]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseDeclaration {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `case` through the last case field.
    pub span: Span,
    /// The case name.
    pub name: Identifier,
    /// Payload fields, in declaration order.
    pub fields: Vec<CaseField>,
}

/// One payload field of a choice case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseField {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the name through the type.
    pub span: Span,
    /// The field name.
    pub name: Identifier,
    /// The field type.
    pub ty: Type,
}

/// A contract declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractDeclaration {
    /// The contract name.
    pub name: Identifier,
    /// Generic parameters introduced with `of`.
    pub generic_parameters: Option<GenericParameters>,
    /// Supercontracts listed after `following`.
    pub supercontracts: Vec<QualifiedName>,
    /// Required method signatures.
    pub methods: Vec<MethodSignature>,
}

/// A method signature inside a contract declaration (no body).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MethodSignature {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `define` through the return type.
    pub span: Span,
    /// The method name.
    pub name: Identifier,
    /// Parameters from the optional `with` clause.
    pub parameters: Vec<MethodParameter>,
    /// The return type after `giving`.
    pub result: Type,
}

/// An implementation declaration `implement ContractType for Type`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImplementationDeclaration {
    /// The contract being implemented, with any type arguments.
    pub contract: ContractType,
    /// The implementing target type.
    pub target: Type,
    /// Method definitions, in declaration order.
    pub methods: Vec<MethodDefinition>,
}

/// A contract reference with optional type arguments in an `implement` header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractType {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the qualified name through the last type argument.
    pub span: Span,
    /// The contract's qualified name.
    pub name: QualifiedName,
    /// Type arguments after `of`, if any.
    pub arguments: Vec<Type>,
}

/// A method definition inside an `implement` block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MethodDefinition {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `define` through the closing `end`.
    pub span: Span,
    /// The method name.
    pub name: Identifier,
    /// Parameters from the optional `with` clause.
    pub parameters: Vec<MethodParameter>,
    /// The return type after `giving`.
    pub result: Type,
    /// The body block.
    pub body: Block,
}

/// A constant declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstantDeclaration {
    /// The constant name.
    pub name: Identifier,
    /// The optional explicit type after `as`.
    pub ty: Option<Type>,
    /// The unparsed initialiser expression after `=`.
    pub value: DeferredExpression,
}

/// A module import `use module name [from "path"] [as alias]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportDeclaration {
    /// The imported module name.
    pub module: Identifier,
    /// The optional relative path after `from`.
    pub from_path: Option<TextLiteral>,
    /// The optional local alias after `as`.
    pub alias: Option<Identifier>,
}

/// An external C-ABI function declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalDeclaration {
    /// The external symbol name after `external`.
    pub symbol: TextLiteral,
    /// The Sushi-side function name.
    pub name: Identifier,
    /// Parameters from the optional `with` clause.
    pub parameters: Vec<Parameter>,
    /// The return type after `giving`.
    pub result: Type,
}

/// A type expression.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Type {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the entire type expression.
    pub span: Span,
    /// The type's syntactic form.
    pub kind: TypeKind,
}

impl Type {
    /// Returns whether this is a bare `Self` type.
    #[must_use]
    pub fn is_self_type(&self) -> bool {
        matches!(self.kind, TypeKind::SelfType)
    }
}

/// Syntactic forms of Sushi types.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TypeKind {
    /// `borrowed T`
    Borrowed(Box<Type>),
    /// `changing T`
    Changing(Box<Type>),
    /// `shared T`
    Shared(Box<Type>),
    /// `whole number`
    WholeNumber,
    /// `natural number`
    NaturalNumber,
    /// `small whole number`
    SmallWholeNumber,
    /// `byte`
    Byte,
    /// `decimal`
    Decimal,
    /// `truth`
    Truth,
    /// `text`
    Text,
    /// `nothing`
    Nothing,
    /// `option of T`
    Option(Box<Type>),
    /// `result of T or E`
    Result {
        /// The success type.
        success: Box<Type>,
        /// The failure type.
        failure: Box<Type>,
    },
    /// `list of T`
    List(Box<Type>),
    /// `map from K to V`
    Map {
        /// Key type.
        key: Box<Type>,
        /// Value type.
        value: Box<Type>,
    },
    /// `array of T with <expression>`
    Array {
        /// Element type.
        element: Box<Type>,
        /// Unparsed compile-time length expression.
        length: DeferredExpression,
    },
    /// `box of T`
    Boxed(Box<Type>),
    /// `function from (A, ...) to R`
    Function {
        /// Parameter types.
        parameters: Vec<Type>,
        /// Return type.
        result: Box<Type>,
    },
    /// `raw pointer to T`
    RawPointer(Box<Type>),
    /// `Self`
    SelfType,
    /// A possibly qualified named type with optional `of` type arguments.
    Named {
        /// The named type or type parameter.
        name: QualifiedName,
        /// Type arguments after `of`, in order.
        arguments: Vec<Type>,
    },
}

/// A source region whose expression syntax is parsed in a later milestone.
///
/// `span` is the exact byte range of the tokens captured in a constant
/// initialiser, an array length, a statement header or a statement body
/// expression. It is empty when the parser reported a missing expression. The
/// tokens are not validated here; milestone 2.4 will replace this node with a
/// real expression AST.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferredExpression {
    /// Stable node identifier.
    pub id: NodeId,
    /// Byte range of the captured token sequence (possibly empty).
    pub span: Span,
}

/// A source region whose pattern syntax is parsed in a later milestone.
///
/// `span` is the exact byte range of the pattern tokens in an `inspect` case.
/// It is empty when the parser reported a missing pattern. The tokens are not
/// validated here; milestone 2.4 replaces this node with a real pattern AST.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferredPattern {
    /// Stable node identifier.
    pub id: NodeId,
    /// Byte range of the captured token sequence (possibly empty).
    pub span: Span,
}

/// A block of statements.
///
/// Function, method, loop, `within scratch region` and `unsafe` bodies own a
/// closing `end`. Clause blocks (`when` branches, `inspect` cases and
/// `attempt` handlers) end at the next clause keyword and have `end_span` set
/// to `None`; the enclosing statement records the closing `end`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the statement content and, when the block owns one, the closing
    /// `end`. For blocks without an `end`, it extends to the next clause
    /// keyword (or the end of the recoverable region).
    pub span: Span,
    /// Statements in source order.
    pub statements: Vec<Statement>,
    /// The closing `end` token's span for blocks that own one; `None` for
    /// clause blocks and for blocks whose `end` was missing.
    pub end_span: Option<Span>,
}

/// One statement together with its source span.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Statement {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the whole statement, including its closing `end` when present.
    pub span: Span,
    /// The statement form and its payload.
    pub kind: StatementKind,
}

/// Syntactic forms of Sushi statements.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StatementKind {
    /// `remember name [as Type] = expression`
    Remember(RememberStatement),
    /// `set place to expression`
    Set(SetStatement),
    /// `show expression`
    Show(DeferredExpression),
    /// `give back [expression]`
    GiveBack(Option<DeferredExpression>),
    /// `when ... otherwise when ... otherwise ... end`
    When(WhenStatement),
    /// `repeat ... end`
    Repeat(RepeatStatement),
    /// `inspect ... case ... otherwise ... end`
    Inspect(InspectStatement),
    /// `attempt ... otherwise name ... end`
    Attempt(AttemptStatement),
    /// `within scratch region ... end`
    WithinScratch(Block),
    /// `unsafe ... end`
    Unsafe(Block),
    /// `stop repeating`
    StopRepeating,
    /// `continue repeating`
    ContinueRepeating,
    /// `store value into place as Type`
    Store(StoreStatement),
    /// An expression used as a statement.
    Expression(DeferredExpression),
}

/// `remember` local binding declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RememberStatement {
    /// The local binding name.
    pub name: Identifier,
    /// The optional explicit type after `as`.
    pub ty: Option<Type>,
    /// The initialiser expression after `=`.
    pub value: DeferredExpression,
}

/// `set place to value` assignment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SetStatement {
    /// The deferred place expression before `to`.
    pub target: DeferredExpression,
    /// The deferred value expression after `to`.
    pub value: DeferredExpression,
}

/// One `when` or `otherwise when` branch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WhenBranch {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the branch keyword through its body, up to the next clause.
    pub span: Span,
    /// The deferred condition after `when`.
    pub condition: DeferredExpression,
    /// The branch body.
    pub block: Block,
}

/// `when` conditional statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WhenStatement {
    /// At least one branch; the first uses `when`, later branches use
    /// `otherwise when`.
    pub branches: Vec<WhenBranch>,
    /// The optional final `otherwise` block.
    pub otherwise: Option<Block>,
    /// The closing `end` token's span, or `None` if it was missing.
    pub end_span: Option<Span>,
}

/// `repeat` loop statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepeatStatement {
    /// The loop form introduced by `repeat`.
    pub clause: RepeatClause,
    /// The loop body, including its closing `end`.
    pub body: Block,
}

/// The three loop forms accepted after `repeat`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RepeatClause {
    /// `for each name from expression to expression`
    Range {
        /// The loop variable.
        variable: Identifier,
        /// The lower bound expression.
        from: DeferredExpression,
        /// The inclusive upper bound expression.
        to: DeferredExpression,
    },
    /// `for each [changing] name in [moving] expression`
    ForEach {
        /// Whether the loop variable writes through the element view.
        changing: bool,
        /// The loop variable.
        variable: Identifier,
        /// Whether the iterated collection is moved into the loop.
        moving: bool,
        /// The iterated collection expression.
        collection: DeferredExpression,
    },
    /// `while condition`
    While {
        /// The loop condition expression.
        condition: DeferredExpression,
    },
}

/// One `case pattern` clause of an `inspect` statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectCase {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `case` through the case body, up to the next clause.
    pub span: Span,
    /// The deferred pattern after `case`.
    pub pattern: DeferredPattern,
    /// The case body.
    pub block: Block,
}

/// `inspect` pattern-matching statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectStatement {
    /// Whether the scrutinee is consumed (`inspect moving`).
    pub moving: bool,
    /// The deferred scrutinee expression.
    pub value: DeferredExpression,
    /// At least one `case` clause.
    pub cases: Vec<InspectCase>,
    /// The optional final `otherwise` block.
    pub otherwise: Option<Block>,
    /// The closing `end` token's span, or `None` if it was missing.
    pub end_span: Option<Span>,
}

/// `attempt` statement for handling a `result` value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttemptStatement {
    /// The deferred result expression.
    pub value: DeferredExpression,
    /// The optional success binding after `as`.
    pub binding: Option<Identifier>,
    /// The failure binding after `otherwise`.
    pub handler: Identifier,
    /// The failure handler block.
    pub otherwise: Block,
    /// The closing `end` token's span, or `None` if it was missing.
    pub end_span: Option<Span>,
}

/// `store value into pointer as Type` unsafe statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreStatement {
    /// The deferred value expression before `into`.
    pub value: DeferredExpression,
    /// The deferred pointer expression before `as`.
    pub pointer: DeferredExpression,
    /// The type written after `as`.
    pub ty: Type,
}
