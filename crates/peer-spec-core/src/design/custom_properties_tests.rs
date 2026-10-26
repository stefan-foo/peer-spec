//! The token scanner and value kinds; reading tokens from a project is covered in `edit_tests`.
use super::*;

/// `(name, value)` of the custom properties `css` declares on `:root` and `html`.
fn declared(css: &str) -> Vec<(&str, &str, bool)> {
    root_declarations(css, 0..css.len())
        .into_iter()
        .map(|found| {
            (
                &css[found.declaration.name.clone()],
                &css[found.declaration.value.clone()],
                found.on_root,
            )
        })
        .collect()
}

#[test]
fn only_top_level_root_and_html_rules_declare_tokens() {
    let css = "\u{feff}/* :root { --comment: 1; } */\n\
        @import url(\"x.css\");\n\
        @media (prefers-color-scheme: dark) { :root { --dark: black; } }\n\
        :root {\n  --accent: #0a84ff;\n  --font: \"A; B {}\", serif ;\n  color: red;\n  --hot: red !important;\n}\n\
        HTML { --space: 8px }\n\
        :root, html { --listed: no; }\n\
        .card { --card: no; }\n\
        :root { --empty:; --url: url(\"a;b\"); /* tail */ }\n";
    assert_eq!(
        declared(css),
        [
            ("--accent", "#0a84ff", true),
            ("--font", "\"A; B {}\", serif", true),
            ("--hot", "red", true),
            ("--space", "8px", false),
            ("--empty", "", true),
            ("--url", "url(\"a;b\")", true),
        ]
    );
}

#[test]
fn an_unclosed_rule_or_comment_ends_the_scan_without_panicking() {
    assert_eq!(declared(":root { --a: 1"), [("--a", "1", true)]);
    assert_eq!(declared(":root { --a: 1; /* open"), [("--a", "1", true)]);
    assert_eq!(declared(":root { --a: \"open"), [("--a", "\"open", true)]);
    assert!(declared("} :root").is_empty());
    assert!(declared("").is_empty());
}

#[test]
fn style_attribute_declarations_keep_their_ranges() {
    let style = " color : red;font-family:'A;B', serif ; ;broken; --x: 1 !IMPORTANT ";
    let names: Vec<(&str, &str)> = declarations(style, 0..style.len())
        .into_iter()
        .map(|found| (&style[found.name], &style[found.value]))
        .collect();
    assert_eq!(
        names,
        [
            ("color", "red"),
            ("font-family", "'A;B', serif"),
            ("--x", "1")
        ]
    );
}

#[test]
fn values_have_kinds() {
    for (value, kind) in [
        ("#0a84ff", CustomPropertyKind::Colour),
        ("#FFF", CustomPropertyKind::Colour),
        ("#ffff", CustomPropertyKind::Colour),
        ("#12345", CustomPropertyKind::Other),
        ("rgb(0 0 0 / 50%)", CustomPropertyKind::Colour),
        ("oklch(70% 0.1 200)", CustomPropertyKind::Colour),
        ("RebeccaPurple", CustomPropertyKind::Colour),
        ("transparent", CustomPropertyKind::Colour),
        ("8px", CustomPropertyKind::Length),
        ("-0.5rem", CustomPropertyKind::Length),
        (".75em", CustomPropertyKind::Length),
        ("50%", CustomPropertyKind::Length),
        ("0", CustomPropertyKind::Length),
        ("12", CustomPropertyKind::Other),
        ("1.2.3px", CustomPropertyKind::Other),
        ("calc(1px + 2px)", CustomPropertyKind::Other),
        ("\"Inter\", sans-serif", CustomPropertyKind::Other),
        ("var(--accent)", CustomPropertyKind::Other),
        ("", CustomPropertyKind::Other),
    ] {
        assert_eq!(kind_of(value), kind, "{value}");
    }
    assert!(NAMED_COLOURS.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn only_relative_paths_are_local_references() {
    for (href, expected) in [
        ("theme.css", Some("theme.css")),
        (" ../brand/tokens.css?v=2#x ", Some("../brand/tokens.css")),
        ("https://fonts.googleapis.com/css", None),
        ("//cdn.example/x.css", None),
        ("/abs.css", None),
        ("c:\\x.css", None),
        ("#only", None),
        ("", None),
        ("my%20theme/%74okens.css", Some("my theme/tokens.css")),
        ("bad%zz.css", None),
        ("a%2Fb.css", None),
        ("a%5Cb.css", None),
        ("%FF.css", None),
    ] {
        assert_eq!(local_reference(href).as_deref(), expected, "{href}");
    }
}

#[test]
fn escapes_stray_closers_and_nested_rules_keep_later_declarations() {
    // An escaped brace outside a string is part of the value.
    assert_eq!(
        declared(":root{--icon:\\}; --brand:red}"),
        [("--icon", "\\}", true), ("--brand", "red", true)]
    );
    // A stray closer in a selector is an ordinary character: the rule is not `:root`, and
    // the rules after it are read.
    assert_eq!(
        declared("a) b] c} { --no: 1 } :root { --yes: 2 }"),
        [("--yes", "2", true)]
    );
    // ... and in a value, the `;` still ends it.
    assert_eq!(
        declared(":root { --a: x); --b: y] ; --c: z }"),
        [("--a", "x)", true), ("--b", "y]", true), ("--c", "z", true)]
    );
    // A nested rule without `;` ends with its block; a custom property's value may hold one.
    assert_eq!(
        declared(":root { --a: 1; a:hover { color: red } --b: 2; --c: { x: y }; --d: 3 }"),
        [
            ("--a", "1", true),
            ("--b", "2", true),
            ("--c", "{ x: y }", true),
            ("--d", "3", true)
        ]
    );
    // A closer inside a parenthesised block does not close the rule.
    assert_eq!(
        declared(":root { --a: (}); --b: 2 }"),
        [("--a", "(})", true), ("--b", "2", true)]
    );
}

#[test]
fn an_important_declaration_wins_the_cascade() {
    let listed = |css: &str| {
        stylesheet_properties(css, &TokenSource::Design)
            .into_iter()
            .map(|property| (property.name, property.value))
            .collect::<Vec<_>>()
    };
    let token = |name: &str, value: &str| vec![(name.to_owned(), value.to_owned())];
    assert_eq!(
        listed(":root { --a: red !important } :root { --a: blue }"),
        token("--a", "red")
    );
    assert_eq!(
        listed(":root { --a: red } html { --a: blue !important }"),
        token("--a", "blue")
    );
    assert_eq!(
        listed("html { --a: red !important } :root { --a: blue !important }"),
        token("--a", "blue")
    );
    assert_eq!(
        listed(":root { --a: red } html { --a: blue }"),
        token("--a", "red")
    );
}
