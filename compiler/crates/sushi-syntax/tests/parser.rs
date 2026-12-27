use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::{DiagnosticBag, HumanRenderer, Severity, codes};
use sushi_source::{FileId, SourceMap, Span};
use sushi_syntax::{
    BinaryOperator, Block, ClosureBody, DeclarationKind, Expression, ExpressionKind, Keyword,
    Literal, ParseOutput, PatternKind, PatternLiteral, PlaceKind, ReceiverMode, RepeatClause,
    Statement, StatementKind, TypeKind, UnaryOperator, Visibility, parse, parse_file,
};

const FILE: FileId = FileId::from_raw(0);

macro_rules! expect_kind {
    ($statement:expr, $variant:ident) => {
        match &($statement).kind {
            StatementKind::$variant(inner) => inner,
            other => panic!("expected {}, found {other:?}", stringify!($variant)),
        }
    };
}

fn function_body(output: &ParseOutput, index: usize) -> &Block {
    let DeclarationKind::Function(function) = &output.module.declarations[index].kind else {
        panic!("expected a function declaration");
    };
    &function.body
}

fn statement_expression<'a>(statement: &'a Statement, source: &'a str) -> &'a str {
    let span = match &statement.kind {
        StatementKind::Show(expression) | StatementKind::Expression(expression) => expression.span,
        _ => panic!("statement is not an expression statement"),
    };
    slice(source, span)
}

fn remember_value(output: &ParseOutput, index: usize) -> &Expression {
    let body = function_body(output, 0);
    let remember = expect_kind!(&body.statements[index], Remember);
    &remember.value
}

fn binary(expression: &Expression) -> (BinaryOperator, &Expression, &Expression) {
    match &expression.kind {
        ExpressionKind::Binary {
            operator,
            left,
            right,
        } => (*operator, left, right),
        other => panic!("expected binary expression, found {other:?}"),
    }
}

fn identifier_name(expression: &Expression) -> &str {
    match &expression.kind {
        ExpressionKind::Identifier(identifier) => &identifier.name,
        other => panic!("expected identifier, found {other:?}"),
    }
}

fn integer_value(expression: &Expression) -> u64 {
    match &expression.kind {
        ExpressionKind::Literal(Literal::Integer(value)) => *value,
        other => panic!("expected integer literal, found {other:?}"),
    }
}

fn parse_direct(source: &str) -> ParseOutput {
    parse(source, FILE)
}

fn parse_ok(source: &str) -> ParseOutput {
    let output = parse_direct(source);
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics:\n{}",
        render(&output.diagnostics, source)
    );
    output
}

fn render(diagnostics: &DiagnosticBag, source: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources
        .add_file("<test>", source)
        .expect("test source is valid UTF-8");
    assert_eq!(file, FILE);
    HumanRenderer::new(&sources).render_all(diagnostics.iter())
}

fn diag_summary(output: &ParseOutput) -> Vec<(&'static str, u32, u32)> {
    output
        .diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code.as_str(),
                diagnostic.primary.span.start(),
                diagnostic.primary.span.end(),
            )
        })
        .collect()
}

fn slice(source: &str, span: Span) -> &str {
    &source[span.start() as usize..span.end() as usize]
}

#[test]
fn empty_and_whitespace_sources_parse_to_empty_modules() {
    for source in ["", "   \n\t\r\n", "# comment\n#* block *#\n## doc only\n"] {
        let output = parse_ok(source);
        assert!(output.module.declarations.is_empty());
        assert_eq!(output.module.span, Span::new(FILE, 0, source.len() as u32));
    }
}

#[test]
fn all_example_files_parse_with_zero_diagnostics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let mut files = Vec::new();
    collect_sushi_files(&root, &mut files);
    files.sort();
    assert_eq!(files.len(), 36, "expected 36 example source files");

    for path in files {
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let output = parse_direct(&source);
        assert!(
            output.diagnostics.is_empty(),
            "{}: unexpected diagnostics:\n{}",
            path.display(),
            render(&output.diagnostics, &source)
        );
        assert!(
            !output.module.declarations.is_empty(),
            "{}: expected at least one declaration",
            path.display()
        );
        assert_eq!(
            output.module.span,
            Span::new(FILE, 0, source.len() as u32),
            "{}",
            path.display()
        );
    }
}

fn collect_sushi_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.expect("directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_sushi_files(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "sushi")
        {
            files.push(path);
        }
    }
}

#[test]
fn parse_file_returns_none_for_unknown_file() {
    let sources = SourceMap::new();
    assert!(parse_file(&sources, FileId::from_raw(7)).is_none());
}

#[test]
fn function_declaration_captures_signature_and_body_regions() {
    let source = "public define identity of T following Named and Aged with value as borrowed T giving T\n    give back value\nend\n";
    let output = parse_ok(source);
    assert_eq!(output.module.declarations.len(), 1);
    let declaration = &output.module.declarations[0];
    assert_eq!(declaration.visibility, Some(Visibility::Public));
    assert_eq!(
        slice(source, declaration.span),
        source.trim_end_matches('\n')
    );

    let DeclarationKind::Function(function) = &declaration.kind else {
        panic!("expected function, got {:?}", declaration.kind);
    };
    assert_eq!(function.name.name, "identity");
    let generics = function.generic_parameters.as_ref().expect("generics");
    assert_eq!(generics.parameters.len(), 1);
    assert_eq!(generics.parameters[0].name.name, "T");
    assert_eq!(generics.parameters[0].bounds.len(), 2);
    assert_eq!(generics.parameters[0].bounds[0].segments.len(), 1);
    assert_eq!(generics.parameters[0].bounds[0].segments[0].name, "Named");
    assert_eq!(generics.parameters[0].bounds[1].segments[0].name, "Aged");
    assert_eq!(function.parameters.len(), 1);
    assert_eq!(function.parameters[0].name.name, "value");
    assert!(matches!(
        function.parameters[0].ty.kind,
        TypeKind::Borrowed(_)
    ));
    assert!(matches!(
        function.result.kind,
        TypeKind::Named { ref name, .. } if name.segments[0].name == "T"
    ));
    assert_eq!(function.body.statements.len(), 1);
    assert_eq!(
        slice(source, function.body.span).trim_end(),
        "give back value\nend"
    );
    assert_eq!(slice(source, function.body.end_span.unwrap()), "end");
    assert!(function.body.span.start() <= function.body.end_span.unwrap().start());
}

#[test]
fn all_type_forms_parse_with_expected_boundaries() {
    let source = "\
define showcase with
    a as whole number and
    b as natural number and
    c as small whole number and
    d as byte and
    e as decimal and
    f as truth and
    g as text and
    h as nothing and
    i as option of list of text and
    j as result of whole number or text and
    k as map from text to list of byte and
    l as array of whole number with 4 and
    m as box of Shape and
    n as function from (whole number, text) to truth and
    o as function from () to nothing and
    p as raw pointer to byte and
    q as borrowed changing shared Self and
    r as synchronization.Lock of whole number and
    s as Pair of A, B
giving nothing
end
";
    let output = parse_ok(source);
    let DeclarationKind::Function(function) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    assert_eq!(function.parameters.len(), 19);
    let kinds: Vec<&TypeKind> = function
        .parameters
        .iter()
        .map(|parameter| &parameter.ty.kind)
        .collect();
    assert!(matches!(kinds[0], TypeKind::WholeNumber));
    assert!(matches!(kinds[1], TypeKind::NaturalNumber));
    assert!(matches!(kinds[2], TypeKind::SmallWholeNumber));
    assert!(matches!(kinds[3], TypeKind::Byte));
    assert!(matches!(kinds[4], TypeKind::Decimal));
    assert!(matches!(kinds[5], TypeKind::Truth));
    assert!(matches!(kinds[6], TypeKind::Text));
    assert!(matches!(kinds[7], TypeKind::Nothing));
    assert!(
        matches!(&kinds[8], TypeKind::Option(inner) if matches!(inner.kind, TypeKind::List(_)))
    );
    assert!(
        matches!(&kinds[9], TypeKind::Result { success, failure } if matches!(success.kind, TypeKind::WholeNumber) && matches!(failure.kind, TypeKind::Text))
    );
    assert!(
        matches!(&kinds[10], TypeKind::Map { key, value } if matches!(key.kind, TypeKind::Text) && matches!(value.kind, TypeKind::List(_)))
    );
    let TypeKind::Array { element, length } = kinds[11] else {
        panic!("expected array");
    };
    assert!(matches!(element.kind, TypeKind::WholeNumber));
    assert_eq!(slice(source, length.span), "4");
    assert!(
        matches!(&kinds[12], TypeKind::Boxed(inner) if matches!(inner.kind, TypeKind::Named { .. }))
    );
    let TypeKind::Function { parameters, result } = kinds[13] else {
        panic!("expected function type");
    };
    assert_eq!(parameters.len(), 2);
    assert!(matches!(parameters[0].kind, TypeKind::WholeNumber));
    assert!(matches!(parameters[1].kind, TypeKind::Text));
    assert!(matches!(result.kind, TypeKind::Truth));
    assert!(matches!(&kinds[14], TypeKind::Function { parameters, .. } if parameters.is_empty()));
    assert!(
        matches!(&kinds[15], TypeKind::RawPointer(inner) if matches!(inner.kind, TypeKind::Byte))
    );
    let TypeKind::Borrowed(outer) = kinds[16] else {
        panic!("expected borrowed");
    };
    let TypeKind::Changing(middle) = &outer.kind else {
        panic!("expected changing");
    };
    let TypeKind::Shared(inner) = &middle.kind else {
        panic!("expected shared");
    };
    assert!(inner.is_self_type());
    let TypeKind::Named { name, arguments } = kinds[17] else {
        panic!("expected named");
    };
    assert_eq!(name.segments.len(), 2);
    assert_eq!(name.segments[0].name, "synchronization");
    assert_eq!(name.segments[1].name, "Lock");
    assert_eq!(arguments.len(), 1);
    assert!(matches!(arguments[0].kind, TypeKind::WholeNumber));
    let TypeKind::Named { name, arguments } = kinds[18] else {
        panic!("expected named");
    };
    assert_eq!(name.segments[0].name, "Pair");
    assert_eq!(arguments.len(), 2);
}

