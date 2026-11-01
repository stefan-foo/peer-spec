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

/// Every request on places tells the agent to change them where they are and never to repeat
/// content the screen already has, the cause of a page holding the same hero several times.
#[test]
fn the_guide_edits_places_in_place_without_repeating_content() {
    for action in [DesignAction::Describe, DesignAction::Polish, DesignAction::Variations] {
        let guide = design_guide(action);
        for expected in [
            "Read the whole screen file before you change it",
            "Change each place where it is",
            "Never add a second copy of content the screen already has",
        ] {
            assert!(guide.contains(expected), "{action:?}: {expected}");
        }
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

/// A project chat's `/design` has no specification yet: its guide asks for one under a
/// specification root first, then keeps the ordinary flow rules and the canvas format.
#[test]
fn the_project_design_guide_creates_the_specification_its_designs_belong_to() {
    let guide = project_design_guide();
    for expected in [
        "create a new specification",
        "specification roots",
        "self-contained .html file in its designs/ folder",
        "For a flow, multiple screens or states",
        "JSON Canvas 1.0",
    ] {
        assert!(guide.contains(expected), "{expected}");
    }
    assert_ne!(guide, design_guide(DesignAction::NewScreen));
}
