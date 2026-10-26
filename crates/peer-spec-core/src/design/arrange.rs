//! Arranging a canvas (SPEC-024 REQ-234, D40, ADR-008, design §22).
//!
//! [`arrange_canvas`] applies a batch of [`ArrangeEdit`]s to the parsed canvas at the revision on
//! screen and writes the result at once as the person's own change through
//! [`crate::own_changes::write_own_change`], so it is undoable and listed in Version history. The
//! batch is atomic: one refused edit writes nothing. Only the canvas file changes; screens are
//! read (a step's start element) but never written. Writing serialises the whole canvas
//! ([`Canvas::write`]: keys sorted, unknown fields kept), so a new section is inserted before
//! every other node (JSON Canvas draws the first node at the bottom) and new screens and steps are
//! appended (REQ-234.4).
//!
//! Refusals, with nothing written: a guest (`NotForGuests`, D60), a canvas no longer at the
//! revision on screen (`CanvasChanged`), a canvas an agent proposal waiting for review changes
//! (`ProposalPending`, REQ-234.3), a step's screen no longer at the revision its element was
//! picked from (`DocumentChanged`) or a stand-in start element (`StandIn`), and the other refusals
//! of an own change. Unknown node or step ids, invalid geometry and labels and a canvas that does
//! not parse are `InvalidInput`; more than [`MAXIMUM_ARRANGE_EDITS`] edits or a result above the
//! canvas limits is `Limit`.
//!
//! Dependency direction: uses `canvas` (parse, write, limits), `source_map` (step selectors),
//! `custom_properties` (reading a screen), `review::presentation` (pending proposals) and
//! `own_changes`; called by the Workbench only.

use super::canvas::{
    Canvas, CanvasMeta, Edge, EdgeMeta, MAXIMUM_COORDINATE, MAXIMUM_EDGES, MAXIMUM_NODES, Node,
    NodeKind, ReadCanvas, read_canvas,
};
use super::custom_properties;
use super::edit::DesignEditElement;
use super::source_map::{SourceElement, SourceMap};
use crate::own_changes::{OwnChangeKind, OwnChangeReceipt, OwnChangeRecord, write_own_change};
use crate::spec_path::SpecPath;
use crate::wire::required_option;
use crate::{
    Cancellation, CoreState, DocumentKind, OwnChangeRefusal, Workbench, WorkbenchError, files,
    local_history,
};
use serde::{Deserialize, Serialize};
use serde_json::Map;
use std::path::Path;

/// Most edits one arrangement applies (design §22).
pub const MAXIMUM_ARRANGE_EDITS: usize = 200;
/// Longest section or step label, in characters.
const MAXIMUM_LABEL_CHARS: usize = 200;
/// Longest step selector, in bytes: what the design protocol's `setSteps` carries (design §21).
const MAXIMUM_SELECTOR_BYTES: usize = 512;

/// One arrangement edit of a canvas (design §22). Positions and sizes are CSS px; node and step
/// ids are the canvas's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ArrangeEdit {
    /// Moves a node's top-left corner (a screen dragged by its label, a section by its title).
    MoveNode {
        id: String,
        x: i64,
        y: i64,
    },
    /// Resizes a node (a screen's bottom-right label handle, "Save size to canvas").
    ResizeNode {
        id: String,
        width: i64,
        height: i64,
    },
    /// A new section, written before every other node so it is drawn below them.
    AddSection {
        label: String,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
    },
    RenameSection {
        id: String,
        label: String,
    },
    /// A new screen showing the HTML design `file` (relative to the specification folder) in
    /// `state` (its fragment without `#`), appended after the other nodes.
    AddScreen {
        file: String,
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<String>))]
        state: Option<String>,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
    },
    /// Removes a node and the steps from or to it. Removing a section keeps the screens inside
    /// it; removing the start screen clears the start.
    RemoveNode {
        id: String,
    },
    /// A new step from screen `from_node` to screen `to_node`, appended after the other steps.
    /// With `start`, the step starts from that element of the source screen; its selector is
    /// derived from the screen's source (design §22).
    AddStep {
        from_node: String,
        to_node: String,
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<StepStart>))]
        start: Option<StepStart>,
        /// An empty label is none.
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<String>))]
        label: Option<String>,
    },
    /// A step's new label; `None` or an empty label removes it.
    RelabelStep {
        id: String,
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<String>))]
        label: Option<String>,
    },
    RemoveStep {
        id: String,
    },
    /// The screen Play starts from (`peerspec.start`).
    SetStart {
        node: String,
    },
}