#[test]
fn structures_choices_contracts_and_implementations_parse() {
    let source = "\
public define structure Pair of First, Second
    first is First
    second is Second
end

define choice Shape
    case circle with radius as decimal
    case rectangle with width as decimal and height as decimal
    case point
end

define contract Store of T
    define read with changing this giving T
    define write with owning this and value as borrowed T giving nothing
    define size giving natural number
end

define contract Ordered following Readable and Writable
    define compare with other as borrowed Self giving whole number
end

implement Store of whole number for Pair of A, B
    define read with changing this giving whole number
        give back this.first
    end
    define write with owning this and value as borrowed whole number giving nothing
    end
end
";
    let output = parse_ok(source);
    assert_eq!(output.module.declarations.len(), 5);

    let DeclarationKind::Structure(structure) = &output.module.declarations[0].kind else {
        panic!("expected structure");
    };
    assert_eq!(structure.name.name, "Pair");
    assert_eq!(
        structure
            .generic_parameters
            .as_ref()
            .unwrap()
            .parameters
            .len(),
        2
    );
    assert_eq!(
        structure
            .fields
            .iter()
            .map(|field| field.name.name.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );

    let DeclarationKind::Choice(choice) = &output.module.declarations[1].kind else {
        panic!("expected choice");
    };
    assert_eq!(choice.cases.len(), 3);
    assert_eq!(choice.cases[0].name.name, "circle");
    assert_eq!(choice.cases[0].fields[0].name.name, "radius");
    assert_eq!(choice.cases[1].fields.len(), 2);
    assert!(choice.cases[2].fields.is_empty());

    let DeclarationKind::Contract(contract) = &output.module.declarations[2].kind else {
        panic!("expected contract");
    };
    assert!(contract.supercontracts.is_empty());
    assert_eq!(contract.methods.len(), 3);
    let receiver = &contract.methods[0].parameters[0];
    assert!(matches!(
        receiver,
        sushi_syntax::MethodParameter::Receiver(receiver) if receiver.mode == ReceiverMode::Changing
    ));
    let receiver = &contract.methods[1].parameters[0];
    assert!(matches!(
        receiver,
        sushi_syntax::MethodParameter::Receiver(receiver) if receiver.mode == ReceiverMode::Owning
    ));
    assert_eq!(contract.methods[1].parameters.len(), 2);

    let DeclarationKind::Contract(ordered) = &output.module.declarations[3].kind else {
        panic!("expected contract");
    };
    assert_eq!(
        ordered
            .supercontracts
            .iter()
            .map(|name| name.segments[0].name.as_str())
            .collect::<Vec<_>>(),
        ["Readable", "Writable"]
    );
    assert_eq!(ordered.methods.len(), 1);

    let DeclarationKind::Implementation(implementation) = &output.module.declarations[4].kind
    else {
        panic!("expected implementation");
    };
    assert_eq!(implementation.contract.name.segments[0].name, "Store");
    assert_eq!(implementation.contract.arguments.len(), 1);
    assert!(matches!(
        implementation.target.kind,
        TypeKind::Named { ref name, ref arguments } if name.segments[0].name == "Pair" && arguments.len() == 2
    ));
    assert_eq!(implementation.methods.len(), 2);
    assert!(implementation.methods[0].body.end_span.is_some());
}

#[test]
fn constants_imports_externals_and_visibility_parse() {
    let source = "\
## The answer.
constant ANSWER as whole number = 40 plus 2
constant DEFAULT = \"text\"
private constant COMPUTED = ANSWER multiplied by 2
use module geometry from \"geometry.sushi\" as geo
use module filesystem
public external \"abs\" function c_abs with value as small whole number giving small whole number
external \"puts\" function c_puts giving nothing
private use module mathematics
public constant LAST = 1
";
    let output = parse_ok(source);
    assert_eq!(output.module.declarations.len(), 9);

    let first = &output.module.declarations[0];
    assert_eq!(first.docs.len(), 1);
    assert_eq!(first.docs[0].text.trim(), "The answer.");
    assert_eq!(first.visibility, None);

    let DeclarationKind::Constant(answer) = &first.kind else {
        panic!("expected constant");
    };
    assert_eq!(slice(source, answer.value.span), "40 plus 2");
    assert!(answer.ty.is_some());

    let DeclarationKind::Constant(default) = &output.module.declarations[1].kind else {
        panic!("expected constant");
    };
    assert!(default.ty.is_none());
    assert_eq!(slice(source, default.value.span), "\"text\"");

    let third = &output.module.declarations[2];
    assert_eq!(third.visibility, Some(Visibility::Private));
    let DeclarationKind::Constant(computed) = &third.kind else {
        panic!("expected constant");
    };
    assert_eq!(slice(source, computed.value.span), "ANSWER multiplied by 2");

    let DeclarationKind::Import(import) = &output.module.declarations[3].kind else {
        panic!("expected import");
    };
    assert_eq!(import.module.name, "geometry");
    assert_eq!(import.from_path.as_ref().unwrap().value, "geometry.sushi");
    assert_eq!(import.alias.as_ref().unwrap().name, "geo");

    let DeclarationKind::Import(import) = &output.module.declarations[4].kind else {
        panic!("expected import");
    };
    assert_eq!(import.module.name, "filesystem");
    assert!(import.from_path.is_none());
    assert!(import.alias.is_none());

    let public_external = &output.module.declarations[5];
    assert_eq!(public_external.visibility, Some(Visibility::Public));
    let DeclarationKind::External(external) = &public_external.kind else {
        panic!("expected external");
    };
    assert_eq!(external.symbol.value, "abs");
    assert_eq!(external.name.name, "c_abs");
    assert_eq!(external.parameters.len(), 1);

    let DeclarationKind::External(external) = &output.module.declarations[6].kind else {
        panic!("expected external");
    };
    assert_eq!(external.symbol.value, "puts");
    assert!(external.parameters.is_empty());

    assert_eq!(
        output.module.declarations[7].visibility,
        Some(Visibility::Private)
    );
    assert!(matches!(
        output.module.declarations[7].kind,
        DeclarationKind::Import(_)
    ));
    assert_eq!(
        output.module.declarations[8].visibility,
        Some(Visibility::Public)
    );
    assert!(matches!(
        output.module.declarations[8].kind,
        DeclarationKind::Constant(_)
    ));
}

#[test]
fn array_length_capture_stops_at_surrounding_delimiters() {
    let source = "\
define f with
    a as array of byte with 1 plus 2 and
    b as result of array of byte with SIZE or text and
    c as function from (array of byte with 3, text) to nothing and
    d as map from array of byte with 4 to array of byte with 5
giving array of byte with 6
    show 1
end
constant TABLE as array of byte with 7 = [1, 2, 3]
define g with x as array of byte with 8 and y as byte giving nothing
end
";
    let output = parse_ok(source);
    let DeclarationKind::Function(function) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    let TypeKind::Array { length, .. } = &function.parameters[0].ty.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "1 plus 2");
    let TypeKind::Result { success, .. } = &function.parameters[1].ty.kind else {
        panic!("expected result");
    };
    let TypeKind::Array { length, .. } = &success.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "SIZE");
    let TypeKind::Function { parameters, .. } = &function.parameters[2].ty.kind else {
        panic!("expected function type");
    };
    let TypeKind::Array { length, .. } = &parameters[0].kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "3");
    let TypeKind::Map { key, value } = &function.parameters[3].ty.kind else {
        panic!("expected map");
    };
    let TypeKind::Array { length, .. } = &key.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "4");
    let TypeKind::Array { length, .. } = &value.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "5");
    let TypeKind::Array { length, .. } = &function.result.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "6");

    let DeclarationKind::Constant(table) = &output.module.declarations[1].kind else {
        panic!("expected constant");
    };
    let TypeKind::Array { length, .. } = &table.ty.as_ref().unwrap().kind else {
        panic!("expected array type");
    };
    assert_eq!(slice(source, length.span), "7");
    assert_eq!(slice(source, table.value.span), "[1, 2, 3]");

    let DeclarationKind::Function(g) = &output.module.declarations[2].kind else {
        panic!("expected function");
    };
    let TypeKind::Array { length, .. } = &g.parameters[0].ty.kind else {
        panic!("expected array");
    };
    assert_eq!(slice(source, length.span), "8");
}

#[test]
fn body_regions_skip_nested_blocks_chains_and_closures() {
    let source = "\
define first giving nothing
    when true
        show 1
    otherwise when false
        show 2
    otherwise
        show 3
    end
    repeat while true
        inspect 1
        case 1
            attempt f() as x
            otherwise problem
                show problem
            end
        end
    end
    within scratch region
        unsafe
            store 1 into x as whole number
        end
    end
    remember f = taking value as changing Node
        set value.x to 1
    end
    remember g = taking giving produce(1, 2)
end
define second giving nothing
end
";
    let output = parse_ok(source);
    assert_eq!(output.module.declarations.len(), 2);
    let DeclarationKind::Function(first) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    let DeclarationKind::Function(second) = &output.module.declarations[1].kind else {
        panic!("expected function");
    };
    let second_end = second.body.end_span.expect("second body end");
    assert_eq!(
        slice(
            source,
            Span::new(
                second.body.span.file(),
                second.body.span.start(),
                second_end.start()
            )
        ),
        ""
    );
    let first_end = first.body.end_span.expect("first body end");
    assert!(first_end.end() <= second.name.span.start());
    assert!(
        slice(
            source,
            Span::new(
                first.body.span.file(),
                first.body.span.start(),
                first_end.start()
            )
        )
        .contains("taking giving produce(1, 2)")
    );
    assert_eq!(first.body.statements.len(), 5);
}

