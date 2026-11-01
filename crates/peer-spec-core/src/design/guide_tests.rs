//! The design guide: its canvas part (SPEC-024 REQ-187.2, D39), the variation markup (REQ-230.2)
//! and the `/design` flow.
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
        "2 changes the structure",
        "keeps the selected element's id",
        "<style> inside it, never in the head",
        "the page's scripts stay outside it",
    ] {
        assert!(guide.contains(expected), "{expected}");
    }
}

/// Only a Variations request writes the variation markup the core checks; every other turn,
/// `/design` and Variations sent from a canvas (which writes new screens) are told to write none.
#[test]
fn only_the_variations_instruction_writes_variation_markup() {
    for action in [
        DesignAction::Describe,
        DesignAction::Polish,
        DesignAction::ComponentEdit,
        DesignAction::ComponentUse,
        DesignAction::AddStates,
        DesignAction::FillContent,
        DesignAction::CheckSizes,
        DesignAction::NewScreen,
    ] {
        let guide = design_guide(action);
        assert!(!guide.contains("data-ps-variants"), "{action:?}");
        assert!(guide.contains("Write no data-ps- attribute"), "{action:?}");
    }
    assert!(!project_design_guide().contains("data-ps-variants"));
    let canvas = canvas_variations_guide(false);
    assert!(!canvas.contains("data-ps-variants"));
    for expected in [
        "-v1, -v2 and -v3",
        "Leave the screen itself unchanged",
        "2 changes the structure",
        "Variations of <screen name>",
        "gap of 80 pixels",
        "before every other node",
        "JSON Canvas 1.0",
    ] {
        assert!(canvas.contains(expected), "{expected}");
    }
}

/// A look-again turn of Variations keeps the alternatives it wrote instead of wrapping them
/// again, which would leave no valid markup; other look-again turns are not told so.
#[test]
fn a_variations_look_again_keeps_its_one_wrapper() {
    let again = look_again_guide(DesignAction::Variations);
    assert!(again.starts_with(&design_guide(DesignAction::Variations)));
    assert!(again.contains("never wrap them again"));
    assert!(!look_again_guide(DesignAction::Describe).contains("never wrap them again"));
    assert!(!canvas_variations_guide(true).contains("never wrap them again"));
}

/// `/design` brainstorms directions as screens of their own on the canvas and keeps the design
/// document listing what a later turn needs to build the app.
#[test]
fn design_command_directions_are_separate_screens_and_the_design_document_lists_them() {
    let guide = design_guide(DesignAction::NewScreen);
    for expected in [
        "write each direction as its own screen file",
        "never write variation markup",
        "design document listing the screens, their states, the tokens and the flow",
        "same custom property names and values",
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