/// The element of a step's source screen the step starts from: the element as the screen's view
/// names it (its `data-ps-at` offset) in the screen's file at `revision`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StepStart {
    /// The revision of the source screen's file the element was picked in.
    pub revision: String,
    pub element: DesignEditElement,
}

/// The selector stored in a step's `peerspec.from` and whether it is structural (design §22).
#[derive(Clone, Debug, PartialEq, Eq)]
struct StepSelector {
    selector: String,
    fragile: bool,
}

fn refused(refusal: OwnChangeRefusal, detail: &str) -> WorkbenchError {
    WorkbenchError::OwnChangeRefused {
        refusal,
        detail: detail.to_owned(),
    }
}

fn invalid(message: impl Into<String>) -> WorkbenchError {
    WorkbenchError::InvalidInput(message.into())
}

/// Applies `edits` in order to the canvas `relative_path` of `specification_id` at
/// `expected_revision` and writes the result as one own change (design §22). Nothing is written
/// when any edit is refused.
pub(crate) fn arrange_canvas(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    expected_revision: &str,
    edits: &[ArrangeEdit],
) -> Result<OwnChangeReceipt, WorkbenchError> {
    if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
        return Err(refused(OwnChangeRefusal::NotForGuests, relative_path));
    }
    if edits.is_empty() {
        return Err(invalid("An arrangement names at least one edit."));
    }
    if edits.len() > MAXIMUM_ARRANGE_EDITS {
        return Err(WorkbenchError::Limit(format!(
            "An arrangement applies at most {MAXIMUM_ARRANGE_EDITS} edits at once."
        )));
    }
    let cancellation = Cancellation::new();
    let (
        root,
        ReadCanvas {
            path,
            text,
            revision,
        },
    ) = read_canvas(core, specification_id, relative_path, &cancellation)?;
    if revision != expected_revision {
        return Err(refused(OwnChangeRefusal::CanvasChanged, path.as_str()));
    }
    if crate::review::presentation::outstanding_proposal_changes(
        &*core.reads()?,
        specification_id,
        &path,
    )? {
        return Err(refused(OwnChangeRefusal::ProposalPending, path.as_str()));
    }
    let mut canvas = Canvas::parse(&text)
        .map_err(|problem| invalid(format!("The canvas cannot be arranged: {problem}.")))?;
    let mut summaries = Vec::with_capacity(edits.len());
    for edit in edits {
        let context = EditContext {
            core,
            specification_id,
            root: &root,
            cancellation: &cancellation,
        };
        summaries.push(context.apply(&mut canvas, edit)?);
    }
    if canvas.nodes.len() > MAXIMUM_NODES {
        return Err(WorkbenchError::Limit(format!(
            "A canvas holds at most {MAXIMUM_NODES} nodes."
        )));
    }
    if canvas.edges.len() > MAXIMUM_EDGES {
        return Err(WorkbenchError::Limit(format!(
            "A canvas holds at most {MAXIMUM_EDGES} steps."
        )));
    }
    let after = canvas.write()?;
    write_own_change(
        core,
        specification_id,
        path.as_str(),
        &revision,
        after.as_bytes(),
        OwnChangeRecord {
            kind: OwnChangeKind::OwnChange,
            summary: local_history::bounded_summary(&batch_summary(edits, summaries)),
            undoes: None,
        },
    )
    .map_err(|error| match error {
        // The canvas changed between the read above and the write.
        WorkbenchError::OwnChangeRefused {
            refusal: OwnChangeRefusal::DocumentChanged,
            detail,
        } => refused(OwnChangeRefusal::CanvasChanged, &detail),
        other => other,
    })
}