#[test]
fn contextual_number_remains_a_valid_identifier() {
    let source = "\
define f with number as whole number giving whole number
    give back number
end
define structure number
    number is natural number
end
";
    let output = parse_ok(source);
    let DeclarationKind::Function(function) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    assert_eq!(function.parameters[0].name.name, "number");
    let DeclarationKind::Structure(structure) = &output.module.declarations[1].kind else {
        panic!("expected structure");
    };
    assert_eq!(structure.name.name, "number");
    assert_eq!(structure.fields[0].name.name, "number");
}

#[test]
fn diagnostics_use_stable_codes_and_recover_at_declaration_boundaries() {
    let source = "\
public
constant = 1
define structure Empty end
define choice NoCases end
define contract NoMethods end
implement Missing for Thing end
constant GOOD = 42
";
    let output = parse_direct(source);
    assert!(!output.diagnostics.is_empty());
    let codes_seen: Vec<&str> = output
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert!(codes_seen.contains(&"E0101"), "{codes_seen:?}");
    assert!(codes_seen.contains(&"E0100"), "{codes_seen:?}");
    for diagnostic in output.diagnostics.iter() {
        assert_eq!(diagnostic.severity, Severity::Error);
    }
    // The final valid declaration is still parsed after the recovery.
    assert!(
        output
            .module
            .declarations
            .iter()
            .any(|declaration| matches!(
                &declaration.kind,
                DeclarationKind::Constant(constant) if constant.name.name == "GOOD"
            )),
        "recovery should reach the final declaration"
    );
    let summary = diag_summary(&output);
    assert!(summary.windows(2).all(|pair| pair[0].1 <= pair[1].1));
}

#[test]
fn unexpected_top_level_tokens_are_reported_with_e0103() {
    let source = "nonsense 42\ndefine main giving nothing\nend\n";
    let output = parse_direct(source);
    assert_eq!(
        diag_summary(&output),
        vec![("E0103", 0, "nonsense".len() as u32)]
    );
    assert_eq!(output.module.declarations.len(), 1);
    let DeclarationKind::Function(function) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    assert_eq!(function.name.name, "main");
}

#[test]
fn generic_contract_following_is_parsed_as_type_parameter_bounds() {
    // The EBNF is ambiguous here: `following` after a contract's generic
    // parameters can be either the last type parameter's bound or the
    // contract's supercontract list. Until the specification resolves it, the
    // parser greedily attaches `following` to the type parameter.
    let source = "\
define contract Store of T following Named
    define read with changing this giving T
end
";
    let output = parse_ok(source);
    let DeclarationKind::Contract(contract) = &output.module.declarations[0].kind else {
        panic!("expected contract");
    };
    let generics = contract.generic_parameters.as_ref().expect("generics");
    assert_eq!(generics.parameters[0].bounds.len(), 1);
    assert_eq!(generics.parameters[0].bounds[0].segments[0].name, "Named");
    assert!(contract.supercontracts.is_empty());
}

#[test]
fn missing_end_recovers_before_the_next_declaration() {
    let source = "\
define broken giving nothing
    show 1
define second giving nothing
    show 2
end
";
    let output = parse_direct(source);
    let summary = diag_summary(&output);
    let next_define = source.find("define second").unwrap() as u32;
    assert_eq!(
        summary,
        vec![("E0104", next_define, next_define + "define".len() as u32)]
    );
    assert_eq!(output.module.declarations.len(), 2);
    let DeclarationKind::Function(first) = &output.module.declarations[0].kind else {
        panic!("expected function");
    };
    assert!(first.body.end_span.is_none());
    let DeclarationKind::Function(second) = &output.module.declarations[1].kind else {
        panic!("expected function");
    };
    assert!(second.body.end_span.is_some());
}

#[test]
fn field_and_case_errors_recover_within_their_declaration() {
    let source = "\
define structure S
    good is text
    bad 42
    also is whole number
end
define choice C
    case ok with value as whole number
    case broken with 42
    case fine
end
define main giving nothing
end
";
    let output = parse_direct(source);
    assert!(output.diagnostics.error_count() >= 2);
    assert_eq!(output.module.declarations.len(), 3);
    let DeclarationKind::Structure(structure) = &output.module.declarations[0].kind else {
        panic!("expected structure");
    };
    assert_eq!(
        structure
            .fields
            .iter()
            .map(|field| field.name.name.as_str())
            .collect::<Vec<_>>(),
        ["good", "also"]
    );
    let DeclarationKind::Choice(choice) = &output.module.declarations[1].kind else {
        panic!("expected choice");
    };
    assert_eq!(
        choice
            .cases
            .iter()
            .map(|case| case.name.name.as_str())
            .collect::<Vec<_>>(),
        ["ok", "fine"]
    );
}

#[test]
fn missing_return_type_and_expression_are_diagnosed() {
    let source = "define f giving\nend\n";
    let output = parse_direct(source);
    let end = source.find("end").unwrap() as u32;
    assert_eq!(diag_summary(&output), vec![("E0102", end, end + 3)]);

    let source = "constant EMPTY =\n";
    let output = parse_direct(source);
    let eof = source.len() as u32;
    assert_eq!(diag_summary(&output), vec![("E0105", eof, eof)]);

    let source = "define f giving array of byte with\nend\n";
    let output = parse_direct(source);
    let end = source.find("end").unwrap() as u32;
    assert_eq!(diag_summary(&output), vec![("E0105", end, end + 3)]);

    let source = "define f giving whole thing\nend\n";
    let output = parse_direct(source);
    let thing = source.find("thing").unwrap() as u32;
    assert_eq!(diag_summary(&output), vec![("E0100", thing, thing + 5)]);
}

#[test]
fn excessively_nested_types_report_e0106_and_recover() {
    let mut source = String::from("define deep giving ");
    for _ in 0..400 {
        source.push_str("borrowed ");
    }
    source.push_str("text\n    show 1\nend\ndefine after giving nothing\nend\n");
    let output = parse_direct(&source);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 1, "{summary:?}");
    assert_eq!(summary[0].0, "E0106");
    assert_eq!(
        slice(&source, Span::new(FILE, summary[0].1, summary[0].2)),
        "borrowed"
    );
    assert_eq!(output.module.declarations.len(), 1);
    let DeclarationKind::Function(after) = &output.module.declarations[0].kind else {
        panic!("expected recovered function");
    };
    assert_eq!(after.name.name, "after");

    // The deferred-expression scanner applies the same limit so a deeply
    // nested type in a constant initialiser cannot overflow the stack either.
    let mut source = String::from("constant DEEP = load value as ");
    for _ in 0..400 {
        source.push_str("option of ");
    }
    source.push_str("text\nconstant OK = 1\n");
    let output = parse_direct(&source);
    assert!(
        output
            .module
            .declarations
            .iter()
            .any(|declaration| matches!(
                &declaration.kind,
                DeclarationKind::Constant(constant) if constant.name.name == "OK"
            ))
    );
}

#[test]
fn lexical_and_syntax_errors_are_combined_in_source_order() {
    let source = "define bad @ giving nothing\nend\nconstant OK = 1\n";
    let output = parse_direct(source);
    let summary = diag_summary(&output);
    assert!(
        summary.iter().any(|entry| entry.0 == "E0001"),
        "{summary:?}"
    );
    assert!(
        summary.iter().any(|entry| entry.0.starts_with("E01")),
        "{summary:?}"
    );
    assert!(summary.windows(2).all(|pair| pair[0].1 <= pair[1].1));
    assert!(
        output
            .module
            .declarations
            .iter()
            .any(|declaration| matches!(
                &declaration.kind,
                DeclarationKind::Constant(constant) if constant.name.name == "OK"
            ))
    );
}

#[test]
fn declaration_diagnostics_render_with_exact_stable_output() {
    let source = "define main giving\nend\n";
    let output = parse_direct(source);
    let mut sources = SourceMap::new();
    let file = sources
        .add_file("main.sushi", source)
        .expect("test source is valid UTF-8");
    assert_eq!(file, FILE);
    let rendered = HumanRenderer::new(&sources).render_all(output.diagnostics.iter());
    assert_eq!(
        rendered,
        "error[E0102]: expected a type, found `end`\n --> main.sushi:2:1\n  |\n2 | end\n  | ^^^ expected a type\n"
    );
}

#[test]
fn parse_is_deterministic() {
    let source = "public define f of T following A and B with x as borrowed array of whole number with 3 giving option of T\n    show x\nend\n";
    let first = parse_ok(source);
    let second = parse_ok(source);
    assert_eq!(first, second);
}

#[test]
fn parser_accepts_keywords_only_through_their_grammar_roles() {
    let source = "define structure S\n    x is whole\nend\n";
    let output = parse_direct(source);
    let end = source.find("end").unwrap() as u32;
    assert_eq!(output.diagnostics.as_slice()[0].code, codes::EXPECTED_TOKEN);
    assert_eq!(
        diag_summary(&output),
        vec![("E0100", end, end + 3), ("E0100", end, end + 3)]
    );
    assert!(
        output
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity == Severity::Error)
    );
    let _ = Keyword::Whole;
}

