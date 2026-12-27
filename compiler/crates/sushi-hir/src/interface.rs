//! Declaration collection, module interfaces, import resolution and type lowering.

use std::collections::{BTreeMap, BTreeSet};

use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_source::Span;
use sushi_syntax::ast;
use sushi_syntax::{BinaryOperator, ExpressionKind, Literal, UnaryOperator};

use crate::types::Type;

/// A generic parameter with resolved contract bounds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericParamInfo {
    /// Parameter name.
    pub name: String,
    /// Canonical contract names from `following`.
    pub bounds: Vec<String>,
}

/// A named value parameter or field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValueInfo {
    /// Parameter or field name.
    pub name: String,
    /// Resolved type.
    pub ty: Type,
    /// Source span.
    pub span: Span,
}

/// Method receiver mode.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ReceiverKind {
    /// Implicit or default borrowed receiver.
    Borrowed,
    /// `changing this`
    Changing,
    /// `owning this`
    Owning,
}

/// A method signature (contract method, implementation method or free function).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MethodInfo {
    /// Method name.
    pub name: String,
    /// Receiver mode (defaults to borrowed when no explicit receiver).
    pub receiver: ReceiverKind,
    /// Explicit receiver span when present.
    pub receiver_span: Option<Span>,
    /// Value parameters (excluding the receiver).
    pub parameters: Vec<ValueInfo>,
    /// Return type.
    pub result: Type,
    /// Source span.
    pub span: Span,
}

/// A structure declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructureInfo {
    /// Local name.
    pub name: String,
    /// Canonical name.
    pub canonical: String,
    /// Generic parameters.
    pub generics: Vec<GenericParamInfo>,
    /// Fields in declaration order.
    pub fields: Vec<ValueInfo>,
    /// Visibility.
    pub public: bool,
    /// Source span.
    pub span: Span,
}

/// One case of a choice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseInfo {
    /// Case name.
    pub name: String,
    /// Payload fields.
    pub fields: Vec<ValueInfo>,
    /// Source span.
    pub span: Span,
}

/// A choice declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChoiceInfo {
    /// Local name.
    pub name: String,
    /// Canonical name.
    pub canonical: String,
    /// Generic parameters.
    pub generics: Vec<GenericParamInfo>,
    /// Cases in declaration order.
    pub cases: Vec<CaseInfo>,
    /// Visibility.
    pub public: bool,
    /// Source span.
    pub span: Span,
}

impl ChoiceInfo {
    /// Finds a case by name.
    #[must_use]
    pub fn case(&self, name: &str) -> Option<&CaseInfo> {
        self.cases.iter().find(|case| case.name == name)
    }
}

/// A contract declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractInfo {
    /// Local name.
    pub name: String,
    /// Canonical name.
    pub canonical: String,
    /// Generic parameters.
    pub generics: Vec<GenericParamInfo>,
    /// Canonical supercontract names.
    pub supercontracts: Vec<String>,
    /// Required methods.
    pub methods: Vec<MethodInfo>,
    /// Visibility.
    pub public: bool,
    /// Source span.
    pub span: Span,
}

/// A function declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionInfo {
    /// Local name.
    pub name: String,
    /// Canonical name.
    pub canonical: String,
    /// Generic parameters.
    pub generics: Vec<GenericParamInfo>,
    /// Value parameters.
    pub parameters: Vec<ValueInfo>,
    /// Return type.
    pub result: Type,
    /// Visibility.
    pub public: bool,
    /// Whether this function requires an `unsafe` context.
    pub external: bool,
    /// C symbol for external functions.
    pub external_symbol: Option<String>,
    /// Source span.
    pub span: Span,
}

/// A constant declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstantInfo {
    /// Local name.
    pub name: String,
    /// Canonical name.
    pub canonical: String,
    /// Explicit type, if any; inferred by the type checker otherwise.
    pub ty: Option<Type>,
    /// Visibility.
    pub public: bool,
    /// Source span.
    pub span: Span,
}

/// An import binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportInfo {
    /// Imported canonical module name.
    pub module: String,
    /// Local binding (alias or module name).
    pub alias: String,
    /// Optional source path.
    pub path: Option<String>,
    /// Source span.
    pub span: Span,
}

/// An implementation declaration interface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImplementationInfo {
    /// Canonical contract name.
    pub contract: String,
    /// Contract type arguments.
    pub contract_arguments: Vec<Type>,
    /// Implementing target type.
    pub target: Type,
    /// Implemented methods.
    pub methods: Vec<MethodInfo>,
    /// Source span.
    pub span: Span,
}

/// All declarations and imports of one module.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ModuleInterface {
    /// Canonical module name (`""` for the prelude).
    pub module: String,
    /// Public contract/type exports and local names.
    pub structures: BTreeMap<String, StructureInfo>,
    /// Choice declarations.
    pub choices: BTreeMap<String, ChoiceInfo>,
    /// Contract declarations.
    pub contracts: BTreeMap<String, ContractInfo>,
    /// Functions.
    pub functions: BTreeMap<String, FunctionInfo>,
    /// Constants.
    pub constants: BTreeMap<String, ConstantInfo>,
    /// Implementation declarations.
    pub implementations: Vec<ImplementationInfo>,
    /// Import bindings by alias.
    pub imports: BTreeMap<String, ImportInfo>,
    /// Local type names mapped to canonical names and arity.
    pub local_types: BTreeMap<String, (String, usize)>,
}

impl ModuleInterface {
    /// Creates an empty module interface.
    #[must_use]
    pub fn new(module: impl Into<String>) -> Self {
        Self {
            module: module.into(),
            ..Self::default()
        }
    }

    /// Returns the canonical name for a local declaration.
    #[must_use]
    pub fn qualify(&self, local: &str) -> String {
        if self.module.is_empty() {
            local.to_owned()
        } else {
            format!("{}.{local}", self.module)
        }
    }

    /// Looks up a nominal type by canonical name.
    #[must_use]
    pub fn lookup_type(&self, canonical: &str) -> Option<TypeLookup<'_>> {
        for structure in self.structures.values() {
            if structure.canonical == canonical {
                return Some(TypeLookup::Structure(structure));
            }
        }
        for choice in self.choices.values() {
            if choice.canonical == canonical {
                return Some(TypeLookup::Choice(choice));
            }
        }
        None
    }

    /// Looks up a contract by canonical name.
    #[must_use]
    pub fn lookup_contract(&self, canonical: &str) -> Option<&ContractInfo> {
        self.contracts
            .values()
            .find(|contract| contract.canonical == canonical)
    }
}

/// Result of a nominal type lookup.
#[derive(Copy, Clone, Debug)]
pub enum TypeLookup<'a> {
    /// Structure declaration.
    Structure(&'a StructureInfo),
    /// Choice declaration.
    Choice(&'a ChoiceInfo),
}

impl<'a> TypeLookup<'a> {
    /// Returns the generic parameter names.
    #[must_use]
    pub fn generics(self) -> &'a [GenericParamInfo] {
        match self {
            Self::Structure(structure) => &structure.generics,
            Self::Choice(choice) => &choice.generics,
        }
    }

    /// Returns visibility.
    #[must_use]
    pub fn public(self) -> bool {
        match self {
            Self::Structure(structure) => structure.public,
            Self::Choice(choice) => choice.public,
        }
    }
}

