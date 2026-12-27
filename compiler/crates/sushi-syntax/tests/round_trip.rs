use std::fs;
use std::path::{Path, PathBuf};

use sushi_diagnostics::HumanRenderer;
use sushi_source::{FileId, SourceMap};
use sushi_syntax::{DeclarationKind, debug_print, parse};

const FILE: FileId = FileId::from_raw(0);

fn render(source: &str, output: &sushi_syntax::ParseOutput) -> String {
    let mut sources = SourceMap::new();
    let file = sources
        .add_file("<round-trip>", source)
        .expect("printed source is valid UTF-8");
    assert_eq!(file, FILE);
    HumanRenderer::new(&sources).render_all(output.diagnostics.iter())
}

fn assert_round_trips(source: &str, label: &str) -> String {
    let first = parse(source, FILE);
    assert!(
        first.diagnostics.is_empty(),
        "{label}: original source has diagnostics:\n{}",
        render(source, &first)
    );
    let printed = debug_print(&first.module, source);
    let second = parse(&printed, FILE);
    assert!(
        second.diagnostics.is_empty(),
        "{label}: printed source failed to parse:\n{}\n--- printed source ---\n{printed}",
        render(&printed, &second)
    );
    let reprinted = debug_print(&second.module, &printed);
    assert_eq!(
        printed, reprinted,
        "{label}: printing the re-parsed module changed the output"
    );
    printed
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
fn round_trip_all_example_files_through_debug_printer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let mut files = Vec::new();
    collect_sushi_files(&root, &mut files);
    files.sort();
    assert_eq!(files.len(), 36, "expected 36 example source files");

    for path in files {
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let printed = assert_round_trips(&source, &path.display().to_string());
        assert!(
            !printed.trim().is_empty(),
            "{}: printed source should not be empty",
            path.display()
        );
        assert!(
            printed.ends_with('\n'),
            "{}: printed source should end with a newline",
            path.display()
        );
    }
}

#[test]
fn round_trip_all_statement_forms_and_declarations() {
    let source = "\
## Documented module contents.
## Second doc line, with trailing spaces.  
public define showcase of T following Showable with
    value as borrowed option of T and
    items as changing list of text
giving result of whole number or text
    remember total = 0
    remember count as natural number = 1
    set total to total plus 1
    set items[0] to \"changed\"
    show \"total \" joined with convert total to text
    give back success(total)
    when total is equal to 0
        show \"zero\"
    otherwise when total is less than 0
        show \"negative\"
    otherwise
        show \"positive\"
    end
    repeat for each index from 0 to 10
        stop repeating
        continue repeating
    end
    repeat for each changing item in items
        set item to \"updated\"
    end
    repeat for each item in moving items
        show item
    end
    repeat while total is greater than 0
        set total to total minus 1
    end
    inspect moving value
    case some(number) guarded by number is greater than 0
        show number
    case Shape.circle(radius)
        show radius
    case none
        show \"none\"
    otherwise
        show \"other\"
    end
    attempt parse(value) as parsed
    otherwise problem
        show problem
    end
    attempt fallback()
    otherwise problem
        give back failure(problem)
    end
    within scratch region
        remember temporary = [1, 2, 3]
    end
    unsafe
        store 1 into address of total as whole number
    end
    notify(total)
end

define structure Point
    x is decimal
    y is decimal
end

define choice Shape
    case circle with radius as decimal
    case empty
end

define contract Showable
    define display giving text
end

implement Showable for Point
    define display giving text
        give back \"point\"
    end
end

constant LIMIT as whole number = 1 plus 2
use module geometry from \"geometry.sushi\" as geo
external \"sushi_abs\" function c_abs with value as small whole number giving small whole number
";
    let printed = assert_round_trips(source, "all statement forms");
    assert!(printed.contains("## Documented module contents.\n"));
    assert!(printed.contains(
        "public define showcase of T following Showable with value as borrowed option of T and items as changing list of text giving result of whole number or text\n"
    ));
    assert!(printed.contains("    when total is equal to 0\n"));
    assert!(printed.contains("    case some(number) guarded by number is greater than 0\n"));
}

#[test]
fn round_trip_empty_and_whitespace_modules() {
    for source in ["", "   \n\t\r\n", "# only a comment\n", "## dangling doc\n"] {
        let printed = assert_round_trips(source, "empty module");
        assert_eq!(printed, "");
    }
}

