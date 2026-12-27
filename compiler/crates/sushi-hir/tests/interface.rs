use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::{ModuleInterface, Type, collect_module_interface, standard_modules};
use sushi_source::FileId;
use sushi_syntax::{ast::DeclarationKind, parse};

const FILE: FileId = FileId::from_raw(0);
fn interfaces(
    source: &str,
    name: &str,
    catalog: &BTreeMap<String, ModuleInterface>,
) -> (sushi_syntax::ast::Module, ModuleInterface, DiagnosticBag) {
    let parsed = parse(source, FILE);
    assert!(
        parsed.diagnostics.is_empty(),
        "syntax must pass for {source:?}: {:?}",
        parsed
            .diagnostics
            .iter()
            .map(|d| (d.code.as_str(), d.message.clone()))
            .collect::<Vec<_>>()
    );
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, name, catalog, &mut bag);
    (parsed.module, interface, bag)
}

#[test]
fn interfaces_resolve_declarations_types_contracts_and_imports() {
    let geometry_source = "\
public define structure Rectangle
    width is decimal
    height is decimal
end
private define structure Hidden
    value is whole number
end
";
    let (_, geometry, diags) = interfaces(geometry_source, "geometry", &BTreeMap::new());
    assert!(diags.is_empty());
    let mut catalog = standard_modules();
    catalog.insert("geometry".to_owned(), geometry);
    let source = "\
use module geometry from \"geometry.sushi\" as geo
define contract Showable
    define show_text giving text
end
define structure Node of T
    label is text
    child is box of T
end
define choice Shape
    case circle with radius as decimal
    case point
end
define helper with value as borrowed option of array of byte with 4 giving option of whole number
end
implement Showable for Node of whole number
    define show_text giving text
        give back this.label
    end
end
constant LIMIT as natural number = 4
";
    let (_, interface, diags) = interfaces(source, "main", &catalog);
    assert!(
        diags.is_empty(),
        "{}",
        diags
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("; ")
    );
    assert_eq!(interface.structures["Node"].canonical, "main.Node");
    assert_eq!(interface.structures["Node"].generics.len(), 1);
    assert!(matches!(
        interface.structures["Node"].fields[1].ty,
        Type::Boxed(_)
    ));
    assert_eq!(interface.choices["Shape"].cases.len(), 2);
    assert_eq!(interface.contracts["Showable"].canonical, "main.Showable");
    assert_eq!(
        interface.functions["helper"].parameters[0].ty.to_string(),
        "borrowed option of array of byte with 4"
    );
    assert_eq!(interface.implementations.len(), 1);
    assert_eq!(interface.implementations[0].contract, "main.Showable");
    assert_eq!(interface.imports["geo"].module, "geometry");
    assert_eq!(interface.constants["LIMIT"].ty, Some(Type::NaturalNumber));

    // Qualified imported type usage.
    let source = "\
use module geometry from \"geometry.sushi\" as geo
define area with rectangle as borrowed geo.Rectangle giving decimal
    give back rectangle.width
end
";
    let (_, interface, diags) = interfaces(source, "main", &catalog);
    assert!(diags.is_empty());
    assert_eq!(
        interface.functions["area"].parameters[0].ty.to_string(),
        "borrowed geometry.Rectangle"
    );
}

#[test]
fn interface_diagnostics_cover_duplicates_unknown_types_and_modules() {
    let source = "\
define structure A
    x is Missing
    x is whole number
end
define structure A
    y is whole number
end
define f with value as Missing giving nothing
end
define f giving nothing
end
";
    let (_, _, bag) = interfaces(source, "main", &BTreeMap::new());
    let codes: Vec<&str> = bag.iter().map(|diag| diag.code.as_str()).collect();
    assert!(codes.contains(&"E0201"));
    assert!(codes.contains(&"E0202"));

    let source = "use module nope\n";
    let (_, _, bag) = interfaces(source, "main", &BTreeMap::new());
    assert_eq!(
        bag.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(),
        ["E0204"]
    );

    let source = "define structure Holder\n    boxed is box of Missing\nend\n";
    let (_, _, bag) = interfaces(source, "main", &BTreeMap::new());
    assert_eq!(
        bag.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(),
        ["E0202"]
    );
}

#[test]
fn private_imported_types_are_rejected() {
    let geometry_source = "private define structure Hidden\n    value is whole number\nend\n";
    let (_, geometry, diags) = interfaces(geometry_source, "geometry", &BTreeMap::new());
    assert!(diags.is_empty());
    let mut catalog = standard_modules();
    catalog.insert("geometry".to_owned(), geometry);
    let source = "use module geometry as geo\ndefine f with h as geo.Hidden giving nothing\nend\n";
    let (_, _, bag) = interfaces(source, "main", &catalog);
    assert_eq!(
        bag.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(),
        ["E0203"]
    );
}

#[test]
fn missing_implementation_methods_and_extra_methods_are_diagnosed() {
    let source = "\
define contract Named
    define name giving text
    define age giving whole number
end
define structure Person
    full_name is text
end
implement Named for Person
    define name giving text
        give back this.full_name
    end
    define extra giving nothing
    end
end
";
    let (_, interface, bag) = interfaces(source, "main", &BTreeMap::new());
    let codes: Vec<&str> = bag.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"E0201"), "missing method");
    assert!(codes.contains(&"E0201"), "extra method");
    let implementation = &interface.implementations[0];
    assert_eq!(implementation.methods.len(), 2);
    let _ = DeclarationKind::Constant;
}