/// Builds the prelude interface (`Problem`, contracts and built-in helpers).
#[must_use]
pub fn prelude_interface() -> ModuleInterface {
    let mut interface = ModuleInterface::new("");
    let span = Span::new(sushi_source::FileId::from_raw(0), 0, 0);
    interface.structures.insert(
        "Problem".to_owned(),
        StructureInfo {
            name: "Problem".to_owned(),
            canonical: "Problem".to_owned(),
            generics: Vec::new(),
            fields: vec![ValueInfo {
                name: "message".to_owned(),
                ty: Type::Text,
                span,
            }],
            public: true,
            span,
        },
    );
    let contract = |name: &str, supers: Vec<&str>, methods: Vec<MethodInfo>| ContractInfo {
        name: name.to_owned(),
        canonical: name.to_owned(),
        generics: Vec::new(),
        supercontracts: supers.into_iter().map(str::to_owned).collect(),
        methods,
        public: true,
        span,
    };
    let method =
        |name: &str, receiver: ReceiverKind, params: Vec<(&str, Type)>, result: Type| MethodInfo {
            name: name.to_owned(),
            receiver,
            receiver_span: None,
            parameters: params
                .into_iter()
                .map(|(name, ty)| ValueInfo {
                    name: name.to_owned(),
                    ty,
                    span,
                })
                .collect(),
            result,
            span,
        };
    let cloneable = contract(
        "Cloneable",
        vec![],
        vec![method(
            "clone",
            ReceiverKind::Borrowed,
            vec![],
            Type::SelfType,
        )],
    );
    let equal = contract(
        "Equal",
        vec![],
        vec![method(
            "equals",
            ReceiverKind::Borrowed,
            vec![("other", Type::Borrowed(Box::new(Type::SelfType)))],
            Type::Truth,
        )],
    );
    let ordered = contract(
        "Ordered",
        vec!["Equal"],
        vec![method(
            "compare",
            ReceiverKind::Borrowed,
            vec![("other", Type::Borrowed(Box::new(Type::SelfType)))],
            Type::WholeNumber,
        )],
    );
    let binary = |name: &str| {
        contract(
            name,
            vec![],
            vec![method(
                "op",
                ReceiverKind::Borrowed,
                vec![("other", Type::Borrowed(Box::new(Type::SelfType)))],
                Type::SelfType,
            )],
        )
    };
    let mut addable = binary("Addable");
    addable.methods[0].name = "add".to_owned();
    let mut subtractable = binary("Subtractable");
    subtractable.methods[0].name = "subtract".to_owned();
    let mut multipliable = binary("Multipliable");
    multipliable.methods[0].name = "multiply".to_owned();
    let mut dividable = binary("Dividable");
    dividable.methods[0].name = "divide".to_owned();
    let mut remainderable = binary("Remainderable");
    remainderable.methods[0].name = "remainder".to_owned();
    let negatable = contract(
        "Negatable",
        vec![],
        vec![method(
            "negate",
            ReceiverKind::Borrowed,
            vec![],
            Type::SelfType,
        )],
    );
    let bitwise_not = contract(
        "BitwiseNot",
        vec![],
        vec![method(
            "invert",
            ReceiverKind::Borrowed,
            vec![],
            Type::SelfType,
        )],
    );
    let displayable = contract(
        "Displayable",
        vec![],
        vec![method(
            "to_text",
            ReceiverKind::Borrowed,
            vec![],
            Type::Text,
        )],
    );
    let cleanup = contract(
        "Cleanup",
        vec![],
        vec![method(
            "clean_up",
            ReceiverKind::Changing,
            vec![],
            Type::Nothing,
        )],
    );
    let hashable = contract(
        "Hashable",
        vec!["Equal"],
        vec![method(
            "hash",
            ReceiverKind::Borrowed,
            vec![],
            Type::NaturalNumber,
        )],
    );
    for contract in [
        cloneable,
        equal,
        ordered,
        addable,
        subtractable,
        multipliable,
        dividable,
        remainderable,
        negatable,
        bitwise_not,
        displayable,
        cleanup,
        hashable,
    ] {
        interface.contracts.insert(contract.name.clone(), contract);
    }
    interface
}

fn builtin_value(name: &str, ty: Type, span: Span) -> ValueInfo {
    ValueInfo {
        name: name.to_owned(),
        ty,
        span,
    }
}

fn builtin_function(
    module: &str,
    name: &str,
    generics: &[&str],
    bounds: &[(&str, &str)],
    parameters: &[(&str, Type)],
    result: Type,
) -> FunctionInfo {
    let span = Span::new(sushi_source::FileId::from_raw(0), 0, 0);
    FunctionInfo {
        name: name.to_owned(),
        canonical: format!("{module}.{name}"),
        generics: generics
            .iter()
            .map(|name| GenericParamInfo {
                name: (*name).to_owned(),
                bounds: bounds
                    .iter()
                    .filter(|(parameter, _)| parameter == name)
                    .map(|(_, bound)| (*bound).to_owned())
                    .collect(),
            })
            .collect(),
        parameters: parameters
            .iter()
            .map(|(name, ty)| builtin_value(name, ty.clone(), span))
            .collect(),
        result,
        public: true,
        external: false,
        external_symbol: None,
        span,
    }
}

