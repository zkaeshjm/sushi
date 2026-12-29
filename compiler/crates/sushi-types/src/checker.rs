//! Type checker implementation.

use std::collections::{BTreeMap, BTreeSet};

use crate::{implemented_contract, is_copy_type};
use sushi_diagnostics::{Diagnostic, DiagnosticBag, Label, codes};
use sushi_hir::Type;
use sushi_hir::interface::{
    CaseInfo, ChoiceInfo, ContractInfo, FunctionInfo, MethodInfo, ModuleInterface, ReceiverKind,
    StructureInfo, prelude_interface, resolve_type, standard_modules,
};
use sushi_source::Span;
use sushi_syntax::Identifier;
use sushi_syntax::ast::{
    self, BinaryOperator, Block, ClosureBody, Expression, ExpressionKind, Literal, MethodParameter,
    NodeId, Pattern, PatternKind, PatternLiteral, Place, PlaceKind, RepeatClause, Statement,
    StatementKind, Type as AstType, UnaryOperator,
};

use crate::{
    CaptureMode, CaptureOwnership, ClosureCapture, ClosureEnvironmentDescriptor, ClosureId,
    ClosureTypeInfo, EnvironmentField, ResolvedCall, ResolvedName, TypedProgram, VariableId,
};

trait CallArgumentExt {
    fn argument_name(&self) -> Option<&Identifier>;
}

impl CallArgumentExt for ast::Argument {
    fn argument_name(&self) -> Option<&Identifier> {
        self.name.as_ref()
    }
}

#[derive(Default)]
struct Unifier {
    bindings: BTreeMap<u32, Type>,
}

impl Unifier {
    fn resolve(&self, ty: &Type) -> Type {
        match ty {
            Type::Variable(id) => match self.bindings.get(id) {
                Some(bound) => self.resolve(bound),
                None => ty.clone(),
            },
            Type::List(inner) => Type::List(Box::new(self.resolve(inner))),
            Type::Map(key, value) => {
                Type::Map(Box::new(self.resolve(key)), Box::new(self.resolve(value)))
            }
            Type::Array(inner, length) => Type::Array(Box::new(self.resolve(inner)), *length),
            Type::Boxed(inner) => Type::Boxed(Box::new(self.resolve(inner))),
            Type::Option(inner) => Type::Option(Box::new(self.resolve(inner))),
            Type::Result(success, failure) => Type::Result(
                Box::new(self.resolve(success)),
                Box::new(self.resolve(failure)),
            ),
            Type::Function { parameters, result } => Type::Function {
                parameters: parameters.iter().map(|p| self.resolve(p)).collect(),
                result: Box::new(self.resolve(result)),
            },
            Type::Shared(inner) => Type::Shared(Box::new(self.resolve(inner))),
            Type::Borrowed(inner) => Type::Borrowed(Box::new(self.resolve(inner))),
            Type::Changing(inner) => Type::Changing(Box::new(self.resolve(inner))),
            Type::RawPointer(inner) => Type::RawPointer(Box::new(self.resolve(inner))),
            Type::Arena(inner) => Type::Arena(Box::new(self.resolve(inner))),
            Type::Handle(inner) => Type::Handle(Box::new(self.resolve(inner))),
            Type::Lock(inner) => Type::Lock(Box::new(self.resolve(inner))),
            Type::ChannelSender(inner) => Type::ChannelSender(Box::new(self.resolve(inner))),
            Type::ChannelReceiver(inner) => Type::ChannelReceiver(Box::new(self.resolve(inner))),
            Type::ChannelPair(inner) => Type::ChannelPair(Box::new(self.resolve(inner))),
            Type::ThreadHandle(inner) => Type::ThreadHandle(Box::new(self.resolve(inner))),
            Type::Named { name, arguments } => Type::Named {
                name: name.clone(),
                arguments: arguments.iter().map(|a| self.resolve(a)).collect(),
            },
            other => other.clone(),
        }
    }

    fn occurs(&self, id: u32, ty: &Type) -> bool {
        match ty {
            Type::Variable(other) => {
                if *other == id {
                    true
                } else {
                    self.bindings
                        .get(other)
                        .is_some_and(|bound| self.occurs(id, bound))
                }
            }
            Type::List(inner)
            | Type::Boxed(inner)
            | Type::Option(inner)
            | Type::Shared(inner)
            | Type::Borrowed(inner)
            | Type::Changing(inner)
            | Type::RawPointer(inner)
            | Type::Arena(inner)
            | Type::Handle(inner)
            | Type::Lock(inner)
            | Type::ChannelSender(inner)
            | Type::ChannelReceiver(inner)
            | Type::ChannelPair(inner)
            | Type::ThreadHandle(inner) => self.occurs(id, inner),
            Type::Array(inner, _) => self.occurs(id, inner),
            Type::Map(a, b) | Type::Result(a, b) => self.occurs(id, a) || self.occurs(id, b),
            Type::Function { parameters, result } => {
                parameters.iter().any(|p| self.occurs(id, p)) || self.occurs(id, result)
            }
            Type::Named { arguments, .. } => arguments.iter().any(|a| self.occurs(id, a)),
            _ => false,
        }
    }

    fn unify(
        &mut self,
        expected: &Type,
        actual: &Type,
        span: sushi_source::Span,
        diagnostics: &mut DiagnosticBag,
    ) -> bool {
        let left = self.resolve(expected);
        let right = self.resolve(actual);
        if left == right || matches!(left, Type::Error) || matches!(right, Type::Error) {
            return true;
        }
        match (&left, &right) {
            (Type::Variable(id), other) => {
                if self.occurs(*id, other) {
                    diagnostics.push(Diagnostic::error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        format!("infinite type: {other} contains itself"),
                        Label::new(span, "infinite type"),
                    ));
                    return false;
                }
                self.bindings.insert(*id, other.clone());
                true
            }
            (other, Type::Variable(id)) => {
                if self.occurs(*id, other) {
                    diagnostics.push(Diagnostic::error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        format!("infinite type: {other} contains itself"),
                        Label::new(span, "infinite type"),
                    ));
                    return false;
                }
                self.bindings.insert(*id, other.clone());
                true
            }
            (Type::List(a), Type::List(b))
            | (Type::Boxed(a), Type::Boxed(b))
            | (Type::Option(a), Type::Option(b))
            | (Type::Shared(a), Type::Shared(b))
            | (Type::Borrowed(a), Type::Borrowed(b))
            | (Type::Changing(a), Type::Changing(b))
            | (Type::RawPointer(a), Type::RawPointer(b))
            | (Type::Arena(a), Type::Arena(b))
            | (Type::Handle(a), Type::Handle(b))
            | (Type::Lock(a), Type::Lock(b))
            | (Type::ChannelSender(a), Type::ChannelSender(b))
            | (Type::ChannelReceiver(a), Type::ChannelReceiver(b))
            | (Type::ChannelPair(a), Type::ChannelPair(b))
            | (Type::ThreadHandle(a), Type::ThreadHandle(b)) => self.unify(a, b, span, diagnostics),
            (Type::Array(a, n), Type::Array(b, m)) => {
                if n != m {
                    diagnostics.push(Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        format!("expected array of length {n}, found array of length {m}"),
                        Label::new(span, "array length mismatch"),
                    ));
                    return false;
                }
                self.unify(a, b, span, diagnostics)
            }
            (Type::Map(ak, av), Type::Map(bk, bv))
            | (Type::Result(ak, av), Type::Result(bk, bv)) => {
                self.unify(ak, bk, span, diagnostics) && self.unify(av, bv, span, diagnostics)
            }
            (
                Type::Function {
                    parameters: ap,
                    result: ar,
                },
                Type::Function {
                    parameters: bp,
                    result: br,
                },
            ) => {
                if ap.len() != bp.len() {
                    self.mismatch(&left, &right, span, diagnostics);
                    return false;
                }
                let mut ok = true;
                for (a, b) in ap.iter().zip(bp) {
                    ok &= self.unify(a, b, span, diagnostics);
                }
                ok && self.unify(ar, br, span, diagnostics)
            }
            (
                Type::Named {
                    name: an,
                    arguments: aa,
                },
                Type::Named {
                    name: bn,
                    arguments: ba,
                },
            ) if an == bn && aa.len() == ba.len() => {
                let mut ok = true;
                for (a, b) in aa.iter().zip(ba) {
                    ok &= self.unify(a, b, span, diagnostics);
                }
                ok
            }
            _ => {
                self.mismatch(&left, &right, span, diagnostics);
                false
            }
        }
    }

    fn mismatch(
        &self,
        expected: &Type,
        actual: &Type,
        span: sushi_source::Span,
        diagnostics: &mut DiagnosticBag,
    ) {
        diagnostics.push(Diagnostic::error(
            codes::TYPE_MISMATCH,
            format!("expected `{expected}`, found `{actual}`"),
            Label::new(span, "type mismatch"),
        ));
    }
}

#[derive(Clone, Debug)]
struct Local {
    ty: Type,
    mutable: bool,
    variable_id: Option<NodeId>,
}

#[derive(Default)]
struct Scope {
    locals: BTreeMap<String, Local>,
}

struct Checker<'a> {
    interface: &'a ModuleInterface,
    catalog: BTreeMap<String, ModuleInterface>,
    prelude: ModuleInterface,
    program: TypedProgram,
    scopes: Vec<Scope>,
    constant_types: BTreeMap<String, Type>,
    generics: Vec<(String, Vec<String>)>,
    self_type: Option<Type>,
    expected_returns: Vec<Type>,
    inferred_returns: Vec<Option<Type>>,
    loop_depth: u32,
    unsafe_depth: u32,
    next_variable: u32,
}

pub(crate) fn check(
    module: &ast::Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
) -> TypedProgram {
    let mut combined = catalog.clone();
    for (name, standard) in standard_modules() {
        combined.entry(name).or_insert(standard);
    }
    let mut checker = Checker {
        interface,
        catalog: combined,
        prelude: prelude_interface(),
        program: TypedProgram {
            expression_types: BTreeMap::new(),
            place_types: BTreeMap::new(),
            pattern_types: BTreeMap::new(),
            binding_types: BTreeMap::new(),
            resolutions: BTreeMap::new(),
            calls: BTreeMap::new(),
            diagnostics: DiagnosticBag::new(),
            closure_captures: BTreeMap::new(),
            closure_types: BTreeMap::new(),
            closure_environments: BTreeMap::new(),
        },
        scopes: Vec::new(),
        constant_types: BTreeMap::new(),
        generics: Vec::new(),
        self_type: None,
        expected_returns: Vec::new(),
        inferred_returns: Vec::new(),
        loop_depth: 0,
        unsafe_depth: 0,
        next_variable: 0,
    };
    checker.validate_recursive_types();
    checker.check_declarations(module);
    let mut diagnostics = std::mem::take(&mut checker.program.diagnostics).into_vec();
    diagnostics.sort_by_key(|diagnostic| {
        (
            diagnostic.primary.span.file().raw(),
            diagnostic.primary.span.start(),
        )
    });
    let mut bag = DiagnosticBag::new();
    for diagnostic in diagnostics {
        bag.push(diagnostic);
    }
    checker.program.diagnostics = bag;
    checker.program
}

