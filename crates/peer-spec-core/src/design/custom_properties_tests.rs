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
    ] {
        assert_eq!(local_reference(href), expected, "{href}");
    }
}
