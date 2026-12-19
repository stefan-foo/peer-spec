//! Variation markup (SPEC-024 design §19, REQ-230.2–.4): which revisions hold variations, the
//! served copy of one alternative and the source Keep this writes. Keep this through the agent's
//! copy is tested with the results (`results_tests.rs`), which run agent turns.
use super::*;

/// A screen whose button the agent replaced with three alternatives, in the order 2, 1, 3.
const VARIED: &str = "<!doctype html>
<html>
<body>
<main>
<div class=\"choices\" data-ps-variants>
  <button data-ps-variant=\"2\" class=\"pay two\">Pay two</button>
  <button class=\"pay one\" data-ps-variant='1'>Pay one</button>
  <a href=\"#pay\" data-ps-variant=3>Pay three</a>
</div>
</main>
</body>
</html>
";

fn map(text: &str) -> SourceMap<'_> {
    SourceMap::parse(text).unwrap()
}

fn variations(text: &str) -> Variations {
    match check(&map(text)) {
        VariationShape::Variations(variations) => variations,
        VariationShape::NotVariations => panic!("variations expected in {text}"),
    }
}

#[test]
fn three_numbered_alternatives_in_one_wrapper_are_variations() {
    assert!(holds_variations(VARIED));
    // Elements nested inside an alternative do not count as alternatives.
    let nested = VARIED.replace(">Pay one<", "><span>Pay</span> one<");
    assert!(holds_variations(&nested));
}

#[test]
fn missing_or_malformed_markup_is_not_variations() {
    for (case, text) in [
        (
            "no markup",
            VARIED
                .replace(" data-ps-variants", "")
                .replace("data-ps-variant", "data-x"),
        ),
        ("no wrapper", VARIED.replace(" data-ps-variants", "")),
        (
            "two wrappers",
            VARIED.replace(
                "<main>",
                "<main><div data-ps-variants><p data-ps-variant=\"1\">x</p></div>",
            ),
        ),
        (
            "a number twice",
            VARIED.replace("data-ps-variant=3", "data-ps-variant=\"1\""),
        ),
        (
            "a number out of range",
            VARIED.replace("data-ps-variant=3", "data-ps-variant=\"4\""),
        ),
        (
            "not a number",
            VARIED.replace("data-ps-variant=3", "data-ps-variant=\"three\""),
        ),
        (
            "two alternatives",
            VARIED.replace("  <a href=\"#pay\" data-ps-variant=3>Pay three</a>\n", ""),
        ),
        (
            "a fourth child",
            VARIED.replace("</div>\n</main>", "<p>Note</p>\n</div>\n</main>"),
        ),
        (
            "a child without a number",
            VARIED.replace(" data-ps-variant=3", ""),
        ),
        (
            "a marked element outside the wrapper",
            VARIED.replace("<main>", "<main><p data-ps-variant=\"1\">x</p>"),
        ),
        ("an unclosed wrapper", VARIED.replace("</div>\n", "")),
    ] {
        assert!(!holds_variations(&text), "{case}");
    }
    assert_eq!(check(&map("")), VariationShape::NotVariations);
}

#[test]
fn a_variant_is_one_two_or_three() {
    assert_eq!(variant_index(1).unwrap(), 0);
    assert_eq!(variant_index(3).unwrap(), 2);
    for refused in [0, 4, u8::MAX] {
        assert!(matches!(
            variant_index(refused),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
}

/// The served copy of alternative 1 shows only that alternative, at its own offsets, with no
/// variation markup; the elements around the wrapper keep theirs.
#[test]
fn the_served_copy_shows_one_alternative_without_markup() {
    let source = map(VARIED);
    let shown = variations(VARIED);
    let probe = ProbeScript::new("/view/__peerspec/probe.js").unwrap();
    let served = shown.served_copy(&source, 0, Some(&probe));
    assert!(served.contains("Pay one"));
    assert!(!served.contains("Pay two"));
    assert!(!served.contains("Pay three"));
    assert!(!served.contains("data-ps-variant"));
    assert!(!served.contains("class=\"choices\""));
    let one = VARIED.find("<button class=\"pay one\"").unwrap();
    assert!(served.contains(&format!(
        "<button data-ps-at=\"{one}\" class=\"pay one\">Pay one</button>"
    )));
    let main = VARIED.find("<main>").unwrap();
    assert!(served.contains(&format!("<main data-ps-at=\"{main}\">")));
    assert!(served.contains(probe.markup()));

    // Alternative 3 is an unquoted, last attribute.
    let three = shown.served_copy(&source, 2, None);
    let at = VARIED.find("<a href").unwrap();
    assert!(three.contains(&format!(
        "<a data-ps-at=\"{at}\" href=\"#pay\">Pay three</a>"
    )));
    assert!(!three.contains("Pay one"));
}

/// Keep this replaces the wrapper with the chosen alternative without its marker and keeps every
/// other byte.
#[test]
fn the_kept_source_holds_only_the_chosen_alternative() {
    let source = map(VARIED);
    let kept = variations(VARIED).kept(&source, 1);
    let expected = VARIED.replace(
        "<div class=\"choices\" data-ps-variants>
  <button data-ps-variant=\"2\" class=\"pay two\">Pay two</button>
  <button class=\"pay one\" data-ps-variant='1'>Pay one</button>
  <a href=\"#pay\" data-ps-variant=3>Pay three</a>
</div>",
        "<button class=\"pay two\">Pay two</button>",
    );
    assert_eq!(kept, expected);
    assert!(!kept.contains("data-ps-"));
    assert!(!holds_variations(&kept));
}
