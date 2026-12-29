//! Canonical debug printer for the untyped AST.
//!
//! This printer emits parseable Sushi source from an AST produced by
//! [`crate::parse`]. It is a diagnostic and testing tool, not the user-facing
//! formatter: it re-indents canonically with four spaces, prints expressions
//! and patterns from their AST nodes with explicit parentheses where the AST
//! contains them, and drops comments that are not documentation comments.
//!
//! The printer is used for round-trip tests: parsing printed source must
//! succeed without diagnostics, and printing the re-parsed AST must produce
//! identical text.

use std::fmt::Write as _;

use crate::ast::{
    AttemptStatement, Block, CaseDeclaration, ChoiceDeclaration, ClosureBody, ClosureExpression,
    ConstantDeclaration, ContractDeclaration, ContractType, Declaration, DeclarationKind,
    ExternalDeclaration, FieldDeclaration, FunctionDeclaration, GenericParameters,
    ImplementationDeclaration, ImportDeclaration, InspectStatement, Literal, MethodDefinition,
    MethodParameter, MethodSignature, Module, Parameter, Pattern, PatternKind, PatternLiteral,
    Place, PlaceKind, QualifiedName, ReceiverParameter, RepeatClause, RepeatStatement, Statement,
    StatementKind, StructureDeclaration, Type, TypeKind, TypeParameter, WhenStatement,
};

/// Prints `module` as canonical, parseable Sushi source.
///
/// The `source` parameter is retained for API compatibility with earlier
/// milestones; the printer now derives all text from the AST and does not
/// slice the original source.
#[must_use]
pub fn debug_print(module: &Module, _source: &str) -> String {
    let mut printer = DebugPrinter {
        output: String::new(),
    };
    for (index, declaration) in module.declarations.iter().enumerate() {
        if index > 0 {
            printer.output.push('\n');
        }
        printer.declaration(declaration);
    }
    printer.output
}

struct DebugPrinter {
    output: String,
}

