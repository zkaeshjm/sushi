//! Semantic type representation shared by the type and ownership checkers.

use std::fmt;

/// A resolved Sushi type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// Error sentinel used after a diagnostic.
    Error,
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
    /// `list of T`
    List(Box<Type>),
    /// `map from K to V`
    Map(Box<Type>, Box<Type>),
    /// `array of T with N`
    Array(Box<Type>, u64),
    /// `box of T`
    Boxed(Box<Type>),
    /// `option of T`
    Option(Box<Type>),
    /// `result of T or E`
    Result(Box<Type>, Box<Type>),
    /// `function from (A, ...) to R`
    Function {
        /// Parameter types.
        parameters: Vec<Type>,
        /// Return type.
        result: Box<Type>,
    },
    /// `shared T`
    Shared(Box<Type>),
    /// `borrowed T`
    Borrowed(Box<Type>),
    /// `changing T`
    Changing(Box<Type>),
    /// `raw pointer to T`
    RawPointer(Box<Type>),
    /// `Self`
    SelfType,
    /// `Arena of T`
    Arena(Box<Type>),
    /// `Handle of T`
    Handle(Box<Type>),
    /// `Lock of T`
    Lock(Box<Type>),
    /// `ChannelSender of T`
    ChannelSender(Box<Type>),
    /// `ChannelReceiver of T`
    ChannelReceiver(Box<Type>),
    /// `ChannelPair of T`
    ChannelPair(Box<Type>),
    /// `ThreadHandle of T`
    ThreadHandle(Box<Type>),
    /// Nominal user or standard type with canonical name.
    Named {
        /// Canonical module-qualified name (for example `geometry.Rectangle`).
        name: String,
        /// Generic type arguments.
        arguments: Vec<Type>,
    },
    /// A declaration type parameter such as `T` before instantiation.
    Parameter(String),
    /// An inference variable.
    Variable(u32),
}

impl Type {
    /// Returns `Some(name)` for a named type.
    #[must_use]
    pub fn named(name: impl Into<String>, arguments: Vec<Type>) -> Self {
        Self::Named {
            name: name.into(),
            arguments,
        }
    }

    /// Returns whether this is an integer type (`byte` included).
    #[must_use]
    pub const fn is_integer(&self) -> bool {
        matches!(
            self,
            Self::WholeNumber | Self::NaturalNumber | Self::SmallWholeNumber | Self::Byte
        )
    }

    /// Returns whether this is a signed integer type.
    #[must_use]
    pub const fn is_signed_integer(&self) -> bool {
        matches!(self, Self::WholeNumber | Self::SmallWholeNumber)
    }

