#![forbid(unsafe_code)]
//! Resolved semantic types, module interfaces and name/declaration resolution.

pub mod interface;
pub mod types;

pub use interface::{
    CaseInfo, ChoiceInfo, ConstantInfo, ContractInfo, FunctionInfo, GenericParamInfo,
    ImplementationInfo, ImportInfo, MethodInfo, ModuleInterface, ReceiverKind, StructureInfo,
    TypeLookup, ValueInfo, collect_module_interface, prelude_interface, standard_modules,
};
pub use types::Type;