impl DebugPrinter {
    fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.output.push_str("    ");
        }
    }

    fn line_start(&mut self, level: usize) {
        self.indent(level);
    }

    fn declaration(&mut self, declaration: &Declaration) {
        for doc in &declaration.docs {
            self.output.push_str("##");
            self.output.push_str(&doc.text);
            self.output.push('\n');
        }
        if let Some(visibility) = declaration.visibility {
            self.output.push_str(visibility.as_str());
            self.output.push(' ');
        }
        match &declaration.kind {
            DeclarationKind::Function(function) => self.function(function),
            DeclarationKind::Structure(structure) => self.structure(structure),
            DeclarationKind::Choice(choice) => self.choice(choice),
            DeclarationKind::Contract(contract) => self.contract(contract),
            DeclarationKind::Implementation(implementation) => {
                self.implementation(implementation);
            }
            DeclarationKind::Constant(constant) => self.constant(constant),
            DeclarationKind::Import(import) => self.import(import),
            DeclarationKind::External(external) => self.external(external),
        }
    }

    fn function(&mut self, function: &FunctionDeclaration) {
        self.output.push_str("define ");
        self.output.push_str(&function.name.name);
        if let Some(generics) = &function.generic_parameters {
            self.generic_parameters(generics);
        }
        self.parameter_clause(&function.parameters, 0);
        self.output.push_str(" giving ");
        self.ty(&function.result, 0);
        self.output.push('\n');
        self.block(&function.body, 1);
        self.line_start(0);
        self.output.push_str("end\n");
    }

    fn structure(&mut self, structure: &StructureDeclaration) {
        self.output.push_str("define structure ");
        self.output.push_str(&structure.name.name);
        if let Some(generics) = &structure.generic_parameters {
            self.generic_parameters(generics);
        }
        self.output.push('\n');
        for field in &structure.fields {
            self.field(field);
        }
        self.line_start(0);
        self.output.push_str("end\n");
    }

    fn field(&mut self, field: &FieldDeclaration) {
        self.line_start(1);
        self.output.push_str(&field.name.name);
        self.output.push_str(" is ");
        self.ty(&field.ty, 1);
        self.output.push('\n');
    }

    fn choice(&mut self, choice: &ChoiceDeclaration) {
        self.output.push_str("define choice ");
        self.output.push_str(&choice.name.name);
        if let Some(generics) = &choice.generic_parameters {
            self.generic_parameters(generics);
        }
        self.output.push('\n');
        for case in &choice.cases {
            self.case_declaration(case);
        }
        self.line_start(0);
        self.output.push_str("end\n");
    }

    fn case_declaration(&mut self, case: &CaseDeclaration) {
        self.line_start(1);
        self.output.push_str("case ");
        self.output.push_str(&case.name.name);
        if !case.fields.is_empty() {
            self.output.push_str(" with ");
            for (index, field) in case.fields.iter().enumerate() {
                if index > 0 {
                    self.output.push_str(" and ");
                }
                self.output.push_str(&field.name.name);
                self.output.push_str(" as ");
                self.ty(&field.ty, 1);
            }
        }
        self.output.push('\n');
    }

    fn contract(&mut self, contract: &ContractDeclaration) {
        self.output.push_str("define contract ");
        self.output.push_str(&contract.name.name);
        if let Some(generics) = &contract.generic_parameters {
            self.generic_parameters(generics);
        }
        if !contract.supercontracts.is_empty() {
            self.output.push_str(" following ");
            self.qualified_name_list(&contract.supercontracts);
        }
        self.output.push('\n');
        for method in &contract.methods {
            self.method_signature(method);
        }
        self.line_start(0);
        self.output.push_str("end\n");
    }

    fn method_signature(&mut self, method: &MethodSignature) {
        self.line_start(1);
        self.output.push_str("define ");
        self.output.push_str(&method.name.name);
        self.method_parameter_clause(&method.parameters, 1);
        self.output.push_str(" giving ");
        self.ty(&method.result, 1);
        self.output.push('\n');
    }

    fn implementation(&mut self, implementation: &ImplementationDeclaration) {
        self.output.push_str("implement ");
        self.contract_type(&implementation.contract);
        self.output.push_str(" for ");
        self.ty(&implementation.target, 0);
        self.output.push('\n');
        for method in &implementation.methods {
            self.method_definition(method);
        }
        self.line_start(0);
        self.output.push_str("end\n");
    }

    fn method_definition(&mut self, method: &MethodDefinition) {
        self.line_start(1);
        self.output.push_str("define ");
        self.output.push_str(&method.name.name);
        self.method_parameter_clause(&method.parameters, 1);
        self.output.push_str(" giving ");
        self.ty(&method.result, 1);
        self.output.push('\n');
        self.block(&method.body, 2);
        self.line_start(1);
        self.output.push_str("end\n");
    }

    fn constant(&mut self, constant: &ConstantDeclaration) {
        self.output.push_str("constant ");
        self.output.push_str(&constant.name.name);
        if let Some(ty) = &constant.ty {
            self.output.push_str(" as ");
            self.ty(ty, 0);
        }
        self.output.push_str(" = ");
        self.expression(&constant.value, 0);
        self.output.push('\n');
    }

    fn import(&mut self, import: &ImportDeclaration) {
        self.output.push_str("use module ");
        self.output.push_str(&import.module.name);
        if let Some(path) = &import.from_path {
            self.output.push_str(" from ");
            self.output.push_str(&quote_text(&path.value));
        }
        if let Some(alias) = &import.alias {
            self.output.push_str(" as ");
            self.output.push_str(&alias.name);
        }
        self.output.push('\n');
    }

    fn external(&mut self, external: &ExternalDeclaration) {
        self.output.push_str("external ");
        self.output.push_str(&quote_text(&external.symbol.value));
        self.output.push_str(" function ");
        self.output.push_str(&external.name.name);
        self.parameter_clause(&external.parameters, 0);
        self.output.push_str(" giving ");
        self.ty(&external.result, 0);
        self.output.push('\n');
    }

    fn contract_type(&mut self, contract: &ContractType) {
        self.qualified_name(&contract.name);
        if !contract.arguments.is_empty() {
            self.output.push_str(" of ");
            for (index, argument) in contract.arguments.iter().enumerate() {
                if index > 0 {
                    self.output.push_str(", ");
                }
                self.ty(argument, 0);
            }
        }
    }

    fn generic_parameters(&mut self, generics: &GenericParameters) {
        self.output.push_str(" of ");
        for (index, parameter) in generics.parameters.iter().enumerate() {
            if index > 0 {
                self.output.push_str(", ");
            }
            self.type_parameter(parameter);
        }
    }

    fn type_parameter(&mut self, parameter: &TypeParameter) {
        self.output.push_str(&parameter.name.name);
        if !parameter.bounds.is_empty() {
            self.output.push_str(" following ");
            self.qualified_name_list(&parameter.bounds);
        }
    }

    fn qualified_name_list(&mut self, names: &[QualifiedName]) {
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                self.output.push_str(" and ");
            }
            self.qualified_name(name);
        }
    }

    fn qualified_name(&mut self, name: &QualifiedName) {
        for (index, segment) in name.segments.iter().enumerate() {
            if index > 0 {
                self.output.push('.');
            }
            self.output.push_str(&segment.name);
        }
    }

    fn parameter_clause(&mut self, parameters: &[Parameter], indent: usize) {
        if parameters.is_empty() {
            return;
        }
        self.output.push_str(" with ");
        for (index, parameter) in parameters.iter().enumerate() {
            if index > 0 {
                self.output.push_str(" and ");
            }
            self.parameter(parameter, indent);
        }
    }

    fn parameter(&mut self, parameter: &Parameter, indent: usize) {
        self.output.push_str(&parameter.name.name);
        self.output.push_str(" as ");
        self.ty(&parameter.ty, indent);
    }

    fn method_parameter_clause(&mut self, parameters: &[MethodParameter], indent: usize) {
        if parameters.is_empty() {
            return;
        }
        self.output.push_str(" with ");
        for (index, parameter) in parameters.iter().enumerate() {
            if index > 0 {
                self.output.push_str(" and ");
            }
            match parameter {
                MethodParameter::Value(parameter) => self.parameter(parameter, indent),
                MethodParameter::Receiver(receiver) => self.receiver(receiver),
            }
        }
    }

    fn receiver(&mut self, receiver: &ReceiverParameter) {
        self.output.push_str(receiver.mode.as_str());
        self.output.push_str(" this");
    }

    fn ty(&mut self, ty: &Type, indent: usize) {
        match &ty.kind {
            TypeKind::Borrowed(inner) => self.prefixed_type("borrowed", inner, indent),
            TypeKind::Changing(inner) => self.prefixed_type("changing", inner, indent),
            TypeKind::Shared(inner) => self.prefixed_type("shared", inner, indent),
            TypeKind::WholeNumber => self.output.push_str("whole number"),
            TypeKind::NaturalNumber => self.output.push_str("natural number"),
            TypeKind::SmallWholeNumber => self.output.push_str("small whole number"),
            TypeKind::Byte => self.output.push_str("byte"),
            TypeKind::Decimal => self.output.push_str("decimal"),
            TypeKind::Truth => self.output.push_str("truth"),
            TypeKind::Text => self.output.push_str("text"),
            TypeKind::Nothing => self.output.push_str("nothing"),
            TypeKind::Option(inner) => self.single_argument_type("option", inner, indent),
            TypeKind::List(inner) => self.single_argument_type("list", inner, indent),
            TypeKind::Boxed(inner) => self.single_argument_type("box", inner, indent),
            TypeKind::Result { success, failure } => {
                self.output.push_str("result of ");
                self.ty(success, indent);
                self.output.push_str(" or ");
                self.ty(failure, indent);
            }
            TypeKind::Map { key, value } => {
                self.output.push_str("map from ");
                self.ty(key, indent);
                self.output.push_str(" to ");
                self.ty(value, indent);
            }
            TypeKind::Array { element, length } => {
                self.output.push_str("array of ");
                self.ty(element, indent);
                self.output.push_str(" with ");
                self.expression(length, indent);
            }
            TypeKind::Function { parameters, result } => {
                self.output.push_str("function from (");
                for (index, parameter) in parameters.iter().enumerate() {
                    if index > 0 {
                        self.output.push_str(", ");
                    }
                    self.ty(parameter, indent);
                }
                self.output.push_str(") to ");
                self.ty(result, indent);
            }
            TypeKind::RawPointer(inner) => {
                self.output.push_str("raw pointer to ");
                self.ty(inner, indent);
            }
            TypeKind::SelfType => self.output.push_str("Self"),
            TypeKind::Named { name, arguments } => {
                self.qualified_name(name);
                if !arguments.is_empty() {
                    self.output.push_str(" of ");
                    for (index, argument) in arguments.iter().enumerate() {
                        if index > 0 {
                            self.output.push_str(", ");
                        }
                        self.ty(argument, indent);
                    }
                }
            }
        }
    }

    fn prefixed_type(&mut self, keyword: &str, inner: &Type, indent: usize) {
        self.output.push_str(keyword);
        self.output.push(' ');
        self.ty(inner, indent);
    }

    fn single_argument_type(&mut self, keyword: &str, inner: &Type, indent: usize) {
        self.output.push_str(keyword);
        self.output.push_str(" of ");
        self.ty(inner, indent);
    }

    fn expression(&mut self, expression: &crate::ast::Expression, indent: usize) {
        use crate::ast::ExpressionKind;
        match &expression.kind {
            ExpressionKind::Missing => {}
            ExpressionKind::Literal(literal) => self.literal(literal),
            ExpressionKind::This => self.output.push_str("this"),
            ExpressionKind::Identifier(identifier) => self.output.push_str(&identifier.name),
            ExpressionKind::Parenthesized(inner) => {
                self.output.push('(');
                self.expression(inner, indent);
                self.output.push(')');
            }
            ExpressionKind::Collection(entries) => {
                self.output.push('[');
                for (index, entry) in entries.iter().enumerate() {
                    if index > 0 {
                        self.output.push_str(", ");
                    }
                    self.expression(&entry.element, indent);
                    if let Some(value) = &entry.value {
                        self.output.push_str(" : ");
                        self.expression(value, indent);
                    }
                }
                self.output.push(']');
            }
            ExpressionKind::Closure(closure) => self.closure(closure, indent),
            ExpressionKind::Some(inner) => self.unary_call("some", inner, indent),
            ExpressionKind::Success(inner) => self.unary_call("success", inner, indent),
            ExpressionKind::Failure(inner) => self.unary_call("failure", inner, indent),
            ExpressionKind::Boxed(inner) => self.unary_call("box", inner, indent),
            ExpressionKind::Unboxed(inner) => self.unary_call("unbox", inner, indent),
            ExpressionKind::AddressOf(place) => {
                self.output.push_str("address of ");
                self.place(place);
            }
            ExpressionKind::Load { value, ty } => {
                self.output.push_str("load ");
                self.expression(value, indent);
                self.output.push_str(" as ");
                self.ty(ty, indent);
            }
            ExpressionKind::NullPointer { ty } => {
                self.output.push_str("null pointer to ");
                self.ty(ty, indent);
            }
            ExpressionKind::Convert { value, ty } => {
                self.output.push_str("convert ");
                self.expression(value, indent);
                self.output.push_str(" to ");
                self.ty(ty, indent);
            }
            ExpressionKind::Call { callee, arguments } => {
                self.expression(callee, indent);
                self.output.push('(');
                for (index, argument) in arguments.iter().enumerate() {
                    if index > 0 {
                        self.output.push_str(", ");
                    }
                    if let Some(name) = &argument.name {
                        self.output.push_str(&name.name);
                        self.output.push_str(" = ");
                    }
                    self.expression(&argument.value, indent);
                }
                self.output.push(')');
            }
            ExpressionKind::Field { receiver, field } => {
                self.expression(receiver, indent);
                self.output.push('.');
                self.output.push_str(&field.name);
            }
            ExpressionKind::Index { receiver, index } => {
                self.expression(receiver, indent);
                self.output.push('[');
                self.expression(index, indent);
                self.output.push(']');
            }
            ExpressionKind::Unary { operator, operand } => {
                self.output.push_str(operator.as_str());
                self.output.push(' ');
                self.expression(operand, indent);
            }
            ExpressionKind::Binary {
                operator,
                left,
                right,
            } => {
                self.expression(left, indent);
                self.output.push(' ');
                self.output.push_str(operator.as_str());
                self.output.push(' ');
                self.expression(right, indent);
            }
        }
    }

    fn unary_call(&mut self, keyword: &str, inner: &crate::ast::Expression, indent: usize) {
        self.output.push_str(keyword);
        self.output.push('(');
        self.expression(inner, indent);
        self.output.push(')');
    }

    fn closure(&mut self, closure: &ClosureExpression, indent: usize) {
        self.output.push_str("taking");
        for (index, parameter) in closure.parameters.iter().enumerate() {
            if index == 0 {
                self.output.push(' ');
            } else {
                self.output.push_str(" and ");
            }
            self.output.push_str(&parameter.name.name);
            if let Some(ty) = &parameter.ty {
                self.output.push_str(" as ");
                self.ty(ty, indent);
            }
        }
        match &closure.body {
            ClosureBody::Expression(value) => {
                self.output.push_str(" giving ");
                self.expression(value, indent);
            }
            ClosureBody::Block(block) => {
                self.output.push('\n');
                self.block(block, indent + 1);
                self.line_start(indent);
                self.output.push_str("end");
            }
        }
    }

    fn place(&mut self, place: &Place) {
        match &place.kind {
            PlaceKind::Missing => {}
            PlaceKind::This => self.output.push_str("this"),
            PlaceKind::Identifier(identifier) => self.output.push_str(&identifier.name),
            PlaceKind::Field { base, field } => {
                self.place(base);
                self.output.push('.');
                self.output.push_str(&field.name);
            }
            PlaceKind::Index { base, index } => {
                self.place(base);
                self.output.push('[');
                self.expression(index, 0);
                self.output.push(']');
            }
        }
    }

    fn literal(&mut self, literal: &Literal) {
        match literal {
            Literal::Integer(value) => {
                let _ = write!(self.output, "{value}");
            }
            Literal::Decimal(value) => self.output.push_str(&format_decimal(value.to_f64())),
            Literal::Text(value) => self.output.push_str(&quote_text(value)),
            Literal::Truth(value) => self.output.push_str(if *value { "true" } else { "false" }),
            Literal::Nothing => self.output.push_str("nothing"),
            Literal::None => self.output.push_str("none"),
        }
    }

    fn pattern(&mut self, pattern: &Pattern) {
        match &pattern.kind {
            PatternKind::Missing => {}
            PatternKind::Box(inner) => self.wrapped_pattern("box", inner),
            PatternKind::Some(inner) => self.wrapped_pattern("some", inner),
            PatternKind::None => self.output.push_str("none"),
            PatternKind::Success(inner) => self.wrapped_pattern("success", inner),
            PatternKind::Failure(inner) => self.wrapped_pattern("failure", inner),
            PatternKind::Constructor { name, arguments } => {
                self.qualified_name(name);
                if !arguments.is_empty() {
                    self.output.push('(');
                    for (index, argument) in arguments.iter().enumerate() {
                        if index > 0 {
                            self.output.push_str(", ");
                        }
                        self.pattern(argument);
                    }
                    self.output.push(')');
                }
            }
            PatternKind::Literal(literal) => match literal {
                PatternLiteral::Integer { negative, value } => {
                    if *negative {
                        self.output.push_str("minus ");
                    }
                    let _ = write!(self.output, "{value}");
                }
                PatternLiteral::Decimal { negative, value } => {
                    if *negative {
                        self.output.push_str("minus ");
                    }
                    self.output.push_str(&format_decimal(value.to_f64()));
                }
                PatternLiteral::Text(value) => self.output.push_str(&quote_text(value)),
                PatternLiteral::Truth(value) => {
                    self.output.push_str(if *value { "true" } else { "false" });
                }
            },
            PatternKind::Identifier(identifier) => self.output.push_str(&identifier.name),
        }
    }

    fn wrapped_pattern(&mut self, keyword: &str, inner: &Pattern) {
        self.output.push_str(keyword);
        self.output.push('(');
        self.pattern(inner);
        self.output.push(')');
    }

    fn block(&mut self, block: &Block, indent: usize) {
        for statement in &block.statements {
            self.statement(statement, indent);
        }
    }

    fn statement(&mut self, statement: &Statement, indent: usize) {
        self.line_start(indent);
        match &statement.kind {
            StatementKind::Remember(remember) => {
                self.output.push_str("remember ");
                self.output.push_str(&remember.name.name);
                if let Some(ty) = &remember.ty {
                    self.output.push_str(" as ");
                    self.ty(ty, indent);
                }
                self.output.push_str(" = ");
                self.expression(&remember.value, indent);
                self.output.push('\n');
            }
            StatementKind::Set(set) => {
                self.output.push_str("set ");
                self.place(&set.target);
                self.output.push_str(" to ");
                self.expression(&set.value, indent);
                self.output.push('\n');
            }
            StatementKind::Show(expression) => {
                self.output.push_str("show ");
                self.expression(expression, indent);
                self.output.push('\n');
            }
            StatementKind::GiveBack(expression) => {
                self.output.push_str("give back");
                if let Some(expression) = expression {
                    self.output.push(' ');
                    self.expression(expression, indent);
                }
                self.output.push('\n');
            }
            StatementKind::When(when) => self.when(when, indent),
            StatementKind::Repeat(repeat) => self.repeat(repeat, indent),
            StatementKind::Inspect(inspect) => self.inspect(inspect, indent),
            StatementKind::Attempt(attempt) => self.attempt(attempt, indent),
            StatementKind::WithinScratch(block) => {
                self.output.push_str("within scratch region\n");
                self.block(block, indent + 1);
                self.line_start(indent);
                self.output.push_str("end\n");
            }
            StatementKind::Unsafe(block) => {
                self.output.push_str("unsafe\n");
                self.block(block, indent + 1);
                self.line_start(indent);
                self.output.push_str("end\n");
            }
            StatementKind::StopRepeating => self.output.push_str("stop repeating\n"),
            StatementKind::ContinueRepeating => self.output.push_str("continue repeating\n"),
            StatementKind::Store(store) => {
                self.output.push_str("store ");
                self.expression(&store.value, indent);
                self.output.push_str(" into ");
                self.expression(&store.pointer, indent);
                self.output.push_str(" as ");
                self.ty(&store.ty, indent);
                self.output.push('\n');
            }
            StatementKind::Expression(expression) => {
                self.expression(expression, indent);
                self.output.push('\n');
            }
        }
    }

    fn when(&mut self, when: &WhenStatement, indent: usize) {
        for (index, branch) in when.branches.iter().enumerate() {
            if index > 0 {
                self.line_start(indent);
                self.output.push_str("otherwise when ");
            } else {
                self.output.push_str("when ");
            }
            self.expression(&branch.condition, indent);
            self.output.push('\n');
            self.block(&branch.block, indent + 1);
        }
        if let Some(otherwise) = &when.otherwise {
            self.line_start(indent);
            self.output.push_str("otherwise\n");
            self.block(otherwise, indent + 1);
        }
        self.line_start(indent);
        self.output.push_str("end\n");
    }

    fn repeat(&mut self, repeat: &RepeatStatement, indent: usize) {
        match &repeat.clause {
            RepeatClause::Range { variable, from, to } => {
                self.output.push_str("repeat for each ");
                self.output.push_str(&variable.name);
                self.output.push_str(" from ");
                self.expression(from, indent);
                self.output.push_str(" to ");
                self.expression(to, indent);
                self.output.push('\n');
            }
            RepeatClause::ForEach {
                changing,
                variable,
                moving,
                collection,
            } => {
                self.output.push_str("repeat for each ");
                if *changing {
                    self.output.push_str("changing ");
                }
                self.output.push_str(&variable.name);
                self.output.push_str(" in ");
                if *moving {
                    self.output.push_str("moving ");
                }
                self.expression(collection, indent);
                self.output.push('\n');
            }
            RepeatClause::ForEachMap {
                key,
                changing_value,
                value,
                moving,
                collection,
            } => {
                self.output.push_str("repeat for each key ");
                self.output.push_str(&key.name);
                self.output.push_str(" and ");
                if *changing_value {
                    self.output.push_str("changing ");
                }
                self.output.push_str("value ");
                self.output.push_str(&value.name);
                self.output.push_str(" in ");
                if *moving {
                    self.output.push_str("moving ");
                }
                self.expression(collection, indent);
                self.output.push('\n');
            }
            RepeatClause::While { condition } => {
                self.output.push_str("repeat while ");
                self.expression(condition, indent);
                self.output.push('\n');
            }
        }
        self.block(&repeat.body, indent + 1);
        self.line_start(indent);
        self.output.push_str("end\n");
    }

    fn inspect(&mut self, inspect: &InspectStatement, indent: usize) {
        self.output.push_str("inspect ");
        if inspect.moving {
            self.output.push_str("moving ");
        }
        self.expression(&inspect.value, indent);
        self.output.push('\n');
        for case in &inspect.cases {
            self.line_start(indent);
            self.output.push_str("case ");
            self.pattern(&case.pattern);
            if let Some(guard) = &case.guard {
                self.output.push_str(" guarded by ");
                self.expression(guard, indent);
            }
            self.output.push('\n');
            self.block(&case.block, indent + 1);
        }
        if let Some(otherwise) = &inspect.otherwise {
            self.line_start(indent);
            self.output.push_str("otherwise\n");
            self.block(otherwise, indent + 1);
        }
        self.line_start(indent);
        self.output.push_str("end\n");
    }

    fn attempt(&mut self, attempt: &AttemptStatement, indent: usize) {
        self.output.push_str("attempt ");
        self.expression(&attempt.value, indent);
        if let Some(binding) = &attempt.binding {
            self.output.push_str(" as ");
            self.output.push_str(&binding.name);
        }
        self.output.push('\n');
        self.line_start(indent);
        self.output.push_str("otherwise ");
        self.output.push_str(&attempt.handler.name);
        self.output.push('\n');
        self.block(&attempt.otherwise, indent + 1);
        self.line_start(indent);
        self.output.push_str("end\n");
    }
}

fn format_decimal(value: f64) -> String {
    let mut text = format!("{value:?}");
    if let Some(index) = text.find(['e', 'E']) {
        if !text[..index].contains('.') {
            text.insert_str(index, ".0");
        }
    } else if !text.contains('.') {
        text.push_str(".0");
    }
    text
}

fn quote_text(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\0' => quoted.push_str("\\0"),
            other if other.is_control() => {
                let _ = write!(quoted, "\\u{{{:X}}}", u32::from(other));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}
