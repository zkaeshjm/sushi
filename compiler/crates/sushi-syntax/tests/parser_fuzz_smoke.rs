use std::collections::BTreeSet;

use sushi_diagnostics::Severity;
use sushi_source::{FileId, SourceError, SourceMap, Span};
use sushi_syntax::ast::{
    Block, CaseDeclaration, CaseField, ChoiceDeclaration, ConstantDeclaration, ContractDeclaration,
    ContractType, Declaration, DeclarationKind, DeferredExpression, ExternalDeclaration,
    FieldDeclaration, FunctionDeclaration, GenericParameters, Identifier,
    ImplementationDeclaration, ImportDeclaration, MethodDefinition, MethodParameter,
    MethodSignature, Module, Parameter, QualifiedName, ReceiverParameter, StructureDeclaration,
    TextLiteral, Type, TypeKind, TypeParameter,
};
use sushi_syntax::{ParseOutput, parse, parse_file};

const FILE: FileId = FileId::from_raw(0);

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        let bound_u64 = u64::try_from(bound).unwrap_or(u64::MAX);
        usize::try_from(self.next_u64() % bound_u64).unwrap_or(0)
    }
}

struct Collector<'a> {
    source: &'a str,
    file: FileId,
    len: u32,
    ids: BTreeSet<u32>,
}

impl<'a> Collector<'a> {
    fn new(source: &'a str, file: FileId) -> Self {
        Self {
            source,
            file,
            len: u32::try_from(source.len()).expect("fuzz inputs are small"),
            ids: BTreeSet::new(),
        }
    }

    fn check_span(&self, span: Span) {
        assert_eq!(span.file(), self.file, "span belongs to the parsed file");
        assert!(span.start() <= span.end(), "span start <= end: {span:?}");
        assert!(span.end() <= self.len, "span in bounds: {span:?}");
        assert!(
            self.source.is_char_boundary(span.start() as usize)
                && self.source.is_char_boundary(span.end() as usize),
            "span on char boundaries: {span:?}"
        );
    }

    fn check_id(&mut self, id: u32, span: Span) {
        self.check_span(span);
        assert!(
            self.ids.insert(id),
            "node id {id} must be unique within one parse"
        );
    }

    fn identifier(&mut self, identifier: &Identifier) {
        self.check_id(identifier.id.raw(), identifier.span);
        assert!(!identifier.name.is_empty());
    }

    fn qualified_name(&mut self, name: &QualifiedName) {
        self.check_id(name.id.raw(), name.span);
        assert!(!name.segments.is_empty(), "qualified names have segments");
        for segment in &name.segments {
            self.identifier(segment);
        }
    }

    fn text_literal(&mut self, literal: &TextLiteral) {
        self.check_id(literal.id.raw(), literal.span);
    }

    fn generic_parameters(&mut self, generics: &GenericParameters) {
        self.check_id(generics.id.raw(), generics.span);
        assert!(!generics.parameters.is_empty());
        for parameter in &generics.parameters {
            self.type_parameter(parameter);
        }
    }

    fn type_parameter(&mut self, parameter: &TypeParameter) {
        self.check_id(parameter.id.raw(), parameter.span);
        self.identifier(&parameter.name);
        for bound in &parameter.bounds {
            self.qualified_name(bound);
        }
    }

    fn parameter(&mut self, parameter: &Parameter) {
        self.check_id(parameter.id.raw(), parameter.span);
        self.identifier(&parameter.name);
        self.ty(&parameter.ty);
    }

    fn receiver(&mut self, receiver: &ReceiverParameter) {
        self.check_id(receiver.id.raw(), receiver.span);
    }

    fn method_parameter(&mut self, parameter: &MethodParameter) {
        match parameter {
            MethodParameter::Value(parameter) => self.parameter(parameter),
            MethodParameter::Receiver(receiver) => self.receiver(receiver),
        }
    }

    fn method_signature(&mut self, method: &MethodSignature) {
        self.check_id(method.id.raw(), method.span);
        self.identifier(&method.name);
        for parameter in &method.parameters {
            self.method_parameter(parameter);
        }
        self.ty(&method.result);
    }

    fn method_definition(&mut self, method: &MethodDefinition) {
        self.check_id(method.id.raw(), method.span);
        self.identifier(&method.name);
        for parameter in &method.parameters {
            self.method_parameter(parameter);
        }
        self.ty(&method.result);
        self.block(&method.body);
    }

    fn contract_type(&mut self, contract: &ContractType) {
        self.check_id(contract.id.raw(), contract.span);
        self.qualified_name(&contract.name);
        for argument in &contract.arguments {
            self.ty(argument);
        }
    }

    fn function(&mut self, function: &FunctionDeclaration) {
        self.identifier(&function.name);
        if let Some(generics) = &function.generic_parameters {
            self.generic_parameters(generics);
        }
        for parameter in &function.parameters {
            self.parameter(parameter);
        }
        self.ty(&function.result);
        self.block(&function.body);
    }

