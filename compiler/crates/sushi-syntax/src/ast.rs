//! Untyped abstract syntax tree for Sushi declarations, types, statements,
//! expressions and patterns.
//!
//! Milestone 2.4 replaces the deferred expression and pattern regions of
//! milestone 2.3 with real expression, place and pattern nodes covering the
//! full grammar in `specification/grammar.ebnf` §7–§8.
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
    /// The initialiser expression after `=`.
    pub value: Expression,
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
        /// Compile-time length expression.
        length: Box<Expression>,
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

/// A decoded decimal literal (IEEE-754 binary64).
///
/// Equality compares the IEEE-754 bit pattern so the AST can derive [`Eq`].
/// Literals are never NaN or infinite (the lexer rejects them); the only
/// non-negative zero is produced by the lexer, and negation is represented by
/// a separate unary `minus` node or pattern flag.
#[derive(Copy, Clone, Debug)]
pub struct DecimalValue(f64);

impl DecimalValue {
    /// Wraps a decoded finite decimal literal.
    #[must_use]
    pub const fn from_f64(value: f64) -> Self {
        Self(value)
    }

    /// Returns the wrapped value.
    #[must_use]
    pub const fn to_f64(self) -> f64 {
        self.0
    }
}

impl PartialEq for DecimalValue {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for DecimalValue {}

/// A literal expression value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Literal {
    /// An integer literal (non-negative; unary `minus` is a separate node).
    Integer(u64),
    /// A decimal literal (non-negative; unary `minus` is a separate node).
    Decimal(DecimalValue),
    /// A decoded text literal.
    Text(String),
    /// `true` or `false`.
    Truth(bool),
    /// `nothing`.
    Nothing,
    /// `none`.
    None,
}

/// An expression node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expression {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the entire expression.
    pub span: Span,
    /// The expression form.
    pub kind: ExpressionKind,
}

/// Syntactic forms of Sushi expressions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpressionKind {
    /// A placeholder produced after a syntax error; never present in a
    /// diagnostic-free parse.
    Missing,
    /// A literal value.
    Literal(Literal),
    /// `this`.
    This,
    /// A bare identifier or path head.
    Identifier(Identifier),
    /// `( expression )`.
    Parenthesized(Box<Expression>),
    /// `[ entries ]`, either a list or map literal.
    Collection(Vec<CollectionEntry>),
    /// `taking ... giving ...` or `taking ... block end`.
    Closure(ClosureExpression),
    /// `some(e)`.
    Some(Box<Expression>),
    /// `success(e)`.
    Success(Box<Expression>),
    /// `failure(e)`.
    Failure(Box<Expression>),
    /// `box(e)`.
    Boxed(Box<Expression>),
    /// `unbox(e)`.
    Unboxed(Box<Expression>),
    /// `address of place`.
    AddressOf(Place),
    /// `load expression as Type`.
    Load {
        /// The address expression.
        value: Box<Expression>,
        /// The loaded type.
        ty: Type,
    },
    /// `null pointer to Type`.
    NullPointer {
        /// The pointee type.
        ty: Type,
    },
    /// `convert expression to Type`.
    Convert {
        /// The value being converted.
        value: Box<Expression>,
        /// The target type.
        ty: Type,
    },
    /// A call or structure/choice constructor with positional and/or named
    /// arguments. The semantic phase decides which name is callable.
    Call {
        /// The callee, path head or method receiver chain.
        callee: Box<Expression>,
        /// Arguments in source order.
        arguments: Vec<Argument>,
    },
    /// `receiver.field`, including paths such as `Shape.circle`.
    Field {
        /// The receiver expression.
        receiver: Box<Expression>,
        /// The field, case or path segment.
        field: Identifier,
    },
    /// `receiver[index]`.
    Index {
        /// The indexed receiver.
        receiver: Box<Expression>,
        /// The index expression.
        index: Box<Expression>,
    },
    /// A prefix unary operation.
    Unary {
        /// The unary operator.
        operator: UnaryOperator,
        /// The operand.
        operand: Box<Expression>,
    },
    /// A binary operation or comparison.
    Binary {
        /// The binary operator.
        operator: BinaryOperator,
        /// The left operand.
        left: Box<Expression>,
        /// The right operand.
        right: Box<Expression>,
    },
}