#[test]
fn all_statement_forms_parse_into_structured_ast() {
    let source = "\
define main giving nothing
    remember count = 0
    remember names as list of text = [\"a\", \"b\"]
    set count to count plus 1
    set names[0] to \"b\"
    show \"hello\" joined with convert count to text
    give back
    when count is equal to 0
        show \"zero\"
    otherwise when count is less than 0
        show \"negative\"
    otherwise
        show \"positive\"
    end
    repeat for each index from 0 to 10
        stop repeating
        continue repeating
    end
    repeat for each changing item in items
        show item
    end
    repeat for each thing in moving things
        show thing
    end
    repeat while count is greater than 0
        set count to count minus 1
    end
    inspect moving value
    case some(x)
        show x
    case Shape.circle(radius)
        show radius
    otherwise
        show \"other\"
    end
    attempt parse(input) as parsed
    otherwise problem
        show problem
    end
    attempt other()
    otherwise problem
        show problem
    end
    within scratch region
        remember temporary = 1
    end
    unsafe
        store 1 into address of x as whole number
    end
    produce()
end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 17);

    let count = expect_kind!(&body.statements[0], Remember);
    assert_eq!(count.name.name, "count");
    assert!(count.ty.is_none());
    assert_eq!(slice(source, count.value.span), "0");

    let names = expect_kind!(&body.statements[1], Remember);
    assert_eq!(names.name.name, "names");
    let names_ty = names.ty.as_ref().expect("explicit remember type");
    assert!(matches!(names_ty.kind, TypeKind::List(_)));
    assert_eq!(slice(source, names_ty.span), "list of text");
    assert_eq!(slice(source, names.value.span), "[\"a\", \"b\"]");

    let set_count = expect_kind!(&body.statements[2], Set);
    assert_eq!(slice(source, set_count.target.span), "count");
    assert_eq!(slice(source, set_count.value.span), "count plus 1");

    let set_name = expect_kind!(&body.statements[3], Set);
    assert_eq!(slice(source, set_name.target.span), "names[0]");
    assert_eq!(slice(source, set_name.value.span), "\"b\"");

    let show = expect_kind!(&body.statements[4], Show);
    assert_eq!(
        slice(source, show.span),
        "\"hello\" joined with convert count to text"
    );

    assert!(matches!(
        &body.statements[5].kind,
        StatementKind::GiveBack(None)
    ));

    let when = expect_kind!(&body.statements[6], When);
    assert_eq!(when.branches.len(), 2);
    assert_eq!(
        slice(source, when.branches[0].condition.span),
        "count is equal to 0"
    );
    assert_eq!(when.branches[0].block.statements.len(), 1);
    assert_eq!(
        slice(source, when.branches[1].condition.span),
        "count is less than 0"
    );
    assert_eq!(when.branches[1].block.statements.len(), 1);
    let otherwise = when.otherwise.as_ref().expect("otherwise block");
    assert_eq!(otherwise.statements.len(), 1);
    assert!(when.end_span.is_some());
    assert_eq!(
        slice(source, when.branches[0].span).trim_end(),
        "when count is equal to 0\n        show \"zero\""
    );

    let range = expect_kind!(&body.statements[7], Repeat);
    let RepeatClause::Range { variable, from, to } = &range.clause else {
        panic!("expected range loop");
    };
    assert_eq!(variable.name, "index");
    assert_eq!(slice(source, from.span), "0");
    assert_eq!(slice(source, to.span), "10");
    assert_eq!(range.body.statements.len(), 2);
    assert!(matches!(
        &range.body.statements[0].kind,
        StatementKind::StopRepeating
    ));
    assert!(matches!(
        &range.body.statements[1].kind,
        StatementKind::ContinueRepeating
    ));

    let changing = expect_kind!(&body.statements[8], Repeat);
    let RepeatClause::ForEach {
        changing: is_changing,
        variable,
        moving,
        collection,
    } = &changing.clause
    else {
        panic!("expected for-each loop");
    };
    assert!(*is_changing);
    assert_eq!(variable.name, "item");
    assert!(!*moving);
    assert_eq!(slice(source, collection.span), "items");

    let moving = expect_kind!(&body.statements[9], Repeat);
    let RepeatClause::ForEach {
        changing: is_changing,
        variable,
        moving: is_moving,
        collection,
    } = &moving.clause
    else {
        panic!("expected for-each loop");
    };
    assert!(!*is_changing);
    assert_eq!(variable.name, "thing");
    assert!(*is_moving);
    assert_eq!(slice(source, collection.span), "things");

    let while_loop = expect_kind!(&body.statements[10], Repeat);
    let RepeatClause::While { condition } = &while_loop.clause else {
        panic!("expected while loop");
    };
    assert_eq!(slice(source, condition.span), "count is greater than 0");
    assert_eq!(while_loop.body.statements.len(), 1);

    let inspect = expect_kind!(&body.statements[11], Inspect);
    assert!(inspect.moving);
    assert_eq!(slice(source, inspect.value.span), "value");
    assert_eq!(inspect.cases.len(), 2);
    assert_eq!(slice(source, inspect.cases[0].pattern.span), "some(x)");
    assert_eq!(inspect.cases[0].block.statements.len(), 1);
    assert_eq!(
        slice(source, inspect.cases[1].pattern.span),
        "Shape.circle(radius)"
    );
    assert_eq!(inspect.cases[1].block.statements.len(), 1);
    assert_eq!(
        inspect
            .otherwise
            .as_ref()
            .expect("inspect otherwise")
            .statements
            .len(),
        1
    );
    assert!(inspect.end_span.is_some());

    let attempt = expect_kind!(&body.statements[12], Attempt);
    assert_eq!(slice(source, attempt.value.span), "parse(input)");
    assert_eq!(
        attempt.binding.as_ref().expect("attempt binding").name,
        "parsed"
    );
    assert_eq!(attempt.handler.name, "problem");
    assert_eq!(attempt.otherwise.statements.len(), 1);
    assert!(attempt.end_span.is_some());

    let bare_attempt = expect_kind!(&body.statements[13], Attempt);
    assert_eq!(slice(source, bare_attempt.value.span), "other()");
    assert!(bare_attempt.binding.is_none());
    assert_eq!(bare_attempt.handler.name, "problem");

    let within = match &body.statements[14].kind {
        StatementKind::WithinScratch(block) => block,
        other => panic!("expected within scratch region, found {other:?}"),
    };
    let temporary = expect_kind!(&within.statements[0], Remember);
    assert_eq!(temporary.name.name, "temporary");
    assert_eq!(slice(source, temporary.value.span), "1");

    let unsafe_block = match &body.statements[15].kind {
        StatementKind::Unsafe(block) => block,
        other => panic!("expected unsafe block, found {other:?}"),
    };
    let store = expect_kind!(&unsafe_block.statements[0], Store);
    assert_eq!(slice(source, store.value.span), "1");
    assert_eq!(slice(source, store.pointer.span), "address of x");
    assert!(matches!(store.ty.kind, TypeKind::WholeNumber));

    assert_eq!(
        statement_expression(&body.statements[16], source),
        "produce()"
    );
    assert_eq!(
        slice(source, body.span),
        source
            .split_once("giving nothing\n")
            .expect("function header")
            .1
            .trim()
    );
    assert_eq!(slice(source, body.end_span.unwrap()), "end");
}

#[test]
fn statement_boundaries_need_no_newlines_or_semicolons() {
    let source = "\
define f giving nothing show 1 remember x = 2 set x to 3 when x is equal to 3 show x otherwise show 0 end repeat while x is greater than 0 set x to x minus 1 end inspect x case 1 show 1 case other show 2 otherwise show 3 end attempt f() as ok otherwise bad show bad end within scratch region show 4 end unsafe show 5 end stop repeating continue repeating produce() give back end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 13);
    assert!(matches!(&body.statements[0].kind, StatementKind::Show(_)));
    assert!(matches!(
        &body.statements[1].kind,
        StatementKind::Remember(_)
    ));
    assert!(matches!(&body.statements[2].kind, StatementKind::Set(_)));
    assert!(matches!(&body.statements[3].kind, StatementKind::When(_)));
    assert!(matches!(&body.statements[4].kind, StatementKind::Repeat(_)));
    assert!(matches!(
        &body.statements[5].kind,
        StatementKind::Inspect(_)
    ));
    assert!(matches!(
        &body.statements[6].kind,
        StatementKind::Attempt(_)
    ));
    assert!(matches!(
        &body.statements[7].kind,
        StatementKind::WithinScratch(_)
    ));
    assert!(matches!(&body.statements[8].kind, StatementKind::Unsafe(_)));
    assert!(matches!(
        &body.statements[9].kind,
        StatementKind::StopRepeating
    ));
    assert!(matches!(
        &body.statements[10].kind,
        StatementKind::ContinueRepeating
    ));
    assert_eq!(
        statement_expression(&body.statements[11], source),
        "produce()"
    );
    assert!(matches!(
        &body.statements[12].kind,
        StatementKind::GiveBack(None)
    ));
    assert_eq!(slice(source, body.statements[0].span), "show 1");
    assert_eq!(slice(source, body.statements[2].span), "set x to 3");
}

#[test]
fn statement_headers_keep_contextual_as_with_load_and_store() {
    let source = "\
define f giving nothing
    attempt load slot as whole number as value
    otherwise problem
        show value
    end
    store convert load slot as whole number to decimal into address of storage as decimal
    remember x = load slot as whole number
    remember y as option of text = none
    attempt load other as text as maybe_text
    otherwise problem
        show maybe_text
    end
end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 5);

    let first = expect_kind!(&body.statements[0], Attempt);
    assert_eq!(slice(source, first.value.span), "load slot as whole number");
    assert_eq!(first.binding.as_ref().expect("binding").name, "value");

    let store = expect_kind!(&body.statements[1], Store);
    assert_eq!(
        slice(source, store.value.span),
        "convert load slot as whole number to decimal"
    );
    assert_eq!(slice(source, store.pointer.span), "address of storage");
    assert!(matches!(store.ty.kind, TypeKind::Decimal));

    let x = expect_kind!(&body.statements[2], Remember);
    assert_eq!(x.name.name, "x");
    assert!(x.ty.is_none());
    assert_eq!(slice(source, x.value.span), "load slot as whole number");

    let y = expect_kind!(&body.statements[3], Remember);
    assert_eq!(y.name.name, "y");
    assert!(matches!(
        y.ty.as_ref().expect("type").kind,
        TypeKind::Option(_)
    ));
    assert_eq!(slice(source, y.value.span), "none");

    let second = expect_kind!(&body.statements[4], Attempt);
    assert_eq!(slice(source, second.value.span), "load other as text");
    assert_eq!(second.binding.as_ref().expect("binding").name, "maybe_text");
}

