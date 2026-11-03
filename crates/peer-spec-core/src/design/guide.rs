//! The built-in design guide (SPEC-024 REQ-187.2): how an agent writes and changes designs that
//! Peer Spec shows. It is application context (`peerspec_design_guide`), sent with the turns that
//! act on a design request, look-again turns ([`look_again_guide`]), Design a screen and Add,
//! and the `/design` chat command, in a specification or a project chat
//! ([`project_design_guide`]). Each action adds its own instruction; Variations sent from a canvas
//! write new screens beside it ([`canvas_variations_guide`]).
//!
//! A guide comes in parts ([`DesignGuide`]): its rules and the canvas format are the same for many
//! requests, so an agent context receives each once, while the instruction belongs to the request
//! and goes with each of its turns.
use super::requests::{
    ADD_STATES_WORDING, CHECK_SIZES_WORDING, DesignAction, FILL_CONTENT_WORDING, POLISH_WORDING,
};

/// The design guide of one turn in its parts. A context keeps the rules and the canvas format
/// between turns, so a turn sends each only when the context does not hold it
/// ([`Self::turn_text`]); the instruction is the request's own and every turn of it states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DesignGuide {
    /// How designs are written here: [`GUIDE`]; for a request that names no place (`/design`,
    /// Design a screen and Add) its own opening and the `/design` flow ([`guide_for`]).
    pub rules: String,
    /// The canvas format with its example, for a turn that may change or create a canvas.
    pub canvas_format: Option<String>,
    /// What this request asks, with where its canvas node goes and the look-again instruction
    /// when they apply.
    pub instruction: String,
}

