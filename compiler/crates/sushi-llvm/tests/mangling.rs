use std::collections::BTreeMap;

use sushi_llvm::mangle_symbol;

#[test]
fn symbol_mangling_is_injective_safe_and_deterministic() {
    let names = [
        "",
        "a",
        "a_b",
        "a__b",
        "a.b",
        "a/b",
        "a-b",
        "a:b",
        "a b",
        "1abc",
        "sushi_show_whole",
        "__s",
        "__s__",
        "__impl__Displayable__main.Thing__to_text",
        "module.function",
        "module_function",
        "__sushi_mono__main.identity_1_w",
        "unicode_é_名",
        "tab\tnewline\n",
        "a.b_c-d",
    ];
    let mut seen = BTreeMap::new();
    for name in names {
        let symbol = mangle_symbol(name);
        assert!(
            symbol
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_'),
            "unsafe symbol {symbol} for {name:?}"
        );
        assert!(symbol.starts_with("__s"), "{symbol}");
        assert!(
            symbol
                .chars()
                .next()
                .is_some_and(|character| !character.is_ascii_digit()),
            "{symbol}"
        );
        assert_eq!(symbol, mangle_symbol(name), "deterministic");
        assert_eq!(
            seen.insert(symbol.clone(), name),
            None,
            "collision for {symbol}"
        );
    }
    // Punctuation and underscores must not collapse onto the same spelling.
    assert_ne!(mangle_symbol("a.b"), mangle_symbol("a_b"));
    assert_ne!(mangle_symbol("a_b"), mangle_symbol("a__b"));
    assert_ne!(mangle_symbol("a-b"), mangle_symbol("a_b"));
    assert_ne!(
        mangle_symbol("module.function"),
        mangle_symbol("module_function")
    );
}