#[test]
fn closure_bodies_in_expressions_do_not_break_statement_boundaries() {
    let source = "\
define f giving nothing
    remember callback = taking value as changing Node
        inspect value
        case some(x)
            show x
        otherwise
            when ready
                show 1
            end
        end
        set value.x to 1
    end
    show callback
end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 2);
    let callback = expect_kind!(&body.statements[0], Remember);
    let closure = slice(source, callback.value.span);
    assert!(closure.starts_with("taking value as changing Node"));
    assert!(closure.ends_with("end"));
    assert!(closure.contains("when ready"));
    assert!(closure.contains("set value.x to 1"));
    assert_eq!(
        statement_expression(&body.statements[1], source),
        "callback"
    );
}

#[test]
fn inspect_reports_missing_pattern_with_e0107() {
    let source = "\
define f giving nothing
    inspect value
    case
    end
end
";
    let output = parse_direct(source);
    let case_end = source.find("end").expect("inspect end") as u32;
    assert_eq!(
        diag_summary(&output),
        vec![("E0107", case_end, case_end + 3)]
    );
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert_eq!(inspect.cases.len(), 1);
    assert_eq!(inspect.cases[0].pattern.span.start(), case_end);
    assert_eq!(inspect.cases[0].pattern.span.end(), case_end);
}

#[test]
fn inspect_requires_at_least_one_case() {
    let source = "\
define f giving nothing
    inspect value
    otherwise
        show 0
    end
end
";
    let output = parse_direct(source);
    let end = source.find("end").expect("inspect end") as u32;
    assert_eq!(diag_summary(&output), vec![("E0100", end, end + 3)]);
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert!(inspect.cases.is_empty());
    assert!(inspect.otherwise.is_some());
}

#[test]
fn malformed_statement_headers_report_specific_diagnostics_and_recover() {
    let cases = [
        (
            "define f giving nothing\n    repeat\n        show 1\n    end\nend\n",
            "E0100",
            "show",
            "repeat missing clause",
        ),
        (
            "define f giving nothing\n    repeat for each changing item from 0 to 3\n        show item\n    end\nend\n",
            "E0100",
            "from",
            "changing range loop",
        ),
        (
            "define f giving nothing\n    repeat for each item\n        show item\n    end\nend\n",
            "E0100",
            "show",
            "for each missing in or from",
        ),
        (
            "define f giving nothing\n    repeat for each\n        show item\n    end\nend\n",
            "E0101",
            "show",
            "for each missing variable",
        ),
        (
            "define f giving nothing\n    attempt f()\n    otherwise\n        show 1\n    end\nend\n",
            "E0101",
            "show",
            "attempt missing handler",
        ),
        (
            "define f giving nothing\n    within region\n        show 1\n    end\nend\n",
            "E0100",
            "region",
            "within missing scratch",
        ),
        (
            "define f giving nothing\n    store 1 address of x as whole number\nend\n",
            "E0100",
            "address",
            "store missing into",
        ),
        (
            "define f giving nothing\n    set x 1\nend\n",
            "E0100",
            "1",
            "set missing to",
        ),
        (
            "define f giving nothing\n    remember = 1\nend\n",
            "E0101",
            "=",
            "remember missing name",
        ),
    ];

    for (source, code, needle, label) in cases {
        let output = parse_direct(source);
        let summary = diag_summary(&output);
        assert_eq!(
            summary.len(),
            1,
            "{label}: expected one diagnostic, got {summary:?}\n{}",
            render(&output.diagnostics, source)
        );
        assert_eq!(summary[0].0, code, "{label}");
        let start = source.find(needle).expect("needle in source") as u32;
        assert_eq!(summary[0].1, start, "{label}");
        assert_eq!(
            slice(source, Span::new(FILE, summary[0].1, summary[0].2)),
            needle,
            "{label}"
        );
        assert_eq!(output.module.declarations.len(), 1, "{label}");
    }
}

#[test]
fn missing_ends_in_each_block_statement_report_e0104() {
    let cases = [
        "repeat while true\n        show 1",
        "inspect 1\n    case 1\n        show 1",
        "attempt f() as x\n    otherwise problem\n        show problem",
        "within scratch region\n        show 1",
        "unsafe\n        show 1",
    ];
    for body in cases {
        let source = format!("define broken giving nothing\n    {body}\n");
        let output = parse_direct(&source);
        let summary = diag_summary(&output);
        assert!(!summary.is_empty(), "{body}");
        assert!(
            summary.iter().all(|entry| entry.0 == "E0104"),
            "{body}: {summary:?}\n{}",
            render(&output.diagnostics, &source)
        );
    }

    let source = "\
define broken giving nothing
    when true
        show 1
define after giving nothing
end
";
    let output = parse_direct(source);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 2, "{summary:?}");
    assert!(summary.iter().all(|entry| entry.0 == "E0104"));
    assert_eq!(output.module.declarations.len(), 2);
    let DeclarationKind::Function(after) = &output.module.declarations[1].kind else {
        panic!("expected recovered function");
    };
    assert_eq!(after.name.name, "after");
}

#[test]
fn excessively_nested_statements_report_e0106_and_recover() {
    let mut source = String::from("define deep giving nothing\n");
    for _ in 0..100 {
        source.push_str("when true\n");
    }
    source.push_str("show 1\n");
    for _ in 0..100 {
        source.push_str("end\n");
    }
    source.push_str("end\n");
    source.push_str("define after giving nothing\n    show 2\nend\n");

    let output = parse_direct(&source);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 1, "{summary:?}");
    assert_eq!(summary[0].0, "E0106");
    assert_eq!(
        slice(&source, Span::new(FILE, summary[0].1, summary[0].2)),
        "when"
    );
    assert_eq!(output.module.declarations.len(), 2);
    let DeclarationKind::Function(after) = &output.module.declarations[1].kind else {
        panic!("expected recovered function");
    };
    assert_eq!(after.name.name, "after");
}

#[test]
fn excessively_nested_patterns_report_e0106_and_recover() {
    let mut pattern = String::new();
    for _ in 0..70 {
        pattern.push_str("some(");
    }
    pattern.push('x');
    for _ in 0..70 {
        pattern.push(')');
    }
    let source = format!(
        "define f giving nothing\n    inspect value\n    case {pattern}\n        show 1\n    end\nend\ndefine after giving nothing\nend\n"
    );
    let output = parse_direct(&source);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 1, "{summary:?}");
    assert_eq!(summary[0].0, "E0106");
    assert_eq!(
        slice(&source, Span::new(FILE, summary[0].1, summary[0].2)),
        "some"
    );
    assert_eq!(output.module.declarations.len(), 2);
    let DeclarationKind::Function(after) = &output.module.declarations[1].kind else {
        panic!("expected recovered function");
    };
    assert_eq!(after.name.name, "after");
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert_eq!(inspect.cases.len(), 1);
    assert_eq!(slice(&source, inspect.cases[0].pattern.span), pattern);
}

#[test]
fn malformed_remember_statement_does_not_swallow_following_statement() {
    let source = "\
define f giving nothing
    remember
    show 2
end
";
    let output = parse_direct(source);
    let show = source.find("show").expect("show") as u32;
    assert_eq!(diag_summary(&output), vec![("E0101", show, show + 4)]);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 1);
    assert_eq!(statement_expression(&body.statements[0], source), "2");
}

#[test]
fn statement_fuzz_smoke_keeps_ast_invariants() {
    let fragments = [
        "remember x = 1 ",
        "remember x as whole number = 1 ",
        "set x to 2 ",
        "show x ",
        "give back ",
        "give back x ",
        "when x\n show 1\n otherwise when y\n show 2\n otherwise\n show 3\n end\n",
        "repeat for each i from 0 to 3\n show i\n end\n",
        "repeat for each changing i in xs\n set i to 0\n end\n",
        "repeat for each moving i in xs\n show i\n end\n",
        "repeat while x\n stop repeating\n end\n",
        "inspect moving x\n case some(y)\n show y\n case none\n show 0\n otherwise\n show 1\n end\n",
        "attempt f() as v\n otherwise e\n show e\n end\n",
        "within scratch region\n remember t = 1\n end\n",
        "unsafe\n store 1 into address of x as whole number\n end\n",
        "stop repeating ",
        "continue repeating ",
        "produce() ",
        "if ",
        "otherwise ",
        "case ",
        "end ",
        "taking x as T\n show x\n end ",
        "\n",
        " ",
    ];
    let mut seed: u64 = 0x57A7_E3E7;
    for case in 0..400 {
        let mut source = String::from("define f giving nothing\n");
        let count = (seed % 8) as usize + 1;
        for _ in 0..count {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let index = ((seed >> 33) as usize) % fragments.len();
            source.push_str(fragments[index]);
            source.push('\n');
        }
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        source.push_str("end\n");
        let output = parse(&source, FILE);
        let again = parse(&source, FILE);
        assert_eq!(output, again, "case {case} must be deterministic");
        let mut starts = output
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.primary.span.start());
        if let Some(mut previous) = starts.next() {
            for start in starts {
                assert!(previous <= start, "diagnostics ordered in case {case}");
                previous = start;
            }
        }
    }
}