/// What applying an edit reads besides the canvas: the specification's files.
struct EditContext<'a> {
    core: &'a CoreState,
    specification_id: &'a str,
    root: &'a std::fs::File,
    cancellation: &'a Cancellation,
}

impl EditContext<'_> {
    /// Applies `edit` to `canvas` and returns its summary for local history.
    fn apply(&self, canvas: &mut Canvas, edit: &ArrangeEdit) -> Result<String, WorkbenchError> {
        match edit {
            ArrangeEdit::MoveNode { id, x, y } => {
                let node = node_mut(canvas, id)?;
                node.x = position(*x)?;
                node.y = position(*y)?;
                Ok(format!("Moved {}", node_name(node)))
            }
            ArrangeEdit::ResizeNode { id, width, height } => {
                let node = node_mut(canvas, id)?;
                node.width = size(*width)?;
                node.height = size(*height)?;
                Ok(format!("Resized {}", node_name(node)))
            }
            ArrangeEdit::AddSection {
                label,
                x,
                y,
                width,
                height,
            } => {
                let label = section_label(label)?;
                let node = Node {
                    id: new_id(canvas),
                    kind: NodeKind::Group,
                    x: position(*x)?,
                    y: position(*y)?,
                    width: size(*width)?,
                    height: size(*height)?,
                    label: Some(label.clone()),
                    file: None,
                    subpath: None,
                    color: None,
                    extra: Map::new(),
                };
                canvas.nodes.insert(0, node);
                Ok(format!("Added section “{label}”"))
            }
            ArrangeEdit::RenameSection { id, label } => {
                let label = section_label(label)?;
                let node = node_mut(canvas, id)?;
                if node.kind != NodeKind::Group {
                    return Err(invalid(format!("The node \"{id}\" is not a section.")));
                }
                node.label = Some(label.clone());
                Ok(format!("Renamed section to “{label}”"))
            }
            ArrangeEdit::AddScreen {
                file,
                state,
                x,
                y,
                width,
                height,
            } => {
                let file = self.screen_file(file)?;
                let subpath = state.as_deref().map(screen_state).transpose()?;
                let node = Node {
                    id: new_id(canvas),
                    kind: NodeKind::File,
                    x: position(*x)?,
                    y: position(*y)?,
                    width: size(*width)?,
                    height: size(*height)?,
                    label: None,
                    file: Some(file),
                    subpath,
                    color: None,
                    extra: Map::new(),
                };
                let summary = format!("Added screen {}", node_name(&node));
                canvas.nodes.push(node);
                Ok(summary)
            }
            ArrangeEdit::RemoveNode { id } => {
                let index = canvas
                    .nodes
                    .iter()
                    .position(|node| &node.id == id)
                    .ok_or_else(|| unknown_node(id))?;
                let node = canvas.nodes.remove(index);
                canvas
                    .edges
                    .retain(|edge| &edge.from_node != id && &edge.to_node != id);
                if let Some(meta) = canvas.peerspec.as_mut()
                    && meta.start.as_ref() == Some(id)
                {
                    meta.start = None;
                    if *meta == CanvasMeta::default() {
                        canvas.peerspec = None;
                    }
                }
                Ok(match node.kind {
                    NodeKind::Group => format!("Removed section {}", node_name(&node)),
                    _ => format!("Removed {}", node_name(&node)),
                })
            }
            ArrangeEdit::AddStep {
                from_node,
                to_node,
                start,
                label,
            } => {
                let from = screen(canvas, from_node)?;
                let to = screen(canvas, to_node)?;
                if from_node == to_node {
                    return Err(invalid("A step leads to another screen."));
                }
                let summary = format!("Linked {} to {}", node_name(from), node_name(to));
                let from_file = from.file.clone().unwrap_or_default();
                let peerspec = match start {
                    Some(start) => {
                        let selector = self.step_selector(&from_file, start)?;
                        Some(EdgeMeta {
                            from: Some(selector.selector),
                            fragile: selector.fragile,
                            extra: Map::new(),
                        })
                    }
                    None => None,
                };
                let edge = Edge {
                    id: new_id(canvas),
                    from_node: from_node.clone(),
                    from_side: None,
                    to_node: to_node.clone(),
                    to_side: None,
                    label: step_label(label.as_deref())?,
                    peerspec,
                    extra: Map::new(),
                };
                canvas.edges.push(edge);
                Ok(summary)
            }
            ArrangeEdit::RelabelStep { id, label } => {
                let label = step_label(label.as_deref())?;
                let edge = canvas
                    .edges
                    .iter_mut()
                    .find(|edge| &edge.id == id)
                    .ok_or_else(|| unknown_step(id))?;
                edge.label = label;
                Ok(match &edge.label {
                    Some(label) => format!("Labelled a step “{label}”"),
                    None => "Removed a step's label".to_owned(),
                })
            }
            ArrangeEdit::RemoveStep { id } => {
                let index = canvas
                    .edges
                    .iter()
                    .position(|edge| &edge.id == id)
                    .ok_or_else(|| unknown_step(id))?;
                canvas.edges.remove(index);
                Ok("Removed a step".to_owned())
            }
            ArrangeEdit::SetStart { node } => {
                let name = node_name(screen(canvas, node)?);
                canvas
                    .peerspec
                    .get_or_insert_with(CanvasMeta::default)
                    .start = Some(node.clone());
                Ok(format!("Set start to {name}"))
            }
        }
    }

    /// The path a new screen names: an HTML design of the specification's inventory.
    fn screen_file(&self, file: &str) -> Result<String, WorkbenchError> {
        let path = SpecPath::parse(file)?;
        if !matches!(files::kind(path.as_str()), DocumentKind::Design) {
            return Err(invalid("Only an HTML design can be a screen."));
        }
        if files::inventory_entry(self.root, &path, self.cancellation)?.is_none() {
            return Err(WorkbenchError::Unavailable(format!(
                "{} is not a file of this specification.",
                path.as_str()
            )));
        }
        Ok(path.as_str().to_owned())
    }

    /// The selector of `start` in the screen `file` (design §22): `#id` when the element has an
    /// `id`, else `[data-id="…"]`, else a structural selector marked fragile.
    fn step_selector(&self, file: &str, start: &StepStart) -> Result<StepSelector, WorkbenchError> {
        let design = custom_properties::read_design(
            self.core,
            self.specification_id,
            file,
            self.cancellation,
        )?;
        if design.revision != start.revision {
            return Err(refused(OwnChangeRefusal::DocumentChanged, file));
        }
        if start.element.stand_in.is_some() {
            return Err(refused(
                OwnChangeRefusal::StandIn,
                &start.element.offset.to_string(),
            ));
        }
        let map = SourceMap::parse(&design.text)
            .map_err(|error| WorkbenchError::Limit(error.to_string()))?;
        let element = usize::try_from(start.element.offset)
            .ok()
            .and_then(|offset| map.element_at(offset))
            .ok_or_else(|| invalid("No element of the screen starts at that place."))?;
        let selector = step_selector(&map, element);
        if selector.selector.len() > MAXIMUM_SELECTOR_BYTES {
            return Err(WorkbenchError::Limit(
                "The element is nested too deeply to name; give it an id.".into(),
            ));
        }
        Ok(selector)
    }
}