/// Builds the standard-library module interfaces required by v0.1 programs.
#[must_use]
pub fn standard_modules() -> BTreeMap<String, ModuleInterface> {
    let span = Span::new(sushi_source::FileId::from_raw(0), 0, 0);
    let mut modules = BTreeMap::new();
    let mut add = |module: &str, functions: Vec<FunctionInfo>| {
        let mut interface = ModuleInterface::new(module);
        for function in functions {
            interface.functions.insert(function.name.clone(), function);
        }
        modules.insert(module.to_owned(), interface);
    };
    let text = Type::Text;
    let borrowed_text = Type::Borrowed(Box::new(Type::Text));
    let problem = Type::named("Problem", vec![]);
    let result = |ok: Type| Type::Result(Box::new(ok), Box::new(problem.clone()));
    let option = |inner: Type| Type::Option(Box::new(inner));
    let t = |name: &str| Type::Parameter(name.to_owned());

    add(
        "mathematics",
        vec![
            builtin_function(
                "mathematics",
                "absolute_whole",
                &[],
                &[],
                &[("value", Type::WholeNumber)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "absolute_decimal",
                &[],
                &[],
                &[("value", Type::Decimal)],
                Type::Decimal,
            ),
            builtin_function(
                "mathematics",
                "minimum_whole",
                &[],
                &[],
                &[("a", Type::WholeNumber), ("b", Type::WholeNumber)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "maximum_whole",
                &[],
                &[],
                &[("a", Type::WholeNumber), ("b", Type::WholeNumber)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "minimum_natural",
                &[],
                &[],
                &[("a", Type::NaturalNumber), ("b", Type::NaturalNumber)],
                Type::NaturalNumber,
            ),
            builtin_function(
                "mathematics",
                "maximum_natural",
                &[],
                &[],
                &[("a", Type::NaturalNumber), ("b", Type::NaturalNumber)],
                Type::NaturalNumber,
            ),
            builtin_function(
                "mathematics",
                "minimum_decimal",
                &[],
                &[],
                &[("a", Type::Decimal), ("b", Type::Decimal)],
                Type::Decimal,
            ),
            builtin_function(
                "mathematics",
                "maximum_decimal",
                &[],
                &[],
                &[("a", Type::Decimal), ("b", Type::Decimal)],
                Type::Decimal,
            ),
            builtin_function(
                "mathematics",
                "square_root",
                &[],
                &[],
                &[("value", Type::Decimal)],
                Type::Decimal,
            ),
            builtin_function(
                "mathematics",
                "power",
                &[],
                &[],
                &[("base", Type::Decimal), ("exponent", Type::WholeNumber)],
                Type::Decimal,
            ),
            builtin_function(
                "mathematics",
                "floor_decimal",
                &[],
                &[],
                &[("value", Type::Decimal)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "ceil_decimal",
                &[],
                &[],
                &[("value", Type::Decimal)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "round_decimal",
                &[],
                &[],
                &[("value", Type::Decimal)],
                Type::WholeNumber,
            ),
            builtin_function(
                "mathematics",
                "parse_whole_number",
                &[],
                &[],
                &[("text_value", borrowed_text.clone())],
                result(Type::WholeNumber),
            ),
            builtin_function(
                "mathematics",
                "parse_natural_number",
                &[],
                &[],
                &[("text_value", borrowed_text.clone())],
                result(Type::NaturalNumber),
            ),
            builtin_function(
                "mathematics",
                "parse_decimal",
                &[],
                &[],
                &[("text_value", borrowed_text.clone())],
                result(Type::Decimal),
            ),
            builtin_function(
                "mathematics",
                "checked_add_whole",
                &[],
                &[],
                &[("a", Type::WholeNumber), ("b", Type::WholeNumber)],
                option(Type::WholeNumber),
            ),
            builtin_function(
                "mathematics",
                "checked_subtract_whole",
                &[],
                &[],
                &[("a", Type::WholeNumber), ("b", Type::WholeNumber)],
                option(Type::WholeNumber),
            ),
            builtin_function(
                "mathematics",
                "checked_multiply_whole",
                &[],
                &[],
                &[("a", Type::WholeNumber), ("b", Type::WholeNumber)],
                option(Type::WholeNumber),
            ),
        ],
    );
    add(
        "strings",
        vec![
            builtin_function(
                "strings",
                "length_in_bytes",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::NaturalNumber,
            ),
            builtin_function(
                "strings",
                "length_in_characters",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::NaturalNumber,
            ),
            builtin_function(
                "strings",
                "is_empty",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::Truth,
            ),
            builtin_function(
                "strings",
                "contains",
                &[],
                &[],
                &[
                    ("value", borrowed_text.clone()),
                    ("part", borrowed_text.clone()),
                ],
                Type::Truth,
            ),
            builtin_function(
                "strings",
                "starts_with",
                &[],
                &[],
                &[
                    ("value", borrowed_text.clone()),
                    ("prefix", borrowed_text.clone()),
                ],
                Type::Truth,
            ),
            builtin_function(
                "strings",
                "ends_with",
                &[],
                &[],
                &[
                    ("value", borrowed_text.clone()),
                    ("suffix", borrowed_text.clone()),
                ],
                Type::Truth,
            ),
            builtin_function(
                "strings",
                "trimmed",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::Text,
            ),
            builtin_function(
                "strings",
                "to_uppercase",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::Text,
            ),
            builtin_function(
                "strings",
                "to_lowercase",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::Text,
            ),
            builtin_function(
                "strings",
                "split_by",
                &[],
                &[],
                &[
                    ("value", borrowed_text.clone()),
                    ("separator", borrowed_text.clone()),
                ],
                Type::List(Box::new(Type::Text)),
            ),
            builtin_function(
                "strings",
                "replace_all",
                &[],
                &[],
                &[
                    ("value", borrowed_text.clone()),
                    ("target", borrowed_text.clone()),
                    ("replacement", borrowed_text.clone()),
                ],
                Type::Text,
            ),
            builtin_function(
                "strings",
                "characters",
                &[],
                &[],
                &[("value", borrowed_text.clone())],
                Type::List(Box::new(Type::Text)),
            ),
        ],
    );
    add(
        "filesystem",
        vec![
            builtin_function(
                "filesystem",
                "read_text",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                result(Type::Text),
            ),
            builtin_function(
                "filesystem",
                "write_text",
                &[],
                &[],
                &[
                    ("path", borrowed_text.clone()),
                    ("content", borrowed_text.clone()),
                ],
                result(Type::Nothing),
            ),
            builtin_function(
                "filesystem",
                "append_text",
                &[],
                &[],
                &[
                    ("path", borrowed_text.clone()),
                    ("content", borrowed_text.clone()),
                ],
                result(Type::Nothing),
            ),
            builtin_function(
                "filesystem",
                "file_exists",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                Type::Truth,
            ),
            builtin_function(
                "filesystem",
                "directory_exists",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                Type::Truth,
            ),
            builtin_function(
                "filesystem",
                "remove_file",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                result(Type::Nothing),
            ),
            builtin_function(
                "filesystem",
                "rename_file",
                &[],
                &[],
                &[
                    ("old_path", borrowed_text.clone()),
                    ("new_path", borrowed_text.clone()),
                ],
                result(Type::Nothing),
            ),
            builtin_function(
                "filesystem",
                "list_directory",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                result(Type::List(Box::new(Type::Text))),
            ),
            builtin_function(
                "filesystem",
                "create_directory",
                &[],
                &[],
                &[("path", borrowed_text.clone())],
                result(Type::Nothing),
            ),
            builtin_function(
                "filesystem",
                "current_directory",
                &[],
                &[],
                &[],
                result(Type::Text),
            ),
        ],
    );
    let tcp_stream = Type::named("networking.TcpStream", vec![]);
    let tcp_listener = Type::named("networking.TcpListener", vec![]);
    add(
        "networking",
        vec![
            builtin_function(
                "networking",
                "connect",
                &[],
                &[],
                &[
                    ("host", borrowed_text.clone()),
                    ("port", Type::NaturalNumber),
                ],
                result(tcp_stream.clone()),
            ),
            builtin_function(
                "networking",
                "listen",
                &[],
                &[],
                &[("port", Type::NaturalNumber)],
                result(tcp_listener.clone()),
            ),
        ],
    );
    add(
        "threads",
        vec![
            builtin_function(
                "threads",
                "start",
                &["T"],
                &[],
                &[(
                    "work",
                    Type::Function {
                        parameters: vec![],
                        result: Box::new(t("T")),
                    },
                )],
                result(Type::ThreadHandle(Box::new(t("T")))),
            ),
            builtin_function(
                "threads",
                "join",
                &["T"],
                &[],
                &[("handle", Type::ThreadHandle(Box::new(t("T"))))],
                t("T"),
            ),
            builtin_function(
                "threads",
                "sleep",
                &[],
                &[],
                &[("milliseconds", Type::NaturalNumber)],
                Type::Nothing,
            ),
        ],
    );
    add(
        "synchronization",
        vec![
            builtin_function(
                "synchronization",
                "new_lock",
                &["T"],
                &[],
                &[("value", t("T"))],
                Type::Lock(Box::new(t("T"))),
            ),
            builtin_function(
                "synchronization",
                "with_lock",
                &["T", "R"],
                &[],
                &[
                    (
                        "lock",
                        Type::Borrowed(Box::new(Type::Lock(Box::new(t("T"))))),
                    ),
                    (
                        "action",
                        Type::Function {
                            parameters: vec![Type::Changing(Box::new(t("T")))],
                            result: Box::new(t("R")),
                        },
                    ),
                ],
                t("R"),
            ),
        ],
    );
    add(
        "channels",
        vec![builtin_function(
            "channels",
            "new_channel",
            &["T"],
            &[],
            &[],
            Type::ChannelPair(Box::new(t("T"))),
        )],
    );
    add(
        "arenas",
        vec![
            builtin_function(
                "arenas",
                "new_arena",
                &["T"],
                &[],
                &[],
                Type::Arena(Box::new(t("T"))),
            ),
            builtin_function(
                "arenas",
                "add",
                &["T"],
                &[],
                &[
                    (
                        "arena",
                        Type::Changing(Box::new(Type::Arena(Box::new(t("T"))))),
                    ),
                    ("value", t("T")),
                ],
                Type::Handle(Box::new(t("T"))),
            ),
            builtin_function(
                "arenas",
                "get",
                &["T"],
                &[],
                &[
                    (
                        "arena",
                        Type::Borrowed(Box::new(Type::Arena(Box::new(t("T"))))),
                    ),
                    ("handle", Type::Handle(Box::new(t("T")))),
                ],
                option(Type::Borrowed(Box::new(t("T")))),
            ),
            builtin_function(
                "arenas",
                "with_value",
                &["T"],
                &[],
                &[
                    (
                        "arena",
                        Type::Changing(Box::new(Type::Arena(Box::new(t("T"))))),
                    ),
                    ("handle", Type::Handle(Box::new(t("T")))),
                    (
                        "action",
                        Type::Function {
                            parameters: vec![Type::Changing(Box::new(t("T")))],
                            result: Box::new(Type::Nothing),
                        },
                    ),
                ],
                Type::Truth,
            ),
            builtin_function(
                "arenas",
                "remove",
                &["T"],
                &[],
                &[
                    (
                        "arena",
                        Type::Changing(Box::new(Type::Arena(Box::new(t("T"))))),
                    ),
                    ("handle", Type::Handle(Box::new(t("T")))),
                ],
                option(t("T")),
            ),
        ],
    );
    // Keep the span used by built-in helpers to avoid dead-code warnings.
    let _ = span;
    let _ = text;
    modules
}

struct LowerContext<'a> {
    module_name: &'a str,
    local_types: &'a BTreeMap<String, (String, usize)>,
    imports: &'a BTreeMap<String, ImportInfo>,
    modules: &'a BTreeMap<String, ModuleInterface>,
    diagnostics: &'a mut DiagnosticBag,
}

impl LowerContext<'_> {
    fn error(
        &mut self,
        code: sushi_diagnostics::DiagnosticCode,
        message: String,
        span: Span,
        label: &str,
    ) {
        self.diagnostics.push(Diagnostic::error(
            code,
            message,
            Label::new(span, label.to_owned()),
        ));
    }

    fn lookup_module(&self, name: &str) -> Option<&ModuleInterface> {
        self.modules.get(name)
    }

    fn lower_type(
        &mut self,
        ty: &ast::Type,
        generics: &[String],
        self_type: Option<&Type>,
    ) -> Type {
        match &ty.kind {
            ast::TypeKind::Borrowed(inner) => {
                Type::Borrowed(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::Changing(inner) => {
                Type::Changing(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::Shared(inner) => {
                Type::Shared(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::WholeNumber => Type::WholeNumber,
            ast::TypeKind::NaturalNumber => Type::NaturalNumber,
            ast::TypeKind::SmallWholeNumber => Type::SmallWholeNumber,
            ast::TypeKind::Byte => Type::Byte,
            ast::TypeKind::Decimal => Type::Decimal,
            ast::TypeKind::Truth => Type::Truth,
            ast::TypeKind::Text => Type::Text,
            ast::TypeKind::Nothing => Type::Nothing,
            ast::TypeKind::Option(inner) => {
                Type::Option(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::Result { success, failure } => Type::Result(
                Box::new(self.lower_type(success, generics, self_type)),
                Box::new(self.lower_type(failure, generics, self_type)),
            ),
            ast::TypeKind::List(inner) => {
                Type::List(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::Map { key, value } => Type::Map(
                Box::new(self.lower_type(key, generics, self_type)),
                Box::new(self.lower_type(value, generics, self_type)),
            ),
            ast::TypeKind::Array { element, length } => {
                let element = self.lower_type(element, generics, self_type);
                let length = eval_const_natural(length).unwrap_or_else(|| {
                    self.error(
                        codes::INVALID_CONSTANT,
                        "array length must be a constant natural number expression".to_owned(),
                        length.span,
                        "not a constant natural number",
                    );
                    0
                });
                Type::Array(Box::new(element), length)
            }
            ast::TypeKind::Boxed(inner) => {
                Type::Boxed(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::Function { parameters, result } => Type::Function {
                parameters: parameters
                    .iter()
                    .map(|parameter| self.lower_type(parameter, generics, self_type))
                    .collect(),
                result: Box::new(self.lower_type(result, generics, self_type)),
            },
            ast::TypeKind::RawPointer(inner) => {
                Type::RawPointer(Box::new(self.lower_type(inner, generics, self_type)))
            }
            ast::TypeKind::SelfType => {
                if let Some(self_type) = self_type {
                    self_type.clone()
                } else {
                    self.error(
                        codes::UNKNOWN_TYPE,
                        "`Self` is only valid inside a contract or implementation".to_owned(),
                        ty.span,
                        "`Self` is not valid here",
                    );
                    Type::SelfType
                }
            }
            ast::TypeKind::Named { name, arguments } => {
                let segments: Vec<String> = name
                    .segments
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                self.lower_named(
                    &segments, arguments, generics, self_type, ty.span, name.span,
                )
            }
        }
    }

    fn lower_named(
        &mut self,
        segments: &[String],
        arguments: &[ast::Type],
        generics: &[String],
        self_type: Option<&Type>,
        span: Span,
        name_span: Span,
    ) -> Type {
        if segments.len() == 1 {
            let name = &segments[0];
            if generics.iter().any(|parameter| parameter == name) {
                let args: Vec<Type> = arguments
                    .iter()
                    .map(|argument| self.lower_type(argument, generics, self_type))
                    .collect();
                if !args.is_empty() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!("type parameter `{name}` cannot take type arguments"),
                        span,
                        "unexpected type arguments",
                    );
                }
                return Type::Parameter(name.clone());
            }
            if name == "Problem" {
                if !arguments.is_empty() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        "Problem takes no type arguments".to_owned(),
                        span,
                        "unexpected type arguments",
                    );
                }
                return Type::named("Problem", vec![]);
            }
            if let Some((canonical, arity)) = self.local_types.get(name) {
                let args: Vec<Type> = arguments
                    .iter()
                    .map(|argument| self.lower_type(argument, generics, self_type))
                    .collect();
                if args.len() != *arity {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "type `{name}` expects {arity} type argument(s), found {}",
                            args.len()
                        ),
                        span,
                        "wrong number of type arguments",
                    );
                }
                return Type::Named {
                    name: canonical.clone(),
                    arguments: args,
                };
            }
            self.error(
                codes::UNKNOWN_TYPE,
                format!("unknown type `{name}`"),
                span,
                "unknown type",
            );
            return Type::Error;
        }
        let root = &segments[0];
        let rest = &segments[1..];
        let Some(import) = self.imports.get(root) else {
            self.error(
                codes::UNKNOWN_MODULE,
                format!("unknown module or import `{root}`"),
                name_span,
                "unknown module",
            );
            return Type::Error;
        };
        let module = import.module.clone();
        let Some(interface) = self.lookup_module(&module).cloned() else {
            self.error(
                codes::UNKNOWN_MODULE,
                format!("module `{module}` is not available"),
                name_span,
                "module not loaded",
            );
            return Type::Error;
        };
        let lowered_args: Vec<Type> = arguments
            .iter()
            .map(|argument| self.lower_type(argument, generics, self_type))
            .collect();
        if rest.len() == 1 {
            let member = &rest[0];
            match (module.as_str(), member.as_str()) {
                ("arenas", "Arena") => return self.single_std_arg(Type::Arena, lowered_args, span),
                ("arenas", "Handle") => {
                    return self.single_std_arg(Type::Handle, lowered_args, span);
                }
                ("synchronization", "Lock") => {
                    return self.single_std_arg(Type::Lock, lowered_args, span);
                }
                ("channels", "ChannelSender") => {
                    return self.single_std_arg(Type::ChannelSender, lowered_args, span);
                }
                ("channels", "ChannelReceiver") => {
                    return self.single_std_arg(Type::ChannelReceiver, lowered_args, span);
                }
                ("channels", "ChannelPair") => {
                    return self.single_std_arg(Type::ChannelPair, lowered_args, span);
                }
                ("threads", "ThreadHandle") => {
                    return self.single_std_arg(Type::ThreadHandle, lowered_args, span);
                }
                ("networking", "TcpStream" | "TcpListener") => {
                    return Type::named(format!("networking.{member}"), vec![]);
                }
                _ => {}
            }
            if let Some(structure) = interface.structures.get(member) {
                if !structure.public {
                    self.error(
                        codes::PRIVATE_ACCESS,
                        format!("type `{root}.{member}` is private"),
                        name_span,
                        "private type",
                    );
                }
                if lowered_args.len() != structure.generics.len() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "type `{root}.{member}` expects {} type argument(s), found {}",
                            structure.generics.len(),
                            lowered_args.len()
                        ),
                        span,
                        "wrong number of type arguments",
                    );
                }
                return Type::Named {
                    name: structure.canonical.clone(),
                    arguments: lowered_args,
                };
            }
            if let Some(choice) = interface.choices.get(member) {
                if !choice.public {
                    self.error(
                        codes::PRIVATE_ACCESS,
                        format!("type `{root}.{member}` is private"),
                        name_span,
                        "private type",
                    );
                }
                if lowered_args.len() != choice.generics.len() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "type `{root}.{member}` expects {} type argument(s), found {}",
                            choice.generics.len(),
                            lowered_args.len()
                        ),
                        span,
                        "wrong number of type arguments",
                    );
                }
                return Type::Named {
                    name: choice.canonical.clone(),
                    arguments: lowered_args,
                };
            }
        }
        self.error(
            codes::UNKNOWN_TYPE,
            format!("unknown type `{}`", segments.join(".")),
            span,
            "unknown type",
        );
        Type::Error
    }

    fn single_std_arg(
        &mut self,
        constructor: fn(Box<Type>) -> Type,
        arguments: Vec<Type>,
        span: Span,
    ) -> Type {
        if arguments.len() == 1 {
            constructor(Box::new(
                arguments.into_iter().next().expect("one argument"),
            ))
        } else {
            self.error(
                codes::WRONG_ARGUMENT_COUNT,
                format!("expected 1 type argument, found {}", arguments.len()),
                span,
                "wrong number of type arguments",
            );
            constructor(Box::new(Type::Error))
        }
    }
}

fn generic_names(generics: Option<&ast::GenericParameters>) -> Vec<GenericParamInfo> {
    generics.map_or_else(Vec::new, |generics| {
        generics
            .parameters
            .iter()
            .map(|parameter| GenericParamInfo {
                name: parameter.name.name.clone(),
                bounds: parameter
                    .bounds
                    .iter()
                    .map(|bound| {
                        bound
                            .segments
                            .iter()
                            .map(|segment| segment.name.as_str())
                            .collect::<Vec<_>>()
                            .join(".")
                    })
                    .collect(),
            })
            .collect()
    })
}

fn eval_const_natural(expression: &ast::Expression) -> Option<u64> {
    match &expression.kind {
        ExpressionKind::Literal(Literal::Integer(value)) => Some(*value),
        ExpressionKind::Parenthesized(inner) => eval_const_natural(inner),
        ExpressionKind::Unary {
            operator: UnaryOperator::Negate,
            ..
        } => None,
        ExpressionKind::Unary {
            operator: UnaryOperator::BitwiseNot,
            operand,
        } => Some(!eval_const_natural(operand)?),
        ExpressionKind::Binary {
            operator,
            left,
            right,
        } => {
            let left = eval_const_natural(left)?;
            let right = eval_const_natural(right)?;
            match operator {
                BinaryOperator::Add => left.checked_add(right),
                BinaryOperator::Subtract => left.checked_sub(right),
                BinaryOperator::Multiply => left.checked_mul(right),
                BinaryOperator::Divide if right != 0 => left.checked_div(right),
                BinaryOperator::Modulo if right != 0 => left.checked_rem(right),
                BinaryOperator::ShiftLeft => left.checked_shl(u32::try_from(right).ok()?),
                BinaryOperator::ShiftRight => left.checked_shr(u32::try_from(right).ok()?),
                BinaryOperator::BitwiseAnd => Some(left & right),
                BinaryOperator::BitwiseOr => Some(left | right),
                BinaryOperator::BitwiseExclusiveOr => Some(left ^ right),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Collects declarations and signatures for one module.
pub fn collect_module_interface(
    module: &ast::Module,
    module_name: &str,
    catalog: &BTreeMap<String, ModuleInterface>,
    diagnostics: &mut DiagnosticBag,
) -> ModuleInterface {
    let mut interface = ModuleInterface::new(module_name);
    let standards = standard_modules();
    let mut type_spans: BTreeMap<String, Span> = BTreeMap::new();
    let mut value_spans: BTreeMap<String, Span> = BTreeMap::new();
    let mut local_type_names: BTreeMap<String, (String, usize)> = BTreeMap::new();

    // First pass: names and imports.
    for declaration in &module.declarations {
        match &declaration.kind {
            ast::DeclarationKind::Import(import) => {
                let module = import.module.name.clone();
                let alias = import
                    .alias
                    .as_ref()
                    .map_or_else(|| module.clone(), |alias| alias.name.clone());
                if let Some(previous) = interface.imports.get(&alias) {
                    let _ = previous;
                    diagnostics.push(Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("import binding `{alias}` is declared more than once"),
                        Label::new(import.module.span, "duplicate import"),
                    ));
                    continue;
                }
                let loaded = catalog.contains_key(&module)
                    || standards.contains_key(&module)
                    || module == module_name;
                if !loaded {
                    diagnostics.push(Diagnostic::error(
                        codes::UNKNOWN_MODULE,
                        format!("module `{module}` could not be found"),
                        Label::new(import.module.span, "unknown module"),
                    ));
                }
                interface.imports.insert(
                    alias.clone(),
                    ImportInfo {
                        module,
                        alias,
                        path: import.from_path.as_ref().map(|path| path.value.clone()),
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Structure(structure) => {
                let canonical = interface.qualify(&structure.name.name);
                if let Some(previous) = type_spans.get(&structure.name.name) {
                    let diagnostic = Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("type `{}` is declared more than once", structure.name.name),
                        Label::new(structure.name.span, "duplicate declaration"),
                    )
                    .with_secondary(Label::new(*previous, "first declared here"));
                    diagnostics.push(diagnostic);
                    continue;
                }
                type_spans.insert(structure.name.name.clone(), structure.name.span);
                let arity = generic_names(structure.generic_parameters.as_ref()).len();
                local_type_names.insert(structure.name.name.clone(), (canonical.clone(), arity));
                interface
                    .local_types
                    .insert(structure.name.name.clone(), (canonical, arity));
            }
            ast::DeclarationKind::Choice(choice) => {
                let canonical = interface.qualify(&choice.name.name);
                if let Some(previous) = type_spans.get(&choice.name.name) {
                    let diagnostic = Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("type `{}` is declared more than once", choice.name.name),
                        Label::new(choice.name.span, "duplicate declaration"),
                    )
                    .with_secondary(Label::new(*previous, "first declared here"));
                    diagnostics.push(diagnostic);
                    continue;
                }
                type_spans.insert(choice.name.name.clone(), choice.name.span);
                let arity = generic_names(choice.generic_parameters.as_ref()).len();
                local_type_names.insert(choice.name.name.clone(), (canonical.clone(), arity));
                interface
                    .local_types
                    .insert(choice.name.name.clone(), (canonical, arity));
            }
            ast::DeclarationKind::Contract(contract) => {
                let canonical = interface.qualify(&contract.name.name);
                if type_spans.contains_key(&contract.name.name) {
                    diagnostics.push(Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!(
                            "contract `{}` conflicts with another type",
                            contract.name.name
                        ),
                        Label::new(contract.name.span, "duplicate declaration"),
                    ));
                } else {
                    type_spans.insert(contract.name.name.clone(), contract.name.span);
                }
                let _ = canonical;
            }
            ast::DeclarationKind::Function(function) => {
                if let Some(previous) = value_spans.get(&function.name.name) {
                    let diagnostic = Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("value `{}` is declared more than once", function.name.name),
                        Label::new(function.name.span, "duplicate declaration"),
                    )
                    .with_secondary(Label::new(*previous, "first declared here"));
                    diagnostics.push(diagnostic);
                } else {
                    value_spans.insert(function.name.name.clone(), function.name.span);
                }
            }
            ast::DeclarationKind::Constant(constant) => {
                if let Some(previous) = value_spans.get(&constant.name.name) {
                    let diagnostic = Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("value `{}` is declared more than once", constant.name.name),
                        Label::new(constant.name.span, "duplicate declaration"),
                    )
                    .with_secondary(Label::new(*previous, "first declared here"));
                    diagnostics.push(diagnostic);
                } else {
                    value_spans.insert(constant.name.name.clone(), constant.name.span);
                }
            }
            ast::DeclarationKind::External(external) => {
                if let Some(previous) = value_spans.get(&external.name.name) {
                    let diagnostic = Diagnostic::error(
                        codes::DUPLICATE_DEFINITION,
                        format!("value `{}` is declared more than once", external.name.name),
                        Label::new(external.name.span, "duplicate declaration"),
                    )
                    .with_secondary(Label::new(*previous, "first declared here"));
                    diagnostics.push(diagnostic);
                } else {
                    value_spans.insert(external.name.name.clone(), external.name.span);
                }
            }
            ast::DeclarationKind::Implementation(_) => {}
        }
    }

    // Contracts are added to local lookup for type lowering bounds resolution.
    let mut contract_names: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for declaration in &module.declarations {
        if let ast::DeclarationKind::Contract(contract) = &declaration.kind {
            let canonical = interface.qualify(&contract.name.name);
            let arity = generic_names(contract.generic_parameters.as_ref()).len();
            contract_names.insert(contract.name.name.clone(), (canonical, arity));
        }
    }

    // Use a combined catalog view containing standard modules as well.
    let mut all_modules = catalog.clone();
    for (name, standard) in standards {
        all_modules.entry(name).or_insert(standard);
    }
    let imports_snapshot = interface.imports.clone();
    let local_types_snapshot = local_type_names.clone();
    let mut lower = LowerContext {
        module_name,
        local_types: &local_types_snapshot,
        imports: &imports_snapshot,
        modules: &all_modules,
        diagnostics,
    };

    // Second pass: lower declarations.
    for declaration in &module.declarations {
        let public = declaration.visibility == Some(ast::Visibility::Public);
        match &declaration.kind {
            ast::DeclarationKind::Structure(structure) => {
                let generics = generic_names(structure.generic_parameters.as_ref());
                let generic_names_vec: Vec<String> = generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect();
                let mut fields = Vec::new();
                let mut seen = BTreeSet::new();
                for field in &structure.fields {
                    if !seen.insert(field.name.name.clone()) {
                        lower.error(
                            codes::DUPLICATE_DEFINITION,
                            format!(
                                "field `{}` is declared more than once in `{}`",
                                field.name.name, structure.name.name
                            ),
                            field.name.span,
                            "duplicate field",
                        );
                    }
                    let ty = lower.lower_type(&field.ty, &generic_names_vec, None);
                    fields.push(ValueInfo {
                        name: field.name.name.clone(),
                        ty,
                        span: field.span,
                    });
                }
                let canonical = interface.qualify(&structure.name.name);
                interface.structures.insert(
                    structure.name.name.clone(),
                    StructureInfo {
                        name: structure.name.name.clone(),
                        canonical,
                        generics,
                        fields,
                        public,
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Choice(choice) => {
                let generics = generic_names(choice.generic_parameters.as_ref());
                let generic_names_vec: Vec<String> = generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect();
                let mut cases = Vec::new();
                let mut seen_cases = BTreeSet::new();
                for case in &choice.cases {
                    if !seen_cases.insert(case.name.name.clone()) {
                        lower.error(
                            codes::DUPLICATE_DEFINITION,
                            format!(
                                "case `{}` is declared more than once in `{}`",
                                case.name.name, choice.name.name
                            ),
                            case.name.span,
                            "duplicate case",
                        );
                    }
                    let mut fields = Vec::new();
                    let mut seen_fields = BTreeSet::new();
                    for field in &case.fields {
                        if !seen_fields.insert(field.name.name.clone()) {
                            lower.error(
                                codes::DUPLICATE_DEFINITION,
                                format!(
                                    "field `{}` is declared more than once in case `{}`",
                                    field.name.name, case.name.name
                                ),
                                field.name.span,
                                "duplicate field",
                            );
                        }
                        let ty = lower.lower_type(&field.ty, &generic_names_vec, None);
                        fields.push(ValueInfo {
                            name: field.name.name.clone(),
                            ty,
                            span: field.span,
                        });
                    }
                    cases.push(CaseInfo {
                        name: case.name.name.clone(),
                        fields,
                        span: case.span,
                    });
                }
                let canonical = interface.qualify(&choice.name.name);
                interface.choices.insert(
                    choice.name.name.clone(),
                    ChoiceInfo {
                        name: choice.name.name.clone(),
                        canonical,
                        generics,
                        cases,
                        public,
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Contract(contract) => {
                let generics = generic_names(contract.generic_parameters.as_ref());
                let generic_names_vec: Vec<String> = generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect();
                let mut methods = Vec::new();
                for method in &contract.methods {
                    let info = lower_method(
                        &mut lower,
                        &method.name,
                        &method.parameters,
                        &method.result,
                        &generic_names_vec,
                        Some(&Type::SelfType),
                        method.span,
                    );
                    methods.push(info);
                }
                let supercontracts = contract
                    .supercontracts
                    .iter()
                    .map(|name| {
                        resolve_contract_name(
                            &name.segments,
                            &imports_snapshot,
                            &all_modules,
                            &contract_names,
                            &interface.module,
                        )
                    })
                    .collect();
                let canonical = interface.qualify(&contract.name.name);
                interface.contracts.insert(
                    contract.name.name.clone(),
                    ContractInfo {
                        name: contract.name.name.clone(),
                        canonical,
                        generics,
                        supercontracts,
                        methods,
                        public,
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Function(function) => {
                let generics = generic_names(function.generic_parameters.as_ref());
                let generic_names_vec: Vec<String> = generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect();
                let mut parameters = Vec::new();
                let mut seen = BTreeSet::new();
                for parameter in &function.parameters {
                    if !seen.insert(parameter.name.name.clone()) {
                        lower.error(
                            codes::DUPLICATE_DEFINITION,
                            format!(
                                "parameter `{}` is declared more than once",
                                parameter.name.name
                            ),
                            parameter.name.span,
                            "duplicate parameter",
                        );
                    }
                    let ty = lower.lower_type(&parameter.ty, &generic_names_vec, None);
                    parameters.push(ValueInfo {
                        name: parameter.name.name.clone(),
                        ty,
                        span: parameter.span,
                    });
                }
                let result = lower.lower_type(&function.result, &generic_names_vec, None);
                let canonical = interface.qualify(&function.name.name);
                interface.functions.insert(
                    function.name.name.clone(),
                    FunctionInfo {
                        name: function.name.name.clone(),
                        canonical,
                        generics,
                        parameters,
                        result,
                        public,
                        external: false,
                        external_symbol: None,
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::External(external) => {
                let mut parameters = Vec::new();
                for parameter in &external.parameters {
                    let ty = lower.lower_type(&parameter.ty, &[], None);
                    parameters.push(ValueInfo {
                        name: parameter.name.name.clone(),
                        ty,
                        span: parameter.span,
                    });
                }
                let result = lower.lower_type(&external.result, &[], None);
                let canonical = interface.qualify(&external.name.name);
                interface.functions.insert(
                    external.name.name.clone(),
                    FunctionInfo {
                        name: external.name.name.clone(),
                        canonical,
                        generics: Vec::new(),
                        parameters,
                        result,
                        public,
                        external: true,
                        external_symbol: Some(external.symbol.value.clone()),
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Constant(constant) => {
                let ty = constant
                    .ty
                    .as_ref()
                    .map(|ty| lower.lower_type(ty, &[], None));
                let canonical = interface.qualify(&constant.name.name);
                interface.constants.insert(
                    constant.name.name.clone(),
                    ConstantInfo {
                        name: constant.name.name.clone(),
                        canonical,
                        ty,
                        public,
                        span: declaration.span,
                    },
                );
            }
            ast::DeclarationKind::Implementation(implementation) => {
                let contract_segments: Vec<String> = implementation
                    .contract
                    .name
                    .segments
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                let contract = resolve_contract_name(
                    &implementation.contract.name.segments,
                    &imports_snapshot,
                    &all_modules,
                    &contract_names,
                    &interface.module,
                );
                if contract == "?" {
                    lower.error(
                        codes::UNKNOWN_TYPE,
                        format!("unknown contract `{}`", contract_segments.join(".")),
                        implementation.contract.name.span,
                        "unknown contract",
                    );
                }
                let contract_arguments: Vec<Type> = implementation
                    .contract
                    .arguments
                    .iter()
                    .map(|argument| lower.lower_type(argument, &[], None))
                    .collect();
                let target = lower.lower_type(&implementation.target, &[], None);
                let mut methods = Vec::new();
                for method in &implementation.methods {
                    let info = lower_method(
                        &mut lower,
                        &method.name,
                        &method.parameters,
                        &method.result,
                        &[],
                        Some(&target),
                        method.span,
                    );
                    methods.push(info);
                }
                interface.implementations.push(ImplementationInfo {
                    contract,
                    contract_arguments,
                    target,
                    methods,
                    span: declaration.span,
                });
            }
            ast::DeclarationKind::Import(_) => {}
        }
    }

    // Check contract bounds exist and implementation method conformance minimally.
    let _ = lower.module_name;
    check_contracts_and_implementations(&interface, &all_modules, diagnostics);
    interface
}

fn resolve_contract_name(
    segments: &[ast::Identifier],
    imports: &BTreeMap<String, ImportInfo>,
    modules: &BTreeMap<String, ModuleInterface>,
    local_contracts: &BTreeMap<String, (String, usize)>,
    module_name: &str,
) -> String {
    if segments.is_empty() {
        return "?".to_owned();
    }
    if segments.len() == 1 {
        let name = &segments[0].name;
        if let Some((canonical, _)) = local_contracts.get(name) {
            return canonical.clone();
        }
        if prelude_interface().contracts.contains_key(name) {
            return name.clone();
        }
        return "?".to_owned();
    }
    let root = &segments[0].name;
    let member = &segments[1].name;
    let Some(import) = imports.get(root) else {
        return "?".to_owned();
    };
    let Some(interface) = modules.get(&import.module) else {
        return "?".to_owned();
    };
    if let Some(contract) = interface.contracts.get(member) {
        return contract.canonical.clone();
    }
    let _ = module_name;
    "?".to_owned()
}

fn lower_method(
    lower: &mut LowerContext<'_>,
    name: &ast::Identifier,
    parameters: &[ast::MethodParameter],
    result: &ast::Type,
    generics: &[String],
    self_type: Option<&Type>,
    span: Span,
) -> MethodInfo {
    let mut receiver = ReceiverKind::Borrowed;
    let mut receiver_span = None;
    let mut value_parameters = Vec::new();
    let mut seen_receiver = false;
    for parameter in parameters {
        match parameter {
            ast::MethodParameter::Receiver(explicit) => {
                if seen_receiver || !value_parameters.is_empty() {
                    lower.error(
                        codes::INVALID_ARGUMENT,
                        "receiver parameter must appear first and only once".to_owned(),
                        explicit.span,
                        "invalid receiver position",
                    );
                }
                seen_receiver = true;
                receiver = match explicit.mode {
                    ast::ReceiverMode::Changing => ReceiverKind::Changing,
                    ast::ReceiverMode::Owning => ReceiverKind::Owning,
                };
                receiver_span = Some(explicit.span);
            }
            ast::MethodParameter::Value(parameter) => {
                let ty = lower.lower_type(&parameter.ty, generics, self_type);
                value_parameters.push(ValueInfo {
                    name: parameter.name.name.clone(),
                    ty,
                    span: parameter.span,
                });
            }
        }
    }
    let result = lower.lower_type(result, generics, self_type);
    MethodInfo {
        name: name.name.clone(),
        receiver,
        receiver_span,
        parameters: value_parameters,
        result,
        span,
    }
}

fn check_contracts_and_implementations(
    interface: &ModuleInterface,
    modules: &BTreeMap<String, ModuleInterface>,
    diagnostics: &mut DiagnosticBag,
) {
    let prelude = prelude_interface();
    let find_contract = |name: &str| -> Option<ContractInfo> {
        interface
            .contracts
            .values()
            .find(|contract| contract.canonical == name)
            .cloned()
            .or_else(|| prelude.contracts.get(name).cloned())
            .or_else(|| {
                modules
                    .values()
                    .flat_map(|module| module.contracts.values())
                    .find(|contract| contract.canonical == name)
                    .cloned()
            })
    };
    for contract in interface.contracts.values() {
        for bound in &contract.supercontracts {
            if bound == "?" || find_contract(bound).is_none() {
                diagnostics.push(Diagnostic::error(
                    codes::UNKNOWN_TYPE,
                    format!("unknown supercontract `{bound}`"),
                    Label::new(contract.span, "unknown supercontract"),
                ));
            }
        }
        for generic in &contract.generics {
            for bound in &generic.bounds {
                let canonical = resolve_contract_text(bound, interface, &prelude, modules);
                if canonical.is_none() {
                    diagnostics.push(Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        format!("unknown contract bound `{bound}`"),
                        Label::new(contract.span, "unknown contract bound"),
                    ));
                }
            }
        }
    }
    for structure in interface.structures.values() {
        for generic in &structure.generics {
            for bound in &generic.bounds {
                if resolve_contract_text(bound, interface, &prelude, modules).is_none() {
                    diagnostics.push(Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        format!("unknown contract bound `{bound}`"),
                        Label::new(structure.span, "unknown contract bound"),
                    ));
                }
            }
        }
    }
    for choice in interface.choices.values() {
        for generic in &choice.generics {
            for bound in &generic.bounds {
                if resolve_contract_text(bound, interface, &prelude, modules).is_none() {
                    diagnostics.push(Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        format!("unknown contract bound `{bound}`"),
                        Label::new(choice.span, "unknown contract bound"),
                    ));
                }
            }
        }
    }
    for function in interface.functions.values() {
        for generic in &function.generics {
            for bound in &generic.bounds {
                if resolve_contract_text(bound, interface, &prelude, modules).is_none() {
                    diagnostics.push(Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        format!("unknown contract bound `{bound}`"),
                        Label::new(function.span, "unknown contract bound"),
                    ));
                }
            }
        }
    }
    let implementations = interface.implementations.clone();
    for implementation in &implementations {
        let Some(contract) = find_contract(&implementation.contract) else {
            diagnostics.push(Diagnostic::error(
                codes::UNKNOWN_TYPE,
                format!("unknown contract `{}`", implementation.contract),
                Label::new(implementation.span, "unknown contract"),
            ));
            continue;
        };
        for required in &contract.methods {
            let Some(provided) = implementation
                .methods
                .iter()
                .find(|method| method.name == required.name)
            else {
                diagnostics.push(Diagnostic::error(
                    codes::DUPLICATE_DEFINITION,
                    format!(
                        "implementation of `{}` is missing method `{}`",
                        contract.name, required.name
                    ),
                    Label::new(implementation.span, "missing required method"),
                ));
                continue;
            };
            let expected = MethodInfo {
                name: required.name.clone(),
                receiver: required.receiver,
                receiver_span: None,
                parameters: required
                    .parameters
                    .iter()
                    .map(|parameter| ValueInfo {
                        name: parameter.name.clone(),
                        ty: parameter
                            .ty
                            .substitute(&[("Self".to_owned(), implementation.target.clone())]),
                        span: parameter.span,
                    })
                    .collect(),
                result: required
                    .result
                    .substitute(&[("Self".to_owned(), implementation.target.clone())]),
                span: required.span,
            };
            if provided.receiver != expected.receiver
                || provided.parameters.len() != expected.parameters.len()
                || provided.result != expected.result
                || provided
                    .parameters
                    .iter()
                    .zip(&expected.parameters)
                    .any(|(left, right)| left.ty != right.ty)
            {
                diagnostics.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    format!(
                        "method `{}` does not match contract `{}` signature",
                        required.name, contract.name
                    ),
                    Label::new(provided.span, "signature mismatch"),
                ));
            }
        }
        for provided in &implementation.methods {
            if !contract
                .methods
                .iter()
                .any(|method| method.name == provided.name)
            {
                diagnostics.push(Diagnostic::error(
                    codes::DUPLICATE_DEFINITION,
                    format!(
                        "method `{}` is not part of contract `{}`",
                        provided.name, contract.name
                    ),
                    Label::new(provided.span, "extra method"),
                ));
            }
        }
    }
}

fn resolve_contract_text(
    bound: &str,
    interface: &ModuleInterface,
    prelude: &ModuleInterface,
    modules: &BTreeMap<String, ModuleInterface>,
) -> Option<String> {
    if bound.contains('.') {
        let mut parts = bound.split('.');
        let root = parts.next()?;
        let member = parts.next()?;
        let import = interface.imports.get(root)?;
        let module = modules.get(&import.module)?;
        return module
            .contracts
            .get(member)
            .map(|contract| contract.canonical.clone());
    }
    interface
        .contracts
        .get(bound)
        .map(|contract| contract.canonical.clone())
        .or_else(|| {
            prelude
                .contracts
                .get(bound)
                .map(|contract| contract.canonical.clone())
        })
}

/// Resolves one AST type in the context of an already collected module interface.
pub fn resolve_type(
    ty: &ast::Type,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    generics: &[String],
    self_type: Option<&Type>,
    diagnostics: &mut DiagnosticBag,
) -> Type {
    let mut modules = catalog.clone();
    for (name, standard) in standard_modules() {
        modules.entry(name).or_insert(standard);
    }
    modules
        .entry(interface.module.clone())
        .or_insert_with(|| interface.clone());
    let local_types = interface.local_types.clone();
    let imports = interface.imports.clone();
    let mut lower = LowerContext {
        module_name: &interface.module,
        local_types: &local_types,
        imports: &imports,
        modules: &modules,
        diagnostics,
    };
    lower.lower_type(ty, generics, self_type)
}
