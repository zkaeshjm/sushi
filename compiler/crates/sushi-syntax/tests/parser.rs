use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::{DiagnosticBag, HumanRenderer, Severity, codes};
use sushi_source::{FileId, SourceMap, Span};
use sushi_syntax::{
    DeclarationKind, Keyword, ParseOutput, ReceiverMode, TypeKind, Visibility, parse, parse_file,
};

const FILE: FileId = FileId::from_raw(0);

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
    assert_eq!(
        slice(source, function.body.content_span),
        "give back value\n"
    );
    assert_eq!(slice(source, function.body.end_span.unwrap()), "end");
    assert!(function.body.span.start() <= function.body.content_span.start());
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
    assert_eq!(slice(source, second.body.content_span), "");
    assert!(first.body.content_span.end() <= second.name.span.start());
    assert!(slice(source, first.body.content_span).contains("taking giving produce(1, 2)"));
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
