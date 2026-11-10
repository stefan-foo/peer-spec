//! The built-in design guide (SPEC-024 REQ-187.2): how an agent writes and changes designs that
//! Peer Spec shows. It is application context (`peerspec_design_guide`), sent with the turns that
//! act on a design request, Design a screen and Add,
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
    /// What this request asks, with where its canvas node goes when that applies.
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

/// What every design turn is told: what the request carries, the shape of a design file and the
/// limits of the frame that shows it (REQ-173.2, D4), what Peer Spec reads back from the files
/// (the hard rules), and the design defaults an agent weighs with its own judgement. Its first
/// paragraph describes the places of a request; [`guide_for`] replaces it for a request that
/// names none.
const GUIDE: &str = "Peer Spec shows HTML designs as rendered pages in a sandboxed frame, at the size the person chose. The request below names places on a design: each place is an element the person pointed at (its byte range and lines in the file, with the component around it: its range, and the element's row and column or position among its siblings), the whole screen or an area, with the person's words and what the page showed there (box in CSS pixels, computed styles, accessible role and name). The ranges are those of the revision the person saw; your working copy is the current file, so when it differs, find the element by its path and text. Read the whole screen file before you change it, so you know what it already holds; the pictures, when given, show the screen with the places numbered.

What a design is here. Each screen is one self-contained .html file: no build step, only files of the project linked by relative paths and the remote hosts listed below. Changes to .html, .canvas, .css, .js and .svg files reach the person's review; other files (raster images, fonts) do not, so show images and illustrations as labelled placeholder boxes. A screen shows its states (empty, loading, error, signed in, ...) from the address's fragment (#empty), read with location.hash and the hashchange event: that is how a canvas screen and the person open a state directly. Use fixture data written in the page; the frame makes no network calls and opens no connections (fetch, XHR, WebSocket, EventSource and beacons are blocked), and allows no frames, workers, forms that submit, <base> or navigation away from the page. Remote files load only from https://cdnjs.cloudflare.com, https://cdn.jsdelivr.net and https://unpkg.com (scripts, styles, fonts) and fonts from https://fonts.googleapis.com and https://fonts.gstatic.com; the request lists what this design tried that was blocked. Attributes that start with data-ps- are Peer Spec's own, which it adds to served pages and reads back from files: write none unless the instruction of this request asks for one.

When the request names places. A pointed element marks where the person is looking, not the limit of the change: from their words decide whether they mean that element, its row, column or siblings, or the whole component, and change that where it is. An area is a region of the screen, so change the elements drawn inside it; the whole screen means its existing sections. The screen's content exists once: when the request needs a hero, heading, intro, call to action or section elsewhere or changed, move or change the existing one rather than adding a second copy. Keep everything outside the target the words mean byte for byte, because the person reviews the change rendered and unrelated edits hide the one they asked for.

Design judgement. Follow the existing design and the design system first, so a change looks as if it had always been there. Keep colours, spacing, radii and type sizes in custom properties on :root (--color-primary, --space-2, ...) used through var(), reusing the design's properties before adding new ones; use the design system's tokens stylesheet when the specification has one, and otherwise let screens of a specification that share tokens link one designs/tokens.css instead of each copying a :root block. Aim for a clear hierarchy (one primary action, ranked headings, related items grouped), text contrast of at least WCAG AA, realistic content rather than lorem ipsum, and a look that belongs to this product rather than a generic template (purple gradients, a stock hero with three feature cards, one font for everything) unless the design already has it. These are defaults: when the person's words or the existing design ask for something else, follow them.

Visual context. Request pictures are listed by path and show the screen as it was when the person sent the request, with places numbered. When available, look_at_design returns a fresh picture of a screen of your working copy at a size you choose. Decide whether either view is useful for the person's request.

Options. When the person's words leave the look of a place open (\"redesign this button\", \"options for the header\"), you may answer with an options block of 2 to 4 directions instead of editing; when they are precise (\"make it blue\"), edit. Each option's preview is the HTML that would replace the place, with any extra styles in a <style> inside it; Peer Spec shows it with the design's stylesheets at the place's size. The previews are the proposal: give options short titles, no description unless a preview cannot show it (behaviour, a flow), and no per-option explanation in your answer. The person's choice comes back with the chosen HTML: then apply it at the place.";

/// The guide with `action`'s instruction.
pub(crate) fn design_guide(action: DesignAction) -> DesignGuide {
    let instruction = match action {
        DesignAction::Describe => {
            "This request: do what the person's words say at each numbered place.".to_owned()
        }
        DesignAction::Polish => format!(
            "This request: \"{POLISH_WORDING}\". Tidy spacing, alignment, type and colour at the selected places with the design's own custom properties; the content and behaviour stay as they are."
        ),
        DesignAction::Variations => format!(
            "This request: write three alternatives of the selection in its place, so the person can flip through them and keep one. Peer Spec finds them by their markup, so this part is exact: one wrapper element carrying data-ps-variants whose only children are the three alternatives, each carrying data-ps-variant=\"1\", \"2\" or \"3\", with no text, <style> or <script> directly in the wrapper. For an element, the wrapper takes its place and each alternative is a complete replacement of it; for an area, the wrapper wraps the elements drawn in it; for the whole screen, it wraps the body's content elements while the page's scripts stay outside it. Peer Spec shows one alternative at a time, and Keep this removes the wrapper, the other two and the kept one's data-ps-variant attribute, so each must stand on its own: keep the selected element's id and every id and class that page scripts or canvas steps use (only one alternative is on the page at a time), and put an alternative's extra styles in a <style> inside it, not in the head. {DIVERGENT_ALTERNATIVES}"
        ),
        DesignAction::ComponentEdit => {
            "This request: edit the shared component in the design system; the screen stays as it is, since every screen that uses the component picks the change up.".to_owned()
        }
        DesignAction::ComponentUse => {
            "This request: use the named component of the design system at the place.".to_owned()
        }
        DesignAction::AddStates => format!(
            "This request: \"{ADD_STATES_WORDING}\". Give the screen of each place the empty, loading and error states it does not show yet, each opened from its fragment (#empty, #loading, #error) as described above, with the content those states really have: an empty list's message and its action, a loading skeleton, an error that says what failed and how to retry. Without a fragment the screen shows what it shows now. When the request comes from a canvas, also add each new state as a screen of the same file with the fragment as its subpath, beside the screen."
        ),
        DesignAction::FillContent => format!(
            "This request: \"{FILL_CONTENT_WORDING}\". Replace placeholder text, lorem ipsum, repeated items and empty images at the selected places with realistic fixture content written in the page: plausible names, prices, dates and lengths of text in the design's language, varied from item to item, with a long and a short case so the layout is tested by both. The layout and styles stay."
        ),
        DesignAction::CheckSizes => format!(
            "This request: \"{CHECK_SIZES_WORDING}\". Besides the request's size, check the screen at a small phone (360 × 780), a tablet (820 × 1180) and a desktop (1440 × 900) CSS pixels, or at sizes that fit this product better. Fix what breaks (overflow and horizontal scrolling, clipped or overlapping text, touch targets too small to hit, lines too long to read) with fluid widths and media queries, and leave the screen as it is at the request's size where it already works."
        ),
        DesignAction::NewScreen => "This request: follow the person's /design instruction. Read the specification and its existing designs first, then create or refine the screens and states they ask for, each screen in a self-contained .html file in designs/ unless they name another place.".to_owned(),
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
const DIVERGENT_ALTERNATIVES: &str = "Make the three diverge with intent, so the comparison is worth the person's time: 1 refines the current direction, 2 changes the structure (layout or hierarchy), 3 takes a bolder, different direction. Alternatives that differ only in colour or font give little to choose between. When the person's words name what should vary (layout, colour, type, copy), vary that instead.";

/// How a `/design` turn shows a flow and checks its work, in a specification or a project chat.
const DESIGN_COMMAND_FLOW: &str = "For a flow, multiple screens or states, create or update a .canvas file in the specification, so the person sees the whole journey together, can select places across its screens and can Play it: a file node per actual HTML screen, a subpath fragment per state, labelled edges for the transitions and a peerspec.start screen. Screens drawn as text nodes, or a whole journey in one HTML page, give the person none of that. When they ask for options, directions or alternatives of a screen, write each direction as its own screen file (for example designs/<screen>-<direction>.html), side by side in a labelled section of the canvas, so they can compare them, Play them and continue with one; a canvas cannot show variation markup inside a screen, so write none here. Give the elements steps start from stable ids. Keep the specification's design document listing the screens, their states, the shared tokens and the flow, so a later implementation turn can build the app from it. Change the design files, shared design assets and canvas this request needs; unrelated specification text stays as it is. Before you finish, check that the canvas parses, that every file node names a screen you wrote, every edge connects existing node ids, every peerspec.from selector matches an element of its screen and no screens overlap: a canvas that does not parse cannot be shown. In your reply, link the canvas and screens by relative path so the person can open them.";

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
const NEW_SPECIFICATION_DESIGN: &str = "This request: follow the person's /design instruction in this project chat. Read the project's existing specifications and their designs first. Unless the person names an existing specification of the project, create a new specification for this work: one new folder under one of the project's specification roots, named and laid out like the project's other specifications, with the documents they have (at least requirements and a design document) written from the person's message. Then design inside that folder: the screens and states the person asks for, each in a self-contained .html file in its designs/ folder, with the canvas or screens referred to from its design document.";

/// The instruction of Variations of a whole screen sent from a canvas: a canvas shows no
/// alternatives inside a screen, so they arrive as three new screens in a section beside it.
const VARIATIONS_ON_CANVAS: &str = "This request comes from the canvas named in the request and varies the whole screen of its place. A canvas cannot show alternatives inside a screen, so write three complete alternative screens as new files next to that screen's file, named after it with -v1, -v2 and -v3 (designs/checkout.html gives designs/checkout-v1.html, designs/checkout-v2.html and designs/checkout-v3.html). The screen itself stays unchanged and no data-ps- attribute is written. Each alternative keeps the ids and classes its scripts and the canvas steps use.";

/// Where a canvas Variations request puts its three screens (as [`NEW_SCREEN_ON_CANVAS`] does).
const VARIATIONS_ON_CANVAS_PLACEMENT: &str = "Then add them to the canvas, the one other file to change: a new section labelled \"Variations of <screen name>\" (the screen's label or file name) holding three \"file\" nodes for the new files at the screen's size, side by side, placed in free space to the right of the screen. A gap of 80 pixels between the screens and around them inside the section reads well; what matters is that nothing overlaps. Put the new section before every other node, since nodes are drawn in array order and a section drawn later would cover its screens.";

/// The guide of a Variations request on a whole screen sent from a canvas, with the canvas
/// format.
pub(crate) fn canvas_variations_guide() -> DesignGuide {
    with_canvas_format(DesignGuide {
        rules: guide_for(DesignAction::Variations),
        canvas_format: None,
        instruction: format!(
            "{VARIATIONS_ON_CANVAS} {DIVERGENT_ALTERNATIVES} {VARIATIONS_ON_CANVAS_PLACEMENT}"
        ),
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
Change the canvas only when the request asks to add, arrange or connect screens. When you do, keep every field you do not change, unknown ones included (other tools keep theirs there), put a new section before every other node so it is drawn under its screens, and add new screens and steps after the existing ones.";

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
const NEW_SCREEN_ON_CANVAS: &str = "This new screen is asked from the canvas named in the request, so the canvas is the one other file to change: add a \"file\" node for the new screen, sized like the canvas's other screens. When the request names a node as \"beside\", put the new node next to it: to the right of that screen (a gap of 80 pixels matches the canvas's spacing), or inside that section when it is a section; without \"beside\", in free space to the right of the other nodes. Nothing overlaps.";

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