#[test]
fn round_trip_canonicalizes_expressions_and_patterns() {
    let source = "\
define f giving nothing
    # This comment is outside any expression and is not printed.
    remember value = compute( 1, # inline comment inside expression
        2 )
    show value
end
";
    let printed = assert_round_trips(source, "expression text");
    assert!(!printed.contains("# inline comment inside expression"));
    assert!(!printed.contains("outside any expression"));
    assert_eq!(
        printed,
        "define f giving nothing\n    remember value = compute(1, 2)\n    show value\nend\n"
    );
}

#[test]
fn round_trip_expressions_closures_patterns_and_literals() {
    let source = "\
constant DEC = 2.0
constant TINY = 1.0e-7
define f giving nothing
    remember value = (1 plus 2) multiplied by 3
    remember callback = taking x as whole number and y giving x plus y
    remember block = taking value as changing Node
        set value.x to 1
    end
    show not alpha and beta is greater than 2
    show Shape.circle(radius = 1)
    show [1, 2, 3]
    show [\"a\" : 1, \"b\" : 2]
    show address of this.child[0]
    show convert load slot as whole number to decimal
    show null pointer to byte
    show \"text\\n\"
    inspect value
    case some(x)
        show x
    case Shape.point
        show 0
    case Shape.circle(radius)
        show radius
    case minus 7
        show 1
    case 2.5
        show 2
    case \"label\"
        show 3
    case true
        show 4
    case binding
        show 5
    end
end
";
    let printed = assert_round_trips(source, "expression and pattern forms");
    assert!(printed.contains("constant DEC = 2.0\n"));
    assert!(printed.contains("constant TINY = 1.0e-7\n"));
    assert!(printed.contains("    remember value = (1 plus 2) multiplied by 3\n"));
    assert!(
        printed
            .contains("    remember callback = taking x as whole number and y giving x plus y\n")
    );
    assert!(printed.contains(
        "    remember block = taking value as changing Node\n        set value.x to 1\n    end\n"
    ));
    assert!(printed.contains("    show not alpha and beta is greater than 2\n"));
    assert!(printed.contains("    show Shape.circle(radius = 1)\n"));
    assert!(printed.contains("    show [1, 2, 3]\n"));
    assert!(printed.contains("    show [\"a\" : 1, \"b\" : 2]\n"));
    assert!(printed.contains("    show address of this.child[0]\n"));
    assert!(printed.contains("    show convert load slot as whole number to decimal\n"));
    assert!(printed.contains("    show null pointer to byte\n"));
    assert!(printed.contains("    show \"text\\n\"\n"));
    assert!(printed.contains("    case some(x)\n"));
    assert!(printed.contains("    case Shape.point\n"));
    assert!(printed.contains("    case Shape.circle(radius)\n"));
    assert!(printed.contains("    case minus 7\n"));
    assert!(printed.contains("    case 2.5\n"));
    assert!(printed.contains("    case \"label\"\n"));
    assert!(printed.contains("    case true\n"));
    assert!(printed.contains("    case binding\n"));
}

#[test]
fn round_trip_escapes_documentation_and_text_literals() {
    let source = "\
## Doc with \"quotes\" and \\\\ backslashes and unicode λ.
use module geometry from \"path\\\\with\\\"quotes\\n\\t\\u{1F642}\\u{7}.sushi\" as geo
external \"sym\\\"bol\\\\with\\ncontrol\\u{1F680}\" function wrapped giving nothing
define main giving nothing
    show \"text with \\\"quotes\\\" and \\\\ and \\u{1F600}\"
end
";
    let printed = assert_round_trips(source, "escaped text and docs");
    assert!(printed.contains("## Doc with \"quotes\" and \\\\ backslashes and unicode λ.\n"));
    assert!(printed.contains("use module geometry from "));

    let first = parse(source, FILE);
    let second = parse(&printed, FILE);
    let DeclarationKind::Import(first_import) = &first.module.declarations[0].kind else {
        panic!("expected import");
    };
    let DeclarationKind::Import(second_import) = &second.module.declarations[0].kind else {
        panic!("expected import");
    };
    assert_eq!(
        first_import.from_path.as_ref().expect("path").value,
        second_import.from_path.as_ref().expect("path").value
    );
    let DeclarationKind::External(first_external) = &first.module.declarations[1].kind else {
        panic!("expected external");
    };
    let DeclarationKind::External(second_external) = &second.module.declarations[1].kind else {
        panic!("expected external");
    };
    assert_eq!(first_external.symbol.value, second_external.symbol.value);
}

#[test]
fn round_trip_canonicalizes_minimal_whitespace() {
    let source = "define f giving nothing remember x=1 show x end";
    let printed = assert_round_trips(source, "minimal whitespace");
    assert_eq!(
        printed,
        "define f giving nothing\n    remember x = 1\n    show x\nend\n"
    );
}