    fn field(&mut self, field: &FieldDeclaration) {
        self.check_id(field.id.raw(), field.span);
        self.identifier(&field.name);
        self.ty(&field.ty);
    }

    fn case(&mut self, case: &CaseDeclaration) {
        self.check_id(case.id.raw(), case.span);
        self.identifier(&case.name);
        for field in &case.fields {
            self.case_field(field);
        }
    }

    fn case_field(&mut self, field: &CaseField) {
        self.check_id(field.id.raw(), field.span);
        self.identifier(&field.name);
        self.ty(&field.ty);
    }

    fn structure(&mut self, structure: &StructureDeclaration) {
        self.identifier(&structure.name);
        if let Some(generics) = &structure.generic_parameters {
            self.generic_parameters(generics);
        }
        for field in &structure.fields {
            self.field(field);
        }
    }

    fn choice(&mut self, choice: &ChoiceDeclaration) {
        self.identifier(&choice.name);
        if let Some(generics) = &choice.generic_parameters {
            self.generic_parameters(generics);
        }
        for case in &choice.cases {
            self.case(case);
        }
    }

    fn contract(&mut self, contract: &ContractDeclaration) {
        self.identifier(&contract.name);
        if let Some(generics) = &contract.generic_parameters {
            self.generic_parameters(generics);
        }
        for supercontract in &contract.supercontracts {
            self.qualified_name(supercontract);
        }
        for method in &contract.methods {
            self.method_signature(method);
        }
    }

    fn implementation(&mut self, implementation: &ImplementationDeclaration) {
        self.contract_type(&implementation.contract);
        self.ty(&implementation.target);
        for method in &implementation.methods {
            self.method_definition(method);
        }
    }

    fn constant(&mut self, constant: &ConstantDeclaration) {
        self.identifier(&constant.name);
        if let Some(ty) = &constant.ty {
            self.ty(ty);
        }
        self.deferred_expression(&constant.value);
    }

    fn import(&mut self, import: &ImportDeclaration) {
        self.identifier(&import.module);
        if let Some(path) = &import.from_path {
            self.text_literal(path);
        }
        if let Some(alias) = &import.alias {
            self.identifier(alias);
        }
    }

    fn external(&mut self, external: &ExternalDeclaration) {
        self.text_literal(&external.symbol);
        self.identifier(&external.name);
        for parameter in &external.parameters {
            self.parameter(parameter);
        }
        self.ty(&external.result);
    }

    fn deferred_expression(&mut self, expression: &DeferredExpression) {
        self.check_id(expression.id.raw(), expression.span);
    }

    fn block(&mut self, block: &Block) {
        self.check_id(block.id.raw(), block.span);
        self.check_span(block.content_span);
        if let Some(end) = block.end_span {
            self.check_span(end);
        }
    }

    fn ty(&mut self, ty: &Type) {
        self.check_id(ty.id.raw(), ty.span);
        match &ty.kind {
            TypeKind::Borrowed(inner)
            | TypeKind::Changing(inner)
            | TypeKind::Shared(inner)
            | TypeKind::Option(inner)
            | TypeKind::List(inner)
            | TypeKind::Boxed(inner)
            | TypeKind::RawPointer(inner) => self.ty(inner),
            TypeKind::Result { success, failure } => {
                self.ty(success);
                self.ty(failure);
            }
            TypeKind::Map { key, value } => {
                self.ty(key);
                self.ty(value);
            }
            TypeKind::Array { element, length } => {
                self.ty(element);
                self.deferred_expression(length);
            }
            TypeKind::Function { parameters, result } => {
                for parameter in parameters {
                    self.ty(parameter);
                }
                self.ty(result);
            }
            TypeKind::Named { name, arguments } => {
                self.qualified_name(name);
                for argument in arguments {
                    self.ty(argument);
                }
            }
            TypeKind::WholeNumber
            | TypeKind::NaturalNumber
            | TypeKind::SmallWholeNumber
            | TypeKind::Byte
            | TypeKind::Decimal
            | TypeKind::Truth
            | TypeKind::Text
            | TypeKind::Nothing
            | TypeKind::SelfType => {}
        }
    }

    fn declaration(&mut self, declaration: &Declaration) {
        self.check_id(declaration.id.raw(), declaration.span);
        for doc in &declaration.docs {
            self.check_span(doc.span);
        }
        match &declaration.kind {
            DeclarationKind::Function(function) => self.function(function),
            DeclarationKind::Structure(structure) => self.structure(structure),
            DeclarationKind::Choice(choice) => self.choice(choice),
            DeclarationKind::Contract(contract) => self.contract(contract),
            DeclarationKind::Implementation(implementation) => self.implementation(implementation),
            DeclarationKind::Constant(constant) => self.constant(constant),
            DeclarationKind::Import(import) => self.import(import),
            DeclarationKind::External(external) => self.external(external),
        }
    }