/// Prefix unary operators.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum UnaryOperator {
    /// `not` (logical negation, binds looser than comparison).
    Not,
    /// `minus` (arithmetic negation).
    Negate,
    /// `bitwise not`.
    BitwiseNot,
}

impl UnaryOperator {
    /// Returns the canonical source spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Not => "not",
            Self::Negate => "minus",
            Self::BitwiseNot => "bitwise not",
        }
    }
}

/// Binary operators and comparisons, including their precedence order.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BinaryOperator {
    /// `or`
    Or,
    /// `and`
    And,
    /// `bitwise or`
    BitwiseOr,
    /// `bitwise exclusive or`
    BitwiseExclusiveOr,
    /// `bitwise and`
    BitwiseAnd,
    /// `shifted left by`
    ShiftLeft,
    /// `shifted right by`
    ShiftRight,
    /// `joined with`
    JoinedWith,
    /// `plus`
    Add,
    /// `minus`
    Subtract,
    /// `multiplied by`
    Multiply,
    /// `divided by`
    Divide,
    /// `modulo`
    Modulo,
    /// `is equal to`
    Equal,
    /// `is not equal to`
    NotEqual,
    /// `is less than`
    LessThan,
    /// `is greater than`
    GreaterThan,
    /// `is at most`
    AtMost,
    /// `is at least`
    AtLeast,
}

impl BinaryOperator {
    /// Returns the canonical source spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Or => "or",
            Self::And => "and",
            Self::BitwiseOr => "bitwise or",
            Self::BitwiseExclusiveOr => "bitwise exclusive or",
            Self::BitwiseAnd => "bitwise and",
            Self::ShiftLeft => "shifted left by",
            Self::ShiftRight => "shifted right by",
            Self::JoinedWith => "joined with",
            Self::Add => "plus",
            Self::Subtract => "minus",
            Self::Multiply => "multiplied by",
            Self::Divide => "divided by",
            Self::Modulo => "modulo",
            Self::Equal => "is equal to",
            Self::NotEqual => "is not equal to",
            Self::LessThan => "is less than",
            Self::GreaterThan => "is greater than",
            Self::AtMost => "is at most",
            Self::AtLeast => "is at least",
        }
    }

    /// Returns whether the operator is a comparison (non-associative).
    #[must_use]
    pub const fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::NotEqual
                | Self::LessThan
                | Self::GreaterThan
                | Self::AtMost
                | Self::AtLeast
        )
    }
}

/// One entry of a list or map literal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CollectionEntry {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the entry including `: value` when present.
    pub span: Span,
    /// The element expression, or the key expression of a map entry.
    pub element: Expression,
    /// The value expression of a `key : value` map entry.
    pub value: Option<Expression>,
}

/// One call argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `name = value` or just `value`.
    pub span: Span,
    /// The argument name for a named argument such as `first = 1`.
    pub name: Option<Identifier>,
    /// The argument value expression.
    pub value: Expression,
}

/// A closure expression.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureExpression {
    /// Closure parameters after `taking`, separated by `and`.
    pub parameters: Vec<ClosureParameter>,
    /// The closure body.
    pub body: ClosureBody,
}

/// One closure parameter `name [as Type]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureParameter {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the parameter name through its optional type.
    pub span: Span,
    /// The parameter name.
    pub name: Identifier,
    /// The optional explicit parameter type.
    pub ty: Option<Type>,
}

/// The body of a closure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClosureBody {
    /// `giving expression`.
    Expression(Box<Expression>),
    /// A block terminated by `end`.
    Block(Block),
}

/// A place expression as accepted by `set` and `address of`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the entire place.
    pub span: Span,
    /// The place form.
    pub kind: PlaceKind,
}