#[test]
fn expression_precedence_and_associativity_are_exact() {
    let source = "\
define f giving nothing
    remember a = 1 plus 2 multiplied by 3
    remember b = 1 minus 2 minus 3
    remember c = 1 or 2 and 3
    remember d = not ready and count is greater than 2
    remember e = 1 joined with 2 plus 3
    remember f = 1 shifted left by 2 bitwise and 3
    remember g = 1 bitwise or 2 bitwise exclusive or 3 bitwise and 4
    remember h = 1 plus 2 is equal to 3
end
";
    let output = parse_ok(source);

    let a = remember_value(&output, 0);
    let (operator, left, right) = binary(a);
    assert_eq!(operator, BinaryOperator::Add);
    assert_eq!(integer_value(left), 1);
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::Multiply);
    assert_eq!(integer_value(left), 2);
    assert_eq!(integer_value(right), 3);

    let b = remember_value(&output, 1);
    let (operator, left, right) = binary(b);
    assert_eq!(operator, BinaryOperator::Subtract);
    assert_eq!(integer_value(right), 3);
    let (operator, left, right) = binary(left);
    assert_eq!(operator, BinaryOperator::Subtract);
    assert_eq!(integer_value(left), 1);
    assert_eq!(integer_value(right), 2);

    let c = remember_value(&output, 2);
    let (operator, left, right) = binary(c);
    assert_eq!(operator, BinaryOperator::Or);
    assert_eq!(integer_value(left), 1);
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::And);
    assert_eq!(integer_value(left), 2);
    assert_eq!(integer_value(right), 3);

    let d = remember_value(&output, 3);
    let (operator, left, right) = binary(d);
    assert_eq!(operator, BinaryOperator::And);
    match &left.kind {
        ExpressionKind::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => assert_eq!(identifier_name(operand), "ready"),
        other => panic!("expected not ready, found {other:?}"),
    }
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::GreaterThan);
    assert_eq!(identifier_name(left), "count");
    assert_eq!(integer_value(right), 2);

    let e = remember_value(&output, 4);
    let (operator, left, right) = binary(e);
    assert_eq!(operator, BinaryOperator::JoinedWith);
    assert_eq!(integer_value(left), 1);
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::Add);
    assert_eq!(integer_value(left), 2);
    assert_eq!(integer_value(right), 3);

    let f = remember_value(&output, 5);
    let (operator, left, right) = binary(f);
    assert_eq!(operator, BinaryOperator::BitwiseAnd);
    assert_eq!(integer_value(right), 3);
    let (operator, left, right) = binary(left);
    assert_eq!(operator, BinaryOperator::ShiftLeft);
    assert_eq!(integer_value(left), 1);
    assert_eq!(integer_value(right), 2);

    let g = remember_value(&output, 6);
    let (operator, left, right) = binary(g);
    assert_eq!(operator, BinaryOperator::BitwiseOr);
    assert_eq!(integer_value(left), 1);
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::BitwiseExclusiveOr);
    assert_eq!(integer_value(left), 2);
    let (operator, left, right) = binary(right);
    assert_eq!(operator, BinaryOperator::BitwiseAnd);
    assert_eq!(integer_value(left), 3);
    assert_eq!(integer_value(right), 4);

    let h = remember_value(&output, 7);
    let (operator, left, right) = binary(h);
    assert_eq!(operator, BinaryOperator::Equal);
    assert_eq!(integer_value(right), 3);
    let (operator, left, right) = binary(left);
    assert_eq!(operator, BinaryOperator::Add);
    assert_eq!(integer_value(left), 1);
    assert_eq!(integer_value(right), 2);
}