    fn module(&mut self, module: &Module) {
        self.check_id(module.id.raw(), module.span);
        assert_eq!(module.span, Span::new(self.file, 0, self.len));
        for declaration in &module.declarations {
            self.declaration(declaration);
        }
    }
}

fn check_invariants(source: &str, file: FileId, output: &ParseOutput) {
    let mut collector = Collector::new(source, file);
    collector.module(&output.module);
    assert_eq!(output.module.id.raw(), 0, "the module is node 0");
    assert!(!collector.ids.is_empty());

    let mut previous_start = 0_u32;
    for diagnostic in output.diagnostics.iter() {
        assert_eq!(diagnostic.severity, Severity::Error);
        collector.check_span(diagnostic.primary.span);
        for secondary in &diagnostic.secondary {
            collector.check_span(secondary.span);
        }
        assert!(
            diagnostic.primary.span.start() >= previous_start,
            "diagnostics are ordered by primary span start"
        );
        previous_start = diagnostic.primary.span.start();
    }
}

fn parse_and_check(source: &str, file: FileId, case: &str) -> ParseOutput {
    let output = parse(source, file);
    check_invariants(source, file, &output);
    let again = parse(source, file);
    assert_eq!(output, again, "{case} must be deterministic");
    output
}

#[test]
fn fuzz_smoke_random_unicode_text_is_total_and_deterministic() {
    let alphabet: Vec<char> = "abcXYZ_019 \t\r\n#*\"\\u{}eE+-.,:=()[]@$;?éλ世🍣\0\u{feff}\u{a0}"
        .chars()
        .collect();
    let mut rng = Rng::new(0x9A25_EED5);
    for case in 0..1_500 {
        let length = rng.below(80);
        let mut source = String::new();
        for _ in 0..length {
            let index = rng.below(alphabet.len());
            source.push(alphabet[index]);
        }
        parse_and_check(&source, FILE, &format!("unicode case {case}"));
    }
}

#[test]
fn fuzz_smoke_every_ascii_character_is_total() {
    for byte in 0_u8..=127 {
        let source = char::from(byte).to_string();
        parse_and_check(&source, FILE, &format!("ascii byte {byte}"));
    }
}

#[test]
fn fuzz_smoke_declaration_token_soup_preserves_invariants() {
    let snippets = [
        "public ",
        "private ",
        "define ",
        "structure ",
        "choice ",
        "contract ",
        "implement ",
        "for ",
        "constant ",
        "use ",
        "module ",
        "from ",
        "external ",
        "function ",
        "with ",
        "giving ",
        "following ",
        "and ",
        "or ",
        "of ",
        "is ",
        "case ",
        "end ",
        "when ",
        "otherwise ",
        "repeat ",
        "inspect ",
        "attempt ",
        "within ",
        "unsafe ",
        "taking ",
        "this ",
        "changing ",
        "owning ",
        "borrowed ",
        "shared ",
        "whole ",
        "natural ",
        "small ",
        "number ",
        "byte ",
        "decimal ",
        "truth ",
        "text ",
        "nothing ",
        "option ",
        "list ",
        "map ",
        "array ",
        "box ",
        "raw ",
        "pointer ",
        "to ",
        "result ",
        "x ",
        "Foo ",
        "A ",
        "1 ",
        "\"ok\" ",
        "(",
        ")",
        "[",
        "]",
        ",",
        ".",
        ":",
        "=",
        "\n",
        " ",
        "é",
        "@",
        ";",
    ];
    let mut rng = Rng::new(0xDEC1_5A11);
    for case in 0..1_500 {
        let count = rng.below(40);
        let mut source = String::new();
        for _ in 0..count {
            let index = rng.below(snippets.len());
            source.push_str(snippets[index]);
        }
        parse_and_check(&source, FILE, &format!("token soup case {case}"));
    }
}

#[test]
fn fuzz_smoke_arbitrary_utf8_bytes_through_source_map() {
    let mut rng = Rng::new(0xB17E_5A11);
    let mut accepted = 0_usize;
    let mut rejected = 0_usize;
    for case in 0..2_000 {
        let length = rng.below(64);
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            let byte = u8::try_from(rng.next_u64() & 0xFF).unwrap_or(0);
            bytes.push(byte);
        }
        let mut map = SourceMap::new();
        match map.add_file("fuzz.sushi", &bytes) {
            Ok(file) => {
                accepted += 1;
                let text = map.text(file).expect("registered file has text").to_owned();
                let via_map = parse_file(&map, file).expect("registered file parses");
                check_invariants(&text, file, &via_map);
                let direct = parse(&text, file);
                assert_eq!(via_map, direct, "byte case {case} must match direct parse");
            }
            Err(error) => {
                rejected += 1;
                assert!(
                    matches!(error, SourceError::InvalidUtf8 { .. }),
                    "unexpected add_file error: {error:?}"
                );
            }
        }
    }
    assert!(accepted > 0, "fuzz corpus should include valid UTF-8");
    assert!(rejected > 0, "fuzz corpus should include invalid UTF-8");
}