/// Syntactic forms of places.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PlaceKind {
    /// A placeholder produced after a syntax error.
    Missing,
    /// `this`.
    This,
    /// A local, field base or module/path head identifier.
    Identifier(Identifier),
    /// `base.field`.
    Field {
        /// The base place.
        base: Box<Place>,
        /// The field name.
        field: Identifier,
    },
    /// `base[index]`.
    Index {
        /// The base place.
        base: Box<Place>,
        /// The index expression.
        index: Box<Expression>,
    },
}

/// A pattern node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pattern {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the entire pattern.
    pub span: Span,
    /// The pattern form.
    pub kind: PatternKind,
}

/// Syntactic forms of patterns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PatternKind {
    /// A placeholder produced after a syntax error.
    Missing,
    /// `box(pattern)`.
    Box(Box<Pattern>),
    /// `some(pattern)`.
    Some(Box<Pattern>),
    /// `none`.
    None,
    /// `success(pattern)`.
    Success(Box<Pattern>),
    /// `failure(pattern)`.
    Failure(Box<Pattern>),
    /// A qualified choice pattern `Choice.case`, optionally with payload
    /// patterns `Choice.case(p1, ...)`.
    Constructor {
        /// The qualified choice/case path with at least two segments.
        name: QualifiedName,
        /// Payload subpatterns (empty for a zero-field case).
        arguments: Vec<Pattern>,
    },
    /// A literal pattern.
    Literal(PatternLiteral),
    /// A bare identifier binding pattern.
    Identifier(Identifier),
}

/// A literal pattern value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PatternLiteral {
    /// An optionally negated integer literal.
    Integer {
        /// Whether the literal is prefixed by `minus`.
        negative: bool,
        /// The non-negative literal magnitude.
        value: u64,
    },
    /// An optionally negated decimal literal.
    Decimal {
        /// Whether the literal is prefixed by `minus`.
        negative: bool,
        /// The non-negative literal magnitude.
        value: DecimalValue,
    },
    /// A text literal pattern.
    Text(String),
    /// `true` or `false`.
    Truth(bool),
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
    Show(Expression),
    /// `give back [expression]`
    GiveBack(Option<Expression>),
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
    Expression(Expression),
}

/// `remember` local binding declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RememberStatement {
    /// The local binding name.
    pub name: Identifier,
    /// The optional explicit type after `as`.
    pub ty: Option<Type>,
    /// The initialiser expression after `=`.
    pub value: Expression,
}

/// `set place to value` assignment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SetStatement {
    /// The place expression before `to`.
    pub target: Place,
    /// The value expression after `to`.
    pub value: Expression,
}

/// One `when` or `otherwise when` branch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WhenBranch {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers the branch keyword through its body, up to the next clause.
    pub span: Span,
    /// The condition after `when`.
    pub condition: Expression,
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
        from: Expression,
        /// The inclusive upper bound expression.
        to: Expression,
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
        collection: Expression,
    },
    /// `for each key name and [changing] value name in [moving] expression`
    ForEachMap {
        /// The key loop binding.
        key: Identifier,
        /// Whether the value loop variable writes through the entry view.
        changing_value: bool,
        /// The value loop binding.
        value: Identifier,
        /// Whether the iterated map is moved into the loop.
        moving: bool,
        /// The iterated map expression.
        collection: Expression,
    },
    /// `while condition`
    While {
        /// The loop condition expression.
        condition: Expression,
    },
}

/// One `case pattern` clause of an `inspect` statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectCase {
    /// Stable node identifier.
    pub id: NodeId,
    /// Covers `case` through the case body, up to the next clause.
    pub span: Span,
    /// The pattern after `case`.
    pub pattern: Pattern,
    /// Optional guard condition after `guarded by`.
    pub guard: Option<Expression>,
    /// The case body.
    pub block: Block,
}

/// `inspect` pattern-matching statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectStatement {
    /// Whether the scrutinee is consumed (`inspect moving`).
    pub moving: bool,
    /// The scrutinee expression.
    pub value: Expression,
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
    /// The result expression.
    pub value: Expression,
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
    /// The value expression before `into`.
    pub value: Expression,
    /// The pointer expression before `as`.
    pub pointer: Expression,
    /// The type written after `as`.
    pub ty: Type,
}
