//! The design guide's canvas part (SPEC-024 REQ-187.2, D39).
use super::*;

/// A canvas turn's guide is the action's guide followed by the canvas format, which names the
/// node kinds, steps and both `peerspec` keys an agent may write.
#[test]
fn the_canvas_format_follows_the_action_guide() {
    let guide = with_canvas_format(design_guide(DesignAction::Describe));
    let (action, format) = guide
        .split_once("\n\nThis request comes from a canvas")
        .unwrap();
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
