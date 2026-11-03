//! The design context of option previews (SPEC-035 T13): what of a design it carries, its bound
//! and the place's size. Reading it for a design discussion is covered in `requests_tests`.
use super::*;
use serde_json::{Value, json};

const DESIGN: &str = "<!doctype html>
<html class=\"theme-dark\" lang=\"en\">
<head>
<style>:root { --accent: #0a84ff; } button { color: var(--accent); }</style>
<link rel=\"stylesheet\" href=\"theme.css\">
<link rel=\"alternate stylesheet\" href=\"print.css\">
<link rel=\"stylesheet\" href=\"https://cdn.jsdelivr.net/npm/x.css\">
<script>document.body.dataset.secret = 'script text';</script>
</head>
<body class=\" app \">
<button class=\"pay\" onclick=\"pay()\">Pay now</button>
<style>.pay::after { content: \"</b>\"; }</style>
<script src=\"app.js\"></script>
</body>
</html>
";

fn context(design: &str, sheets: &[(&str, &str)]) -> (Value, Vec<String>) {
    let map = SourceMap::parse(design).unwrap();
    let mut asked = Vec::new();
    let context = OptionPreviewContext::compose(&map, 108, 64, |href| {
        asked.push(href.to_owned());
        Ok(sheets
            .iter()
            .find(|(name, _)| *name == href)
            .map(|(_, text)| (*text).to_owned()))
    })
    .unwrap();
    (serde_json::from_str(&context.json).unwrap(), asked)
}

/// The context holds the design's stylesheets in document order (inline ones and the linked ones
/// that style the frame) with `</` written so it cannot close its element, the classes of `html`
/// and `body` and the place's size; no markup, attribute or script of the design.
#[test]
fn the_context_carries_the_designs_styles_and_classes_but_no_scripts() {
    let (context, asked) = context(DESIGN, &[("theme.css", "body { background: #111; }")]);
    assert_eq!(
        asked,
        ["theme.css", "https://cdn.jsdelivr.net/npm/x.css"],
        "an alternate stylesheet is not read"
    );
    assert_eq!(
        context,
        json!({
            "styles": ":root { --accent: #0a84ff; } button { color: var(--accent); }\nbody { background: #111; }\n.pay::after { content: \"<\\/b>\"; }",
            "htmlClass": "theme-dark",
            "bodyClass": "app",
            "width": 108,
            "height": 64,
        })
    );
    let text = context.to_string();
    for absent in ["script", "secret", "onclick", "Pay now", "app.js"] {
        assert!(!text.contains(absent), "{absent}: {text}");
    }
}

/// A design without styles or classes carries only the size.
#[test]
fn a_bare_design_carries_only_the_size() {
    let (context, _) = context("<p>Plain</p>", &[]);
    assert_eq!(context, json!({"width": 108, "height": 64}));
}

/// Styles that would make the context longer than its limit are left out whole, never cut; the
/// size and classes stay.
#[test]
fn styles_over_the_limit_are_left_out_whole() {
    let large = format!(
        "a {{ color: red; }}\n{}",
        "/* padding */".repeat(MAXIMUM_OPTION_CONTEXT_BYTES as usize / 13)
    );
    let (context, _) = context(DESIGN, &[("theme.css", &large)]);
    assert_eq!(
        context,
        json!({"htmlClass": "theme-dark", "bodyClass": "app", "width": 108, "height": 64})
    );
    let map = SourceMap::parse(DESIGN).unwrap();
    let within =
        OptionPreviewContext::compose(&map, 1, 1, |_| Ok(Some("a{}".repeat(1_000)))).unwrap();
    assert!(within.json.len() <= MAXIMUM_OPTION_CONTEXT_BYTES as usize);
    assert!(within.json.contains("a{}a{}"));
}

/// A place's size is its measured box in whole pixels; without a box of at least a pixel each
/// way it is the request's viewport.
#[test]
fn the_size_is_the_places_box_else_the_viewport() {
    let viewport = DesignViewport {
        width: 393,
        height: 852,
        name: None,
    };
    let bounds = |width, height| {
        Some(DesignPlaceBox {
            x: 4.0,
            y: 8.0,
            width,
            height,
        })
    };
    assert_eq!(
        PreviewPlace::size(bounds(107.6, 44.2), &viewport),
        (108, 44)
    );
    assert_eq!(PreviewPlace::size(bounds(0.2, 44.0), &viewport), (393, 852));
    assert_eq!(PreviewPlace::size(None, &viewport), (393, 852));
}