/// The selector of `element` (design §22): `#id` when it has an `id`, else `[data-id="…"]`, else
/// a structural selector (fragile): `tag:nth-of-type(n)` steps from the nearest ancestor with an
/// `id`, else from `body` (or `head`). `nth-of-type` counts only same-tag siblings, so the
/// elements a parser moves (implied `html`, `head` and `body`) do not shift the positions.
/// Attribute values holding character references are not used, since the source spells them
/// differently from the document.
fn step_selector(map: &SourceMap<'_>, element: &SourceElement) -> StepSelector {
    if let Some(id) = usable_attribute(map, element, "id") {
        return StepSelector {
            selector: format!("#{}", css_identifier(id)),
            fragile: false,
        };
    }
    if let Some(data_id) = usable_attribute(map, element, "data-id") {
        return StepSelector {
            selector: format!("[data-id=\"{}\"]", css_string(data_id)),
            fragile: false,
        };
    }
    let mut steps = Vec::new();
    let mut anchor = "body".to_owned();
    let mut current = Some(element);
    while let Some(node) = current {
        match node.tag() {
            tag @ ("body" | "head") => {
                anchor = tag.to_owned();
                break;
            }
            "html" => {
                // An element directly under `html` lies in the parser's `body`.
                if steps.is_empty() {
                    anchor = "html".to_owned();
                }
                break;
            }
            _ => {}
        }
        if !std::ptr::eq(node, element)
            && let Some(id) = usable_attribute(map, node, "id")
        {
            anchor = format!("#{}", css_identifier(id));
            break;
        }
        steps.push(format!(
            "{}:nth-of-type({})",
            css_identifier(node.tag()),
            position_of_type(map, node)
        ));
        current = node.parent().and_then(|parent| map.element(parent));
    }
    if steps.is_empty() {
        return StepSelector {
            selector: anchor,
            fragile: false,
        };
    }
    steps.push(anchor);
    steps.reverse();
    StepSelector {
        selector: steps.join(" > "),
        fragile: true,
    }
}