impl DesignGuide {
    /// The whole guide, as a context that holds none of it reads it.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.turn_text(true, true)
    }

    /// The guide a turn sends: the rules when `rules`, the canvas format when `canvas_format`
    /// and the guide has one, then the instruction.
    pub(crate) fn turn_text(&self, rules: bool, canvas_format: bool) -> String {
        let format = self.canvas_format.as_deref().filter(|_| canvas_format);
        [
            rules.then_some(self.rules.as_str()),
            format,
            Some(self.instruction.as_str()),
        ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// What every design turn is told: the shape of a design file and the limits of the frame that
/// shows it (REQ-173.2, D4).
const GUIDE: &str = "Peer Spec shows HTML designs as rendered pages in a sandboxed frame, at the size the person chose. The request below names places on a design: each place is an element (its byte range and lines in the file), the whole screen or an area, with the person's words and what the page showed there (box in CSS pixels, computed styles, accessible role and name). The ranges are those of the revision the person saw; your working copy is the current file, so when it differs, find the element by its path and text. Read the whole screen file before you change it, so you know what it already contains; the pictures, when given, show the screen with the places numbered.

How to write and change designs:
- Keep each screen one self-contained .html file: no build step, only files of the project (linked by relative paths) and the remote files allowed below. Use the design system's tokens stylesheet when the specification has one; without one, screens of a specification that share tokens link one designs/tokens.css instead of each copying a :root block. Changes to .html, .canvas, .css, .js and .svg files reach the person's review; other files (raster images, fonts) do not.
- Put colours, spacing, radii and type sizes in custom properties on :root (--color-primary, --space-2, ...), with a small type scale and one spacing rhythm, and use them through var(); reuse the design's existing properties before adding new ones.
- Follow the existing design and the design system first. Give each screen a clear visual hierarchy (one primary action, ranked headings, related items grouped) and text contrast of at least WCAG AA.
- Use realistic content, never lorem ipsum. Show images and illustrations as labelled placeholder boxes, not hand-drawn pictures.
- Avoid generic template looks (default purple gradients, a stock hero with three feature cards, one font for everything) unless the design already uses them.
- Show states (empty, loading, error, signed in, ...) from the address's fragment (#empty), read with location.hash and the hashchange event, so each state can be opened directly.
- Make no API calls and open no connections: the frame blocks fetch, XHR, WebSocket, EventSource and beacons. Use fixture data written in the page.
- Load remote files only from https://cdnjs.cloudflare.com, https://cdn.jsdelivr.net and https://unpkg.com (scripts, styles, fonts), and fonts from https://fonts.googleapis.com and https://fonts.gstatic.com. Anything else is blocked; the request lists what this design tried.
- No frames, workers, forms that submit, <base> or navigation away from the page.
- Write no data-ps- attribute unless the instruction of this request below says to.
- Change each place where it is: edit or replace the selected element itself. An area is a region of the screen, not a new slot: change the elements drawn inside it. A whole-screen place changes the existing sections.
- Never add a second copy of content the screen already has (a hero, heading, intro, call to action or section). When the request needs it elsewhere or changed, move or change the existing one.
- Change only what the request asks for and keep everything else byte for byte; the person reviews the change rendered.
- When the person's words leave the look of a place open (\"redesign this button\", \"options for the header\"), you may answer with an options block of 2 to 4 directions instead of editing; when they are precise (\"make it blue\"), edit. Each option's preview is the HTML replacing the place, with any extra styles in a <style> inside it; Peer Spec shows it with the design's stylesheets at the place's size. The person's choice comes back with the chosen HTML: then apply it at the place.";

/// The guide with `action`'s instruction.
pub(crate) fn design_guide(action: DesignAction) -> DesignGuide {
    let instruction = match action {
        DesignAction::Describe => {
            "This request: do what the person's words say at each numbered place.".to_owned()
        }
        DesignAction::Polish => format!(
            "This request: \"{POLISH_WORDING}\". Tidy the selected places' spacing, alignment, type and colour with the design's own custom properties; change no content or behaviour."
        ),
        DesignAction::Variations => format!(
            "This request: write exactly three alternatives of the selection in its place, so the person can compare directions and keep one. Write them in one wrapper element carrying data-ps-variants whose only children are the three alternatives, each carrying data-ps-variant=\"1\", \"2\" or \"3\"; put no text, <style> or <script> directly in the wrapper. For an element, the wrapper takes its place and each alternative is a complete replacement of it. For an area, the wrapper wraps the elements drawn in it. For the whole screen, the wrapper wraps the body's content elements and the page's scripts stay outside it; this replaces changing the existing sections. {DIVERGENT_ALTERNATIVES} Peer Spec shows one at a time, and the person keeps one: the wrapper and the other two are removed and the kept one loses its data-ps-variant attribute, so each must stand on its own. Each alternative keeps the selected element's id and every id and class that page scripts or canvas steps use (only one alternative is on the page at a time), and puts its own extra styles in a <style> inside it, never in the head."
        ),
        DesignAction::ComponentEdit => {
            "This request: edit the shared component in the design system, not the screen.".to_owned()
        }
        DesignAction::ComponentUse => {
            "This request: use the named component of the design system at the place.".to_owned()
        }
        DesignAction::AddStates => format!(
            "This request: \"{ADD_STATES_WORDING}\". Add to the screen of each place an empty, a loading and an error state that it does not show yet, each opened from its fragment (#empty, #loading, #error) as above, with the content those states really have (an empty list's message and its action, a loading skeleton, an error that says what failed and how to retry). Keep the screen as it is when no fragment is given. When the request comes from a canvas, also add each new state as a screen of the same file with the fragment as its subpath, beside the screen."
        ),
        DesignAction::FillContent => format!(
            "This request: \"{FILL_CONTENT_WORDING}\". Replace placeholder text, lorem ipsum, repeated items and empty images at the selected places with realistic fixture content written in the page: plausible names, prices, dates and lengths of text in the design's language, varied from item to item, including a long and a short case. Keep the layout and styles."
        ),
        DesignAction::CheckSizes => format!(
            "This request: \"{CHECK_SIZES_WORDING}\". Besides the request's size, the screen should work at 360 × 780 (small phone), 820 × 1180 (tablet) and 1440 × 900 (desktop) CSS pixels. Fix what breaks at those sizes (overflow and horizontal scrolling, clipped or overlapping text, touch targets under 44 pixels, lines too long to read) with fluid widths and media queries, and keep the screen unchanged at the request's size where it already works."
        ),
        DesignAction::NewScreen => "This request: follow the person's /design instruction. Read the specification and existing designs first. Create or refine the screens and states the person asks for, with each screen in a self-contained .html file in designs/ unless they name another place.".to_owned(),
    };
    let guide = DesignGuide {
        rules: guide_for(action),
        canvas_format: None,
        instruction,
    };
    if action == DesignAction::NewScreen {
        with_canvas_format(guide)
    } else {
        guide
    }
}

/// How three alternatives differ, in place (Variations) or as new screens (from a canvas).
const DIVERGENT_ALTERNATIVES: &str = "Make the three diverge with intent: 1 refines the current direction, 2 changes the structure (layout or hierarchy), 3 takes a bolder, different direction. They differ in layout or hierarchy, not only in colour or font; when the person's words name what should vary (layout, colour, type, copy), vary that.";

/// How a `/design` turn shows a flow and checks its work, in a specification or a project chat.
const DESIGN_COMMAND_FLOW: &str = "For a flow, multiple screens or states, create or update a .canvas file in the specification so the whole journey is visible together: use file nodes for actual HTML screens, subpath fragments for their states, labelled edges for transitions and a peerspec.start screen for Play. Do not draw screens as text nodes or combine the whole journey into one HTML page. When the person asks for options, directions or alternatives of a screen, write each direction as its own screen file (for example designs/<screen>-<direction>.html), side by side in a labelled canvas section, so the person can compare them, Play them and continue with one; never write variation markup. Use realistic fixture content, the shared tokens, readable spacing between screens and stable element ids for clickable transitions. Keep the specification's design document listing the screens, their states, the shared tokens and the flow, so a later implementation turn can build the app from it. Update only the design files, shared design assets and canvas needed for this request; keep unrelated specification text unchanged. Before finishing, parse the canvas JSON, verify every file node names a screen you wrote, every edge connects existing screen ids, every clickable selector exists and screens do not overlap. In your reply link the canvas and screens by relative path so the person can open and review them.";

/// The guide of a `/design` message in a project chat, which has no specification of its own:
/// the turn writes a new specification with its designs (or designs for the specification the
/// person names), then follows the ordinary `/design` flow and canvas rules inside its folder.
/// Its rules are those of a specification chat's `/design`.
pub(crate) fn project_design_guide() -> DesignGuide {
    with_canvas_format(DesignGuide {
        rules: guide_for(DesignAction::NewScreen),
        canvas_format: None,
        instruction: NEW_SPECIFICATION_DESIGN.to_owned(),
    })
}

/// The project chat's `/design` instruction; its rules hold [`DESIGN_COMMAND_FLOW`].
const NEW_SPECIFICATION_DESIGN: &str = "This request: follow the person's /design instruction in this project chat. Unless the person names an existing specification of the project, create a new specification for it: one new folder under one of the project's specification roots, named and laid out like the project's existing specifications, with the documents they have (at least requirements and a design document) written from the person's message. Read the existing specifications and their designs first. Then design inside that specification's folder: create the screens and states the person asks for, each in a self-contained .html file in its designs/ folder, and refer to the canvas or screens from its design document.";

/// What a look-again turn is told after the request's own instruction (SPEC-024 REQ-185.1): the
/// pictures show its copy after its change, and it fixes what is wrong once.
const LOOK_AGAIN: &str = "This turn: Peer Spec rendered your copy of the changed screens at the request's size after your last change; the pictures of the message are what it shows. Compare them with the request and fix what is wrong (layout, overflow, contrast, missing states). Change nothing when it already looks right. Peer Spec does not look again after this turn.";

/// What a look-again turn of a Variations request is also told: its copy already holds the
/// alternatives, which wrapping again would leave without valid markup ("No variations found").
const LOOK_AGAIN_VARIATIONS: &str = "Your copy already holds the three alternatives: keep its one data-ps-variants wrapper and the three alternatives in it, fix what is wrong inside them and never wrap them again.";

/// The guide of a look-again turn: [`design_guide`] of the request's `action` whose instruction
/// adds [`LOOK_AGAIN`], and for Variations [`LOOK_AGAIN_VARIATIONS`].
pub(crate) fn look_again_guide(action: DesignAction) -> DesignGuide {
    let mut guide = design_guide(action);
    guide.instruction = match action {
        DesignAction::Variations => format!(
            "{}\n\n{LOOK_AGAIN} {LOOK_AGAIN_VARIATIONS}",
            guide.instruction
        ),
        _ => format!("{}\n\n{LOOK_AGAIN}", guide.instruction),
    };
    guide
}

/// The instruction of Variations of a whole screen sent from a canvas: a canvas shows no
/// alternatives inside a screen, so they arrive as three new screens in a section beside it.
const VARIATIONS_ON_CANVAS: &str = "This request comes from the canvas named in the request and varies the whole screen of its place: write three new screen files next to that screen's file, named after it with -v1, -v2 and -v3 (designs/checkout.html gives designs/checkout-v1.html, designs/checkout-v2.html and designs/checkout-v3.html), each a complete alternative of that screen. Leave the screen itself unchanged and write no data-ps- attribute. Each alternative keeps the ids and classes its scripts and the canvas steps use.";

/// Where a canvas Variations request puts its three screens (as [`NEW_SCREEN_ON_CANVAS`] does).
const VARIATIONS_ON_CANVAS_PLACEMENT: &str = "Then change the canvas, the one other file to change: add a new section labelled \"Variations of <screen name>\" (the screen's label or file name) holding three \"file\" nodes for the new files, each at the screen's size, side by side with gaps of 80 pixels, the section sized to hold them wholly with a margin of 80 pixels and placed to the right of the screen with a gap of 80 pixels. Put the new section before every other node and do not overlap other nodes.";

/// The guide of a Variations request on a whole screen sent from a canvas, with the
/// look-again instruction on a look-again turn and the canvas format.
pub(crate) fn canvas_variations_guide(look_again: bool) -> DesignGuide {
    let instruction =
        format!("{VARIATIONS_ON_CANVAS} {DIVERGENT_ALTERNATIVES} {VARIATIONS_ON_CANVAS_PLACEMENT}");
    with_canvas_format(DesignGuide {
        rules: guide_for(DesignAction::Variations),
        canvas_format: None,
        instruction: if look_again {
            format!("{instruction}\n\n{LOOK_AGAIN}")
        } else {
            instruction
        },
    })
}

/// The canvas format (D39, ADR-007), told on turns that may change or create a canvas.
const CANVAS_FORMAT: &str = "Canvas files use JSON Canvas 1.0 to arrange the specification's screens on one board. When a request names an existing canvas, canvas_map lists its sections, screens and steps. The format:
- \"nodes\" are drawn in array order, the first at the bottom. Every node has a unique \"id\", a \"type\" and integer \"x\", \"y\", \"width\" and \"height\" in CSS pixels.
- A \"group\" node is a section with a \"label\"; the screens inside its box belong to it.
- A \"file\" node is a screen: \"file\" is an .html design relative to the specification folder, \"width\" and \"height\" are the device size, and an optional \"subpath\" such as \"#payment-failed\" names the state the screen reads from its address's fragment.
- Other node types (text, link) show as placeholders.
- \"edges\" are steps: \"id\", \"fromNode\", \"toNode\", optional \"fromSide\" and \"toSide\" (top, right, bottom, left) and \"label\". An edge's \"peerspec\": {\"from\": \"<CSS selector>\"} names the element of the source screen the step starts from; prefer an id selector.
- The top-level \"peerspec\": {\"version\": 1, \"start\": \"<node id>\"} names the screen Play starts from.
Change the canvas only when the request asks to add, arrange or connect screens: put a new section before every other node and new screens and steps after the existing ones, and keep every field you do not change, unknown ones included.";

/// `guide` with the canvas format, for a turn whose request may change or create a canvas
/// (REQ-187.2).
pub(crate) fn with_canvas_format(guide: DesignGuide) -> DesignGuide {
    DesignGuide {
        canvas_format: Some(format!(
            "{CANVAS_FORMAT}\n\nExample flow (replace these paths, states, ids and labels with the actual screens you write; file paths are relative to the specification folder, even when the canvas is in a subfolder):\n```json\n{}\n```",
            include_str!("flow-example.canvas").trim_end()
        )),
        ..guide
    }
}

/// What a new screen asked from a canvas (Add ▸ New screen…, REQ-237.2) changes besides its file:
/// the canvas gets a node for it, where the request's `beside` says.
const NEW_SCREEN_ON_CANVAS: &str = "This new screen is asked from the canvas named in the request, so the canvas is the one other file to change: add a \"file\" node for the new screen, sized like the canvas's other screens. When the request names a node as \"beside\", put the new node next to it: to the right of that screen with a gap of 80 pixels, or inside that section when it is a section; without \"beside\", put it in free space to the right of the other nodes. Do not overlap other nodes.";

/// `guide` (with the canvas format) whose instruction adds where a new screen asked from a canvas
/// goes.
pub(crate) fn new_screen_on_canvas(guide: DesignGuide) -> DesignGuide {
    DesignGuide {
        instruction: format!("{}\n\n{NEW_SCREEN_ON_CANVAS}", guide.instruction),
        ..guide
    }
}

/// [`GUIDE`], whose opening paragraph describes the places of a request on an existing design;
/// a new screen has none, so it opens with the frame alone and follows the `/design` flow, which
/// every `/design` turn shares.
fn guide_for(action: DesignAction) -> String {
    match (action, GUIDE.split_once("\n\n")) {
        (DesignAction::NewScreen, Some((_, rules))) => {
            format!("{NEW_SCREEN_OPENING}\n\n{rules}\n\n{DESIGN_COMMAND_FLOW}")
        }
        _ => GUIDE.to_owned(),
    }
}

/// The opening of the guide for a request that names no place (Design a screen, REQ-187.1).
const NEW_SCREEN_OPENING: &str = "Peer Spec shows HTML designs as rendered pages in a sandboxed frame, at the size the person chose. The person's message asks to create or refine screens and flows; it names no selected place on a design.";

/// Whether a message invokes Peer Spec's built-in design command. Only a leading, complete
/// `/design` word is a command; quoted examples, paths and longer command names remain text.
pub(crate) fn is_design_command(body: &str) -> bool {
    body.trim_start()
        .strip_prefix("/design")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

#[cfg(test)]
#[path = "guide_tests.rs"]
mod tests;