impl Checker<'_> {
    fn error(
        &mut self,
        code: sushi_diagnostics::DiagnosticCode,
        message: String,
        span: sushi_source::Span,
        label: &str,
    ) {
        self.program.diagnostics.push(Diagnostic::error(
            code,
            message,
            Label::new(span, label.to_owned()),
        ));
    }

    fn fresh(&mut self) -> Type {
        let id = self.next_variable;
        self.next_variable += 1;
        Type::Variable(id)
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn insert_local(
        &mut self,
        name: &str,
        ty: Type,
        mutable: bool,
        variable_id: Option<NodeId>,
        span: sushi_source::Span,
    ) {
        if let Some(scope) = self.scopes.last_mut() {
            if scope.locals.contains_key(name) {
                // This is checked before insertion by the callers where needed.
                let _ = span;
            }
            scope.locals.insert(
                name.to_owned(),
                Local {
                    ty,
                    mutable,
                    variable_id,
                },
            );
        }
    }

    fn local(&self, name: &str) -> Option<Local> {
        for scope in self.scopes.iter().rev() {
            if let Some(local) = scope.locals.get(name) {
                return Some(local.clone());
            }
        }
        None
    }

    fn in_current_scope(&self, name: &str) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| scope.locals.contains_key(name))
    }

    fn resolve_ast_type(&mut self, ty: &AstType, span_for_error: sushi_source::Span) -> Type {
        let generic_names: Vec<String> =
            self.generics.iter().map(|(name, _)| name.clone()).collect();
        let self_ty = self.self_type.clone();
        let before = self.program.diagnostics.len();
        let resolved = resolve_type(
            ty,
            self.interface,
            &self.catalog,
            &generic_names,
            self_ty.as_ref(),
            &mut self.program.diagnostics,
        );
        let _ = (before, span_for_error);
        resolved
    }

    fn find_structure(&self, canonical: &str) -> Option<StructureInfo> {
        if let Some(structure) = self
            .interface
            .structures
            .values()
            .find(|structure| structure.canonical == canonical)
        {
            return Some(structure.clone());
        }
        if let Some(structure) = self
            .prelude
            .structures
            .values()
            .find(|structure| structure.canonical == canonical)
        {
            return Some(structure.clone());
        }
        for module in self.catalog.values() {
            if let Some(structure) = module
                .structures
                .values()
                .find(|structure| structure.canonical == canonical)
            {
                return Some(structure.clone());
            }
        }
        None
    }

    fn find_choice(&self, canonical: &str) -> Option<ChoiceInfo> {
        if let Some(choice) = self
            .interface
            .choices
            .values()
            .find(|choice| choice.canonical == canonical)
        {
            return Some(choice.clone());
        }
        for module in self.catalog.values() {
            if let Some(choice) = module
                .choices
                .values()
                .find(|choice| choice.canonical == canonical)
            {
                return Some(choice.clone());
            }
        }
        None
    }

    fn find_contract(&self, canonical: &str) -> Option<ContractInfo> {
        if let Some(contract) = self
            .interface
            .contracts
            .values()
            .find(|contract| contract.canonical == canonical)
        {
            return Some(contract.clone());
        }
        if let Some(contract) = self.prelude.contracts.get(canonical) {
            return Some(contract.clone());
        }
        for module in self.catalog.values() {
            if let Some(contract) = module
                .contracts
                .values()
                .find(|contract| contract.canonical == canonical)
            {
                return Some(contract.clone());
            }
        }
        None
    }

    fn find_implementation(
        &self,
        contract: &str,
        target: &Type,
    ) -> Option<sushi_hir::ImplementationInfo> {
        let base = self.strip_all(target);
        let matches = |implementation: &sushi_hir::ImplementationInfo| {
            implementation.contract == contract && self.strip_all(&implementation.target) == base
        };
        if let Some(found) = self
            .interface
            .implementations
            .iter()
            .find(|implementation| matches(implementation))
        {
            return Some(found.clone());
        }
        for import in self.interface.imports.values() {
            if let Some(module) = self.catalog.get(&import.module) {
                if let Some(found) = module
                    .implementations
                    .iter()
                    .find(|implementation| matches(implementation))
                {
                    return Some(found.clone());
                }
            }
        }
        None
    }

    fn strip_all(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(inner)
            | Type::Changing(inner)
            | Type::Boxed(inner)
            | Type::Shared(inner) => self.strip_all(inner),
            other => other.clone(),
        }
    }

    fn is_copy(&self, ty: &Type) -> bool {
        is_copy_type(self.interface, &self.catalog, ty)
    }

    fn implements_contract(&self, ty: &Type, contract: &str) -> bool {
        let base = self.strip_all(ty);
        if let Type::Parameter(name) = &base {
            if let Some((_, bounds)) = self.generics.iter().find(|(name_, _)| name_ == name) {
                for bound in bounds {
                    if let Some(canonical) = self.resolve_bound_name(bound) {
                        if self.contract_extends(&canonical, contract) {
                            return true;
                        }
                    }
                }
            }
        }
        implemented_contract(self.interface, &self.catalog, &base, contract)
    }

    fn contract_extends(&self, contract: &str, target: &str) -> bool {
        if contract == target {
            return true;
        }
        self.find_contract(contract).is_some_and(|info| {
            info.supercontracts
                .iter()
                .any(|supercontract| self.contract_extends(supercontract, target))
        })
    }

    fn type_is_sendable(&self, ty: &Type) -> bool {
        match ty {
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Nothing
            | Type::Text
            | Type::Handle(_) => true,
            Type::List(inner)
            | Type::Boxed(inner)
            | Type::Option(inner)
            | Type::Array(inner, _) => self.type_is_sendable(inner),
            Type::Map(k, v) | Type::Result(k, v) => {
                self.type_is_sendable(k) && self.type_is_sendable(v)
            }
            Type::Shared(inner) => self.type_is_shareable(inner),
            Type::Lock(inner)
            | Type::ChannelSender(inner)
            | Type::ChannelReceiver(inner)
            | Type::ChannelPair(inner)
            | Type::Arena(inner) => self.type_is_sendable(inner),
            Type::Function { parameters, result } => {
                parameters.iter().all(|p| self.type_is_sendable(p)) && self.type_is_sendable(result)
            }
            Type::Named { name, arguments } => {
                if let Some(structure) = self.find_structure(name) {
                    let substitutions: Vec<(String, Type)> = structure
                        .generics
                        .iter()
                        .map(|g| g.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    structure
                        .fields
                        .iter()
                        .all(|field| self.type_is_sendable(&field.ty.substitute(&substitutions)))
                } else if let Some(choice) = self.find_choice(name) {
                    let substitutions: Vec<(String, Type)> = choice
                        .generics
                        .iter()
                        .map(|g| g.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    choice.cases.iter().all(|case| {
                        case.fields.iter().all(|field| {
                            self.type_is_sendable(&field.ty.substitute(&substitutions))
                        })
                    })
                } else {
                    name == "Problem"
                }
            }
            _ => false,
        }
    }

    fn type_is_shareable(&self, ty: &Type) -> bool {
        match ty {
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Nothing
            | Type::Text
            | Type::Handle(_) => true,
            Type::List(inner)
            | Type::Boxed(inner)
            | Type::Option(inner)
            | Type::Array(inner, _) => self.type_is_shareable(inner),
            Type::Map(k, v) | Type::Result(k, v) => {
                self.type_is_shareable(k) && self.type_is_shareable(v)
            }
            Type::Shared(inner) | Type::Lock(inner) if self.type_is_sendable(inner) => true,
            Type::ChannelSender(inner) => self.type_is_sendable(inner),
            Type::Function { parameters, result } => {
                parameters.iter().all(|p| self.type_is_sendable(p)) && self.type_is_sendable(result)
            }
            Type::Named { name, arguments } => {
                if let Some(structure) = self.find_structure(name) {
                    let substitutions: Vec<(String, Type)> = structure
                        .generics
                        .iter()
                        .map(|g| g.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    structure
                        .fields
                        .iter()
                        .all(|field| self.type_is_shareable(&field.ty.substitute(&substitutions)))
                } else if let Some(choice) = self.find_choice(name) {
                    let substitutions: Vec<(String, Type)> = choice
                        .generics
                        .iter()
                        .map(|g| g.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    choice.cases.iter().all(|case| {
                        case.fields.iter().all(|field| {
                            self.type_is_shareable(&field.ty.substitute(&substitutions))
                        })
                    })
                } else {
                    name == "Problem"
                }
            }
            _ => false,
        }
    }

    fn validate_recursive_types(&mut self) {
        let mut declarations: BTreeMap<String, (Vec<Type>, sushi_source::Span)> = BTreeMap::new();
        for structure in self.interface.structures.values() {
            let substitutions: Vec<(String, Type)> = structure
                .generics
                .iter()
                .map(|g| (g.name.clone(), Type::Parameter(g.name.clone())))
                .collect();
            declarations.insert(
                structure.canonical.clone(),
                (
                    structure
                        .fields
                        .iter()
                        .map(|field| field.ty.substitute(&substitutions))
                        .collect(),
                    structure.span,
                ),
            );
        }
        for choice in self.interface.choices.values() {
            let substitutions: Vec<(String, Type)> = choice
                .generics
                .iter()
                .map(|g| (g.name.clone(), Type::Parameter(g.name.clone())))
                .collect();
            let mut fields = Vec::new();
            for case in &choice.cases {
                for field in &case.fields {
                    fields.push(field.ty.substitute(&substitutions));
                }
            }
            declarations.insert(choice.canonical.clone(), (fields, choice.span));
        }
        let canonicals: BTreeSet<String> = declarations.keys().cloned().collect();
        for (name, (_, span)) in &declarations {
            let mut visited = BTreeSet::new();
            if self.reaches_type(name, name, &declarations, &canonicals, &mut visited) {
                self.error(
                    codes::INVALID_RECURSIVE_TYPE,
                    format!("type `{name}` is recursive by value without indirection"),
                    *span,
                    "recursive type needs `box of T`, a collection, `shared`, a handle or a function boundary",
                );
            }
        }
    }

    fn reaches_type(
        &self,
        start: &str,
        current: &str,
        declarations: &BTreeMap<String, (Vec<Type>, sushi_source::Span)>,
        canonicals: &BTreeSet<String>,
        visited: &mut BTreeSet<String>,
    ) -> bool {
        let Some((fields, _)) = declarations.get(current) else {
            return false;
        };
        for field in fields {
            let mut direct = Vec::new();
            self.collect_by_value_edges(field, canonicals, &mut direct);
            for edge in direct {
                if edge == start {
                    return true;
                }
                if visited.insert(edge.clone())
                    && self.reaches_type(start, &edge, declarations, canonicals, visited)
                {
                    return true;
                }
            }
        }
        false
    }

    fn collect_by_value_edges(
        &self,
        ty: &Type,
        canonicals: &BTreeSet<String>,
        out: &mut Vec<String>,
    ) {
        match ty {
            Type::Named { name, .. } => {
                if canonicals.contains(name) {
                    out.push(name.clone());
                }
            }
            Type::Option(inner) | Type::Result(inner, _) | Type::Array(inner, _) => {
                self.collect_by_value_edges(inner, canonicals, out);
                if let Type::Result(_, failure) = ty {
                    self.collect_by_value_edges(failure, canonicals, out);
                }
            }
            _ => {}
        }
    }

    fn check_declarations(&mut self, module: &ast::Module) {
        // Constants first, in declaration order, so later expressions can refer to them.
        for declaration in &module.declarations {
            if let ast::DeclarationKind::Constant(constant) = &declaration.kind {
                self.check_constant(constant);
            }
        }
        for declaration in &module.declarations {
            match &declaration.kind {
                ast::DeclarationKind::Function(function) => {
                    if let Some(info) = self.interface.functions.get(&function.name.name).cloned() {
                        self.check_function(function, &info);
                    }
                }
                ast::DeclarationKind::Implementation(implementation) => {
                    let info = self
                        .interface
                        .implementations
                        .iter()
                        .find(|candidate| candidate.span == declaration.span)
                        .cloned();
                    let target = info.as_ref().map(|info| info.target.clone());
                    for method in &implementation.methods {
                        let method_info = info.as_ref().and_then(|info| {
                            info.methods
                                .iter()
                                .find(|candidate| candidate.name == method.name.name)
                                .cloned()
                        });
                        self.check_method_definition(method, method_info.as_ref(), target.clone());
                    }
                }
                _ => {}
            }
        }
        // Re-check constants with unknown types: we already did in order.
    }

    fn check_constant(&mut self, constant: &ast::ConstantDeclaration) {
        let declared = constant
            .ty
            .as_ref()
            .map(|ty| self.resolve_ast_type(ty, constant.name.span));
        let initializer_type = self.check_expr(&constant.value, declared.as_ref());
        let mut unifier = Unifier::default();
        let final_type = if let Some(declared) = &declared {
            unifier.unify(
                declared,
                &initializer_type,
                constant.value.span,
                &mut self.program.diagnostics,
            );
            self.program
                .expression_types
                .get(&constant.value.id)
                .cloned()
                .unwrap_or_else(|| declared.clone())
        } else {
            self.program
                .expression_types
                .get(&constant.value.id)
                .cloned()
                .unwrap_or(initializer_type)
        };
        if !declared.is_some() && final_type.has_variable() {
            self.error(
                codes::UNRESOLVED_TYPE_VARIABLE,
                format!(
                    "cannot infer a unique type for constant `{}`",
                    constant.name.name
                ),
                constant.name.span,
                "add an explicit type annotation",
            );
        }
        self.constant_types
            .insert(constant.name.name.clone(), final_type);
        if !self.is_const_expression(&constant.value) {
            self.error(
                codes::INVALID_CONSTANT,
                format!(
                    "constant `{}` initializer is not a compile-time constant expression",
                    constant.name.name
                ),
                constant.value.span,
                "not a constant expression",
            );
        }
    }

    fn is_const_expression(&self, expression: &Expression) -> bool {
        match &expression.kind {
            ExpressionKind::Literal(_) | ExpressionKind::Identifier(_) => true,
            ExpressionKind::Parenthesized(inner) => self.is_const_expression(inner),
            ExpressionKind::Collection(entries) => entries.iter().all(|entry| {
                self.is_const_expression(&entry.element)
                    && entry
                        .value
                        .as_ref()
                        .is_none_or(|value| self.is_const_expression(value))
            }),
            ExpressionKind::Convert { value, .. } => self.is_const_expression(value),
            ExpressionKind::Unary { operand, .. } => self.is_const_expression(operand),
            ExpressionKind::Binary { left, right, .. } => {
                self.is_const_expression(left) && self.is_const_expression(right)
            }
            _ => false,
        }
    }

    fn check_function(&mut self, function: &ast::FunctionDeclaration, info: &FunctionInfo) {
        let previous_generics = std::mem::take(&mut self.generics);
        self.generics = info
            .generics
            .iter()
            .map(|generic| (generic.name.clone(), generic.bounds.clone()))
            .collect();
        let previous_self = self.self_type.take();
        let previous_returns = self.expected_returns.last().cloned();
        self.expected_returns.push(info.result.clone());
        self.push_scope();
        for (ast_parameter, parameter) in function.parameters.iter().zip(&info.parameters) {
            self.program
                .binding_types
                .insert(ast_parameter.name.id, parameter.ty.clone());
            self.insert_local(
                &parameter.name,
                parameter.ty.clone(),
                true,
                Some(ast_parameter.name.id),
                parameter.span,
            );
        }
        let falls_through = self.check_block(&function.body, &info.result);
        self.pop_scope();
        if info.result != Type::Nothing && falls_through {
            self.error(
                codes::MISSING_RETURN,
                format!(
                    "function `{}` may reach the end without giving back a value",
                    function.name.name
                ),
                function.body.span,
                "missing `give back` on some path",
            );
        }
        self.expected_returns.pop();
        self.self_type = previous_self;
        self.generics = previous_generics;
        let _ = previous_returns;
    }

    fn check_method_definition(
        &mut self,
        method: &ast::MethodDefinition,
        info: Option<&MethodInfo>,
        self_type: Option<Type>,
    ) {
        let (receiver, result, parameters) = if let Some(info) = info {
            (info.receiver, info.result.clone(), info.parameters.clone())
        } else {
            let parameters = method
                .parameters
                .iter()
                .filter_map(|parameter| match parameter {
                    MethodParameter::Value(value) => Some(sushi_hir::ValueInfo {
                        name: value.name.name.clone(),
                        ty: self.resolve_ast_type(&value.ty, value.name.span),
                        span: value.span,
                    }),
                    MethodParameter::Receiver(_) => None,
                })
                .collect();
            (
                ReceiverKind::Borrowed,
                self.resolve_ast_type(&method.result, method.name.span),
                parameters,
            )
        };
        let previous_generics = std::mem::take(&mut self.generics);
        let previous_self = std::mem::replace(&mut self.self_type, self_type.clone());
        self.expected_returns.push(result.clone());
        self.push_scope();
        if let Some(target) = &self_type {
            let mutable = receiver != ReceiverKind::Borrowed;
            self.insert_local(
                "this",
                target.clone(),
                mutable,
                Some(method.name.id),
                method.name.span,
            );
        }
        for parameter in &parameters {
            let mutable = !matches!(parameter.ty, Type::Borrowed(_));
            let variable_id = method
                .parameters
                .iter()
                .find_map(|ast_param| match ast_param {
                    MethodParameter::Value(value) if value.name.name == parameter.name => {
                        Some(value.name.id)
                    }
                    MethodParameter::Receiver(_) => None,
                    _ => None,
                });
            if let Some(id) = variable_id {
                self.program.binding_types.insert(id, parameter.ty.clone());
            }
            self.insert_local(
                &parameter.name,
                parameter.ty.clone(),
                mutable,
                variable_id,
                parameter.span,
            );
        }
        if let Some(target) = &self_type {
            for ast_param in &method.parameters {
                if let MethodParameter::Receiver(receiver) = ast_param {
                    self.program
                        .binding_types
                        .insert(receiver.id, target.clone());
                }
            }
        }
        let falls_through = self.check_block(&method.body, &result);
        self.pop_scope();
        if result != Type::Nothing && falls_through {
            self.error(
                codes::MISSING_RETURN,
                format!(
                    "method `{}` may reach the end without giving back a value",
                    method.name.name
                ),
                method.body.span,
                "missing `give back` on some path",
            );
        }
        self.expected_returns.pop();
        self.self_type = previous_self;
        self.generics = previous_generics;
    }

    fn check_block(&mut self, block: &Block, expected_return: &Type) -> bool {
        self.push_scope();
        let mut falls_through = true;
        for statement in &block.statements {
            let statement_falls = self.check_statement(statement, expected_return);
            if falls_through && !statement_falls {
                falls_through = false;
            }
        }
        self.pop_scope();
        falls_through
    }

    fn check_statement(&mut self, statement: &Statement, expected_return: &Type) -> bool {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                if self.in_current_scope(&remember.name.name) {
                    self.error(
                        codes::DUPLICATE_DEFINITION,
                        format!("`{}` is already declared in this scope", remember.name.name),
                        remember.name.span,
                        "duplicate binding",
                    );
                }
                let declared = remember
                    .ty
                    .as_ref()
                    .map(|ty| self.resolve_ast_type(ty, remember.name.span));
                let actual = self.check_expr(&remember.value, declared.as_ref());
                let mut unifier = Unifier::default();
                let ty = if let Some(declared) = declared {
                    unifier.unify(
                        &declared,
                        &actual,
                        remember.value.span,
                        &mut self.program.diagnostics,
                    );
                    declared
                } else {
                    unifier.resolve(&actual)
                };
                if ty == Type::Nothing {
                    // `remember x = nothing` is allowed; no special restriction.
                }
                self.program
                    .binding_types
                    .insert(remember.name.id, ty.clone());
                self.insert_local(
                    &remember.name.name,
                    ty,
                    true,
                    Some(remember.name.id),
                    remember.name.span,
                );
                true
            }
            StatementKind::Set(set) => {
                let (target_ty, mutable) = self.check_place(&set.target);
                if !mutable {
                    self.error(
                        codes::MUTATE_IMMUTABLE,
                        "cannot assign to an immutable place".to_owned(),
                        set.target.span,
                        "immutable place",
                    );
                }
                let value_ty = self.check_expr(&set.value, Some(&target_ty));
                let mut unifier = Unifier::default();
                unifier.unify(
                    &target_ty,
                    &value_ty,
                    set.value.span,
                    &mut self.program.diagnostics,
                );
                true
            }
            StatementKind::Show(expression) => {
                let ty = self.check_expr(expression, None);
                if !self.implements_contract(&ty, "Displayable") {
                    self.error(
                        codes::UNKNOWN_METHOD,
                        format!("type `{ty}` cannot be shown because it does not implement `Displayable`"),
                        expression.span,
                        "not Displayable",
                    );
                }
                true
            }
            StatementKind::GiveBack(expression) => {
                let expected = if expected_return == &Type::Nothing {
                    Type::Nothing
                } else {
                    expected_return.clone()
                };
                let compare_expected = match &expected {
                    Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                    other => other.clone(),
                };
                match expression {
                    Some(expression) => {
                        let actual = self.check_expr(expression, Some(&compare_expected));
                        let mut unifier = Unifier::default();
                        unifier.unify(
                            &compare_expected,
                            &actual,
                            expression.span,
                            &mut self.program.diagnostics,
                        );
                        if let Some(slot) = self.inferred_returns.last_mut() {
                            if slot.is_none() {
                                *slot = Some(actual);
                            }
                        }
                    }
                    None => {
                        if expected != Type::Nothing {
                            self.error(
                                codes::TYPE_MISMATCH,
                                format!("expected a `give back` value of type `{expected}`"),
                                statement.span,
                                "value required",
                            );
                        }
                    }
                }
                false
            }
            StatementKind::When(when) => {
                let mut branches_fall = false;
                for branch in &when.branches {
                    let cond_ty = self.check_expr(&branch.condition, Some(&Type::Truth));
                    if cond_ty != Type::Truth {
                        self.error(
                            codes::INVALID_CONDITION,
                            format!("`when` condition must be `truth`, found `{cond_ty}`"),
                            branch.condition.span,
                            "expected `truth`",
                        );
                    }
                    let block_falls = self.check_block(&branch.block, expected_return);
                    branches_fall |= block_falls;
                }
                if let Some(otherwise) = &when.otherwise {
                    let block_falls = self.check_block(otherwise, expected_return);
                    branches_fall || block_falls
                } else {
                    true
                }
            }
            StatementKind::Repeat(repeat) => {
                self.push_scope();
                let element_type = match &repeat.clause {
                    RepeatClause::Range { variable, from, to } => {
                        let from_ty = self.check_expr(from, Some(&Type::WholeNumber));
                        self.expect_type(&Type::WholeNumber, &from_ty, from.span, "range start");
                        let to_ty = self.check_expr(to, Some(&Type::WholeNumber));
                        self.expect_type(&Type::WholeNumber, &to_ty, to.span, "range end");
                        self.program
                            .binding_types
                            .insert(variable.id, Type::WholeNumber);
                        self.insert_local(
                            &variable.name,
                            Type::WholeNumber,
                            false,
                            Some(variable.id),
                            variable.span,
                        );
                        None
                    }
                    RepeatClause::ForEach {
                        changing,
                        variable,
                        moving,
                        collection,
                    } => {
                        let collection_ty = self.check_expr(collection, None);
                        let base = self.strip_all(&collection_ty);
                        let element = match &base {
                            Type::List(inner) | Type::Array(inner, _) => (**inner).clone(),
                            Type::Map(_, _) => {
                                self.error(
                                    codes::INVALID_OPERATOR,
                                    format!(
                                        "cannot iterate over `{collection_ty}` with one variable; use `repeat for each key <key> and value <value> in ...`"
                                    ),
                                    collection.span,
                                    "expected a list or array",
                                );
                                Type::Error
                            }
                            _ => {
                                self.error(
                                    codes::INVALID_OPERATOR,
                                    format!("cannot iterate over `{collection_ty}`"),
                                    collection.span,
                                    "expected a list or array",
                                );
                                Type::Error
                            }
                        };
                        if *changing && *moving {
                            self.error(
                                codes::INVALID_ARGUMENT,
                                "a loop variable cannot be both `changing` and `moving`".to_owned(),
                                variable.span,
                                "conflicting loop modes",
                            );
                        }
                        let variable_ty = if *changing {
                            Type::Changing(Box::new(element))
                        } else if *moving || self.is_copy(&element) {
                            element
                        } else {
                            Type::Borrowed(Box::new(element))
                        };
                        let mutable = *changing;
                        self.program
                            .binding_types
                            .insert(variable.id, variable_ty.clone());
                        self.insert_local(
                            &variable.name,
                            variable_ty.clone(),
                            mutable,
                            Some(variable.id),
                            variable.span,
                        );
                        Some(variable_ty)
                    }
                    RepeatClause::ForEachMap {
                        key,
                        changing_value,
                        value,
                        moving,
                        collection,
                    } => {
                        let collection_ty = self.check_expr(collection, None);
                        let base = self.strip_all(&collection_ty);
                        let (key_element, value_element) = match &base {
                            Type::Map(key_ty, value_ty) => {
                                ((**key_ty).clone(), (**value_ty).clone())
                            }
                            _ => {
                                self.error(
                                    codes::INVALID_OPERATOR,
                                    format!("cannot iterate over `{collection_ty}` as a map"),
                                    collection.span,
                                    "expected a map",
                                );
                                (Type::Error, Type::Error)
                            }
                        };
                        if *changing_value && *moving {
                            self.error(
                                codes::INVALID_ARGUMENT,
                                "a loop value cannot be both `changing` and `moving`".to_owned(),
                                value.span,
                                "conflicting loop modes",
                            );
                        }
                        let key_ty = if *moving || self.is_copy(&key_element) {
                            key_element
                        } else {
                            Type::Borrowed(Box::new(key_element))
                        };
                        let value_ty = if *changing_value {
                            Type::Changing(Box::new(value_element))
                        } else if *moving || self.is_copy(&value_element) {
                            value_element
                        } else {
                            Type::Borrowed(Box::new(value_element))
                        };
                        self.program.binding_types.insert(key.id, key_ty.clone());
                        self.program
                            .binding_types
                            .insert(value.id, value_ty.clone());
                        self.insert_local(&key.name, key_ty, false, Some(key.id), key.span);
                        self.insert_local(
                            &value.name,
                            value_ty,
                            *changing_value,
                            Some(value.id),
                            value.span,
                        );
                        None
                    }
                    RepeatClause::While { condition } => {
                        let ty = self.check_expr(condition, Some(&Type::Truth));
                        if ty != Type::Truth {
                            self.error(
                                codes::INVALID_CONDITION,
                                format!("`repeat while` condition must be `truth`, found `{ty}`"),
                                condition.span,
                                "expected `truth`",
                            );
                        }
                        None
                    }
                };
                let _ = element_type;
                self.loop_depth += 1;
                let _ = self.check_block(&repeat.body, expected_return);
                self.loop_depth -= 1;
                self.pop_scope();
                true
            }
            StatementKind::Inspect(inspect) => {
                let scrutinee_raw = self.check_expr(&inspect.value, None);
                // `box of T` stays visible as a box here so that `box(p)`
                // patterns can open it; auto-deref of boxes is a read/borrow
                // concern, not a pattern-matching concern.
                let scrutinee = self.strip_view_type(&scrutinee_raw);
                let mut matrix: Vec<Vec<Pat>> = Vec::new();
                let mut cases_fall = false;
                for case in &inspect.cases {
                    self.push_scope();
                    let _ = self.check_pattern(&case.pattern, &scrutinee, inspect.moving);
                    if let Some(guard) = &case.guard {
                        let guard_ty = self.check_expr(guard, Some(&Type::Truth));
                        if guard_ty != Type::Truth {
                            self.error(
                                codes::INVALID_CONDITION,
                                format!("pattern guard must be `truth`, found `{guard_ty}`"),
                                guard.span,
                                "expected `truth`",
                            );
                        }
                    }
                    let normalized = self.normalize_pattern(&case.pattern, &scrutinee);
                    let useful = self.is_useful(
                        &matrix,
                        std::slice::from_ref(&normalized),
                        std::slice::from_ref(&scrutinee),
                    );
                    if !useful {
                        self.error(
                            codes::UNREACHABLE_PATTERN,
                            "unreachable pattern case".to_owned(),
                            case.pattern.span,
                            "already covered",
                        );
                    }
                    // A guarded case may fail after its pattern matches, so it
                    // contributes to reachability checks only for earlier
                    // unconditional cases, never to exhaustiveness coverage.
                    if case.guard.is_none() {
                        matrix.push(vec![normalized]);
                    }
                    let block_falls = self.check_block(&case.block, expected_return);
                    cases_fall |= block_falls;
                    self.pop_scope();
                }
                let (exhaustive, otherwise_falls) = if let Some(otherwise) = &inspect.otherwise {
                    (true, self.check_block(otherwise, expected_return))
                } else {
                    (
                        !self.is_useful(&matrix, &[Pat::Wild], std::slice::from_ref(&scrutinee)),
                        false,
                    )
                };
                if !exhaustive {
                    self.error(
                        codes::NON_EXHAUSTIVE_PATTERN,
                        format!("`inspect` over `{scrutinee}` is not exhaustive"),
                        inspect.value.span,
                        "add missing cases or `otherwise`",
                    );
                }
                if !exhaustive || inspect.otherwise.is_some() {
                    cases_fall || otherwise_falls
                } else {
                    cases_fall
                }
            }
            StatementKind::Attempt(attempt) => {
                let value_ty = self.check_expr(&attempt.value, None);
                let base = self.strip_all(&value_ty);
                let (success_ty, failure_ty) = match base {
                    Type::Result(success, failure) => (*success, *failure),
                    _ => {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("`attempt` requires a `result` value, found `{value_ty}`"),
                            attempt.value.span,
                            "expected `result of T or E`",
                        );
                        (Type::Error, Type::Error)
                    }
                };
                if let Some(binding) = &attempt.binding {
                    // Binding persists in the enclosing scope after the attempt.
                    if self.in_current_scope(&binding.name) {
                        self.error(
                            codes::DUPLICATE_DEFINITION,
                            format!("`{}` is already declared in this scope", binding.name),
                            binding.span,
                            "duplicate binding",
                        );
                    }
                } else if success_ty != Type::Nothing && success_ty != Type::Error {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!(
                            "an `attempt` without `as` requires a `result of nothing or E`, found success type `{success_ty}`"
                        ),
                        attempt.value.span,
                        "add `as name` or handle the success value",
                    );
                }
                self.push_scope();
                self.program
                    .binding_types
                    .insert(attempt.handler.id, failure_ty.clone());
                self.insert_local(
                    &attempt.handler.name,
                    failure_ty,
                    true,
                    Some(attempt.handler.id),
                    attempt.handler.span,
                );
                let _ = self.check_block(&attempt.otherwise, expected_return);
                self.pop_scope();
                if let Some(binding) = &attempt.binding {
                    self.program
                        .binding_types
                        .insert(binding.id, success_ty.clone());
                    self.insert_local(
                        &binding.name,
                        success_ty,
                        false,
                        Some(binding.id),
                        binding.span,
                    );
                }
                true
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                if matches!(statement.kind, StatementKind::Unsafe(_)) {
                    self.unsafe_depth += 1;
                }
                let falls = self.check_block(block, expected_return);
                if matches!(statement.kind, StatementKind::Unsafe(_)) {
                    self.unsafe_depth -= 1;
                }
                falls
            }
            StatementKind::StopRepeating | StatementKind::ContinueRepeating => {
                if self.loop_depth == 0 {
                    self.error(
                        codes::LOOP_CONTROL_OUTSIDE_LOOP,
                        "loop control statement used outside a loop".to_owned(),
                        statement.span,
                        "not inside a loop",
                    );
                }
                false
            }
            StatementKind::Store(store) => {
                if self.unsafe_depth == 0 {
                    self.error(
                        codes::INVALID_OPERATOR,
                        "`store` is only permitted inside an `unsafe` block".to_owned(),
                        statement.span,
                        "requires `unsafe`",
                    );
                }
                let ty = self.resolve_ast_type(&store.ty, statement.span);
                let value_ty = self.check_expr(&store.value, Some(&ty));
                self.expect_type(&ty, &value_ty, store.value.span, "store value");
                let pointer_ty = self.check_expr(&store.pointer, None);
                let pointer_base = self.strip_all(&pointer_ty);
                match pointer_base {
                    Type::RawPointer(pointee) if *pointee == ty => {}
                    _ => self.error(
                        codes::TYPE_MISMATCH,
                        format!("`store` requires a `raw pointer to {ty}`, found `{pointer_ty}`"),
                        store.pointer.span,
                        "pointer type mismatch",
                    ),
                }
                true
            }
            StatementKind::Expression(expression) => {
                let ty = self.check_expr(expression, Some(&Type::Nothing));
                if ty != Type::Nothing && ty != Type::Error {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("an expression statement must have type `nothing`, found `{ty}`"),
                        expression.span,
                        "unused value",
                    );
                }
                true
            }
        }
    }

    fn expect_type(
        &mut self,
        expected: &Type,
        actual: &Type,
        span: sushi_source::Span,
        _context: &str,
    ) {
        let mut unifier = Unifier::default();
        unifier.unify(expected, actual, span, &mut self.program.diagnostics);
    }

    fn record_expr(&mut self, expression: &Expression, ty: Type) -> Type {
        self.program
            .expression_types
            .insert(expression.id, ty.clone());
        ty
    }

    fn check_expr(&mut self, expression: &Expression, expected: Option<&Type>) -> Type {
        match &expression.kind {
            ExpressionKind::Missing => self.record_expr(expression, Type::Error),
            ExpressionKind::Literal(literal) => {
                let ty = match literal {
                    Literal::Integer(_) => expected
                        .filter(|ty| ty.is_integer())
                        .cloned()
                        .unwrap_or(Type::WholeNumber),
                    Literal::Decimal(_) => Type::Decimal,
                    Literal::Text(_) => Type::Text,
                    Literal::Truth(_) => Type::Truth,
                    Literal::Nothing => Type::Nothing,
                    Literal::None => match expected.map(|ty| self.strip_view_type(ty)) {
                        Some(Type::Option(inner)) => Type::Option(inner),
                        _ => {
                            self.error(
                                codes::UNRESOLVED_TYPE_VARIABLE,
                                "cannot infer the element type of `none` without an expected `option of T`"
                                    .to_owned(),
                                expression.span,
                                "add a type annotation",
                            );
                            Type::Option(Box::new(Type::Error))
                        }
                    },
                };
                self.record_expr(expression, ty)
            }
            ExpressionKind::This => {
                if let Some(local) = self.local("this") {
                    self.program.resolutions.insert(
                        expression.id,
                        ResolvedName::Local {
                            name: "this".to_owned(),
                            ty: local.ty.clone(),
                            mutable: local.mutable,
                        },
                    );
                    let ty = self.strip_view_type(&local.ty);
                    self.record_expr(expression, ty)
                } else {
                    self.error(
                        codes::UNDEFINED_NAME,
                        "`this` is only valid inside a method implementation".to_owned(),
                        expression.span,
                        "`this` is not available here",
                    );
                    self.record_expr(expression, Type::Error)
                }
            }
            ExpressionKind::Identifier(identifier) => {
                if let Some(local) = self.local(&identifier.name) {
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Local {
                            name: identifier.name.clone(),
                            ty: local.ty.clone(),
                            mutable: local.mutable,
                        },
                    );
                    let ty = self.strip_view_type(&local.ty);
                    self.record_expr(expression, ty)
                } else if let Some(ty) = self.constant_types.get(&identifier.name).cloned() {
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Constant {
                            canonical: self.interface.qualify(&identifier.name),
                            ty: ty.clone(),
                        },
                    );
                    self.record_expr(expression, ty)
                } else if let Some(function) = self.interface.functions.get(&identifier.name) {
                    let canonical = function.canonical.clone();
                    let params: Vec<Type> = function
                        .parameters
                        .iter()
                        .map(|parameter| parameter.ty.clone())
                        .collect();
                    let result = function.result.clone();
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Function {
                            canonical: canonical.clone(),
                        },
                    );
                    self.record_expr(
                        expression,
                        Type::Function {
                            parameters: params,
                            result: Box::new(result),
                        },
                    )
                } else if let Some(structure) =
                    self.find_structure(&self.interface.qualify(&identifier.name))
                {
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Structure {
                            canonical: structure.canonical.clone(),
                        },
                    );
                    self.record_expr(expression, Type::Error)
                } else if let Some(choice) =
                    self.find_choice(&self.interface.qualify(&identifier.name))
                {
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Choice {
                            canonical: choice.canonical.clone(),
                        },
                    );
                    self.record_expr(expression, Type::Error)
                } else if self.interface.imports.contains_key(&identifier.name) {
                    let module = self.interface.imports[&identifier.name].module.clone();
                    self.program
                        .resolutions
                        .insert(identifier.id, ResolvedName::Module { module });
                    self.record_expr(expression, Type::Error)
                } else {
                    self.error(
                        codes::UNDEFINED_NAME,
                        format!("undefined name `{}`", identifier.name),
                        identifier.span,
                        "not found in scope",
                    );
                    self.record_expr(expression, Type::Error)
                }
            }
            ExpressionKind::Parenthesized(inner) => {
                let ty = self.check_expr(inner, expected);
                self.record_expr(expression, ty)
            }
            ExpressionKind::Collection(entries) => {
                let ty = self.check_collection(entries, expected, expression.span);
                self.record_expr(expression, ty)
            }
            ExpressionKind::Closure(closure) => {
                let ty = self.check_closure(closure, expected, expression.id, expression.span);
                self.record_expr(expression, ty)
            }
            ExpressionKind::Some(inner) => {
                let expected_inner =
                    expected
                        .map(|ty| self.strip_view_type(ty))
                        .and_then(|ty| match ty {
                            Type::Option(inner) => Some(*inner),
                            _ => None,
                        });
                let inner_ty = self.check_expr(inner, expected_inner.as_ref());
                let mut unifier = Unifier::default();
                let ty = Type::Option(Box::new(inner_ty));
                if let Some(expected) = expected {
                    unifier.unify(
                        expected,
                        &ty,
                        expression.span,
                        &mut self.program.diagnostics,
                    );
                    self.record_expr(expression, unifier.resolve(expected))
                } else {
                    self.record_expr(expression, ty)
                }
            }
            ExpressionKind::Success(inner) | ExpressionKind::Failure(inner) => {
                let is_success = matches!(expression.kind, ExpressionKind::Success(_));
                let expected_part =
                    expected
                        .map(|ty| self.strip_view_type(ty))
                        .and_then(|ty| match ty {
                            Type::Result(success, failure) => {
                                Some(if is_success { *success } else { *failure })
                            }
                            _ => None,
                        });
                let inner_ty = self.check_expr(inner, expected_part.as_ref());
                let mut unifier = Unifier::default();
                let mut success_ty = Type::Error;
                let mut failure_ty = Type::Error;
                if let Some(expected) = expected {
                    let stripped = self.strip_view_type(expected);
                    if let Type::Result(s, f) = stripped {
                        success_ty = *s;
                        failure_ty = *f;
                    }
                }
                if is_success {
                    success_ty = inner_ty;
                } else {
                    failure_ty = inner_ty;
                }
                if success_ty == Type::Error && failure_ty == Type::Error {
                    self.error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        "cannot infer the result type without an expected `result of T or E`"
                            .to_owned(),
                        expression.span,
                        "add a type annotation",
                    );
                } else if success_ty == Type::Error || failure_ty == Type::Error {
                    // A result constructor needs the opposite side from context; leave it as an
                    // error to avoid inventing a type when no annotation exists.
                    let missing = if success_ty == Type::Error {
                        "success"
                    } else {
                        "failure"
                    };
                    self.error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        format!("cannot infer the {missing} type of this `result`"),
                        expression.span,
                        "add a result type annotation",
                    );
                }
                let ty = Type::Result(Box::new(success_ty), Box::new(failure_ty));
                if let Some(expected) = expected {
                    unifier.unify(
                        expected,
                        &ty,
                        expression.span,
                        &mut self.program.diagnostics,
                    );
                }
                self.record_expr(expression, ty)
            }
            ExpressionKind::Boxed(inner) => {
                let expected_inner =
                    expected
                        .map(|ty| self.strip_view_type(ty))
                        .and_then(|ty| match ty {
                            Type::Boxed(inner) => Some(*inner),
                            _ => None,
                        });
                let inner_ty = self.check_expr(inner, expected_inner.as_ref());
                let ty = Type::Boxed(Box::new(inner_ty));
                if let Some(expected) = expected {
                    let mut unifier = Unifier::default();
                    unifier.unify(
                        expected,
                        &ty,
                        expression.span,
                        &mut self.program.diagnostics,
                    );
                }
                self.record_expr(expression, ty)
            }
            ExpressionKind::Unboxed(inner) => {
                let inner_ty = self.check_expr(inner, None);
                let base = self.strip_view_type(&inner_ty);
                let ty = match base {
                    Type::Boxed(inner) => *inner,
                    _ => {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("`unbox` expects `box of T`, found `{inner_ty}`"),
                            inner.span,
                            "expected `box of T`",
                        );
                        Type::Error
                    }
                };
                self.record_expr(expression, ty)
            }
            ExpressionKind::AddressOf(place) => {
                if self.unsafe_depth == 0 {
                    self.error(
                        codes::INVALID_OPERATOR,
                        "`address of` is only permitted inside an `unsafe` block".to_owned(),
                        expression.span,
                        "requires `unsafe`",
                    );
                }
                let (place_ty, _mutable) = self.check_place(place);
                let ty = Type::RawPointer(Box::new(place_ty));
                self.record_expr(expression, ty)
            }
            ExpressionKind::Load { value, ty } => {
                if self.unsafe_depth == 0 {
                    self.error(
                        codes::INVALID_OPERATOR,
                        "`load` is only permitted inside an `unsafe` block".to_owned(),
                        expression.span,
                        "requires `unsafe`",
                    );
                }
                let pointer_ty = self.check_expr(value, None);
                let target_ty = self.resolve_ast_type(ty, expression.span);
                let base = self.strip_view_type(&pointer_ty);
                match base {
                    Type::RawPointer(pointee) if *pointee == target_ty => {}
                    _ => self.error(
                        codes::TYPE_MISMATCH,
                        format!(
                            "`load` requires `raw pointer to {target_ty}`, found `{pointer_ty}`"
                        ),
                        value.span,
                        "pointer type mismatch",
                    ),
                }
                self.record_expr(expression, target_ty)
            }
            ExpressionKind::NullPointer { ty } => {
                let target = self.resolve_ast_type(ty, expression.span);
                let ty = Type::RawPointer(Box::new(target));
                self.record_expr(expression, ty)
            }
            ExpressionKind::Convert { value, ty } => {
                let target = self.resolve_ast_type(ty, expression.span);
                let source = self.check_expr(value, None);
                if !self.valid_conversion(&source, &target) {
                    self.error(
                        codes::INVALID_CONVERSION,
                        format!("cannot convert `{source}` to `{target}`"),
                        expression.span,
                        "unsupported conversion",
                    );
                }
                self.record_expr(expression, target)
            }
            ExpressionKind::Call { callee, arguments } => {
                let ty = self.check_call(expression, callee, arguments, expected);
                self.record_expr(expression, ty)
            }
            ExpressionKind::Field { receiver, field } => {
                if let Some(ty) = self.try_resolve_path_value(expression, expected) {
                    let _ = field;
                    return self.record_expr(expression, ty);
                }
                let receiver_ty = self.check_expr(receiver, None);
                let ty = self.field_type(&receiver_ty, &field.name, field.span);
                if ty != Type::Error {
                    self.program.resolutions.insert(
                        field.id,
                        ResolvedName::Field {
                            name: field.name.clone(),
                        },
                    );
                } else {
                    self.error(
                        codes::UNKNOWN_FIELD,
                        format!("type `{receiver_ty}` has no field `{}`", field.name),
                        field.span,
                        "unknown field",
                    );
                }
                self.record_expr(expression, ty)
            }
            ExpressionKind::Index { receiver, index } => {
                let receiver_ty = self.check_expr(receiver, None);
                let index_ty = self.check_expr(index, None);
                if !index_ty.is_integer() && index_ty != Type::Error {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("index must be an integer type, found `{index_ty}`"),
                        index.span,
                        "expected an integer index",
                    );
                }
                let base = self.strip_all(&receiver_ty);
                let ty = match base {
                    Type::List(inner) | Type::Array(inner, _) => *inner,
                    _ => {
                        self.error(
                            codes::INVALID_OPERATOR,
                            format!("type `{receiver_ty}` is not indexable"),
                            expression.span,
                            "expected a list or array",
                        );
                        Type::Error
                    }
                };
                self.record_expr(expression, ty)
            }
            ExpressionKind::Unary { operator, operand } => {
                let operand_expected =
                    expected
                        .map(|ty| self.strip_view_type(ty))
                        .filter(|ty| match operator {
                            UnaryOperator::Not => *ty == Type::Truth,
                            UnaryOperator::Negate => {
                                ty.is_numeric() || matches!(ty, Type::Named { .. })
                            }
                            UnaryOperator::BitwiseNot => {
                                ty.is_integer() || matches!(ty, Type::Named { .. })
                            }
                        });
                let operand_ty = self.check_expr(operand, operand_expected.as_ref());
                let base = self.strip_view_type(&operand_ty);
                let ty = match operator {
                    UnaryOperator::Not => {
                        if base != Type::Truth && base != Type::Error {
                            self.error(
                                codes::INVALID_OPERATOR,
                                format!("`not` requires `truth`, found `{operand_ty}`"),
                                expression.span,
                                "expected `truth`",
                            );
                        }
                        Type::Truth
                    }
                    UnaryOperator::Negate => {
                        if base.is_numeric() {
                            base
                        } else if let Some(implementation) =
                            self.find_implementation("Negatable", &base)
                        {
                            implementation.target
                        } else {
                            self.error(
                                codes::INVALID_OPERATOR,
                                format!("unary `minus` requires a numeric type or `Negatable`, found `{operand_ty}`"),
                                expression.span,
                                "unsupported operand",
                            );
                            Type::Error
                        }
                    }
                    UnaryOperator::BitwiseNot => {
                        if base.is_integer()
                            || self.find_implementation("BitwiseNot", &base).is_some()
                        {
                            base
                        } else {
                            self.error(
                                codes::INVALID_OPERATOR,
                                format!("`bitwise not` requires an integer type or `BitwiseNot`, found `{operand_ty}`"),
                                expression.span,
                                "unsupported operand",
                            );
                            Type::Error
                        }
                    }
                };
                self.record_expr(expression, ty)
            }
            ExpressionKind::Binary {
                operator,
                left,
                right,
            } => {
                let expected_base = expected.map(|ty| self.strip_view_type(ty));
                let is_numeric_op = matches!(
                    operator,
                    BinaryOperator::Add
                        | BinaryOperator::Subtract
                        | BinaryOperator::Multiply
                        | BinaryOperator::Divide
                        | BinaryOperator::Modulo
                        | BinaryOperator::BitwiseAnd
                        | BinaryOperator::BitwiseOr
                        | BinaryOperator::BitwiseExclusiveOr
                        | BinaryOperator::ShiftLeft
                        | BinaryOperator::ShiftRight
                );
                let left_expected = if is_numeric_op {
                    expected_base.as_ref().filter(|ty| ty.is_numeric()).cloned()
                } else {
                    None
                };
                let left_ty = self.check_expr(left, left_expected.as_ref());
                let stripped_left = self.strip_view_type(&left_ty);
                let right_expected = if matches!(
                    operator,
                    BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight
                ) {
                    None
                } else {
                    Some(stripped_left.clone())
                };
                let right_ty = self.check_expr(right, right_expected.as_ref());
                let ty = self.check_binary(*operator, &left_ty, &right_ty, expression.span);
                if let Some(expected_base) = expected_base {
                    if is_numeric_op {
                        let mut unifier = Unifier::default();
                        unifier.unify(
                            &expected_base,
                            &ty,
                            expression.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
                self.record_expr(expression, ty)
            }
        }
    }

    fn strip_view_type(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(inner) | Type::Changing(inner) => self.strip_view_type(inner),
            other => other.clone(),
        }
    }

    fn valid_conversion(&self, source: &Type, target: &Type) -> bool {
        let source = self.strip_view_type(source);
        if source == Type::Error || target == &Type::Error {
            return true;
        }
        if source == *target {
            return true;
        }
        let source_int = source.is_integer();
        let target_int = target.is_integer();
        if source_int && target_int {
            return true;
        }
        if (source_int || source == Type::Decimal) && *target == Type::Decimal {
            return true;
        }
        if source == Type::Decimal && target_int {
            return true;
        }
        if source == Type::Truth && target_int {
            return true;
        }
        if (source_int || source == Type::Decimal || source == Type::Truth) && *target == Type::Text
        {
            return true;
        }
        false
    }

    fn check_collection(
        &mut self,
        entries: &[ast::CollectionEntry],
        expected: Option<&Type>,
        span: sushi_source::Span,
    ) -> Type {
        let expected = expected.map(|ty| self.strip_view_type(ty));
        match expected {
            Some(Type::Map(key_ty, value_ty)) => {
                if !self.implements_contract(&key_ty, "Hashable") {
                    self.error(
                        codes::BOUND_NOT_SATISFIED,
                        format!("map key type `{key_ty}` does not implement `Hashable`"),
                        span,
                        "key is not Hashable",
                    );
                }
                for entry in entries {
                    let key = self.check_expr(&entry.element, Some(&key_ty));
                    self.expect_type(&key_ty, &key, entry.element.span, "map key");
                    if let Some(value) = &entry.value {
                        let value_actual = self.check_expr(value, Some(&value_ty));
                        self.expect_type(&value_ty, &value_actual, value.span, "map value");
                    } else {
                        self.error(
                            codes::TYPE_MISMATCH,
                            "map entries must use `key : value` syntax".to_owned(),
                            entry.span,
                            "missing `: value`",
                        );
                    }
                }
                Type::Map(key_ty, value_ty)
            }
            Some(Type::List(element)) => {
                for entry in entries {
                    if entry.value.is_some() {
                        self.error(
                            codes::TYPE_MISMATCH,
                            "list entries cannot use `key : value` syntax".to_owned(),
                            entry.span,
                            "unexpected `:`",
                        );
                    }
                    let actual = self.check_expr(&entry.element, Some(&element));
                    self.expect_type(&element, &actual, entry.element.span, "list element");
                }
                Type::List(element)
            }
            Some(Type::Array(element, length)) => {
                if entries.len() as u64 != length {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "array literal has {} element(s), expected {length}",
                            entries.len()
                        ),
                        span,
                        "wrong array literal length",
                    );
                }
                for entry in entries {
                    if entry.value.is_some() {
                        self.error(
                            codes::TYPE_MISMATCH,
                            "array entries cannot use `key : value` syntax".to_owned(),
                            entry.span,
                            "unexpected `:`",
                        );
                    }
                    let actual = self.check_expr(&entry.element, Some(&element));
                    self.expect_type(&element, &actual, entry.element.span, "array element");
                }
                Type::Array(element, length)
            }
            Some(other) => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a collection literal cannot initialize `{other}`"),
                    span,
                    "expected a list, array or map type",
                );
                Type::Error
            }
            None => {
                if entries.is_empty() {
                    self.error(
                        codes::UNRESOLVED_TYPE_VARIABLE,
                        "cannot infer the type of an empty collection literal".to_owned(),
                        span,
                        "add a type annotation",
                    );
                    return Type::Error;
                }
                let has_map = entries.iter().any(|entry| entry.value.is_some());
                let all_map = entries.iter().all(|entry| entry.value.is_some());
                if has_map && !all_map {
                    self.error(
                        codes::TYPE_MISMATCH,
                        "collection literal mixes list and map entries".to_owned(),
                        span,
                        "mixed entries",
                    );
                    return Type::Error;
                }
                if all_map {
                    let mut key_ty = None;
                    let mut value_ty = None;
                    for entry in entries {
                        let key = self.check_expr(&entry.element, key_ty.as_ref());
                        let value_expr = entry.value.as_ref().expect("map entry");
                        let value = self.check_expr(value_expr, value_ty.as_ref());
                        if key_ty.is_none() {
                            key_ty = Some(key);
                        } else if let Some(existing) = &key_ty {
                            let mut unifier = Unifier::default();
                            unifier.unify(
                                existing,
                                &key,
                                entry.element.span,
                                &mut self.program.diagnostics,
                            );
                        }
                        if value_ty.is_none() {
                            value_ty = Some(value);
                        } else if let Some(existing) = &value_ty {
                            let mut unifier = Unifier::default();
                            unifier.unify(
                                existing,
                                &value,
                                value_expr.span,
                                &mut self.program.diagnostics,
                            );
                        }
                    }
                    let inferred_key = key_ty.unwrap_or(Type::Error);
                    if inferred_key != Type::Error
                        && !self.implements_contract(&inferred_key, "Hashable")
                    {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("map key type `{inferred_key}` does not implement `Hashable`"),
                            span,
                            "key is not Hashable",
                        );
                    }
                    Type::Map(
                        Box::new(inferred_key),
                        Box::new(value_ty.unwrap_or(Type::Error)),
                    )
                } else {
                    let mut element_ty = None;
                    for entry in entries {
                        let actual = self.check_expr(&entry.element, element_ty.as_ref());
                        if element_ty.is_none() {
                            element_ty = Some(actual);
                        } else if let Some(existing) = &element_ty {
                            let mut unifier = Unifier::default();
                            unifier.unify(
                                existing,
                                &actual,
                                entry.element.span,
                                &mut self.program.diagnostics,
                            );
                        }
                    }
                    Type::List(Box::new(element_ty.unwrap_or(Type::Error)))
                }
            }
        }
    }

    fn closure_capture_names(&self, closure: &ast::ClosureExpression) -> Vec<(String, Span)> {
        let mut bound = BTreeSet::new();
        for parameter in &closure.parameters {
            bound.insert(parameter.name.name.clone());
        }
        self.collect_bound_closure(closure, &mut bound);

        let mut seen = BTreeSet::new();
        let mut ordered = Vec::new();
        match &closure.body {
            ClosureBody::Expression(expression) => {
                self.collect_referenced_expr(expression, &bound, &mut seen, &mut ordered)
            }
            ClosureBody::Block(block) => {
                self.collect_referenced_block(block, &bound, &mut seen, &mut ordered)
            }
        }
        ordered
            .into_iter()
            .filter(|(name, _)| self.local(name).is_some())
            .collect()
    }

    fn collect_bound_closure(
        &self,
        closure: &ast::ClosureExpression,
        bound: &mut BTreeSet<String>,
    ) {
        for parameter in &closure.parameters {
            bound.insert(parameter.name.name.clone());
        }
        match &closure.body {
            ClosureBody::Expression(expression) => self.collect_bound_expr(expression, bound),
            ClosureBody::Block(block) => self.collect_bound_block(block, bound),
        }
    }

    fn collect_bound_expr(&self, expression: &Expression, bound: &mut BTreeSet<String>) {
        match &expression.kind {
            ExpressionKind::Closure(closure) => self.collect_bound_closure(closure, bound),
            ExpressionKind::Parenthesized(inner)
            | ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner)
            | ExpressionKind::Load { value: inner, .. }
            | ExpressionKind::Convert { value: inner, .. } => self.collect_bound_expr(inner, bound),
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.collect_bound_expr(&entry.element, bound);
                    if let Some(value) = &entry.value {
                        self.collect_bound_expr(value, bound);
                    }
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                self.collect_bound_expr(callee, bound);
                for argument in arguments {
                    self.collect_bound_expr(&argument.value, bound);
                }
            }
            ExpressionKind::AddressOf(place) => self.collect_bound_place(place, bound),
            ExpressionKind::Unary { operand, .. } => self.collect_bound_expr(operand, bound),
            ExpressionKind::Binary { left, right, .. } => {
                self.collect_bound_expr(left, bound);
                self.collect_bound_expr(right, bound);
            }
            ExpressionKind::Field { receiver, .. } => self.collect_bound_expr(receiver, bound),
            ExpressionKind::Index { receiver, index } => {
                self.collect_bound_expr(receiver, bound);
                self.collect_bound_expr(index, bound);
            }
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::This
            | ExpressionKind::Identifier(_)
            | ExpressionKind::NullPointer { .. } => {}
        }
    }

    fn collect_bound_place(&self, place: &Place, bound: &mut BTreeSet<String>) {
        match &place.kind {
            PlaceKind::Field { base, .. } => self.collect_bound_place(base, bound),
            PlaceKind::Index { base, index } => {
                self.collect_bound_place(base, bound);
                self.collect_bound_expr(index, bound);
            }
            PlaceKind::Missing | PlaceKind::This | PlaceKind::Identifier(_) => {}
        }
    }

    fn collect_bound_block(&self, block: &Block, bound: &mut BTreeSet<String>) {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Remember(remember) => {
                    bound.insert(remember.name.name.clone());
                    self.collect_bound_expr(&remember.value, bound);
                }
                StatementKind::Show(expression)
                | StatementKind::GiveBack(Some(expression))
                | StatementKind::Expression(expression) => {
                    self.collect_bound_expr(expression, bound)
                }
                StatementKind::Set(set) => {
                    self.collect_bound_place(&set.target, bound);
                    self.collect_bound_expr(&set.value, bound);
                }
                StatementKind::When(when) => {
                    for branch in &when.branches {
                        self.collect_bound_expr(&branch.condition, bound);
                        self.collect_bound_block(&branch.block, bound);
                    }
                    if let Some(otherwise) = &when.otherwise {
                        self.collect_bound_block(otherwise, bound);
                    }
                }
                StatementKind::Repeat(repeat) => self.collect_bound_repeat(repeat, bound),
                StatementKind::Inspect(inspect) => {
                    self.collect_bound_expr(&inspect.value, bound);
                    for inspect_case in &inspect.cases {
                        self.collect_bound_pattern(&inspect_case.pattern, bound);
                        if let Some(guard) = &inspect_case.guard {
                            self.collect_bound_expr(guard, bound);
                        }
                        self.collect_bound_block(&inspect_case.block, bound);
                    }
                    if let Some(block) = &inspect.otherwise {
                        self.collect_bound_block(block, bound);
                    }
                }
                StatementKind::Attempt(attempt) => {
                    self.collect_bound_expr(&attempt.value, bound);
                    if let Some(binding) = &attempt.binding {
                        bound.insert(binding.name.clone());
                    }
                    bound.insert(attempt.handler.name.clone());
                    self.collect_bound_block(&attempt.otherwise, bound);
                }
                StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                    self.collect_bound_block(block, bound)
                }
                StatementKind::Store(store) => {
                    self.collect_bound_expr(&store.value, bound);
                    self.collect_bound_expr(&store.pointer, bound);
                }
                StatementKind::GiveBack(None)
                | StatementKind::StopRepeating
                | StatementKind::ContinueRepeating => {}
            }
        }
    }

    fn collect_bound_pattern(&self, pattern: &Pattern, bound: &mut BTreeSet<String>) {
        match &pattern.kind {
            PatternKind::Box(inner)
            | PatternKind::Some(inner)
            | PatternKind::Success(inner)
            | PatternKind::Failure(inner) => self.collect_bound_pattern(inner, bound),
            PatternKind::Constructor { arguments, .. } => {
                for argument in arguments {
                    self.collect_bound_pattern(argument, bound);
                }
            }
            PatternKind::Identifier(identifier) => {
                bound.insert(identifier.name.clone());
            }
            PatternKind::Missing | PatternKind::None | PatternKind::Literal(_) => {}
        }
    }

    fn collect_bound_repeat(&self, repeat: &ast::RepeatStatement, bound: &mut BTreeSet<String>) {
        match &repeat.clause {
            RepeatClause::While { condition } => {
                self.collect_bound_expr(condition, bound);
                self.collect_bound_block(&repeat.body, bound);
            }
            RepeatClause::Range { variable, from, to } => {
                bound.insert(variable.name.clone());
                self.collect_bound_expr(from, bound);
                self.collect_bound_expr(to, bound);
                self.collect_bound_block(&repeat.body, bound);
            }
            RepeatClause::ForEach {
                variable,
                changing,
                collection,
                ..
            } => {
                let _ = changing;
                bound.insert(variable.name.clone());
                self.collect_bound_expr(collection, bound);
                self.collect_bound_block(&repeat.body, bound);
            }
            RepeatClause::ForEachMap {
                key,
                value,
                changing_value,
                collection,
                ..
            } => {
                let _ = changing_value;
                bound.insert(key.name.clone());
                bound.insert(value.name.clone());
                self.collect_bound_expr(collection, bound);
                self.collect_bound_block(&repeat.body, bound);
            }
        }
    }

    fn collect_referenced_expr(
        &self,
        expression: &Expression,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, Span)>,
    ) {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => {
                if !bound.contains(&identifier.name) && seen.insert(identifier.name.clone()) {
                    ordered.push((identifier.name.clone(), identifier.span));
                }
            }
            ExpressionKind::This => {
                if !bound.contains("this") && seen.insert("this".to_owned()) {
                    ordered.push(("this".to_owned(), expression.span));
                }
            }
            ExpressionKind::Parenthesized(inner)
            | ExpressionKind::Some(inner)
            | ExpressionKind::Success(inner)
            | ExpressionKind::Failure(inner)
            | ExpressionKind::Boxed(inner)
            | ExpressionKind::Unboxed(inner)
            | ExpressionKind::Load { value: inner, .. }
            | ExpressionKind::Convert { value: inner, .. } => {
                self.collect_referenced_expr(inner, bound, seen, ordered)
            }
            ExpressionKind::Collection(entries) => {
                for entry in entries {
                    self.collect_referenced_expr(&entry.element, bound, seen, ordered);
                    if let Some(value) = &entry.value {
                        self.collect_referenced_expr(value, bound, seen, ordered);
                    }
                }
            }
            ExpressionKind::Closure(closure) => {
                let mut inner_bound = bound.clone();
                self.collect_bound_closure(closure, &mut inner_bound);
                match &closure.body {
                    ClosureBody::Expression(inner) => {
                        self.collect_referenced_expr(inner, &inner_bound, seen, ordered)
                    }
                    ClosureBody::Block(block) => {
                        self.collect_referenced_block(block, &inner_bound, seen, ordered)
                    }
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                self.collect_referenced_expr(callee, bound, seen, ordered);
                for argument in arguments {
                    self.collect_referenced_expr(&argument.value, bound, seen, ordered);
                }
            }
            ExpressionKind::Unary { operand, .. } => {
                self.collect_referenced_expr(operand, bound, seen, ordered)
            }
            ExpressionKind::Binary { left, right, .. } => {
                self.collect_referenced_expr(left, bound, seen, ordered);
                self.collect_referenced_expr(right, bound, seen, ordered);
            }
            ExpressionKind::Field { receiver, .. } => {
                self.collect_referenced_expr(receiver, bound, seen, ordered)
            }
            ExpressionKind::Index { receiver, index } => {
                self.collect_referenced_expr(receiver, bound, seen, ordered);
                self.collect_referenced_expr(index, bound, seen, ordered);
            }
            ExpressionKind::AddressOf(place) => {
                self.collect_referenced_place(place, bound, seen, ordered)
            }
            ExpressionKind::Missing
            | ExpressionKind::Literal(_)
            | ExpressionKind::NullPointer { .. } => {}
        }
    }

    fn collect_referenced_place(
        &self,
        place: &Place,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, Span)>,
    ) {
        match &place.kind {
            PlaceKind::Identifier(identifier) => {
                if !bound.contains(&identifier.name) && seen.insert(identifier.name.clone()) {
                    ordered.push((identifier.name.clone(), identifier.span));
                }
            }
            PlaceKind::This => {
                if !bound.contains("this") && seen.insert("this".to_owned()) {
                    ordered.push(("this".to_owned(), place.span));
                }
            }
            PlaceKind::Field { base, .. } => {
                self.collect_referenced_place(base, bound, seen, ordered)
            }
            PlaceKind::Index { base, index } => {
                self.collect_referenced_place(base, bound, seen, ordered);
                self.collect_referenced_expr(index, bound, seen, ordered);
            }
            PlaceKind::Missing => {}
        }
    }

    fn collect_referenced_block(
        &self,
        block: &Block,
        bound: &BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, Span)>,
    ) {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Remember(remember) => {
                    self.collect_referenced_expr(&remember.value, bound, seen, ordered)
                }
                StatementKind::Set(set) => {
                    self.collect_referenced_place(&set.target, bound, seen, ordered);
                    self.collect_referenced_expr(&set.value, bound, seen, ordered);
                }
                StatementKind::Show(expression)
                | StatementKind::Expression(expression)
                | StatementKind::GiveBack(Some(expression)) => {
                    self.collect_referenced_expr(expression, bound, seen, ordered)
                }
                StatementKind::When(when) => {
                    for branch in &when.branches {
                        self.collect_referenced_expr(&branch.condition, bound, seen, ordered);
                        self.collect_referenced_block(&branch.block, bound, seen, ordered);
                    }
                    if let Some(otherwise) = &when.otherwise {
                        self.collect_referenced_block(otherwise, bound, seen, ordered);
                    }
                }
                StatementKind::Repeat(repeat) => match &repeat.clause {
                    RepeatClause::While { condition } => {
                        self.collect_referenced_expr(condition, bound, seen, ordered);
                        self.collect_referenced_block(&repeat.body, bound, seen, ordered);
                    }
                    RepeatClause::Range { from, to, .. } => {
                        self.collect_referenced_expr(from, bound, seen, ordered);
                        self.collect_referenced_expr(to, bound, seen, ordered);
                        self.collect_referenced_block(&repeat.body, bound, seen, ordered);
                    }
                    RepeatClause::ForEach { collection, .. }
                    | RepeatClause::ForEachMap { collection, .. } => {
                        self.collect_referenced_expr(collection, bound, seen, ordered);
                        self.collect_referenced_block(&repeat.body, bound, seen, ordered);
                    }
                },
                StatementKind::Inspect(inspect) => {
                    self.collect_referenced_expr(&inspect.value, bound, seen, ordered);
                    for inspect_case in &inspect.cases {
                        if let Some(guard) = &inspect_case.guard {
                            self.collect_referenced_expr(guard, bound, seen, ordered);
                        }
                        self.collect_referenced_block(&inspect_case.block, bound, seen, ordered);
                    }
                    if let Some(block) = &inspect.otherwise {
                        self.collect_referenced_block(block, bound, seen, ordered);
                    }
                }
                StatementKind::Attempt(attempt) => {
                    self.collect_referenced_expr(&attempt.value, bound, seen, ordered);
                    self.collect_referenced_block(&attempt.otherwise, bound, seen, ordered);
                }
                StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                    self.collect_referenced_block(block, bound, seen, ordered)
                }
                StatementKind::Store(store) => {
                    self.collect_referenced_expr(&store.value, bound, seen, ordered);
                    self.collect_referenced_expr(&store.pointer, bound, seen, ordered);
                }
                StatementKind::GiveBack(None)
                | StatementKind::StopRepeating
                | StatementKind::ContinueRepeating => {}
            }
        }
    }

    fn check_closure(
        &mut self,
        closure: &ast::ClosureExpression,
        expected: Option<&Type>,
        expression_id: NodeId,
        span: sushi_source::Span,
    ) -> Type {
        let capture_names = self.closure_capture_names(closure);
        let mut captures = Vec::new();
        for (name, capture_span) in &capture_names {
            if let Some(local) = self.local(name) {
                if matches!(local.ty, Type::Borrowed(_) | Type::Changing(_)) {
                    self.error(
                        codes::INVALID_BORROW_ESCAPE,
                        format!("closure cannot capture borrowed view `{name}` by value"),
                        *capture_span,
                        "borrowed value cannot be captured",
                    );
                    continue;
                }
                let variable_id = local.variable_id.unwrap_or(expression_id);
                let ownership = if self.is_copy(&local.ty) {
                    CaptureOwnership::Copy
                } else {
                    CaptureOwnership::Owned
                };
                let field_index = captures.len();
                captures.push(ClosureCapture {
                    variable: VariableId(variable_id),
                    name: name.clone(),
                    ty: local.ty.clone(),
                    span: *capture_span,
                    mode: CaptureMode::ByValue,
                    ownership,
                    field_index,
                });
            }
        }
        let expected_fn = expected
            .map(|ty| self.strip_view_type(ty))
            .and_then(|ty| match ty {
                Type::Function { parameters, result } => Some((parameters, result)),
                _ => None,
            });
        let mut parameter_types = Vec::new();
        let mut unifier = Unifier::default();
        self.push_scope();
        for (index, parameter) in closure.parameters.iter().enumerate() {
            let expected_param = expected_fn
                .as_ref()
                .and_then(|(parameters, _)| parameters.get(index).cloned());
            let declared = parameter
                .ty
                .as_ref()
                .map(|ty| self.resolve_ast_type(ty, parameter.span));
            let ty = if let Some(declared) = declared {
                if let Some(expected_param) = &expected_param {
                    unifier.unify(
                        expected_param,
                        &declared,
                        parameter.span,
                        &mut self.program.diagnostics,
                    );
                }
                declared
            } else if let Some(expected_param) = expected_param {
                expected_param
            } else {
                self.fresh()
            };
            let mutable = matches!(ty, Type::Changing(_));
            self.program
                .binding_types
                .insert(parameter.name.id, ty.clone());
            self.insert_local(
                &parameter.name.name,
                ty.clone(),
                mutable,
                Some(parameter.name.id),
                parameter.span,
            );
            parameter_types.push(ty);
        }
        if let Some((expected_params, _)) = &expected_fn {
            if expected_params.len() != closure.parameters.len() {
                self.error(
                    codes::WRONG_ARGUMENT_COUNT,
                    format!(
                        "closure takes {} parameter(s), expected {}",
                        closure.parameters.len(),
                        expected_params.len()
                    ),
                    span,
                    "wrong number of closure parameters",
                );
            }
        }
        let expected_result = expected_fn
            .as_ref()
            .map(|(_, result)| unifier.resolve(result));
        let result_ty = match &closure.body {
            ClosureBody::Expression(expression) => {
                let actual = self.check_expr(expression, expected_result.as_ref());
                if let Some(expected_result) = &expected_result {
                    unifier.unify(
                        expected_result,
                        &actual,
                        expression.span,
                        &mut self.program.diagnostics,
                    );
                    unifier.resolve(expected_result)
                } else {
                    actual
                }
            }
            ClosureBody::Block(block) => {
                let result_slot = expected_result.clone().unwrap_or_else(|| self.fresh());
                self.expected_returns.push(result_slot.clone());
                self.inferred_returns.push(None);
                let falls = self.check_block(block, &result_slot);
                let inferred = self.inferred_returns.pop().flatten();
                self.expected_returns.pop();
                let mut resolved = unifier.resolve(&result_slot);
                if let Some(inferred) = inferred {
                    if resolved.has_variable() {
                        unifier.unify(
                            &resolved,
                            &inferred,
                            block.span,
                            &mut self.program.diagnostics,
                        );
                        resolved = unifier.resolve(&resolved);
                    } else if resolved == Type::Nothing {
                        // A block that gives back a value has that value's type.
                        resolved = inferred;
                    }
                } else if resolved.has_variable() {
                    unifier.unify(
                        &resolved,
                        &Type::Nothing,
                        block.span,
                        &mut self.program.diagnostics,
                    );
                    resolved = Type::Nothing;
                }
                if falls && resolved != Type::Nothing {
                    self.error(
                        codes::MISSING_RETURN,
                        "closure block may finish without giving back a value".to_owned(),
                        block.span,
                        "missing `give back` on some path",
                    );
                }
                resolved
            }
        };
        self.pop_scope();
        let ty = Type::Function {
            parameters: parameter_types,
            result: Box::new(result_ty),
        };
        if let Some(expected) = expected {
            unifier.unify(expected, &ty, span, &mut self.program.diagnostics);
        }
        let closure_id = ClosureId(expression_id);
        let fields = captures
            .iter()
            .map(|capture| EnvironmentField {
                variable: capture.variable,
                name: capture.name.clone(),
                ty: capture.ty.clone(),
                ownership: capture.ownership,
                field_index: capture.field_index,
            })
            .collect();
        let substitutions = self
            .generics
            .iter()
            .map(|(name, _)| (name.clone(), Type::Parameter(name.clone())))
            .collect();
        let environment = ClosureEnvironmentDescriptor {
            closure_id,
            fields,
            substitutions,
        };
        self.program
            .closure_environments
            .insert(closure_id, environment.clone());
        self.program.closure_captures.insert(closure_id, captures);
        self.program.closure_types.insert(
            closure_id,
            ClosureTypeInfo {
                closure_id,
                signature: ty.clone(),
                environment,
            },
        );
        ty
    }

    fn check_binary(
        &mut self,
        operator: BinaryOperator,
        left_ty: &Type,
        right_ty: &Type,
        span: sushi_source::Span,
    ) -> Type {
        let left = self.strip_view_type(left_ty);
        let right = self.strip_view_type(right_ty);
        if left == Type::Error || right == Type::Error {
            return Type::Error;
        }
        match operator {
            BinaryOperator::And | BinaryOperator::Or => {
                if left != Type::Truth || right != Type::Truth {
                    self.error(
                        codes::INVALID_OPERATOR,
                        format!("`{operator:?}` requires two `truth` operands, found `{left}` and `{right}`"),
                        span,
                        "expected `truth`",
                    );
                }
                Type::Truth
            }
            BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::LessThan
            | BinaryOperator::GreaterThan
            | BinaryOperator::AtMost
            | BinaryOperator::AtLeast => {
                let contract =
                    if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
                        "Equal"
                    } else {
                        "Ordered"
                    };
                if left != right {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("comparison operands must have the same type, found `{left}` and `{right}`"),
                        span,
                        "operand type mismatch",
                    );
                } else if !self.implements_contract(&left, contract) {
                    self.error(
                        codes::INVALID_OPERATOR,
                        format!("`{contract}` is not implemented for `{left}`"),
                        span,
                        "missing contract implementation",
                    );
                }
                Type::Truth
            }
            BinaryOperator::JoinedWith => {
                if left != Type::Text || right != Type::Text {
                    self.error(
                        codes::INVALID_OPERATOR,
                        format!("`joined with` requires two `text` operands, found `{left}` and `{right}`"),
                        span,
                        "expected `text`",
                    );
                }
                Type::Text
            }
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::Modulo => {
                if left != right {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("arithmetic operands must have the same type, found `{left}` and `{right}`"),
                        span,
                        "operand type mismatch",
                    );
                    return Type::Error;
                }
                match &left {
                    Type::Decimal => {
                        if operator == BinaryOperator::Modulo {
                            self.error(
                                codes::INVALID_OPERATOR,
                                "`modulo` is not defined for `decimal`".to_owned(),
                                span,
                                "unsupported operand",
                            );
                        }
                        Type::Decimal
                    }
                    ty if ty.is_integer() => left,
                    _ => {
                        let contract = match operator {
                            BinaryOperator::Add => "Addable",
                            BinaryOperator::Subtract => "Subtractable",
                            BinaryOperator::Multiply => "Multipliable",
                            BinaryOperator::Divide => "Dividable",
                            BinaryOperator::Modulo => "Remainderable",
                            _ => unreachable!(),
                        };
                        if let Some(implementation) = self.find_implementation(contract, &left) {
                            implementation.target
                        } else if self.implements_contract(&left, contract) {
                            left
                        } else {
                            self.error(
                                codes::INVALID_OPERATOR,
                                format!("`{contract}` is not implemented for `{left}`"),
                                span,
                                "missing contract implementation",
                            );
                            Type::Error
                        }
                    }
                }
            }
            BinaryOperator::BitwiseAnd
            | BinaryOperator::BitwiseOr
            | BinaryOperator::BitwiseExclusiveOr => {
                if left != right || !left.is_integer() {
                    self.error(
                        codes::INVALID_OPERATOR,
                        format!("bitwise operators require two equal integer types, found `{left}` and `{right}`"),
                        span,
                        "expected equal integer types",
                    );
                    return Type::Error;
                }
                left
            }
            BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight => {
                if !left.is_integer() || !right.is_integer() {
                    self.error(
                        codes::INVALID_OPERATOR,
                        format!("shifts require an integer left operand and integer count, found `{left}` and `{right}`"),
                        span,
                        "expected integer operands",
                    );
                    return Type::Error;
                }
                left
            }
        }
    }

    fn try_resolve_path_segments(
        &self,
        expression: &Expression,
    ) -> Option<(Identifier, Vec<Identifier>)> {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => Some((identifier.clone(), Vec::new())),
            ExpressionKind::Field { receiver, field } => {
                let (root, mut segments) = self.try_resolve_path_segments(receiver)?;
                segments.push(field.clone());
                Some((root, segments))
            }
            _ => None,
        }
    }

    fn try_resolve_path_value(
        &mut self,
        expression: &Expression,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let (root, segments) = self.try_resolve_path_segments(expression)?;
        if self.local(&root.name).is_some() {
            return None;
        }
        if let Some(import) = self.interface.imports.get(&root.name).cloned() {
            let module = self.catalog.get(&import.module).cloned()?;
            if segments.len() == 1 {
                let member = &segments[0].name;
                if let Some(constant) = module.constants.get(member).cloned() {
                    if !constant.public {
                        self.error(
                            codes::PRIVATE_ACCESS,
                            format!("constant `{}.{member}` is private", import.alias),
                            segments[0].span,
                            "private constant",
                        );
                    }
                    if let Some(ty) = constant.ty {
                        self.program.resolutions.insert(
                            root.id,
                            ResolvedName::Module {
                                module: import.module.clone(),
                            },
                        );
                        return Some(ty);
                    }
                }
            }
            return None;
        }
        if segments.len() == 1 {
            let choice = self.find_choice(&self.interface.qualify(&root.name))?;
            let case_name = &segments[0].name;
            let Some(case) = choice.case(case_name) else {
                self.error(
                    codes::UNKNOWN_CASE,
                    format!("choice `{}` has no case `{case_name}`", choice.name),
                    segments[0].span,
                    "unknown case",
                );
                return Some(Type::Error);
            };
            if !case.fields.is_empty() {
                self.error(
                    codes::WRONG_ARGUMENT_COUNT,
                    format!(
                        "case `{}.{case_name}` requires {} argument(s) or parentheses",
                        choice.name,
                        case.fields.len()
                    ),
                    segments[0].span,
                    "missing case payload",
                );
                return Some(Type::Error);
            }
            self.program.resolutions.insert(
                root.id,
                ResolvedName::Choice {
                    canonical: choice.canonical.clone(),
                },
            );
            self.program.resolutions.insert(
                segments[0].id,
                ResolvedName::ChoiceCase {
                    choice: choice.canonical.clone(),
                    case: case_name.clone(),
                },
            );
            let result = self.instantiate_payload_free_choice_case(&choice, expression, expected);
            return Some(result);
        }
        // Imported choice case like `geo.Shape.circle`.
        if segments.len() == 2 {
            let import = self.interface.imports.get(&root.name)?.clone();
            let module = self.catalog.get(&import.module)?.clone();
            let choice = module.choices.get(&segments[0].name).cloned()?;
            let case = choice.case(&segments[1].name)?;
            if !case.fields.is_empty() {
                return None;
            }
            let result = self.instantiate_payload_free_choice_case(&choice, expression, expected);
            return Some(result);
        }
        None
    }

    /// Instantiates a generic choice case used as a payload-free value (for
    /// example `Tree.leaf`) using the expected type when one is available.
    fn instantiate_payload_free_choice_case(
        &mut self,
        choice: &ChoiceInfo,
        expression: &Expression,
        expected: Option<&Type>,
    ) -> Type {
        let mut unifier = Unifier::default();
        let arguments: Vec<Type> = (0..choice.generics.len()).map(|_| self.fresh()).collect();
        if let Some(expected) = expected {
            let expected = self.strip_view_type(expected);
            if let Type::Named {
                name,
                arguments: expected_arguments,
            } = expected
            {
                if name == choice.canonical && expected_arguments.len() == arguments.len() {
                    for (variable, argument) in arguments.iter().zip(expected_arguments.iter()) {
                        unifier.unify(
                            variable,
                            argument,
                            expression.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
            }
        }
        let arguments: Vec<Type> = arguments
            .iter()
            .map(|argument| unifier.resolve(argument))
            .collect();
        if arguments.iter().any(Type::has_variable) {
            self.error(
                codes::UNRESOLVED_TYPE_VARIABLE,
                format!("cannot infer type arguments for choice `{}`", choice.name),
                expression.span,
                "add a type annotation",
            );
        }
        for (generic, argument_ty) in choice.generics.iter().zip(arguments.iter()) {
            if argument_ty.has_variable() {
                continue;
            }
            for bound in &generic.bounds {
                let canonical = self.resolve_bound_name(bound);
                if let Some(canonical) = canonical {
                    if !self.implements_contract(argument_ty, &canonical) {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("type `{argument_ty}` does not implement bound `{bound}`"),
                            expression.span,
                            "bound not satisfied",
                        );
                    }
                }
            }
        }
        Type::Named {
            name: choice.canonical.clone(),
            arguments,
        }
    }

    fn field_type(&mut self, receiver_ty: &Type, field: &str, _span: sushi_source::Span) -> Type {
        let base = self.strip_all(receiver_ty);
        match &base {
            Type::Named { name, arguments } => {
                if let Some(structure) = self.find_structure(name) {
                    let substitutions: Vec<(String, Type)> = structure
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(arguments.iter().cloned())
                        .collect();
                    if let Some(field_info) = structure
                        .fields
                        .iter()
                        .find(|field_info| field_info.name == field)
                    {
                        return field_info.ty.substitute(&substitutions);
                    }
                }
                if let Some(choice) = self.find_choice(name) {
                    let _ = choice;
                }
                Type::Error
            }
            Type::ChannelPair(inner) => match field {
                "sender" => Type::ChannelSender(inner.clone()),
                "receiver" => Type::ChannelReceiver(inner.clone()),
                _ => Type::Error,
            },
            _ => Type::Error,
        }
    }

    fn check_place(&mut self, place: &Place) -> (Type, bool) {
        let (ty, mutable) = match &place.kind {
            PlaceKind::Missing => (Type::Error, false),
            PlaceKind::This => {
                if let Some(local) = self.local("this") {
                    let ty = self.strip_view_type(&local.ty);
                    self.program.resolutions.insert(
                        place.id,
                        ResolvedName::Local {
                            name: "this".to_owned(),
                            ty: local.ty.clone(),
                            mutable: local.mutable,
                        },
                    );
                    (ty, local.mutable)
                } else {
                    self.error(
                        codes::UNDEFINED_NAME,
                        "`this` is only valid inside a method implementation".to_owned(),
                        place.span,
                        "`this` is not available here",
                    );
                    (Type::Error, false)
                }
            }
            PlaceKind::Identifier(identifier) => {
                if let Some(local) = self.local(&identifier.name) {
                    self.program.resolutions.insert(
                        identifier.id,
                        ResolvedName::Local {
                            name: identifier.name.clone(),
                            ty: local.ty.clone(),
                            mutable: local.mutable,
                        },
                    );
                    (self.strip_view_type(&local.ty), local.mutable)
                } else if let Some(ty) = self.constant_types.get(&identifier.name).cloned() {
                    (ty, false)
                } else {
                    self.error(
                        codes::UNDEFINED_NAME,
                        format!("undefined place `{}`", identifier.name),
                        identifier.span,
                        "not found in scope",
                    );
                    (Type::Error, false)
                }
            }
            PlaceKind::Field { base, field } => {
                let (base_ty, base_mutable) = self.check_place(base);
                let ty = self.field_type(&base_ty, &field.name, field.span);
                if ty == Type::Error {
                    self.error(
                        codes::UNKNOWN_FIELD,
                        format!("type `{base_ty}` has no field `{}`", field.name),
                        field.span,
                        "unknown field",
                    );
                }
                (ty, base_mutable)
            }
            PlaceKind::Index { base, index } => {
                let (base_ty, base_mutable) = self.check_place(base);
                let index_ty = self.check_expr(index, None);
                if !index_ty.is_integer() && index_ty != Type::Error {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("index must be an integer type, found `{index_ty}`"),
                        index.span,
                        "expected an integer index",
                    );
                }
                let base = self.strip_all(&base_ty);
                let ty = match base {
                    Type::List(inner) | Type::Array(inner, _) => *inner,
                    _ => {
                        self.error(
                            codes::INVALID_OPERATOR,
                            format!("type `{base_ty}` is not indexable"),
                            place.span,
                            "expected a list or array",
                        );
                        Type::Error
                    }
                };
                (ty, base_mutable)
            }
        };
        self.program.place_types.insert(place.id, ty.clone());
        (ty, mutable)
    }

    fn pattern_mismatch(&mut self, pattern: &Pattern, scrutinee: &Type, kind: &str) {
        self.error(
            codes::TYPE_MISMATCH,
            format!("{kind} pattern cannot match scrutinee type `{scrutinee}`"),
            pattern.span,
            "pattern type mismatch",
        );
    }

    fn resolve_pattern_choice(&self, name: &ast::QualifiedName) -> Option<String> {
        let segments: Vec<&str> = name
            .segments
            .iter()
            .map(|segment| segment.name.as_str())
            .collect();
        match segments.as_slice() {
            [choice, _case] => {
                let canonical = self.interface.qualify(choice);
                if self.find_choice(&canonical).is_some() {
                    Some(canonical)
                } else if self.find_choice(choice).is_some() {
                    Some((*choice).to_owned())
                } else {
                    None
                }
            }
            [root, choice, _case] => {
                let import = self.interface.imports.get(*root)?;
                let module = self.catalog.get(&import.module)?;
                module
                    .choices
                    .get(*choice)
                    .map(|choice| choice.canonical.clone())
            }
            _ => None,
        }
    }

    fn check_pattern(&mut self, pattern: &Pattern, scrutinee: &Type, moving: bool) -> bool {
        let base = self.strip_view_type(scrutinee);
        let ty = match &pattern.kind {
            PatternKind::Missing => Type::Error,
            PatternKind::Box(inner) => {
                match &base {
                    Type::Boxed(payload) => {
                        let inner_ty = (**payload).clone();
                        self.check_pattern(inner, &inner_ty, moving);
                    }
                    _ => self.pattern_mismatch(pattern, scrutinee, "box"),
                }
                base.clone()
            }
            PatternKind::Some(inner) => {
                match &base {
                    Type::Option(payload) => {
                        self.check_pattern(inner, payload, moving);
                    }
                    _ => self.pattern_mismatch(pattern, scrutinee, "some"),
                }
                base.clone()
            }
            PatternKind::None => {
                if !matches!(base, Type::Option(_)) {
                    self.pattern_mismatch(pattern, scrutinee, "none");
                }
                base.clone()
            }
            PatternKind::Success(inner) => {
                match &base {
                    Type::Result(success, _) => {
                        self.check_pattern(inner, success, moving);
                    }
                    _ => self.pattern_mismatch(pattern, scrutinee, "success"),
                }
                base.clone()
            }
            PatternKind::Failure(inner) => {
                match &base {
                    Type::Result(_, failure) => {
                        self.check_pattern(inner, failure, moving);
                    }
                    _ => self.pattern_mismatch(pattern, scrutinee, "failure"),
                }
                base.clone()
            }
            PatternKind::Constructor { name, arguments } => {
                let canonical = self.resolve_pattern_choice(name);
                let Some(choice) = canonical
                    .as_ref()
                    .and_then(|canonical| self.find_choice(canonical))
                else {
                    self.error(
                        codes::UNKNOWN_CASE,
                        format!(
                            "unknown choice in pattern `{}`",
                            name.segments
                                .iter()
                                .map(|segment| segment.name.as_str())
                                .collect::<Vec<_>>()
                                .join(".")
                        ),
                        name.span,
                        "unknown choice",
                    );
                    return false;
                };
                let case_name = name
                    .segments
                    .last()
                    .map(|segment| segment.name.clone())
                    .unwrap_or_default();
                let Some(case) = choice.case(&case_name) else {
                    self.error(
                        codes::UNKNOWN_CASE,
                        format!("choice `{}` has no case `{case_name}`", choice.name),
                        name.span,
                        "unknown case",
                    );
                    return false;
                };
                if let Type::Named {
                    name: scrutinee_name,
                    arguments: type_arguments,
                } = &base
                {
                    if scrutinee_name != &choice.canonical {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!(
                                "pattern matches `{}` but scrutinee is `{scrutinee}`",
                                choice.name
                            ),
                            pattern.span,
                            "wrong choice type",
                        );
                    }
                    let choice_args = if type_arguments.len() == choice.generics.len() {
                        type_arguments.clone()
                    } else {
                        choice
                            .generics
                            .iter()
                            .map(|_| Type::Error)
                            .collect::<Vec<_>>()
                    };
                    let substitutions: Vec<(String, Type)> = choice
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .zip(choice_args)
                        .collect();
                    if arguments.len() != case.fields.len() {
                        self.error(
                            codes::WRONG_ARGUMENT_COUNT,
                            format!(
                                "case `{case_name}` has {} field(s), pattern supplies {}",
                                case.fields.len(),
                                arguments.len()
                            ),
                            pattern.span,
                            "wrong number of subpatterns",
                        );
                    }
                    for (index, argument) in arguments.iter().enumerate() {
                        if let Some(field) = case.fields.get(index) {
                            let field_ty = field.ty.substitute(&substitutions);
                            self.check_pattern(argument, &field_ty, moving);
                        }
                    }
                } else {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!(
                            "pattern matches `{}` but scrutinee is `{scrutinee}`",
                            choice.name
                        ),
                        pattern.span,
                        "scrutinee type mismatch",
                    );
                }
                base.clone()
            }
            PatternKind::Literal(literal) => {
                match literal {
                    PatternLiteral::Integer { .. } => {
                        if !base.is_integer() {
                            self.pattern_mismatch(pattern, scrutinee, "integer literal");
                        }
                    }
                    PatternLiteral::Decimal { .. } => {
                        if base != Type::Decimal {
                            self.pattern_mismatch(pattern, scrutinee, "decimal literal");
                        }
                    }
                    PatternLiteral::Text(_) => {
                        if base != Type::Text {
                            self.pattern_mismatch(pattern, scrutinee, "text literal");
                        }
                    }
                    PatternLiteral::Truth(_) => {
                        if base != Type::Truth {
                            self.pattern_mismatch(pattern, scrutinee, "truth literal");
                        }
                    }
                }
                base.clone()
            }
            PatternKind::Identifier(identifier) => {
                let ty = if moving || self.is_copy(&base) {
                    base.clone()
                } else {
                    Type::Borrowed(Box::new(base.clone()))
                };
                if self.in_current_scope(&identifier.name) {
                    self.error(
                        codes::DUPLICATE_DEFINITION,
                        format!(
                            "pattern binding `{}` is already declared in this scope",
                            identifier.name
                        ),
                        identifier.span,
                        "duplicate binding",
                    );
                }
                self.program.binding_types.insert(identifier.id, ty.clone());
                self.insert_local(
                    &identifier.name,
                    ty.clone(),
                    false,
                    Some(identifier.id),
                    identifier.span,
                );
                self.program.resolutions.insert(
                    identifier.id,
                    ResolvedName::Local {
                        name: identifier.name.clone(),
                        ty: ty.clone(),
                        mutable: false,
                    },
                );
                base
            }
        };
        self.program.pattern_types.insert(pattern.id, ty);
        true
    }

    fn choice_variants_for_pattern(&self, ty: &Type) -> Option<Vec<Vec<Type>>> {
        match &self.strip_all(ty) {
            Type::Option(inner) => Some(vec![vec![(**inner).clone()], Vec::new()]),
            Type::Result(success, failure) => {
                Some(vec![vec![(**success).clone()], vec![(**failure).clone()]])
            }
            Type::Named { name, arguments } => {
                let choice = self.find_choice(name)?;
                let substitutions: Vec<(String, Type)> = choice
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(arguments.iter().cloned())
                    .collect();
                Some(
                    choice
                        .cases
                        .iter()
                        .map(|case| {
                            case.fields
                                .iter()
                                .map(|field| field.ty.substitute(&substitutions))
                                .collect()
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }

    fn normalize_pattern(&self, pattern: &Pattern, ty: &Type) -> Pat {
        let base = self.strip_all(ty);
        match &pattern.kind {
            PatternKind::Box(inner) => match &base {
                Type::Boxed(payload) => {
                    Pat::Boxed(Box::new(self.normalize_pattern(inner, payload)))
                }
                _ => Pat::Wild,
            },
            PatternKind::Some(inner) => match &base {
                Type::Option(payload) => Pat::Variant {
                    tag: 0,
                    fields: vec![self.normalize_pattern(inner, payload)],
                },
                _ => Pat::Wild,
            },
            PatternKind::None => Pat::Variant {
                tag: 1,
                fields: Vec::new(),
            },
            PatternKind::Success(inner) => match &base {
                Type::Result(success, _) => Pat::Variant {
                    tag: 0,
                    fields: vec![self.normalize_pattern(inner, success)],
                },
                _ => Pat::Wild,
            },
            PatternKind::Failure(inner) => match &base {
                Type::Result(_, failure) => Pat::Variant {
                    tag: 1,
                    fields: vec![self.normalize_pattern(inner, failure)],
                },
                _ => Pat::Wild,
            },
            PatternKind::Constructor { name, arguments } => {
                let Type::Named {
                    name: canonical,
                    arguments: type_arguments,
                } = &base
                else {
                    return Pat::Wild;
                };
                let Some(choice) = self.find_choice(canonical) else {
                    return Pat::Wild;
                };
                let case_name = name
                    .segments
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or("");
                let Some((tag, case)) = choice
                    .cases
                    .iter()
                    .enumerate()
                    .find(|(_, case)| case.name == case_name)
                else {
                    return Pat::Wild;
                };
                let substitutions: Vec<(String, Type)> = choice
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(type_arguments.iter().cloned())
                    .collect();
                let mut fields = Vec::new();
                for (index, field) in case.fields.iter().enumerate() {
                    let field_ty = field.ty.substitute(&substitutions);
                    if let Some(argument) = arguments.get(index) {
                        fields.push(self.normalize_pattern(argument, &field_ty));
                    } else {
                        fields.push(Pat::Wild);
                    }
                }
                Pat::Variant {
                    tag: tag as u32,
                    fields,
                }
            }
            PatternKind::Literal(literal) => match literal {
                PatternLiteral::Integer { negative, value } => Pat::Int {
                    negative: *negative,
                    value: *value,
                },
                PatternLiteral::Decimal { negative, value } => Pat::Decimal {
                    negative: *negative,
                    bits: value.to_f64().to_bits(),
                },
                PatternLiteral::Text(value) => Pat::Text(value.clone()),
                PatternLiteral::Truth(value) => Pat::Bool(*value),
            },
            PatternKind::Identifier(_) | PatternKind::Missing => Pat::Wild,
        }
    }

    fn pattern_head(pat: &Pat) -> Option<(PatHead, Vec<Pat>)> {
        match pat {
            Pat::Wild => None,
            Pat::Bool(value) => Some((PatHead::Bool(*value), Vec::new())),
            Pat::Int { negative, value } => Some((PatHead::Int(*negative, *value), Vec::new())),
            Pat::Decimal { negative, bits } => {
                Some((PatHead::Decimal(*negative, *bits), Vec::new()))
            }
            Pat::Text(value) => Some((PatHead::Text(value.clone()), Vec::new())),
            Pat::Variant { tag, fields } => Some((PatHead::Variant(*tag), fields.clone())),
            Pat::Boxed(inner) => Some((PatHead::Box, vec![(**inner).clone()])),
        }
    }

    fn finite_pattern_constructors(&self, ty: &Type) -> Option<Vec<(PatHead, Vec<Type>)>> {
        match &self.strip_all(ty) {
            Type::Truth => Some(vec![
                (PatHead::Bool(true), Vec::new()),
                (PatHead::Bool(false), Vec::new()),
            ]),
            Type::Boxed(inner) => Some(vec![(PatHead::Box, vec![(**inner).clone()])]),
            other => self.choice_variants_for_pattern(other).map(|variants| {
                variants
                    .into_iter()
                    .enumerate()
                    .map(|(tag, fields)| (PatHead::Variant(tag as u32), fields))
                    .collect()
            }),
        }
    }

    fn pattern_field_types(&self, ty: &Type, head: &PatHead) -> Vec<Type> {
        match head {
            PatHead::Variant(tag) => self
                .choice_variants_for_pattern(ty)
                .and_then(|variants| variants.get(*tag as usize).cloned())
                .unwrap_or_default(),
            PatHead::Bool(_) | PatHead::Int(_, _) | PatHead::Decimal(_, _) | PatHead::Text(_) => {
                Vec::new()
            }
            PatHead::Box => match self.strip_all(ty) {
                Type::Boxed(inner) => vec![*inner],
                _ => Vec::new(),
            },
        }
    }

    fn specialize_pattern_matrix(
        &self,
        matrix: &[Vec<Pat>],
        head: &PatHead,
        arity: usize,
    ) -> Vec<Vec<Pat>> {
        let mut result = Vec::new();
        for row in matrix {
            let Some(first) = row.first() else {
                continue;
            };
            match first {
                Pat::Wild => {
                    let mut new_row = vec![Pat::Wild; arity];
                    new_row.extend_from_slice(&row[1..]);
                    result.push(new_row);
                }
                other => {
                    if let Some((row_head, fields)) = Self::pattern_head(other) {
                        if &row_head == head {
                            let mut new_row = fields;
                            new_row.resize(arity, Pat::Wild);
                            new_row.truncate(arity);
                            new_row.extend_from_slice(&row[1..]);
                            result.push(new_row);
                        }
                    }
                }
            }
        }
        result
    }

    fn default_pattern_matrix(&self, matrix: &[Vec<Pat>]) -> Vec<Vec<Pat>> {
        matrix
            .iter()
            .filter(|row| matches!(row.first(), Some(Pat::Wild)))
            .map(|row| row[1..].to_vec())
            .collect()
    }

    fn is_useful(&self, matrix: &[Vec<Pat>], query: &[Pat], types: &[Type]) -> bool {
        if matrix.is_empty() {
            return true;
        }
        if matrix
            .iter()
            .any(|row| row.iter().all(|pattern| matches!(pattern, Pat::Wild)))
        {
            return false;
        }
        if types.is_empty() {
            return false;
        }
        // Specialize a concrete column first. This keeps recursive algebraic types
        // finite: every step consumes one concrete pattern node instead of expanding
        // an all-wild recursive column forever.
        let column = (0..types.len())
            .find(|&index| {
                query
                    .get(index)
                    .is_some_and(|pattern| !matches!(pattern, Pat::Wild))
            })
            .or_else(|| {
                (0..types.len()).find(|&index| {
                    matrix.iter().any(|row| {
                        row.get(index)
                            .is_some_and(|pattern| !matches!(pattern, Pat::Wild))
                    })
                })
            });
        if let Some(column) = column {
            if column != 0 {
                let mut reordered_types = types.to_vec();
                let moved_type = reordered_types.remove(column);
                reordered_types.insert(0, moved_type);
                let mut reordered_query = query.to_vec();
                if column < reordered_query.len() {
                    let moved_pattern = reordered_query.remove(column);
                    reordered_query.insert(0, moved_pattern);
                }
                let reordered_matrix: Vec<Vec<Pat>> = matrix
                    .iter()
                    .map(|row| {
                        let mut new_row = row.clone();
                        if column < new_row.len() {
                            let moved_pattern = new_row.remove(column);
                            new_row.insert(0, moved_pattern);
                        }
                        new_row
                    })
                    .collect();
                return self.is_useful(&reordered_matrix, &reordered_query, &reordered_types);
            }
        }
        let head_query = &query[0];
        let ty = &types[0];
        if let Some((head, fields)) = Self::pattern_head(head_query) {
            let field_types = self.pattern_field_types(ty, &head);
            let arity = field_types.len();
            let specialized = self.specialize_pattern_matrix(matrix, &head, arity);
            let mut new_query = fields;
            new_query.resize(arity, Pat::Wild);
            new_query.truncate(arity);
            new_query.extend_from_slice(&query[1..]);
            let mut new_types = field_types;
            new_types.extend_from_slice(&types[1..]);
            return self.is_useful(&specialized, &new_query, &new_types);
        }
        if let Some(constructors) = self.finite_pattern_constructors(ty) {
            for (head, field_types) in constructors {
                let arity = field_types.len();
                let specialized = self.specialize_pattern_matrix(matrix, &head, arity);
                let mut new_query = vec![Pat::Wild; arity];
                new_query.extend_from_slice(&query[1..]);
                let mut new_types = field_types;
                new_types.extend_from_slice(&types[1..]);
                if self.is_useful(&specialized, &new_query, &new_types) {
                    return true;
                }
            }
            return false;
        }
        let mut heads: Vec<PatHead> = Vec::new();
        for row in matrix {
            if let Some(first) = row.first() {
                if let Some((head, _)) = Self::pattern_head(first) {
                    if !heads.contains(&head) {
                        heads.push(head);
                    }
                }
            }
        }
        for head in heads {
            let field_types = self.pattern_field_types(ty, &head);
            let arity = field_types.len();
            let specialized = self.specialize_pattern_matrix(matrix, &head, arity);
            let mut new_query = vec![Pat::Wild; arity];
            new_query.extend_from_slice(&query[1..]);
            let mut new_types = field_types;
            new_types.extend_from_slice(&types[1..]);
            if self.is_useful(&specialized, &new_query, &new_types) {
                return true;
            }
        }
        let default_matrix = self.default_pattern_matrix(matrix);
        self.is_useful(&default_matrix, &query[1..], &types[1..])
    }

    fn check_call(
        &mut self,
        call_expr: &Expression,
        callee: &Expression,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Type {
        // A path starting at a type, module import, prelude function or builtin.
        if let Some((root, segments)) = self.try_resolve_path_segments(callee) {
            if self.local(&root.name).is_none() {
                if segments.is_empty() {
                    if let Some(function) = self.interface.functions.get(&root.name).cloned() {
                        return self
                            .check_function_call(call_expr, &function, arguments, expected, None);
                    }
                }
                if let Some(ty) =
                    self.try_check_static_call(call_expr, &root, &segments, arguments, expected)
                {
                    return ty;
                }
            }
        }
        // Method calls: receiver.method(args) where the receiver is a value expression.
        if let ExpressionKind::Field { receiver, field } = &callee.kind {
            return self.check_method_call(call_expr, receiver, field, arguments, expected);
        }
        // Callable value (closure/function variable).
        let callee_ty = self.check_expr(callee, None);
        self.program
            .calls
            .insert(call_expr.id, ResolvedCall::FunctionValue);
        let base = self.strip_view_type(&callee_ty);
        match base {
            Type::Function { parameters, result } => {
                if arguments.len() != parameters.len() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "function value expects {} argument(s), found {}",
                            parameters.len(),
                            arguments.len()
                        ),
                        call_expr.span,
                        "wrong number of arguments",
                    );
                }
                for (index, argument) in arguments.iter().enumerate() {
                    if argument.argument_name().is_some() {
                        self.error(
                            codes::INVALID_ARGUMENT,
                            "named arguments are only allowed in structure construction".to_owned(),
                            argument.span,
                            "named argument not allowed",
                        );
                    }
                    let expected_param = parameters.get(index).cloned();
                    let expected_inner = expected_param.as_ref().map(|ty| match ty {
                        Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                        other => other.clone(),
                    });
                    let actual = self.check_expr(&argument.value, expected_inner.as_ref());
                    if let Some(expected_param) = expected_param {
                        let is_view =
                            matches!(expected_param, Type::Borrowed(_) | Type::Changing(_));
                        let expected_for_unify = match &expected_param {
                            Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                            other => other.clone(),
                        };
                        let mut unifier = Unifier::default();
                        let resolved_actual = if is_view {
                            self.strip_all(&actual)
                        } else {
                            self.strip_view_type(&actual)
                        };
                        unifier.unify(
                            &expected_for_unify,
                            &resolved_actual,
                            argument.value.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
                let mut result = *result;
                if let Some(expected) = expected {
                    let mut unifier = Unifier::default();
                    unifier.unify(
                        expected,
                        &result,
                        call_expr.span,
                        &mut self.program.diagnostics,
                    );
                    result = unifier.resolve(&result);
                }
                result
            }
            _ => {
                self.error(
                    codes::NOT_CALLABLE,
                    format!("expression of type `{callee_ty}` is not callable"),
                    callee.span,
                    "not callable",
                );
                Type::Error
            }
        }
    }

    fn try_check_static_call(
        &mut self,
        call_expr: &Expression,
        root: &Identifier,
        segments: &[Identifier],
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Option<Type> {
        // Builtin helpers callable without an import.
        if segments.is_empty() {
            match root.name.as_str() {
                "new_list" | "new_map" | "clone" | "share" | "option_or" | "result_or" => {
                    return Some(
                        self.check_builtin_call(call_expr, &root.name, arguments, expected),
                    );
                }
                _ => {}
            }
            if let Some(contract) = self.find_prelude_contract(&root.name) {
                if !contract.methods.is_empty() && false {
                    return None;
                }
            }
        }
        // Local structure constructor: `Type(...)`.
        if segments.is_empty() {
            if root.name == "Problem" {
                if let Some(structure) = self.find_structure("Problem") {
                    self.program.resolutions.insert(
                        root.id,
                        ResolvedName::Structure {
                            canonical: structure.canonical.clone(),
                        },
                    );
                    return Some(
                        self.check_structure_constructor(
                            call_expr, &structure, arguments, expected,
                        ),
                    );
                }
            }
            if let Some(structure) = self.find_structure(&self.interface.qualify(&root.name)) {
                if self.interface.structures.contains_key(&root.name) {
                    self.program.resolutions.insert(
                        root.id,
                        ResolvedName::Structure {
                            canonical: structure.canonical.clone(),
                        },
                    );
                    return Some(
                        self.check_structure_constructor(
                            call_expr, &structure, arguments, expected,
                        ),
                    );
                }
            }
            if let Some(function) = self.interface.functions.get(&root.name).cloned() {
                return Some(
                    self.check_function_call(call_expr, &function, arguments, expected, None),
                );
            }
            // Local choice case must be qualified, so an unqualified choice call is an error.
            if let Some(choice) = self.find_choice(&self.interface.qualify(&root.name)) {
                if self.interface.choices.contains_key(&root.name) {
                    self.error(
                        codes::UNKNOWN_CASE,
                        format!(
                            "choice `{}` must be constructed through a qualified case",
                            choice.name
                        ),
                        call_expr.span,
                        "qualify the case name",
                    );
                    return Some(Type::Error);
                }
            }
            // Module import with a single member name appears as `alias.member` (segments len 1).
        }
        if segments.len() == 1 {
            let alias = &root.name;
            let member = &segments[0];
            if let Some(import) = self.interface.imports.get(alias).cloned() {
                let Some(module) = self.catalog.get(&import.module).cloned() else {
                    self.error(
                        codes::UNKNOWN_MODULE,
                        format!("module `{}` is not loaded", import.module),
                        root.span,
                        "module not available",
                    );
                    return Some(Type::Error);
                };
                self.program.resolutions.insert(
                    root.id,
                    ResolvedName::Module {
                        module: import.module.clone(),
                    },
                );
                if let Some(function) = module.functions.get(&member.name).cloned() {
                    if !function.public {
                        self.error(
                            codes::PRIVATE_ACCESS,
                            format!("function `{alias}.{}` is private", member.name),
                            member.span,
                            "private function",
                        );
                    }
                    return Some(self.check_function_call(
                        call_expr,
                        &function,
                        arguments,
                        expected,
                        Some(&module),
                    ));
                }
                if let Some(structure) = module.structures.get(&member.name).cloned() {
                    if !structure.public {
                        self.error(
                            codes::PRIVATE_ACCESS,
                            format!("type `{alias}.{}` is private", member.name),
                            member.span,
                            "private type",
                        );
                    }
                    self.program.resolutions.insert(
                        member.id,
                        ResolvedName::Structure {
                            canonical: structure.canonical.clone(),
                        },
                    );
                    return Some(
                        self.check_structure_constructor(
                            call_expr, &structure, arguments, expected,
                        ),
                    );
                }
                if module.choices.contains_key(&member.name) {
                    // Calling a choice type directly is invalid unless it has a single case?
                    self.error(
                        codes::UNKNOWN_CASE,
                        format!(
                            "choice `{alias}.{}` must be constructed through a case",
                            member.name
                        ),
                        member.span,
                        "qualify the case name",
                    );
                    return Some(Type::Error);
                }
                if module.constants.contains_key(&member.name) {
                    self.error(
                        codes::NOT_CALLABLE,
                        format!("constant `{alias}.{}` is not callable", member.name),
                        call_expr.span,
                        "not callable",
                    );
                    return Some(Type::Error);
                }
                return None;
            }
        }
        // Local choice case constructor `Shape.circle(...)`.
        if segments.len() == 1 {
            let canonical = self.interface.qualify(&root.name);
            if let Some(choice) = self.find_choice(&canonical) {
                let case_name = &segments[0].name;
                let Some(case) = choice.case(case_name).cloned() else {
                    self.error(
                        codes::UNKNOWN_CASE,
                        format!("choice `{}` has no case `{case_name}`", choice.name),
                        segments[0].span,
                        "unknown case",
                    );
                    return Some(Type::Error);
                };
                self.program.resolutions.insert(
                    root.id,
                    ResolvedName::Choice {
                        canonical: choice.canonical.clone(),
                    },
                );
                self.program.resolutions.insert(
                    segments[0].id,
                    ResolvedName::ChoiceCase {
                        choice: choice.canonical.clone(),
                        case: case_name.clone(),
                    },
                );
                return Some(self.check_choice_case_constructor(
                    call_expr, &choice, &case, arguments, expected,
                ));
            }
        }
        // Imported choice case `alias.Choice.case(...)` has root alias and segments [Choice, case].
        if segments.len() == 2 {
            let alias = &root.name;
            if let Some(import) = self.interface.imports.get(alias).cloned() {
                if let Some(module) = self.catalog.get(&import.module).cloned() {
                    if let Some(choice) = module.choices.get(&segments[0].name).cloned() {
                        let case_name = &segments[1].name;
                        let Some(case) = choice.case(case_name).cloned() else {
                            self.error(
                                codes::UNKNOWN_CASE,
                                format!("choice `{}` has no case `{case_name}`", choice.name),
                                segments[1].span,
                                "unknown case",
                            );
                            return Some(Type::Error);
                        };
                        return Some(self.check_choice_case_constructor(
                            call_expr, &choice, &case, arguments, expected,
                        ));
                    }
                }
            }
        }
        // Explicit contract method call `Contract.method(receiver, args)`.
        if segments.len() == 1 {
            if let Some(contract) = self.find_contract(&self.interface.qualify(&root.name)) {
                let _ = contract;
            }
        }
        // Fall back to checking a local/imported variable with the same name only when it is not
        // a known static path.
        None
    }

    fn find_prelude_contract(&self, name: &str) -> Option<&ContractInfo> {
        self.prelude.contracts.get(name)
    }

    fn check_function_call(
        &mut self,
        call_expr: &Expression,
        function: &FunctionInfo,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
        _module: Option<&ModuleInterface>,
    ) -> Type {
        if function.external && self.unsafe_depth == 0 {
            self.error(
                codes::INVALID_OPERATOR,
                format!(
                    "external function `{}` requires an `unsafe` block",
                    function.name
                ),
                call_expr.span,
                "requires `unsafe`",
            );
        }
        let mut unifier = Unifier::default();
        let mut substitutions: Vec<(String, Type)> = Vec::new();
        for generic in &function.generics {
            let variable = self.fresh();
            substitutions.push((generic.name.clone(), variable));
        }
        let type_arguments: Vec<Type> = substitutions.iter().map(|(_, ty)| ty.clone()).collect();
        if arguments.len() != function.parameters.len() {
            self.error(
                codes::WRONG_ARGUMENT_COUNT,
                format!(
                    "function `{}` expects {} argument(s), found {}",
                    function.name,
                    function.parameters.len(),
                    arguments.len()
                ),
                call_expr.span,
                "wrong number of arguments",
            );
        }
        for (index, argument) in arguments.iter().enumerate() {
            if argument.argument_name().is_some() {
                self.error(
                    codes::INVALID_ARGUMENT,
                    "named arguments are only valid for structure construction".to_owned(),
                    argument.span,
                    "named argument not allowed",
                );
            }
            let Some(parameter) = function.parameters.get(index) else {
                self.check_expr(&argument.value, None);
                continue;
            };
            let parameter_ty = unifier.resolve(&parameter.ty.substitute(&substitutions));
            let (expected_inner, is_view) = match &parameter_ty {
                Type::Borrowed(inner) | Type::Changing(inner) => ((**inner).clone(), true),
                other => (other.clone(), false),
            };
            if is_view
                && matches!(parameter_ty, Type::Changing(_))
                && !self.expr_is_mutable_place(&argument.value)
            {
                self.error(
                    codes::MUTATE_IMMUTABLE,
                    "a `changing` argument requires a mutable place".to_owned(),
                    argument.value.span,
                    "immutable place",
                );
            }
            let actual = self.check_expr(&argument.value, Some(&expected_inner));
            let actual = unifier.resolve(&actual);
            let actual_for_unify = if is_view {
                self.strip_all(&actual)
            } else {
                self.strip_view_type(&actual)
            };
            unifier.unify(
                &expected_inner,
                &actual_for_unify,
                argument.value.span,
                &mut self.program.diagnostics,
            );
        }
        let mut result = unifier.resolve(&function.result.substitute(&substitutions));
        if let Some(expected) = expected {
            unifier.unify(
                expected,
                &result,
                call_expr.span,
                &mut self.program.diagnostics,
            );
            result = unifier.resolve(&result);
        }
        // Check bounds against resolved type arguments.
        for (index, generic) in function.generics.iter().enumerate() {
            let argument_ty = unifier.resolve(&type_arguments[index]);
            if argument_ty.has_variable() {
                continue;
            }
            for bound in &generic.bounds {
                let canonical = self.resolve_bound_name(bound);
                if let Some(canonical) = canonical {
                    if !self.implements_contract(&argument_ty, &canonical) {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("type `{argument_ty}` does not implement bound `{bound}`"),
                            call_expr.span,
                            "bound not satisfied",
                        );
                    }
                }
            }
        }
        if result.has_variable() {
            self.error(
                codes::UNRESOLVED_TYPE_VARIABLE,
                format!(
                    "cannot infer all type arguments for call to `{}`",
                    function.name
                ),
                call_expr.span,
                "add a type annotation or argument context",
            );
        }
        self.program.calls.insert(
            call_expr.id,
            ResolvedCall::Function {
                canonical: function.canonical.clone(),
                type_arguments: type_arguments
                    .iter()
                    .map(|ty| unifier.resolve(ty))
                    .collect(),
            },
        );
        result
    }

    fn resolve_bound_name(&self, bound: &str) -> Option<String> {
        let last = bound.split('.').next_back().unwrap_or(bound);
        if self.prelude.contracts.contains_key(last) {
            Some(last.to_owned())
        } else {
            self.interface
                .contracts
                .values()
                .find(|contract| contract.name == bound || contract.canonical == bound)
                .map(|contract| contract.canonical.clone())
        }
    }

    fn check_structure_constructor(
        &mut self,
        call_expr: &Expression,
        structure: &StructureInfo,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Type {
        let mut unifier = Unifier::default();
        let substitutions: Vec<(String, Type)> = structure
            .generics
            .iter()
            .map(|generic| (generic.name.clone(), self.fresh()))
            .collect();
        if let Some(expected) = expected {
            let expected = self.strip_view_type(expected);
            if let Type::Named { name, arguments } = expected {
                if name == structure.canonical && arguments.len() == structure.generics.len() {
                    for ((_, variable), argument) in substitutions.iter().zip(arguments.iter()) {
                        if let Type::Variable(_) = variable {
                            // Unified below.
                        }
                        unifier.unify(
                            variable,
                            argument,
                            call_expr.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
            }
        }
        let mut supplied = BTreeSet::new();
        for argument in arguments {
            let Some(name) = argument.argument_name() else {
                self.error(
                    codes::INVALID_ARGUMENT,
                    "structure construction requires named arguments".to_owned(),
                    argument.span,
                    "expected `field = value`",
                );
                self.check_expr(&argument.value, None);
                continue;
            };
            if !supplied.insert(name.name.clone()) {
                self.error(
                    codes::INVALID_ARGUMENT,
                    format!("field `{}` is supplied more than once", name.name),
                    name.span,
                    "duplicate field",
                );
            }
            let Some(field) = structure
                .fields
                .iter()
                .find(|field| field.name == name.name)
            else {
                self.error(
                    codes::UNKNOWN_FIELD,
                    format!(
                        "structure `{}` has no field `{}`",
                        structure.name, name.name
                    ),
                    name.span,
                    "unknown field",
                );
                self.check_expr(&argument.value, None);
                continue;
            };
            let field_ty = unifier.resolve(&field.ty.substitute(&substitutions));
            let actual = self.check_expr(&argument.value, Some(&field_ty));
            unifier.unify(
                &field_ty,
                &actual,
                argument.value.span,
                &mut self.program.diagnostics,
            );
        }
        for field in &structure.fields {
            if !supplied.contains(&field.name) {
                self.error(
                    codes::WRONG_ARGUMENT_COUNT,
                    format!(
                        "missing field `{}` in construction of `{}`",
                        field.name, structure.name
                    ),
                    call_expr.span,
                    "missing named field",
                );
            }
        }
        let type_arguments: Vec<Type> = substitutions
            .iter()
            .map(|(_, ty)| unifier.resolve(ty))
            .collect();
        let result = Type::Named {
            name: structure.canonical.clone(),
            arguments: type_arguments.clone(),
        };
        if let Some(expected) = expected {
            unifier.unify(
                expected,
                &result,
                call_expr.span,
                &mut self.program.diagnostics,
            );
        }
        if type_arguments.iter().any(Type::has_variable) {
            self.error(
                codes::UNRESOLVED_TYPE_VARIABLE,
                format!(
                    "cannot infer type arguments for structure `{}`",
                    structure.name
                ),
                call_expr.span,
                "add a type annotation",
            );
        }
        for (generic, argument_ty) in structure.generics.iter().zip(type_arguments.iter()) {
            if argument_ty.has_variable() {
                continue;
            }
            for bound in &generic.bounds {
                let canonical = self.resolve_bound_name(bound);
                if let Some(canonical) = canonical {
                    if !self.implements_contract(argument_ty, &canonical) {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("type `{argument_ty}` does not implement bound `{bound}`"),
                            call_expr.span,
                            "bound not satisfied",
                        );
                    }
                }
            }
        }
        self.program.calls.insert(
            call_expr.id,
            ResolvedCall::Structure {
                canonical: structure.canonical.clone(),
                type_arguments,
            },
        );
        result
    }

    fn check_choice_case_constructor(
        &mut self,
        call_expr: &Expression,
        choice: &ChoiceInfo,
        case: &CaseInfo,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Type {
        let mut unifier = Unifier::default();
        let substitutions: Vec<(String, Type)> = choice
            .generics
            .iter()
            .map(|generic| (generic.name.clone(), self.fresh()))
            .collect();
        if let Some(expected) = expected {
            let expected = self.strip_view_type(expected);
            if let Type::Named { name, arguments } = expected {
                if name == choice.canonical && arguments.len() == choice.generics.len() {
                    for ((_, variable), argument) in substitutions.iter().zip(arguments.iter()) {
                        unifier.unify(
                            variable,
                            argument,
                            call_expr.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
            }
        }
        if arguments.len() != case.fields.len() {
            self.error(
                codes::WRONG_ARGUMENT_COUNT,
                format!(
                    "case `{}.{}` expects {} field(s), found {}",
                    choice.name,
                    case.name,
                    case.fields.len(),
                    arguments.len()
                ),
                call_expr.span,
                "wrong number of payload arguments",
            );
        }
        for (index, argument) in arguments.iter().enumerate() {
            if argument.argument_name().is_some() {
                self.error(
                    codes::INVALID_ARGUMENT,
                    "choice case arguments are positional".to_owned(),
                    argument.span,
                    "named argument not allowed",
                );
            }
            let Some(field) = case.fields.get(index) else {
                self.check_expr(&argument.value, None);
                continue;
            };
            let field_ty = unifier.resolve(&field.ty.substitute(&substitutions));
            let actual = self.check_expr(&argument.value, Some(&field_ty));
            unifier.unify(
                &field_ty,
                &actual,
                argument.value.span,
                &mut self.program.diagnostics,
            );
        }
        let type_arguments: Vec<Type> = substitutions
            .iter()
            .map(|(_, ty)| unifier.resolve(ty))
            .collect();
        let result = Type::Named {
            name: choice.canonical.clone(),
            arguments: type_arguments.clone(),
        };
        if let Some(expected) = expected {
            unifier.unify(
                expected,
                &result,
                call_expr.span,
                &mut self.program.diagnostics,
            );
        }
        if type_arguments.iter().any(Type::has_variable) {
            self.error(
                codes::UNRESOLVED_TYPE_VARIABLE,
                format!("cannot infer type arguments for choice `{}`", choice.name),
                call_expr.span,
                "add a type annotation",
            );
        }
        for (generic, argument_ty) in choice.generics.iter().zip(type_arguments.iter()) {
            if argument_ty.has_variable() {
                continue;
            }
            for bound in &generic.bounds {
                let canonical = self.resolve_bound_name(bound);
                if let Some(canonical) = canonical {
                    if !self.implements_contract(argument_ty, &canonical) {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("type `{argument_ty}` does not implement bound `{bound}`"),
                            call_expr.span,
                            "bound not satisfied",
                        );
                    }
                }
            }
        }
        self.program.calls.insert(
            call_expr.id,
            ResolvedCall::ChoiceCase {
                choice: choice.canonical.clone(),
                case: case.name.clone(),
                type_arguments,
            },
        );
        result
    }

    fn check_builtin_call(
        &mut self,
        call_expr: &Expression,
        name: &str,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Type {
        let expected_base = expected.map(|ty| self.strip_view_type(ty));
        let result = match name {
            "new_list" => {
                if arguments.len() > 1 {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        "`new_list` accepts at most one initial-capacity argument".to_owned(),
                        call_expr.span,
                        "unexpected arguments",
                    );
                }
                if let Some(argument) = arguments.first() {
                    let capacity_ty = self.check_expr(&argument.value, Some(&Type::NaturalNumber));
                    self.expect_type(
                        &Type::NaturalNumber,
                        &capacity_ty,
                        argument.value.span,
                        "list initial capacity",
                    );
                }
                match expected_base {
                    Some(Type::List(inner)) => Type::List(inner),
                    _ => {
                        self.error(
                            codes::UNRESOLVED_TYPE_VARIABLE,
                            "`new_list` requires an expected `list of T` type".to_owned(),
                            call_expr.span,
                            "add a type annotation",
                        );
                        Type::Error
                    }
                }
            }
            "new_map" => {
                if !arguments.is_empty() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        "`new_map()` takes no arguments".to_owned(),
                        call_expr.span,
                        "unexpected arguments",
                    );
                }
                match expected_base {
                    Some(Type::Map(key, value)) => {
                        if !self.implements_contract(&key, "Hashable") {
                            self.error(
                                codes::BOUND_NOT_SATISFIED,
                                format!("map key type `{key}` does not implement `Hashable`"),
                                call_expr.span,
                                "key is not Hashable",
                            );
                        }
                        Type::Map(key, value)
                    }
                    _ => {
                        self.error(
                            codes::UNRESOLVED_TYPE_VARIABLE,
                            "`new_map()` requires an expected `map from K to V` type".to_owned(),
                            call_expr.span,
                            "add a type annotation",
                        );
                        Type::Error
                    }
                }
            }
            "clone" => {
                if arguments.len() != 1 {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        "`clone` takes exactly one argument".to_owned(),
                        call_expr.span,
                        "wrong number of arguments",
                    );
                    Type::Error
                } else {
                    let actual = self.check_expr(&arguments[0].value, None);
                    let base = self.strip_view_type(&actual);
                    if !self.implements_contract(&base, "Cloneable") {
                        self.error(
                            codes::BOUND_NOT_SATISFIED,
                            format!("type `{base}` does not implement `Cloneable`"),
                            arguments[0].value.span,
                            "not Cloneable",
                        );
                    }
                    base
                }
            }
            "share" => {
                if arguments.len() != 1 {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        "`share` takes exactly one argument".to_owned(),
                        call_expr.span,
                        "wrong number of arguments",
                    );
                    Type::Error
                } else {
                    let actual = self.check_expr(&arguments[0].value, None);
                    let base = self.strip_view_type(&actual);
                    if !self.type_is_shareable(&base) {
                        self.error(
                            codes::NOT_SENDABLE,
                            format!("type `{base}` is not Shareable and cannot be shared"),
                            arguments[0].value.span,
                            "not Shareable",
                        );
                    }
                    Type::Shared(Box::new(base))
                }
            }
            "option_or" => {
                let value_ty = arguments
                    .first()
                    .map(|argument| self.check_expr(&argument.value, None))
                    .unwrap_or(Type::Error);
                let default_ty = arguments
                    .get(1)
                    .map(|argument| self.check_expr(&argument.value, None))
                    .unwrap_or(Type::Error);
                let inner = match self.strip_view_type(&value_ty) {
                    Type::Option(inner) => *inner,
                    _ => {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("`option_or` expects an option value, found `{value_ty}`"),
                            call_expr.span,
                            "expected `option of T`",
                        );
                        Type::Error
                    }
                };
                let mut unifier = Unifier::default();
                unifier.unify(
                    &inner,
                    &default_ty,
                    call_expr.span,
                    &mut self.program.diagnostics,
                );
                inner
            }
            "result_or" => {
                let value_ty = arguments
                    .first()
                    .map(|argument| self.check_expr(&argument.value, None))
                    .unwrap_or(Type::Error);
                let default_ty = arguments
                    .get(1)
                    .map(|argument| self.check_expr(&argument.value, None))
                    .unwrap_or(Type::Error);
                let inner = match self.strip_view_type(&value_ty) {
                    Type::Result(inner, _) => *inner,
                    _ => {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("`result_or` expects a result value, found `{value_ty}`"),
                            call_expr.span,
                            "expected `result of T or E`",
                        );
                        Type::Error
                    }
                };
                let mut unifier = Unifier::default();
                unifier.unify(
                    &inner,
                    &default_ty,
                    call_expr.span,
                    &mut self.program.diagnostics,
                );
                inner
            }
            _ => Type::Error,
        };
        self.program.calls.insert(
            call_expr.id,
            ResolvedCall::Builtin {
                name: name.to_owned(),
            },
        );
        result
    }

    fn check_method_call(
        &mut self,
        call_expr: &Expression,
        receiver: &Expression,
        field: &Identifier,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Type {
        let receiver_ty = self.check_expr(receiver, None);
        let base = self.strip_all(&receiver_ty);
        let method = &field.name;
        self.program.resolutions.insert(
            field.id,
            ResolvedName::Field {
                name: method.clone(),
            },
        );
        let mut result = None;
        match &base {
            Type::List(element) => {
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        ("length", vec![], Type::NaturalNumber, false),
                        ("capacity", vec![], Type::NaturalNumber, false),
                        ("is_empty", vec![], Type::Truth, false),
                        (
                            "push",
                            vec![element.clone().as_ref().clone()],
                            Type::Nothing,
                            true,
                        ),
                        ("pop", vec![], Type::Option(element.clone()), true),
                        (
                            "get",
                            vec![Type::WholeNumber],
                            Type::Option(Box::new(Type::Borrowed(element.clone()))),
                            false,
                        ),
                        (
                            "insert_at",
                            vec![Type::WholeNumber, element.clone().as_ref().clone()],
                            Type::Nothing,
                            true,
                        ),
                        (
                            "remove_at",
                            vec![Type::WholeNumber],
                            element.clone().as_ref().clone(),
                            true,
                        ),
                        ("clear", vec![], Type::Nothing, true),
                        ("clone", vec![], base.clone(), false),
                    ],
                );
            }
            Type::Array(element, _) => {
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        ("length", vec![], Type::NaturalNumber, false),
                        (
                            "get",
                            vec![Type::WholeNumber],
                            Type::Option(Box::new(Type::Borrowed(element.clone()))),
                            false,
                        ),
                    ],
                );
            }
            Type::Map(key, value) => {
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        ("length", vec![], Type::NaturalNumber, false),
                        ("is_empty", vec![], Type::Truth, false),
                        (
                            "insert",
                            vec![key.clone().as_ref().clone(), value.clone().as_ref().clone()],
                            Type::Option(value.clone()),
                            true,
                        ),
                        (
                            "get",
                            vec![key.clone().as_ref().clone()],
                            Type::Option(Box::new(Type::Borrowed(value.clone()))),
                            false,
                        ),
                        (
                            "contains",
                            vec![key.clone().as_ref().clone()],
                            Type::Truth,
                            false,
                        ),
                        (
                            "remove",
                            vec![key.clone().as_ref().clone()],
                            Type::Option(value.clone()),
                            true,
                        ),
                        ("clear", vec![], Type::Nothing, true),
                        ("clone", vec![], base.clone(), false),
                    ],
                );
            }
            Type::ChannelSender(element) => {
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        (
                            "send",
                            vec![element.clone().as_ref().clone()],
                            Type::Truth,
                            false,
                        ),
                        ("clone", vec![], base.clone(), false),
                    ],
                );
            }
            Type::ChannelReceiver(element) => {
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[("receive", vec![], Type::Option(element.clone()), true)],
                );
            }
            Type::Named { name, .. } if name == "networking.TcpStream" => {
                let problem = Type::named("Problem", vec![]);
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        (
                            "send_all",
                            vec![Type::Text],
                            Type::Result(Box::new(Type::Nothing), Box::new(problem.clone())),
                            true,
                        ),
                        (
                            "read_to_end",
                            vec![],
                            Type::Result(Box::new(Type::Text), Box::new(problem.clone())),
                            true,
                        ),
                        ("close", vec![], Type::Nothing, false),
                    ],
                );
            }
            Type::Named { name, .. } if name == "networking.TcpListener" => {
                let problem = Type::named("Problem", vec![]);
                result = self.check_builtin_method(
                    call_expr,
                    method,
                    &base,
                    receiver,
                    arguments,
                    expected,
                    &[
                        (
                            "accept",
                            vec![],
                            Type::Result(
                                Box::new(Type::named("networking.TcpStream", vec![])),
                                Box::new(problem.clone()),
                            ),
                            true,
                        ),
                        ("local_port", vec![], Type::NaturalNumber, false),
                        ("close", vec![], Type::Nothing, false),
                    ],
                );
            }
            Type::Parameter(parameter_name) => {
                if let Some(result_ty) = self.check_generic_bound_method(
                    call_expr,
                    parameter_name,
                    method,
                    &base,
                    arguments,
                    expected,
                ) {
                    result = Some(result_ty);
                }
            }
            _ => {}
        }
        if let Some(result) = result {
            self.program.calls.insert(
                call_expr.id,
                ResolvedCall::Method {
                    name: method.clone(),
                    receiver: base,
                },
            );
            return result;
        }
        // User contract implementations.
        if let Some(implementation) = self.find_method_implementation(&base, method) {
            let method_info = implementation
                .methods
                .iter()
                .find(|candidate| candidate.name == *method)
                .cloned()
                .expect("method exists");
            if method_info.receiver == ReceiverKind::Changing
                && !self.expr_is_mutable_place(receiver)
            {
                self.error(
                    codes::MUTATE_IMMUTABLE,
                    format!("method `{method}` requires a mutable receiver"),
                    receiver.span,
                    "immutable receiver",
                );
            }
            let mut unifier = Unifier::default();
            if arguments.len() != method_info.parameters.len() {
                self.error(
                    codes::WRONG_ARGUMENT_COUNT,
                    format!(
                        "method `{method}` expects {} argument(s), found {}",
                        method_info.parameters.len(),
                        arguments.len()
                    ),
                    call_expr.span,
                    "wrong number of arguments",
                );
            }
            for (index, argument) in arguments.iter().enumerate() {
                if argument.argument_name().is_some() {
                    self.error(
                        codes::INVALID_ARGUMENT,
                        "named arguments are only valid for structure construction".to_owned(),
                        argument.span,
                        "named argument not allowed",
                    );
                }
                let Some(parameter) = method_info.parameters.get(index) else {
                    self.check_expr(&argument.value, None);
                    continue;
                };
                let parameter_ty = unifier.resolve(&parameter.ty);
                let expected_inner = match &parameter_ty {
                    Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                    other => other.clone(),
                };
                let actual = self.check_expr(&argument.value, Some(&expected_inner));
                unifier.unify(
                    &expected_inner,
                    &actual,
                    argument.value.span,
                    &mut self.program.diagnostics,
                );
            }
            let result_ty = unifier.resolve(&method_info.result);
            if let Some(expected) = expected {
                unifier.unify(
                    expected,
                    &result_ty,
                    call_expr.span,
                    &mut self.program.diagnostics,
                );
            }
            self.program.calls.insert(
                call_expr.id,
                ResolvedCall::Method {
                    name: method.clone(),
                    receiver: base,
                },
            );
            return result_ty;
        }
        self.error(
            codes::UNKNOWN_METHOD,
            format!("type `{receiver_ty}` has no method `{method}`"),
            field.span,
            "unknown method",
        );
        Type::Error
    }

    fn check_generic_bound_method(
        &mut self,
        call_expr: &Expression,
        parameter_name: &str,
        method: &str,
        base: &Type,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
    ) -> Option<Type> {
        let bounds = self
            .generics
            .iter()
            .find(|(name, _)| name == parameter_name)
            .map(|(_, bounds)| bounds.clone())?;
        for bound in bounds {
            let canonical = self.resolve_bound_name(&bound)?;
            let contract = self.find_contract(&canonical)?;
            if let Some(method_info) = contract
                .methods
                .iter()
                .find(|candidate| candidate.name == method)
            {
                let substitutions = vec![("Self".to_owned(), base.clone())];
                let parameters: Vec<Type> = method_info
                    .parameters
                    .iter()
                    .map(|parameter| parameter.ty.substitute(&substitutions))
                    .collect();
                let result = method_info.result.substitute(&substitutions);
                if arguments.len() != parameters.len() {
                    self.error(
                        codes::WRONG_ARGUMENT_COUNT,
                        format!(
                            "method `{method}` expects {} argument(s), found {}",
                            parameters.len(),
                            arguments.len()
                        ),
                        call_expr.span,
                        "wrong number of arguments",
                    );
                }
                for (index, argument) in arguments.iter().enumerate() {
                    let expected_inner = parameters.get(index).map(|ty| match ty {
                        Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                        other => other.clone(),
                    });
                    let actual = self.check_expr(&argument.value, expected_inner.as_ref());
                    if let Some(expected_inner) = expected_inner {
                        let mut unifier = Unifier::default();
                        unifier.unify(
                            &expected_inner,
                            &actual,
                            argument.value.span,
                            &mut self.program.diagnostics,
                        );
                    }
                }
                if let Some(expected) = expected {
                    let mut unifier = Unifier::default();
                    unifier.unify(
                        expected,
                        &result,
                        call_expr.span,
                        &mut self.program.diagnostics,
                    );
                }
                return Some(result);
            }
        }
        None
    }

    fn find_method_implementation(
        &self,
        receiver: &Type,
        method: &str,
    ) -> Option<sushi_hir::ImplementationInfo> {
        let mut implementations = self.interface.implementations.clone();
        for import in self.interface.imports.values() {
            if let Some(module) = self.catalog.get(&import.module) {
                implementations.extend(module.implementations.clone());
            }
        }
        implementations.into_iter().find(|implementation| {
            self.strip_all(&implementation.target) == *receiver
                && implementation
                    .methods
                    .iter()
                    .any(|candidate| candidate.name == method)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn check_builtin_method(
        &mut self,
        call_expr: &Expression,
        method: &str,
        _base: &Type,
        receiver: &Expression,
        arguments: &[ast::Argument],
        expected: Option<&Type>,
        signatures: &[(&str, Vec<Type>, Type, bool)],
    ) -> Option<Type> {
        let (_, parameters, result, requires_mutable) =
            signatures.iter().find(|(name, _, _, _)| *name == method)?;
        if *requires_mutable && !self.expr_is_mutable_place(receiver) {
            self.error(
                codes::MUTATE_IMMUTABLE,
                format!("method `{method}` requires a mutable receiver"),
                receiver.span,
                "immutable receiver",
            );
        }
        if arguments.len() != parameters.len() {
            self.error(
                codes::WRONG_ARGUMENT_COUNT,
                format!(
                    "method `{method}` expects {} argument(s), found {}",
                    parameters.len(),
                    arguments.len()
                ),
                call_expr.span,
                "wrong number of arguments",
            );
        }
        for (index, argument) in arguments.iter().enumerate() {
            if argument.argument_name().is_some() {
                self.error(
                    codes::INVALID_ARGUMENT,
                    "named arguments are only valid for structure construction".to_owned(),
                    argument.span,
                    "named argument not allowed",
                );
            }
            let expected_param = parameters.get(index);
            let expected_inner = expected_param.map(|ty| match ty {
                Type::Borrowed(inner) | Type::Changing(inner) => (**inner).clone(),
                other => other.clone(),
            });
            let actual = self.check_expr(&argument.value, expected_inner.as_ref());
            if let Some(expected_inner) = expected_inner {
                let mut unifier = Unifier::default();
                unifier.unify(
                    &expected_inner,
                    &actual,
                    argument.value.span,
                    &mut self.program.diagnostics,
                );
            }
        }
        let mut result = result.clone();
        if let Some(expected) = expected {
            let mut unifier = Unifier::default();
            unifier.unify(
                expected,
                &result,
                call_expr.span,
                &mut self.program.diagnostics,
            );
            result = unifier.resolve(&result);
        }
        Some(result)
    }

    fn expr_is_mutable_place(&self, expression: &Expression) -> bool {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => self
                .local(&identifier.name)
                .is_some_and(|local| local.mutable),
            ExpressionKind::This => self.local("this").is_some_and(|local| local.mutable),
            ExpressionKind::Field { receiver, .. } => self.expr_is_mutable_place(receiver),
            ExpressionKind::Index { receiver, .. } => self.expr_is_mutable_place(receiver),
            ExpressionKind::Parenthesized(inner) => self.expr_is_mutable_place(inner),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Pat {
    Wild,
    Bool(bool),
    Int { negative: bool, value: u64 },
    Decimal { negative: bool, bits: u64 },
    Text(String),
    Variant { tag: u32, fields: Vec<Pat> },
    Boxed(Box<Pat>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum PatHead {
    Variant(u32),
    Bool(bool),
    Int(bool, u64),
    Decimal(bool, u64),
    Text(String),
    Box,
}