#[test]
fn unary_pointer_conversion_collection_and_postfix_forms_parse() {
    let source = "\
define f with source as raw pointer to whole number giving nothing
    remember a = minus 1
    remember b = bitwise not value
    remember c = convert load source as whole number to text
    remember d = null pointer to byte
    remember e = address of this.child.items[0]
    remember f = [1, 2, 3]
    remember g = [\"apples\" : 4, \"pears\" : 2]
    remember h = []
    remember i = some(success(1))
    remember j = failure(problem)
    remember k = box(unbox(value))
    remember l = (1 plus 2) multiplied by 3
    remember m = this
    remember n = nothing
    remember o = none
    remember p = true
    remember q = 1.5
    remember r = 2.0
    remember s = Shape.circle(radius = 1)
    remember t = geo.Rectangle(1, 2)
    remember u = object.method(1).field[0]
    remember v = Shape.point
    remember w = object.child[name]
end
";
    let output = parse_ok(source);

    match &remember_value(&output, 0).kind {
        ExpressionKind::Unary {
            operator: UnaryOperator::Negate,
            operand,
        } => assert_eq!(integer_value(operand), 1),
        other => panic!("expected unary minus, found {other:?}"),
    }
    match &remember_value(&output, 1).kind {
        ExpressionKind::Unary {
            operator: UnaryOperator::BitwiseNot,
            operand,
        } => assert_eq!(identifier_name(operand), "value"),
        other => panic!("expected bitwise not, found {other:?}"),
    }
    match &remember_value(&output, 2).kind {
        ExpressionKind::Convert { value, ty } => {
            assert!(matches!(ty.kind, TypeKind::Text));
            match &value.kind {
                ExpressionKind::Load { value, ty } => {
                    assert_eq!(identifier_name(value), "source");
                    assert!(matches!(ty.kind, TypeKind::WholeNumber));
                }
                other => panic!("expected load, found {other:?}"),
            }
        }
        other => panic!("expected convert, found {other:?}"),
    }
    match &remember_value(&output, 3).kind {
        ExpressionKind::NullPointer { ty } => assert!(matches!(ty.kind, TypeKind::Byte)),
        other => panic!("expected null pointer, found {other:?}"),
    }
    let address = remember_value(&output, 4);
    assert_eq!(
        slice(source, address.span),
        "address of this.child.items[0]"
    );
    match &address.kind {
        ExpressionKind::AddressOf(place) => {
            assert_eq!(slice(source, place.span), "this.child.items[0]");
            match &place.kind {
                PlaceKind::Index { base, index } => {
                    assert_eq!(integer_value(index), 0);
                    match &base.kind {
                        PlaceKind::Field { base, field } => {
                            assert_eq!(field.name, "items");
                            match &base.kind {
                                PlaceKind::Field { base, field } => {
                                    assert_eq!(field.name, "child");
                                    assert!(matches!(base.kind, PlaceKind::This));
                                }
                                other => panic!("expected .child place, found {other:?}"),
                            }
                        }
                        other => panic!("expected .items place, found {other:?}"),
                    }
                }
                other => panic!("expected indexed place, found {other:?}"),
            }
        }
        other => panic!("expected address of, found {other:?}"),
    }

    match &remember_value(&output, 5).kind {
        ExpressionKind::Collection(entries) => {
            assert_eq!(entries.len(), 3);
            assert!(entries.iter().all(|entry| entry.value.is_none()));
            assert_eq!(integer_value(&entries[0].element), 1);
            assert_eq!(integer_value(&entries[2].element), 3);
        }
        other => panic!("expected list literal, found {other:?}"),
    }
    match &remember_value(&output, 6).kind {
        ExpressionKind::Collection(entries) => {
            assert_eq!(entries.len(), 2);
            assert_eq!(
                match &entries[0].element.kind {
                    ExpressionKind::Literal(Literal::Text(text)) => text.as_str(),
                    other => panic!("expected text key, found {other:?}"),
                },
                "apples"
            );
            assert_eq!(integer_value(entries[0].value.as_ref().unwrap()), 4);
            assert_eq!(integer_value(entries[1].value.as_ref().unwrap()), 2);
        }
        other => panic!("expected map literal, found {other:?}"),
    }
    assert!(matches!(
        remember_value(&output, 7).kind,
        ExpressionKind::Collection(ref entries) if entries.is_empty()
    ));
    match &remember_value(&output, 8).kind {
        ExpressionKind::Some(inner) => match &inner.kind {
            ExpressionKind::Success(value) => assert_eq!(integer_value(value), 1),
            other => panic!("expected success, found {other:?}"),
        },
        other => panic!("expected some, found {other:?}"),
    }
    match &remember_value(&output, 9).kind {
        ExpressionKind::Failure(inner) => assert_eq!(identifier_name(inner), "problem"),
        other => panic!("expected failure, found {other:?}"),
    }
    match &remember_value(&output, 10).kind {
        ExpressionKind::Boxed(inner) => match &inner.kind {
            ExpressionKind::Unboxed(value) => assert_eq!(identifier_name(value), "value"),
            other => panic!("expected unbox, found {other:?}"),
        },
        other => panic!("expected box, found {other:?}"),
    }
    let l = remember_value(&output, 11);
    let (operator, left, right) = binary(l);
    assert_eq!(operator, BinaryOperator::Multiply);
    assert_eq!(integer_value(right), 3);
    match &left.kind {
        ExpressionKind::Parenthesized(inner) => {
            let (operator, left, right) = binary(inner);
            assert_eq!(operator, BinaryOperator::Add);
            assert_eq!(integer_value(left), 1);
            assert_eq!(integer_value(right), 2);
        }
        other => panic!("expected parenthesized expression, found {other:?}"),
    }
    assert!(matches!(
        remember_value(&output, 12).kind,
        ExpressionKind::This
    ));
    assert!(matches!(
        remember_value(&output, 13).kind,
        ExpressionKind::Literal(Literal::Nothing)
    ));
    assert!(matches!(
        remember_value(&output, 14).kind,
        ExpressionKind::Literal(Literal::None)
    ));
    assert!(matches!(
        remember_value(&output, 15).kind,
        ExpressionKind::Literal(Literal::Truth(true))
    ));
    match &remember_value(&output, 16).kind {
        ExpressionKind::Literal(Literal::Decimal(value)) => assert_eq!(value.to_f64(), 1.5),
        other => panic!("expected decimal literal, found {other:?}"),
    }
    match &remember_value(&output, 17).kind {
        ExpressionKind::Literal(Literal::Decimal(value)) => assert_eq!(value.to_f64(), 2.0),
        other => panic!("expected decimal literal, found {other:?}"),
    }

    match &remember_value(&output, 18).kind {
        ExpressionKind::Call { callee, arguments } => {
            match &callee.kind {
                ExpressionKind::Field { receiver, field } => {
                    assert_eq!(identifier_name(receiver), "Shape");
                    assert_eq!(field.name, "circle");
                }
                other => panic!("expected Shape.circle path, found {other:?}"),
            }
            assert_eq!(arguments.len(), 1);
            assert_eq!(arguments[0].name.as_ref().unwrap().name, "radius");
            assert_eq!(integer_value(&arguments[0].value), 1);
        }
        other => panic!("expected named-argument call, found {other:?}"),
    }
    match &remember_value(&output, 19).kind {
        ExpressionKind::Call { callee, arguments } => {
            match &callee.kind {
                ExpressionKind::Field { receiver, field } => {
                    assert_eq!(identifier_name(receiver), "geo");
                    assert_eq!(field.name, "Rectangle");
                }
                other => panic!("expected geo.Rectangle path, found {other:?}"),
            }
            assert_eq!(arguments.len(), 2);
            assert!(arguments.iter().all(|argument| argument.name.is_none()));
            assert_eq!(integer_value(&arguments[0].value), 1);
            assert_eq!(integer_value(&arguments[1].value), 2);
        }
        other => panic!("expected constructor call, found {other:?}"),
    }
    match &remember_value(&output, 20).kind {
        ExpressionKind::Index { receiver, index } => {
            assert_eq!(integer_value(index), 0);
            match &receiver.kind {
                ExpressionKind::Field { receiver, field } => {
                    assert_eq!(field.name, "field");
                    match &receiver.kind {
                        ExpressionKind::Call { callee, arguments } => {
                            assert_eq!(arguments.len(), 1);
                            assert_eq!(integer_value(&arguments[0].value), 1);
                            match &callee.kind {
                                ExpressionKind::Field { receiver, field } => {
                                    assert_eq!(identifier_name(receiver), "object");
                                    assert_eq!(field.name, "method");
                                }
                                other => panic!("expected object.method, found {other:?}"),
                            }
                        }
                        other => panic!("expected method call, found {other:?}"),
                    }
                }
                other => panic!("expected .field postfix, found {other:?}"),
            }
        }
        other => panic!("expected indexed postfix, found {other:?}"),
    }
    match &remember_value(&output, 21).kind {
        ExpressionKind::Field { receiver, field } => {
            assert_eq!(identifier_name(receiver), "Shape");
            assert_eq!(field.name, "point");
        }
        other => panic!("expected Shape.point path, found {other:?}"),
    }
    match &remember_value(&output, 22).kind {
        ExpressionKind::Index { receiver, index } => {
            assert_eq!(identifier_name(index), "name");
            match &receiver.kind {
                ExpressionKind::Field { receiver, field } => {
                    assert_eq!(identifier_name(receiver), "object");
                    assert_eq!(field.name, "child");
                }
                other => panic!("expected .child postfix, found {other:?}"),
            }
        }
        other => panic!("expected indexed postfix, found {other:?}"),
    }
}

#[test]
fn closures_parse_expression_and_block_bodies() {
    let source = "\
define f giving nothing
    remember a = taking giving produce(1)
    remember b = taking x as whole number and y giving x plus y
    remember c = taking value as changing Node
        inspect value
        case some(inner)
            show inner
        otherwise
            show 0
        end
        set value.x to 1
    end
    remember d = taking
        show 1
    end
end
";
    let output = parse_ok(source);

    match &remember_value(&output, 0).kind {
        ExpressionKind::Closure(closure) => {
            assert!(closure.parameters.is_empty());
            match &closure.body {
                ClosureBody::Expression(expression) => {
                    assert!(matches!(expression.kind, ExpressionKind::Call { .. }));
                }
                other => panic!("expected expression body, found {other:?}"),
            }
        }
        other => panic!("expected closure, found {other:?}"),
    }
    match &remember_value(&output, 1).kind {
        ExpressionKind::Closure(closure) => {
            assert_eq!(closure.parameters.len(), 2);
            assert_eq!(closure.parameters[0].name.name, "x");
            assert!(matches!(
                closure.parameters[0].ty.as_ref().unwrap().kind,
                TypeKind::WholeNumber
            ));
            assert_eq!(closure.parameters[1].name.name, "y");
            assert!(closure.parameters[1].ty.is_none());
            match &closure.body {
                ClosureBody::Expression(expression) => {
                    let (operator, left, right) = binary(expression);
                    assert_eq!(operator, BinaryOperator::Add);
                    assert_eq!(identifier_name(left), "x");
                    assert_eq!(identifier_name(right), "y");
                }
                other => panic!("expected expression body, found {other:?}"),
            }
        }
        other => panic!("expected closure, found {other:?}"),
    }
    match &remember_value(&output, 2).kind {
        ExpressionKind::Closure(closure) => {
            assert_eq!(closure.parameters.len(), 1);
            assert_eq!(closure.parameters[0].name.name, "value");
            match &closure.parameters[0].ty.as_ref().unwrap().kind {
                TypeKind::Changing(inner) => {
                    assert!(matches!(inner.kind, TypeKind::Named { .. }));
                }
                other => panic!("expected changing type, found {other:?}"),
            }
            match &closure.body {
                ClosureBody::Block(block) => {
                    assert_eq!(block.statements.len(), 2);
                    assert!(matches!(
                        block.statements[0].kind,
                        StatementKind::Inspect(_)
                    ));
                    assert!(matches!(block.statements[1].kind, StatementKind::Set(_)));
                }
                other => panic!("expected block body, found {other:?}"),
            }
        }
        other => panic!("expected closure, found {other:?}"),
    }
    match &remember_value(&output, 3).kind {
        ExpressionKind::Closure(closure) => {
            assert!(closure.parameters.is_empty());
            match &closure.body {
                ClosureBody::Block(block) => assert_eq!(block.statements.len(), 1),
                other => panic!("expected block body, found {other:?}"),
            }
        }
        other => panic!("expected closure, found {other:?}"),
    }
}

#[test]
fn patterns_cover_all_grammar_forms() {
    let source = "\
define f giving nothing
    inspect value
    case box(inner)
        show 1
    case some(x)
        show 2
    case none
        show 3
    case success(ok)
        show 4
    case failure(error)
        show 5
    case Shape.circle(radius)
        show 6
    case Shape.point
        show 7
    case geo.Rectangle(width, height)
        show 8
    case 42
        show 9
    case minus 7
        show 10
    case 3.5
        show 11
    case minus 0.25
        show 12
    case \"text\"
        show 13
    case true
        show 14
    case false
        show 15
    case binding
        show 16
    end
end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert_eq!(inspect.cases.len(), 16);
    let pattern_sources = [
        "box(inner)",
        "some(x)",
        "none",
        "success(ok)",
        "failure(error)",
        "Shape.circle(radius)",
        "Shape.point",
        "geo.Rectangle(width, height)",
        "42",
        "minus 7",
        "3.5",
        "minus 0.25",
        "\"text\"",
        "true",
        "false",
        "binding",
    ];
    for (case, expected_source) in inspect.cases.iter().zip(pattern_sources) {
        assert_eq!(slice(source, case.pattern.span), expected_source);
    }

    assert!(matches!(
        &inspect.cases[0].pattern.kind,
        PatternKind::Box(inner) if matches!(inner.kind, PatternKind::Identifier(_))
    ));
    assert!(matches!(
        &inspect.cases[1].pattern.kind,
        PatternKind::Some(inner) if matches!(inner.kind, PatternKind::Identifier(_))
    ));
    assert!(matches!(inspect.cases[2].pattern.kind, PatternKind::None));
    assert!(matches!(
        &inspect.cases[3].pattern.kind,
        PatternKind::Success(inner) if matches!(inner.kind, PatternKind::Identifier(_))
    ));
    assert!(matches!(
        &inspect.cases[4].pattern.kind,
        PatternKind::Failure(inner) if matches!(inner.kind, PatternKind::Identifier(_))
    ));
    match &inspect.cases[5].pattern.kind {
        PatternKind::Constructor { name, arguments } => {
            assert_eq!(
                name.segments
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>(),
                ["Shape", "circle"]
            );
            assert_eq!(arguments.len(), 1);
            assert!(matches!(arguments[0].kind, PatternKind::Identifier(_)));
        }
        other => panic!("expected constructor pattern, found {other:?}"),
    }
    match &inspect.cases[6].pattern.kind {
        PatternKind::Constructor { name, arguments } => {
            assert_eq!(
                name.segments
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>(),
                ["Shape", "point"]
            );
            assert!(arguments.is_empty());
        }
        other => panic!("expected zero-field constructor pattern, found {other:?}"),
    }
    match &inspect.cases[7].pattern.kind {
        PatternKind::Constructor { name, arguments } => {
            assert_eq!(name.segments.len(), 2);
            assert_eq!(arguments.len(), 2);
        }
        other => panic!("expected two-field constructor pattern, found {other:?}"),
    }
    assert!(matches!(
        inspect.cases[8].pattern.kind,
        PatternKind::Literal(PatternLiteral::Integer {
            negative: false,
            value: 42
        })
    ));
    assert!(matches!(
        inspect.cases[9].pattern.kind,
        PatternKind::Literal(PatternLiteral::Integer {
            negative: true,
            value: 7
        })
    ));
    assert!(matches!(
        &inspect.cases[10].pattern.kind,
        PatternKind::Literal(PatternLiteral::Decimal { negative: false, value })
            if value.to_f64() == 3.5
    ));
    assert!(matches!(
        &inspect.cases[11].pattern.kind,
        PatternKind::Literal(PatternLiteral::Decimal { negative: true, value })
            if value.to_f64() == 0.25
    ));
    assert!(matches!(
        &inspect.cases[12].pattern.kind,
        PatternKind::Literal(PatternLiteral::Text(text)) if text == "text"
    ));
    assert!(matches!(
        inspect.cases[13].pattern.kind,
        PatternKind::Literal(PatternLiteral::Truth(true))
    ));
    assert!(matches!(
        inspect.cases[14].pattern.kind,
        PatternKind::Literal(PatternLiteral::Truth(false))
    ));
    match &inspect.cases[15].pattern.kind {
        PatternKind::Identifier(identifier) => assert_eq!(identifier.name, "binding"),
        other => panic!("expected binding pattern, found {other:?}"),
    }
}

#[test]
fn malformed_expressions_report_specific_diagnostics() {
    let cases = [
        ("show (1 plus)\n", "E0105", ")"),
        ("show f(1\n", "E0100", "end"),
        ("show [1,]\n", "E0105", "]"),
        ("show [1, 2\n", "E0100", "end"),
        ("show f(x = )\n", "E0105", ")"),
        ("show alpha is bigger\n", "E0100", "bigger"),
        ("show alpha is equal beta\n", "E0100", "beta"),
        ("show 1 shifted sideways 2\n", "E0100", "sideways"),
        ("show 1 multiplied omega\n", "E0100", "omega"),
        ("show 1 joined omega\n", "E0100", "omega"),
        ("show 1 bitwise omega\n", "E0100", "omega"),
        ("show bitwise 1\n", "E0100", "1"),
        ("show convert 1\n", "E0100", "end"),
        ("show convert 1 to\n", "E0102", "end"),
        ("show load slot\n", "E0100", "end"),
        ("show load slot as\n", "E0102", "end"),
        ("show null\n", "E0100", "end"),
        ("show null pointer\n", "E0100", "end"),
        ("show null pointer to\n", "E0102", "end"),
        ("show address\n", "E0100", "end"),
        ("show address of\n", "E0108", "end"),
        ("show some 1\n", "E0100", "1"),
        ("set to 1\n", "E0108", "to"),
        ("set x. to 1\n", "E0101", "to"),
        ("set x[0 to 1\n", "E0100", "to"),
        ("remember c = taking x and giving 1\n", "E0101", "giving"),
        ("remember c = taking x as giving 1\n", "E0102", "giving"),
    ];

    for (fragment, code, needle) in cases {
        let source = format!("define f giving nothing\n    {fragment}end\n");
        let output = parse_direct(&source);
        let summary = diag_summary(&output);
        assert_eq!(
            summary.len(),
            1,
            "fragment {fragment:?}: expected one diagnostic, got {summary:?}\n{}",
            render(&output.diagnostics, &source)
        );
        assert_eq!(summary[0].0, code, "fragment {fragment:?}");
        let start = source
            .find(needle)
            .unwrap_or_else(|| panic!("needle {needle:?} in {source:?}"))
            as u32;
        if needle == "end" || needle == "giving" {
            // The wrapper header or footer shares this spelling; use the
            // occurrence inside the fragment.
            let last = source.rfind(needle).expect("needle") as u32;
            assert_eq!(summary[0].1, last, "fragment {fragment:?}");
        } else {
            assert_eq!(summary[0].1, start, "fragment {fragment:?}");
        }
        assert_eq!(
            slice(&source, Span::new(FILE, summary[0].1, summary[0].2)),
            needle,
            "fragment {fragment:?}"
        );
    }
}

#[test]
fn malformed_patterns_report_specific_diagnostics_and_recover() {
    let source = "\
define f giving nothing
    inspect value
    case some x
        show 1
    end
end
";
    let output = parse_direct(source);
    let x = source.find('x').expect("x") as u32;
    assert_eq!(diag_summary(&output), vec![("E0100", x, x + 1)]);
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert_eq!(inspect.cases.len(), 1);
    assert_eq!(slice(source, inspect.cases[0].pattern.span), "some");

    let source = "\
define f giving nothing
    inspect value
    case Shape.
        show 1
    end
end
";
    let output = parse_direct(source);
    let show = source.find("show").expect("show") as u32;
    assert_eq!(diag_summary(&output), vec![("E0101", show, show + 4)]);

    for pattern in ["Shape.circle()", "Shape.pair(x,)", "minus"] {
        let source = format!(
            "define f giving nothing\n    inspect value\n    case {pattern}\n        show 1\n    end\nend\n"
        );
        let output = parse_direct(&source);
        let summary = diag_summary(&output);
        assert_eq!(
            summary.len(),
            1,
            "pattern {pattern:?}: expected one diagnostic, got {summary:?}\n{}",
            render(&output.diagnostics, &source)
        );
        assert_eq!(summary[0].0, "E0107", "pattern {pattern:?}");
        let expected_needle = match pattern {
            "Shape.circle()" | "Shape.pair(x,)" => ")",
            "minus" => "show",
            _ => unreachable!(),
        };
        let at = source.find(expected_needle).expect("needle") as u32;
        assert_eq!(summary[0].1, at, "pattern {pattern:?}");
    }
}

#[test]
fn non_associative_comparisons_reject_chaining() {
    let source = "\
define f giving nothing
    show 1 is less than 2 is less than 3
end
";
    let output = parse_direct(source);
    let second_is = source.rfind("is").expect("second is") as u32;
    assert_eq!(
        diag_summary(&output),
        vec![("E0103", second_is, second_is + 2)]
    );

    let source = "\
define f giving nothing
    show 1 is less than 2 and 3 is less than 4 is less than 5
end
";
    let output = parse_direct(source);
    let third_is = source.rfind("is").expect("third is") as u32;
    assert_eq!(
        diag_summary(&output),
        vec![("E0103", third_is, third_is + 2)]
    );
}

#[test]
fn excessively_nested_expressions_report_e0106_and_recover() {
    let mut expression = String::new();
    for _ in 0..70 {
        expression.push('(');
    }
    expression.push('1');
    for _ in 0..70 {
        expression.push(')');
    }
    let source = format!(
        "define f giving nothing\n    remember deep = {expression}\n    show after\nend\ndefine later giving nothing\nend\n"
    );
    let output = parse_direct(&source);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 1, "{summary:?}");
    assert_eq!(summary[0].0, "E0106");
    assert_eq!(
        slice(&source, Span::new(FILE, summary[0].1, summary[0].2)),
        "("
    );
    assert_eq!(output.module.declarations.len(), 2);
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 2);
    assert_eq!(statement_expression(&body.statements[1], &source), "after");

    let mut unary = String::from("define f giving nothing\n    show ");
    for _ in 0..70 {
        unary.push_str("not ");
    }
    unary.push_str("true\n    show after\nend\n");
    let output = parse_direct(&unary);
    let summary = diag_summary(&output);
    assert_eq!(summary.len(), 1, "{summary:?}");
    assert_eq!(summary[0].0, "E0106");
    assert_eq!(
        slice(&unary, Span::new(FILE, summary[0].1, summary[0].2)),
        "not"
    );
    let body = function_body(&output, 0);
    assert_eq!(body.statements.len(), 2);
}

