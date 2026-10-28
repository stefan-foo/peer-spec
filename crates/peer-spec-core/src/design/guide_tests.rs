//! The design guide: its canvas part (SPEC-024 REQ-187.2, D39) and the variation markup (REQ-230.2).
use super::*;

/// A canvas turn's guide is the action's guide followed by the canvas format, which names the
/// node kinds, steps and both `peerspec` keys an agent may write.
#[test]
fn the_canvas_format_follows_the_action_guide() {
    let guide = with_canvas_format(design_guide(DesignAction::Describe));
    let (action, format) = guide.split_once("\n\nCanvas files use").unwrap();
    assert_eq!(action, design_guide(DesignAction::Describe));
    for expected in [
        "JSON Canvas 1.0",
        "\"group\" node is a section",
        "\"file\" node is a screen",
        "\"subpath\"",
        "\"peerspec\": {\"from\": \"<CSS selector>\"}",
        "\"peerspec\": {\"version\": 1, \"start\": \"<node id>\"}",
        "put a new section before every other node",
        "unknown ones included",
    ] {
        assert!(format.contains(expected), "{expected}");
    }
}

/// SPEC-024 REQ-230.2: a Variations turn is told the wrapper and the three numbered alternatives
/// that the core checks, and that the kept one stands on its own.
#[test]
fn the_variations_guide_names_the_markup_the_core_checks() {
    let guide = design_guide(DesignAction::Variations);
    for expected in [
        "data-ps-variants",
        "data-ps-variant=\"1\", \"2\" or \"3\"",
        "exactly three alternatives",
        "each must stand on its own",
    ] {
        assert!(guide.contains(expected), "{expected}");
    }
}

/// The command is a complete leading word, never an incidental mention or a path prefix.
#[test]
fn design_command_boundaries() {
    for body in ["/design", "/design Checkout", " /design\nCheckout"] {
        assert!(is_design_command(body), "{body}");
    }
    for body in [
        "/designer Checkout",
        "/design/app.canvas",
        "Use /design",
        "`/design`",
        "",
    ] {
        assert!(!is_design_command(body), "{body}");
    }
}