/// The 1-based position of `element` among its siblings with the same tag.
fn position_of_type(map: &SourceMap<'_>, element: &SourceElement) -> usize {
    let siblings = match element.parent().and_then(|parent| map.element(parent)) {
        Some(parent) => parent.children(),
        None => map.roots(),
    };
    1 + siblings
        .iter()
        .filter_map(|id| map.element(*id))
        .take_while(|sibling| sibling.id() != element.id())
        .filter(|sibling| sibling.tag() == element.tag())
        .count()
}

/// The attribute `name` of `element` when it can name the element: not empty, without character
/// references and control characters.
fn usable_attribute<'a>(
    map: &SourceMap<'a>,
    element: &SourceElement,
    name: &str,
) -> Option<&'a str> {
    map.attribute_value(element, name).filter(|value| {
        !value.is_empty() && !value.contains('&') && !value.chars().any(char::is_control)
    })
}

/// `value` as a CSS identifier, escaped as `CSS.escape` does.
fn css_identifier(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    let chars: Vec<char> = value.chars().collect();
    for (index, &character) in chars.iter().enumerate() {
        let leading_digit =
            character.is_ascii_digit() && (index == 0 || (index == 1 && chars[0] == '-'));
        if character == '\0' {
            escaped.push('\u{FFFD}');
        } else if character.is_control() || leading_digit {
            escaped.push_str(&format!("\\{:x} ", u32::from(character)));
        } else if index == 0 && chars.len() == 1 && character == '-' {
            escaped.push_str("\\-");
        } else if !character.is_ascii()
            || character.is_ascii_alphanumeric()
            || character == '-'
            || character == '_'
        {
            escaped.push(character);
        } else {
            escaped.push('\\');
            escaped.push(character);
        }
    }
    escaped
}

/// `value` as the inside of a double-quoted CSS string.
fn css_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' | '\\' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}

/// A position within the canvas limits.
fn position(value: i64) -> Result<i64, WorkbenchError> {
    if value.unsigned_abs() as f64 > MAXIMUM_COORDINATE {
        return Err(invalid("A position is out of range."));
    }
    Ok(value)
}

/// A size of at least 1 px within the canvas limits.
fn size(value: i64) -> Result<i64, WorkbenchError> {
    if value < 1 || value as f64 > MAXIMUM_COORDINATE {
        return Err(invalid("A width or height is at least 1 px and in range."));
    }
    Ok(value)
}

/// A section's name: trimmed, not empty, at most [`MAXIMUM_LABEL_CHARS`] characters, one line.
fn section_label(label: &str) -> Result<String, WorkbenchError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(invalid("A section needs a name."));
    }
    checked_label(label)
}

/// A step's label: trimmed; empty is none.
fn step_label(label: Option<&str>) -> Result<Option<String>, WorkbenchError> {
    match label.map(str::trim).filter(|label| !label.is_empty()) {
        Some(label) => checked_label(label).map(Some),
        None => Ok(None),
    }
}