#[test]
fn comparisons_cover_all_phrases_and_not_binds_outside_them() {
    let source = "\
define f giving nothing
    remember c1 = value is equal to 1
    remember c2 = value is not equal to 1
    remember c3 = value is less than 1
    remember c4 = value is greater than 1
    remember c5 = value is at most 1
    remember c6 = value is at least 1
    remember c7 = not value is equal to 1
end
";
    let output = parse_ok(source);
    let expected = [
        BinaryOperator::Equal,
        BinaryOperator::NotEqual,
        BinaryOperator::LessThan,
        BinaryOperator::GreaterThan,
        BinaryOperator::AtMost,
        BinaryOperator::AtLeast,
    ];
    for (index, operator) in expected.into_iter().enumerate() {
        let (actual, left, right) = binary(remember_value(&output, index));
        assert_eq!(actual, operator);
        assert_eq!(identifier_name(left), "value");
        assert_eq!(integer_value(right), 1);
    }
    match &remember_value(&output, 6).kind {
        ExpressionKind::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => {
            let (operator, left, right) = binary(operand);
            assert_eq!(operator, BinaryOperator::Equal);
            assert_eq!(identifier_name(left), "value");
            assert_eq!(integer_value(right), 1);
        }
        other => panic!("expected not around comparison, found {other:?}"),
    }
}

#[test]
fn not_is_rejected_on_the_right_of_comparison() {
    let source = "\
define f giving nothing
    show alpha is equal to not beta
end
";
    let output = parse_direct(source);
    let at = source.rfind("not").expect("not in expression") as u32;
    assert_eq!(diag_summary(&output), vec![("E0105", at, at + 3)]);
}

#[test]
fn unqualified_pattern_call_splits_as_binding_and_expression_statement() {
    let source = "\
define f giving nothing
    inspect value
    case foo(x)
        show 1
    end
end
";
    let output = parse_ok(source);
    let body = function_body(&output, 0);
    let inspect = expect_kind!(&body.statements[0], Inspect);
    assert_eq!(inspect.cases.len(), 1);
    assert_eq!(slice(source, inspect.cases[0].pattern.span), "foo");
    match &inspect.cases[0].pattern.kind {
        PatternKind::Identifier(identifier) => assert_eq!(identifier.name, "foo"),
        other => panic!("expected binding pattern, found {other:?}"),
    }
    assert_eq!(inspect.cases[0].block.statements.len(), 2);
    match &inspect.cases[0].block.statements[0].kind {
        StatementKind::Expression(expression) => {
            assert_eq!(slice(source, expression.span), "(x)");
            match &expression.kind {
                ExpressionKind::Parenthesized(inner) => {
                    assert_eq!(identifier_name(inner), "x");
                }
                other => panic!("expected parenthesized expression, found {other:?}"),
            }
        }
        other => panic!("expected expression statement, found {other:?}"),
    }
}

#[test]
fn multiple_syntax_errors_report_all_and_recover_later_declarations() {
    let source = "\
define first giving nothing
    remember = 1
    show (1 plus)
end
define second giving
end
constant THIRD =
define after giving nothing
    show 1
end
";
    let output = parse_direct(source);
    let codes: Vec<&str> = diag_summary(&output)
        .into_iter()
        .map(|(code, _, _)| code)
        .collect();
    assert_eq!(codes, ["E0101", "E0105", "E0102", "E0105"]);
    assert_eq!(output.module.declarations.len(), 3);
    assert!(matches!(
        output.module.declarations[0].kind,
        DeclarationKind::Function(_)
    ));
    assert!(matches!(
        output.module.declarations[1].kind,
        DeclarationKind::Constant(_)
    ));
    let DeclarationKind::Function(after) = &output.module.declarations[2].kind else {
        panic!("expected recovered final function");
    };
    assert_eq!(after.name.name, "after");
    assert_eq!(after.body.statements.len(), 1);
}