    /// Returns whether this is a numeric type (`decimal` or integer).
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        self.is_integer() || matches!(self, Self::Decimal)
    }

    /// Returns whether this is a view type.
    #[must_use]
    pub const fn is_view(&self) -> bool {
        matches!(self, Self::Borrowed(_) | Self::Changing(_))
    }

    /// Returns the inner type of a view, or the type itself.
    #[must_use]
    pub fn stripped_view(&self) -> &Self {
        match self {
            Self::Borrowed(inner) | Self::Changing(inner) => inner,
            other => other,
        }
    }

    /// Returns whether the type has no borrowed/changing view at the top level.
    #[must_use]
    pub fn is_owned(&self) -> bool {
        !self.is_view()
    }

    /// Substitutes declaration type parameters.
    #[must_use]
    pub fn substitute(&self, substitutions: &[(String, Type)]) -> Self {
        if substitutions.is_empty() {
            return self.clone();
        }
        match self {
            Self::Parameter(name) => substitutions
                .iter()
                .find(|(parameter, _)| parameter == name)
                .map_or_else(|| self.clone(), |(_, replacement)| replacement.clone()),
            Self::SelfType => substitutions
                .iter()
                .find(|(parameter, _)| parameter == "Self")
                .map_or_else(|| self.clone(), |(_, replacement)| replacement.clone()),
            Self::List(inner) => Self::List(Box::new(inner.substitute(substitutions))),
            Self::Map(key, value) => Self::Map(
                Box::new(key.substitute(substitutions)),
                Box::new(value.substitute(substitutions)),
            ),
            Self::Array(inner, length) => {
                Self::Array(Box::new(inner.substitute(substitutions)), *length)
            }
            Self::Boxed(inner) => Self::Boxed(Box::new(inner.substitute(substitutions))),
            Self::Option(inner) => Self::Option(Box::new(inner.substitute(substitutions))),
            Self::Result(success, failure) => Self::Result(
                Box::new(success.substitute(substitutions)),
                Box::new(failure.substitute(substitutions)),
            ),
            Self::Function { parameters, result } => Self::Function {
                parameters: parameters
                    .iter()
                    .map(|parameter| parameter.substitute(substitutions))
                    .collect(),
                result: Box::new(result.substitute(substitutions)),
            },
            Self::Shared(inner) => Self::Shared(Box::new(inner.substitute(substitutions))),
            Self::Borrowed(inner) => Self::Borrowed(Box::new(inner.substitute(substitutions))),
            Self::Changing(inner) => Self::Changing(Box::new(inner.substitute(substitutions))),
            Self::RawPointer(inner) => Self::RawPointer(Box::new(inner.substitute(substitutions))),
            Self::Arena(inner) => Self::Arena(Box::new(inner.substitute(substitutions))),
            Self::Handle(inner) => Self::Handle(Box::new(inner.substitute(substitutions))),
            Self::Lock(inner) => Self::Lock(Box::new(inner.substitute(substitutions))),
            Self::ChannelSender(inner) => {
                Self::ChannelSender(Box::new(inner.substitute(substitutions)))
            }
            Self::ChannelReceiver(inner) => {
                Self::ChannelReceiver(Box::new(inner.substitute(substitutions)))
            }
            Self::ChannelPair(inner) => {
                Self::ChannelPair(Box::new(inner.substitute(substitutions)))
            }
            Self::ThreadHandle(inner) => {
                Self::ThreadHandle(Box::new(inner.substitute(substitutions)))
            }
            Self::Named { name, arguments } => Self::Named {
                name: name.clone(),
                arguments: arguments
                    .iter()
                    .map(|argument| argument.substitute(substitutions))
                    .collect(),
            },
            Self::Error
            | Self::WholeNumber
            | Self::NaturalNumber
            | Self::SmallWholeNumber
            | Self::Byte
            | Self::Decimal
            | Self::Truth
            | Self::Text
            | Self::Nothing
            | Self::Variable(_) => self.clone(),
        }
    }

    /// Returns whether this type still contains an unresolved type parameter,
    /// `Self`, inference variable or error sentinel.
    #[must_use]
    pub fn contains_unresolved(&self) -> bool {
        match self {
            Self::Parameter(_) | Self::SelfType | Self::Variable(_) | Self::Error => true,
            Self::List(inner)
            | Self::Boxed(inner)
            | Self::Option(inner)
            | Self::Shared(inner)
            | Self::Borrowed(inner)
            | Self::Changing(inner)
            | Self::RawPointer(inner)
            | Self::Arena(inner)
            | Self::Handle(inner)
            | Self::Lock(inner)
            | Self::ChannelSender(inner)
            | Self::ChannelReceiver(inner)
            | Self::ChannelPair(inner)
            | Self::ThreadHandle(inner) => inner.contains_unresolved(),
            Self::Array(inner, _) => inner.contains_unresolved(),
            Self::Map(key, value) | Self::Result(key, value) => {
                key.contains_unresolved() || value.contains_unresolved()
            }
            Self::Function { parameters, result } => {
                parameters.iter().any(Self::contains_unresolved) || result.contains_unresolved()
            }
            Self::Named { arguments, .. } => arguments.iter().any(Self::contains_unresolved),
            _ => false,
        }
    }

    /// Returns whether inference variables appear in this type.
    #[must_use]
    pub fn has_variable(&self) -> bool {
        match self {
            Self::Variable(_) => true,
            Self::List(inner)
            | Self::Boxed(inner)
            | Self::Option(inner)
            | Self::Shared(inner)
            | Self::Borrowed(inner)
            | Self::Changing(inner)
            | Self::RawPointer(inner)
            | Self::Arena(inner)
            | Self::Handle(inner)
            | Self::Lock(inner)
            | Self::ChannelSender(inner)
            | Self::ChannelReceiver(inner)
            | Self::ChannelPair(inner)
            | Self::ThreadHandle(inner) => inner.has_variable(),
            Self::Array(inner, _) => inner.has_variable(),
            Self::Map(key, value) | Self::Result(key, value) => {
                key.has_variable() || value.has_variable()
            }
            Self::Function { parameters, result } => {
                parameters.iter().any(Self::has_variable) || result.has_variable()
            }
            Self::Named { arguments, .. } => arguments.iter().any(Self::has_variable),
            _ => false,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => formatter.write_str("<error>"),
            Self::WholeNumber => formatter.write_str("whole number"),
            Self::NaturalNumber => formatter.write_str("natural number"),
            Self::SmallWholeNumber => formatter.write_str("small whole number"),
            Self::Byte => formatter.write_str("byte"),
            Self::Decimal => formatter.write_str("decimal"),
            Self::Truth => formatter.write_str("truth"),
            Self::Text => formatter.write_str("text"),
            Self::Nothing => formatter.write_str("nothing"),
            Self::List(inner) => write!(formatter, "list of {inner}"),
            Self::Map(key, value) => write!(formatter, "map from {key} to {value}"),
            Self::Array(inner, length) => write!(formatter, "array of {inner} with {length}"),
            Self::Boxed(inner) => write!(formatter, "box of {inner}"),
            Self::Option(inner) => write!(formatter, "option of {inner}"),
            Self::Result(success, failure) => {
                write!(formatter, "result of {success} or {failure}")
            }
            Self::Function { parameters, result } => {
                formatter.write_str("function from (")?;
                for (index, parameter) in parameters.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{parameter}")?;
                }
                write!(formatter, ") to {result}")
            }
            Self::Shared(inner) => write!(formatter, "shared {inner}"),
            Self::Borrowed(inner) => write!(formatter, "borrowed {inner}"),
            Self::Changing(inner) => write!(formatter, "changing {inner}"),
            Self::RawPointer(inner) => write!(formatter, "raw pointer to {inner}"),
            Self::SelfType => formatter.write_str("Self"),
            Self::Arena(inner) => write!(formatter, "Arena of {inner}"),
            Self::Handle(inner) => write!(formatter, "Handle of {inner}"),
            Self::Lock(inner) => write!(formatter, "Lock of {inner}"),
            Self::ChannelSender(inner) => write!(formatter, "ChannelSender of {inner}"),
            Self::ChannelReceiver(inner) => write!(formatter, "ChannelReceiver of {inner}"),
            Self::ChannelPair(inner) => write!(formatter, "ChannelPair of {inner}"),
            Self::ThreadHandle(inner) => write!(formatter, "ThreadHandle of {inner}"),
            Self::Named { name, arguments } => {
                formatter.write_str(name)?;
                if !arguments.is_empty() {
                    formatter.write_str(" of ")?;
                    for (index, argument) in arguments.iter().enumerate() {
                        if index > 0 {
                            formatter.write_str(", ")?;
                        }
                        write!(formatter, "{argument}")?;
                    }
                }
                Ok(())
            }
            Self::Parameter(name) => formatter.write_str(name),
            Self::Variable(id) => write!(formatter, "?{id}"),
        }
    }
}