fn checked_label(label: &str) -> Result<String, WorkbenchError> {
    if label.chars().count() > MAXIMUM_LABEL_CHARS {
        return Err(invalid(format!(
            "A label has at most {MAXIMUM_LABEL_CHARS} characters."
        )));
    }
    if label.chars().any(char::is_control) {
        return Err(invalid("A label is one line of text."));
    }
    Ok(label.to_owned())
}

/// A screen's subpath for `state` (without `#`): `#state`.
fn screen_state(state: &str) -> Result<String, WorkbenchError> {
    if state.is_empty()
        || state.starts_with('#')
        || state
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(invalid(
            "A screen's state is a fragment name without # or spaces.",
        ));
    }
    Ok(format!("#{state}"))
}

fn unknown_node(id: &str) -> WorkbenchError {
    invalid(format!("The canvas has no node \"{id}\"."))
}

fn unknown_step(id: &str) -> WorkbenchError {
    invalid(format!("The canvas has no step \"{id}\"."))
}

fn node_mut<'c>(canvas: &'c mut Canvas, id: &str) -> Result<&'c mut Node, WorkbenchError> {
    canvas
        .nodes
        .iter_mut()
        .find(|node| node.id == id)
        .ok_or_else(|| unknown_node(id))
}

/// The screen node `id`.
fn screen<'c>(canvas: &'c Canvas, id: &str) -> Result<&'c Node, WorkbenchError> {
    let node = canvas.node(id).ok_or_else(|| unknown_node(id))?;
    if !node.is_screen() {
        return Err(invalid(format!("The node \"{id}\" is not a screen.")));
    }
    Ok(node)
}

/// A node as summaries name it: a screen by its file name and state, a section by its title.
fn node_name(node: &Node) -> String {
    match (&node.kind, node.file.as_deref()) {
        (NodeKind::File, Some(file)) => {
            let name = Path::new(file)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(file);
            match node.state() {
                Some(state) => format!("{name} #{state}"),
                None => name.to_owned(),
            }
        }
        (NodeKind::Group, _) => format!("“{}”", node.label.as_deref().unwrap_or("Untitled")),
        _ => format!("node \"{}\"", node.id),
    }
}

/// A new node or edge id: 16 hex digits, as JSON Canvas tools write them, unused in `canvas`.
fn new_id(canvas: &Canvas) -> String {
    loop {
        let id = uuid::Uuid::new_v4().simple().to_string()[..16].to_owned();
        if canvas.node(&id).is_none() && canvas.edges.iter().all(|edge| edge.id != id) {
            return id;
        }
    }
}

/// The history summary of a batch: the edit's own for one edit, else a count.
fn batch_summary(edits: &[ArrangeEdit], summaries: Vec<String>) -> String {
    match summaries.as_slice() {
        [only] => only.clone(),
        _ if edits
            .iter()
            .all(|edit| matches!(edit, ArrangeEdit::MoveNode { .. })) =>
        {
            format!("Moved {} items", edits.len())
        }
        _ => format!("Arranged the canvas ({} changes)", edits.len()),
    }
}

impl Workbench {
    /// Applies `edits` in order to the canvas `relative_path` shown at `expected_revision` and
    /// writes the result at once as the person's own change, recorded in local history and
    /// undoable (REQ-234, D40). The batch is atomic. Returns the history entry and the canvas's
    /// new revision; the change notice names the canvas.
    ///
    /// Errors: [`WorkbenchError::OwnChangeRefused`] with `CanvasChanged` (reload the canvas),
    /// `ProposalPending` (an agent proposal changing the canvas waits for review),
    /// `NotForGuests`, `DocumentChanged` or `StandIn` for a step's start element, or the other
    /// refusals of an own change; `InvalidInput` for unknown ids, invalid geometry or labels and a
    /// canvas that does not parse; `Limit` above the edit or canvas limits. Nothing is written on
    /// any error.
    pub fn arrange_canvas(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        edits: &[ArrangeEdit],
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        arrange_canvas(
            &self.core,
            specification_id,
            relative_path,
            expected_revision,
            edits,
        )
    }
}

#[cfg(test)]
#[path = "arrange_tests.rs"]
mod tests;
