//! Canvases: `.canvas` files in JSON Canvas 1.0 that arrange a specification's HTML screens on
//! one board (SPEC-024 REQ-231, D39, ADR-007, design §20).
//!
//! [`Canvas`] is the file's typed value: `group` nodes are sections, `file` nodes are screens and
//! every other node type is kept as a placeholder; edges are steps. The `peerspec` key adds the
//! start screen (top level) and the element a step starts from (per edge). Every field this module
//! does not model is kept in an `extra` map, so [`Canvas::write`] returns the file with unknown
//! fields intact; keys are written sorted (D57) with two-space indentation.
//!
//! [`Workbench::open_canvas`] reads a canvas of a specification and resolves its screens to the
//! specification's designs; [`canvas_map`] is the text the agent receives about the canvas a
//! request was sent from (REQ-231.5). Only `design/arrange.rs` writes canvases (SPEC-024 T6.5);
//! agents change them as any text file. Each screen comes with its dependencies revision
//! ([`dependencies_revision`]), which canvas pictures are keyed by so a changed linked stylesheet,
//! script or image never shows an old picture. This module depends on `files` for verified reads,
//! on `custom_properties` for where linked files resolve, on `source_map` for a screen's links and
//! on `system` for the design system's gallery and Components section, and never writes.
use super::custom_properties::LinkScope;
use super::source_map::{Namespace, SourceMap};
use super::system::{CanvasComponents, CanvasDesignSystem};
use crate::cancellation::Cancellation;
use crate::digest::DigestEncoder;
use crate::spec_path::SpecPath;
use crate::{CoreState, DocumentKind, Workbench, WorkbenchError, files};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Most nodes a canvas holds (design §16).
pub(crate) const MAXIMUM_NODES: usize = 200;
/// Most edges a canvas holds (design §16).
pub(crate) const MAXIMUM_EDGES: usize = 400;
/// Most bytes of the canvas map an agent receives (design §20).
pub(crate) const MAXIMUM_MAP_BYTES: usize = 8 * 1024;
/// Largest magnitude of a position or size; larger values are refused rather than drawn.
pub(crate) const MAXIMUM_COORDINATE: f64 = 1_000_000_000.0;
/// Most linked files a screen's dependencies revision follows; later links are not followed.
const MAXIMUM_LINKED_FILES: usize = 64;

/// A parsed canvas file. Owns no state beyond the file's value; writing it back with
/// [`Canvas::write`] keeps every field it does not model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Canvas {
    /// In drawing order: the first node is drawn at the bottom.
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peerspec: Option<CanvasMeta>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The canvas's top-level `peerspec` key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct CanvasMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// The node Play starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One node. Positions and sizes are integers in CSS px; non-integer numbers are rounded when
/// read, so they are written back rounded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: NodeKind,
    #[serde(deserialize_with = "coordinate")]
    pub x: i64,
    #[serde(deserialize_with = "coordinate")]
    pub y: i64,
    #[serde(deserialize_with = "coordinate")]
    pub width: i64,
    #[serde(deserialize_with = "coordinate")]
    pub height: i64,
    /// A section's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A screen's design, relative to the specification folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A screen's state: the fragment (`#‹state›`) the screen reads from its address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A node's `type`: the two kinds a canvas arranges, and any other kept by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub(crate) enum NodeKind {
    Group,
    File,
    Other(String),
}

impl From<String> for NodeKind {
    fn from(value: String) -> Self {
        match value.as_str() {
            "group" => Self::Group,
            "file" => Self::File,
            _ => Self::Other(value),
        }
    }
}

impl From<NodeKind> for String {
    fn from(kind: NodeKind) -> Self {
        match kind {
            NodeKind::Group => "group".to_owned(),
            NodeKind::File => "file".to_owned(),
            NodeKind::Other(name) => name,
        }
    }
}

/// One edge: a step from one node to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edge {
    pub id: String,
    #[serde(rename = "fromNode")]
    pub from_node: String,
    #[serde(rename = "fromSide", default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<CanvasSide>,
    #[serde(rename = "toNode")]
    pub to_node: String,
    #[serde(rename = "toSide", default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<CanvasSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peerspec: Option<EdgeMeta>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An edge's `peerspec` key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct EdgeMeta {
    /// A CSS selector of the element of the source screen the step starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The selector is structural and may stop matching when the screen changes (design §22).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fragile: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The side of a node an edge attaches to, as JSON Canvas spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CanvasSide {
    Top,
    Right,
    Bottom,
    Left,
}

/// Reads a JSON number as an integer coordinate, rounding a fraction.
fn coordinate<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() || value.abs() > MAXIMUM_COORDINATE {
        return Err(serde::de::Error::custom(
            "a position or size is out of range",
        ));
    }
    // In range by the check above, so the cast is exact after rounding.
    Ok(value.round() as i64)
}

/// Why a canvas cannot be shown: the parse error with its position when the JSON reader gave
/// one, or a broken rule of the canvas (limits, duplicate ids) without a position (REQ-231.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasProblem {
    pub message: String,
    /// From 1.
    pub line: Option<u32>,
    /// From 1.
    pub column: Option<u32>,
}

impl CanvasProblem {
    fn rule(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            line: None,
            column: None,
        }
    }

    fn from_json(error: &serde_json::Error) -> Self {
        let position = |value: usize| u32::try_from(value).ok().filter(|value| *value > 0);
        // serde_json's message ends with " at line L column C"; the position is reported apart.
        let full = error.to_string();
        let message = match full.rfind(" at line ") {
            Some(index) if error.line() > 0 => full[..index].to_owned(),
            _ => full,
        };
        Self {
            message,
            line: position(error.line()),
            column: position(error.column()),
        }
    }
}

impl std::fmt::Display for CanvasProblem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.column) {
            (Some(line), Some(column)) => {
                write!(formatter, "{} (line {line}, column {column})", self.message)
            }
            (Some(line), None) => write!(formatter, "{} (line {line})", self.message),
            _ => formatter.write_str(&self.message),
        }
    }
}

impl Canvas {
    /// Parses a canvas file's text. Text that is empty or only whitespace is an empty canvas (a
    /// new file before its first node). Refuses more than [`MAXIMUM_NODES`] nodes or
    /// [`MAXIMUM_EDGES`] edges and repeated node or edge ids.
    pub(crate) fn parse(text: &str) -> Result<Self, CanvasProblem> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        let canvas: Self =
            serde_json::from_str(text).map_err(|error| CanvasProblem::from_json(&error))?;
        if canvas.nodes.len() > MAXIMUM_NODES {
            return Err(CanvasProblem::rule(format!(
                "A canvas holds at most {MAXIMUM_NODES} nodes; this one has {}.",
                canvas.nodes.len()
            )));
        }
        if canvas.edges.len() > MAXIMUM_EDGES {
            return Err(CanvasProblem::rule(format!(
                "A canvas holds at most {MAXIMUM_EDGES} edges; this one has {}.",
                canvas.edges.len()
            )));
        }
        let mut node_ids = HashSet::new();
        if let Some(node) = canvas.nodes.iter().find(|node| !node_ids.insert(&node.id)) {
            return Err(CanvasProblem::rule(format!(
                "Two nodes have the id \"{}\".",
                node.id
            )));
        }
        let mut edge_ids = HashSet::new();
        if let Some(edge) = canvas.edges.iter().find(|edge| !edge_ids.insert(&edge.id)) {
            return Err(CanvasProblem::rule(format!(
                "Two edges have the id \"{}\".",
                edge.id
            )));
        }
        Ok(canvas)
    }

    /// The file's text: pretty JSON with two-space indentation, keys sorted at every level (D57)
    /// and a final newline. Unknown fields are kept.
    pub(crate) fn write(&self) -> Result<String, serde_json::Error> {
        let value = sorted(serde_json::to_value(self)?);
        let mut text = serde_json::to_string_pretty(&value)?;
        text.push('\n');
        Ok(text)
    }

    /// The node `id`.
    pub(crate) fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// The screen Play starts from: the `peerspec.start` node when it is a screen, else the first
    /// screen; `None` without screens.
    pub(crate) fn start(&self) -> Option<&Node> {
        self.peerspec
            .as_ref()
            .and_then(|meta| meta.start.as_deref())
            .and_then(|id| self.node(id))
            .filter(|node| node.is_screen())
            .or_else(|| self.nodes.iter().find(|node| node.is_screen()))
    }

    /// The innermost section whose box holds `node`'s box (JSON Canvas groups by geometry).
    pub(crate) fn section_of(&self, node: &Node) -> Option<&Node> {
        self.nodes
            .iter()
            .filter(|group| group.kind == NodeKind::Group && group.id != node.id)
            .filter(|group| {
                node.x >= group.x
                    && node.y >= group.y
                    && node.x + node.width <= group.x + group.width
                    && node.y + node.height <= group.y + group.height
            })
            .min_by_key(|group| group.width.saturating_mul(group.height))
    }
}

/// `value` with the keys of every object in sorted order, whatever map order `serde_json` was
/// built with (another crate of the application may enable its insertion order).
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, sorted(value)))
                    .collect(),
            )
        }
        Value::Array(values) => Value::Array(values.into_iter().map(sorted).collect()),
        other => other,
    }
}

impl Node {
    /// Whether the node is a screen: a `file` node that names a file. A `file` node without one
    /// is a placeholder.
    pub(crate) fn is_screen(&self) -> bool {
        self.kind == NodeKind::File && self.file.is_some()
    }

    /// A screen's state without its `#`; `None` without one or for a subpath that is not a
    /// fragment.
    pub(crate) fn state(&self) -> Option<&str> {
        self.subpath
            .as_deref()
            .and_then(|subpath| subpath.strip_prefix('#'))
            .filter(|state| !state.is_empty())
    }

    /// A screen's file name without its extension, as labels and the canvas map name it.
    fn screen_name(file: &str) -> String {
        Path::new(file)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(file)
            .to_owned()
    }
}

/// A canvas of a specification as the interface shows it (REQ-231, REQ-232).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasDocument {
    pub specification_id: String,
    pub relative_path: String,
    /// The digest of the bytes read; arrangement edits name it as their expected revision.
    pub revision: String,
    pub content: CanvasContent,
    /// The design system's Components section (REQ-235.2, design §23): `None` when no screen of
    /// this canvas links the design system's tokens stylesheet or components script, when the
    /// project has no design system, and for a canvas that does not parse.
    pub components: Option<CanvasComponents>,
}

/// A canvas that parsed, or why it did not: the reader then opens Source with the problem and
/// Design is disabled with it (REQ-231.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CanvasContent {
    Arranged(CanvasLayout),
    Invalid(CanvasProblem),
}

/// The nodes and steps of a parsed canvas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasLayout {
    /// In the file's order, which is the drawing order: the first is drawn at the bottom.
    pub nodes: Vec<CanvasNode>,
    pub steps: Vec<CanvasStep>,
    /// The start screen's node id (`peerspec.start`, else the first screen); `None` without
    /// screens.
    pub start: Option<String>,
    /// What the canvas names that cannot be followed but does not stop it from showing: a start
    /// that is not a screen, a subpath that is not a fragment.
    pub problems: Vec<String>,
}

/// One node with its box in CSS px.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasNode {
    pub id: String,
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    /// JSON Canvas colour: a preset `"1"`–`"6"` or a hex colour.
    pub color: Option<String>,
    pub kind: CanvasNodeKind,
}

/// What a node is on the canvas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CanvasNodeKind {
    /// A `group` node.
    Section { label: Option<String> },
    /// A `file` node: the design shown at the node's size in `state`.
    Screen {
        /// As the node names it, relative to the specification folder.
        file: String,
        /// The file's name without its extension.
        name: String,
        /// The subpath's fragment without `#`.
        state: Option<String>,
        /// The innermost section holding the screen.
        section: Option<String>,
        resolution: ScreenResolution,
    },
    /// Any other node type (text, link, or one JSON Canvas may add), shown as a placeholder.
    Placeholder { node_type: String },
}

/// What a screen's file is in the specification (REQ-231.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ScreenResolution {
    /// A design of the specification at `revision`, to register a live view with.
    /// `dependencies_revision` also covers the local files the design links; the screen's canvas
    /// picture is keyed by it.
    Design {
        revision: String,
        dependencies_revision: String,
    },
    /// The project's design system's gallery (REQ-235, design §20), named by a relative path
    /// that leaves the specification: register its live view with this specification, path and
    /// revision, which are the design system's. `dependencies_revision` as for a design.
    DesignSystemGallery {
        specification_id: String,
        relative_path: String,
        revision: String,
        dependencies_revision: String,
    },
    /// No file of the specification's inventory at that path: "File not found".
    NotFound,
    /// A file of the specification that is not an HTML design: "Not a design".
    NotADesign,
    /// A design that could not be read (too large, changed while read).
    Unreadable { reason: String },
}

/// One edge as a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasStep {
    pub id: String,
    pub from_node: String,
    pub from_side: Option<CanvasSide>,
    pub to_node: String,
    pub to_side: Option<CanvasSide>,
    pub label: Option<String>,
    /// The CSS selector of the element the step starts from (`peerspec.from`).
    pub start_element: Option<String>,
    /// The selector is structural and may move (design §22).
    pub fragile: bool,
    /// The step's ends the canvas has no node for, drawn as "missing screen".
    pub missing_nodes: Vec<String>,
}

impl Canvas {
    /// The layout the interface shows, with each screen resolved by `resolve` (called once per
    /// distinct file).
    fn layout(
        &self,
        mut resolve: impl FnMut(&str) -> Result<ScreenResolution, WorkbenchError>,
    ) -> Result<CanvasLayout, WorkbenchError> {
        let mut resolved: HashMap<&str, ScreenResolution> = HashMap::new();
        let mut problems = Vec::new();
        let mut nodes = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let kind = match (&node.kind, node.file.as_deref()) {
                (NodeKind::Group, _) => CanvasNodeKind::Section {
                    label: node.label.clone(),
                },
                (NodeKind::File, Some(file)) => {
                    let resolution = match resolved.get(file) {
                        Some(resolution) => resolution.clone(),
                        None => {
                            let resolution = resolve(file)?;
                            resolved.insert(file, resolution.clone());
                            resolution
                        }
                    };
                    if node.subpath.is_some() && node.state().is_none() {
                        problems.push(format!(
                            "The screen \"{}\" has a subpath that does not start with #.",
                            node.id
                        ));
                    }
                    CanvasNodeKind::Screen {
                        file: file.to_owned(),
                        name: Node::screen_name(file),
                        state: node.state().map(str::to_owned),
                        section: self.section_of(node).map(|section| section.id.clone()),
                        resolution,
                    }
                }
                (NodeKind::File, None) => CanvasNodeKind::Placeholder {
                    node_type: "file".to_owned(),
                },
                (NodeKind::Other(name), _) => CanvasNodeKind::Placeholder {
                    node_type: name.clone(),
                },
            };
            nodes.push(CanvasNode {
                id: node.id.clone(),
                x: node.x,
                y: node.y,
                width: node.width,
                height: node.height,
                color: node.color.clone(),
                kind,
            });
        }
        if let Some(start) = self
            .peerspec
            .as_ref()
            .and_then(|meta| meta.start.as_deref())
            && self.node(start).is_none_or(|node| !node.is_screen())
        {
            problems.push(format!(
                "The start \"{start}\" is not a screen of this canvas."
            ));
        }
        let steps = self
            .edges
            .iter()
            .map(|edge| {
                let meta = edge.peerspec.as_ref();
                CanvasStep {
                    id: edge.id.clone(),
                    from_node: edge.from_node.clone(),
                    from_side: edge.from_side,
                    to_node: edge.to_node.clone(),
                    to_side: edge.to_side,
                    label: edge.label.clone(),
                    start_element: meta.and_then(|meta| meta.from.clone()),
                    fragile: meta.is_some_and(|meta| meta.fragile),
                    missing_nodes: [&edge.from_node, &edge.to_node]
                        .into_iter()
                        .filter(|id| self.node(id).is_none())
                        .cloned()
                        .collect(),
                }
            })
            .collect();
        Ok(CanvasLayout {
            nodes,
            steps,
            start: self.start().map(|node| node.id.clone()),
            problems,
        })
    }
}

/// The text map of the canvas `relative_path` the agent receives with a request sent from it
/// (REQ-231.5): its start, its sections with their screens (file, state, size, node id), the
/// screens outside sections, the other nodes by type, then its steps (`from › “start element”
/// → to: label`). At most [`MAXIMUM_MAP_BYTES`], cut at a line and ending with how many lines
/// were left out.
pub(crate) fn canvas_map(relative_path: &str, canvas: &Canvas) -> String {
    let mut lines = vec![match canvas.start() {
        Some(start) => format!(
            "Canvas {relative_path}. Play starts at {}.",
            endpoint(canvas, &start.id)
        ),
        None => format!("Canvas {relative_path}. It has no screens."),
    }];
    let screen_line = |node: &Node| {
        let mut line = format!("- {}", node.file.as_deref().unwrap_or_default());
        if let Some(state) = node.state() {
            line.push_str(&format!(", state #{state}"));
        }
        line.push_str(&format!(
            ", {} × {} (node \"{}\")",
            node.width, node.height, node.id
        ));
        line
    };
    let screens = || canvas.nodes.iter().filter(|node| node.is_screen());
    for section in canvas
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Group)
    {
        lines.push(format!(
            "Section \"{}\" (node \"{}\"):",
            section.label.as_deref().unwrap_or("Untitled"),
            section.id
        ));
        let inside: Vec<String> = screens()
            .filter(|node| {
                canvas
                    .section_of(node)
                    .is_some_and(|of| of.id == section.id)
            })
            .map(screen_line)
            .collect();
        if inside.is_empty() {
            lines.push("- no screens".to_owned());
        }
        lines.extend(inside);
    }
    let outside: Vec<String> = screens()
        .filter(|node| canvas.section_of(node).is_none())
        .map(screen_line)
        .collect();
    if !outside.is_empty() {
        lines.push("Screens outside sections:".to_owned());
        lines.extend(outside);
    }
    let mut others: Vec<(String, usize)> = Vec::new();
    for node in &canvas.nodes {
        let name = match (&node.kind, &node.file) {
            (NodeKind::Other(name), _) => name.clone(),
            (NodeKind::File, None) => "file without a path".to_owned(),
            _ => continue,
        };
        match others.iter_mut().find(|(other, _)| *other == name) {
            Some((_, count)) => *count += 1,
            None => others.push((name, 1)),
        }
    }
    if !others.is_empty() {
        let listed: Vec<String> = others
            .iter()
            .map(|(name, count)| format!("{count} {name}"))
            .collect();
        lines.push(format!(
            "Other nodes (shown as placeholders): {}.",
            listed.join(", ")
        ));
    }
    if !canvas.edges.is_empty() {
        lines.push("Steps:".to_owned());
        for edge in &canvas.edges {
            let mut line = format!("- {}", endpoint(canvas, &edge.from_node));
            match edge.peerspec.as_ref().and_then(|meta| meta.from.as_deref()) {
                Some(selector) => {
                    line.push_str(&format!(" › “{selector}”"));
                    if edge.peerspec.as_ref().is_some_and(|meta| meta.fragile) {
                        line.push_str(" (start element may move)");
                    }
                }
                None => line.push_str(" (no start element)"),
            }
            line.push_str(&format!(" → {}", endpoint(canvas, &edge.to_node)));
            if let Some(label) = &edge.label {
                line.push_str(&format!(": {label}"));
            }
            lines.push(line);
        }
    }
    bounded_lines(lines)
}

/// The canvas map of a canvas's bytes, or what the agent is told when they do not parse.
pub(crate) fn canvas_map_of(relative_path: &str, bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => match Canvas::parse(text) {
            Ok(canvas) => canvas_map(relative_path, &canvas),
            Err(problem) => format!("Canvas {relative_path} does not parse: {problem}."),
        },
        Err(_) => format!("Canvas {relative_path} is not UTF-8 text."),
    }
}

/// How the canvas map names a step's end.
fn endpoint(canvas: &Canvas, id: &str) -> String {
    match canvas.node(id) {
        Some(node) => match (&node.kind, node.file.as_deref()) {
            (NodeKind::File, Some(file)) => match node.state() {
                Some(state) => format!("{file}#{state}"),
                None => file.to_owned(),
            },
            (NodeKind::Group, _) => format!(
                "section \"{}\"",
                node.label.as_deref().unwrap_or("Untitled")
            ),
            (NodeKind::File, None) => format!("file node \"{id}\""),
            (NodeKind::Other(name), _) => format!("{name} node \"{id}\""),
        },
        None => format!("missing node \"{id}\""),
    }
}

/// `lines` joined by newlines within [`MAXIMUM_MAP_BYTES`]: whole lines are kept while the rest
/// fits, then one line says how many were left out.
fn bounded_lines(lines: Vec<String>) -> String {
    let total = lines.len();
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        let omitted = |kept: usize| format!("… {} more lines left out.", total - kept);
        let separator = usize::from(!text.is_empty());
        let rest_fits = text.len() + separator + line.len() <= MAXIMUM_MAP_BYTES;
        let room_for_note = index + 1 == total
            || text.len() + separator + line.len() + 1 + omitted(index + 1).len()
                <= MAXIMUM_MAP_BYTES;
        if !(rest_fits && room_for_note) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&omitted(index));
            return text;
        }
        if separator == 1 {
            text.push('\n');
        }
        text.push_str(line);
    }
    text
}

/// A canvas file of a specification as read: its path, text and revision.
pub(crate) struct ReadCanvas {
    pub path: SpecPath,
    pub text: String,
    /// The digest of the bytes read; arrangement edits name it as their expected revision.
    pub revision: String,
}

/// Reads the canvas `relative_path` of `specification_id`: a `.canvas` file of the
/// specification's inventory, as UTF-8 text without null bytes. Returns the specification's root
/// with it for reading its screens.
///
/// Errors: `InvalidInput` for a path that is not a `.canvas` file, `Unavailable` for one outside
/// the specification's inventory, `Limit` above 2 MiB, `InvalidEncoding`, `Cancelled`, and the
/// specification's errors.
pub(crate) fn read_canvas(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    cancellation: &Cancellation,
) -> Result<(std::fs::File, ReadCanvas), WorkbenchError> {
    let path = SpecPath::parse(relative_path)?;
    if !matches!(files::kind(path.as_str()), DocumentKind::Canvas) {
        return Err(WorkbenchError::InvalidInput(
            "Only a .canvas file opens as a canvas.".into(),
        ));
    }
    let root = core.specification_root(specification_id)?;
    if files::inventory_entry(&root, &path, cancellation)?.is_none() {
        return Err(WorkbenchError::Unavailable(
            "The canvas is outside this specification inventory.".into(),
        ));
    }
    let bytes =
        files::read_verified_with_cancellation(&root, &path, files::TEXT_LIMIT, cancellation)?;
    let (text, revision) = canvas_text(bytes)?;
    Ok((
        root,
        ReadCanvas {
            path,
            text,
            revision,
        },
    ))
}

/// The text and revision of a canvas's bytes, which must be UTF-8 without null bytes.
fn canvas_text(bytes: Vec<u8>) -> Result<(String, String), WorkbenchError> {
    if bytes.contains(&0) {
        return Err(WorkbenchError::InvalidEncoding(
            "Binary null bytes cannot be shown as a canvas.".into(),
        ));
    }
    let revision = files::digest(&bytes);
    let text = String::from_utf8(bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("The canvas is not UTF-8 text.".into()))?;
    Ok((text, revision))
}

/// What tells a screen's pictures apart beyond its own file (design §20): a `digest-v2` of the
/// design's `revision` and, for each local file the design at `design` (a path below the links'
/// root) loads, in document order, once each and at most [`MAXIMUM_LINKED_FILES`], its path and
/// version. A file of `recorded` (specification-relative, as a proposal side records it, `None`
/// for one the side does not have) counts by its recorded digest; any other by its stamp on disk
/// ([`file_stamp`]), so the revision costs no reads of the linked files' bytes. The links followed
/// are stylesheets, icons and other `link`s, the `src` of scripts, images and media, `video`
/// posters and SVG `image`/`use` references, which covers the design system's tokens and
/// components when a screen links them; what a stylesheet imports or a script fetches is not
/// followed.
///
/// Errors: `Cancelled`.
pub(crate) fn dependencies_revision(
    links: &LinkScope,
    design: &SpecPath,
    revision: &str,
    text: &str,
    recorded: &[(SpecPath, Option<String>)],
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    let mut encoder = DigestEncoder::new("canvas-screen-dependencies");
    encoder.text(revision);
    for path in followed_links(design, text) {
        cancellation.check()?;
        let side = links
            .in_specification(&path)
            .and_then(|path| recorded.iter().find(|(recorded, _)| *recorded == path));
        let version = match side {
            Some((_, Some(digest))) => format!("recorded {digest}"),
            Some((_, None)) => "missing".to_owned(),
            None => file_stamp(links.root(), &path),
        };
        encoder.text(path.as_str()).text(&version);
    }
    Ok(encoder.finish())
}

/// The local files the design at `design` (a path below the links' root) loads, as
/// [`dependencies_revision`] counts them: in document order, once each and at most
/// [`MAXIMUM_LINKED_FILES`]. A design too large to parse loads none (a view shows nothing either).
fn followed_links(design: &SpecPath, text: &str) -> Vec<SpecPath> {
    let Ok(map) = SourceMap::parse(text) else {
        return Vec::new();
    };
    let mut followed: Vec<SpecPath> = Vec::new();
    for href in linked_references(&map) {
        let Some(path) = LinkScope::linked_path(design, href) else {
            continue;
        };
        if followed.contains(&path) {
            continue;
        }
        if followed.len() == MAXIMUM_LINKED_FILES {
            break;
        }
        followed.push(path);
    }
    followed
}

/// The files of the specification that screen `screen` (specification-relative) with design text
/// `text` loads, the ones [`dependencies_revision`] counts that lie inside the specification
/// folder: a proposal changing one of them changes how the screen looks (REQ-238).
pub(crate) fn linked_specification_files(
    links: &LinkScope,
    screen: &SpecPath,
    text: &str,
) -> Vec<SpecPath> {
    followed_links(&links.in_root(screen), text)
        .iter()
        .filter_map(|path| links.in_specification(path))
        .collect()
}

/// The URL attributes of `map`'s elements that load a file into the frame, in document order.
fn linked_references<'m>(map: &'m SourceMap<'_>) -> impl Iterator<Item = &'m str> {
    map.elements().iter().flat_map(move |element| {
        let names: &[&str] = match (element.namespace(), element.tag()) {
            (Namespace::Html, "link") => &["href"],
            (
                Namespace::Html,
                "script" | "img" | "source" | "track" | "embed" | "audio" | "input",
            ) => &["src"],
            (Namespace::Html, "video") => &["src", "poster"],
            (Namespace::Svg, "image" | "use") => &["href", "xlink:href"],
            _ => &[],
        };
        names
            .iter()
            .filter_map(move |name| map.attribute_value(element, name))
    })
}

/// A linked file's version without reading it: its identity, length and modification time, or
/// `missing` when it cannot be opened as a file below `root` (the frame loads nothing from it
/// then either).
fn file_stamp(root: &std::fs::File, path: &SpecPath) -> String {
    let opened = files::open_relative(root, path, false)
        .and_then(|file| Ok((files::identity(&file)?, file.metadata()?)));
    match opened {
        Ok((identity, metadata)) if metadata.is_file() => {
            let modified = crate::platform::modified_time(&metadata);
            format!(
                "{identity} {} {}.{:09}",
                metadata.len(),
                modified.seconds,
                modified.nanoseconds
            )
        }
        _ => "missing".to_owned(),
    }
}

/// What the file a screen names is in the specification rooted at `root` (REQ-231.3). Paths are
/// relative to the specification folder; one that leaves it is not found.
fn resolve_screen(
    root: &std::fs::File,
    links: &LinkScope,
    file: &str,
    cancellation: &Cancellation,
) -> Result<ScreenResolution, WorkbenchError> {
    let Ok(path) = SpecPath::parse(file) else {
        return Ok(ScreenResolution::NotFound);
    };
    if files::inventory_entry(root, &path, cancellation)?.is_none() {
        return Ok(ScreenResolution::NotFound);
    }
    if !matches!(files::kind(path.as_str()), DocumentKind::Design) {
        return Ok(ScreenResolution::NotADesign);
    }
    match files::read_verified_with_cancellation(root, &path, files::TEXT_LIMIT, cancellation) {
        Ok(bytes) => {
            let revision = files::digest(&bytes);
            let dependencies_revision = dependencies_revision(
                links,
                &links.in_root(&path),
                &revision,
                &String::from_utf8_lossy(&bytes),
                &[],
                cancellation,
            )?;
            Ok(ScreenResolution::Design {
                revision,
                dependencies_revision,
            })
        }
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        Err(error) => Ok(ScreenResolution::Unreadable {
            reason: error.to_string(),
        }),
    }
}

/// The screen files a canvas's text names (its `file` nodes with a path inside the specification
/// folder); empty for text that does not parse.
pub(crate) fn screen_files(text: &str) -> HashSet<SpecPath> {
    Canvas::parse(text)
        .map(|canvas| {
            canvas
                .nodes
                .iter()
                .filter(|node| node.kind == NodeKind::File)
                .filter_map(|node| SpecPath::parse(node.file.as_deref()?).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The canvas `text` of `specification_id` (rooted at `root`) as one side of a proposal shows it
/// (REQ-238.2): a screen whose file the proposal records on that side (`recorded`: the file and
/// its digest there, `None` where the side has no such file) resolves to those bytes, the design
/// system's gallery and every other file to the saved specification. A recorded screen's
/// dependencies revision counts the files the side records by their recorded digests. No
/// Components section: the canvas shows the saved one beside either side.
///
/// Errors: `Cancelled`, and those of reading the recorded and saved screens.
pub(crate) fn side_content(
    core: &CoreState,
    specification_id: &str,
    root: &std::fs::File,
    text: &str,
    recorded: &[(SpecPath, Option<String>)],
    cancellation: &Cancellation,
) -> Result<CanvasContent, WorkbenchError> {
    let canvas = match Canvas::parse(text) {
        Ok(canvas) => canvas,
        Err(problem) => return Ok(CanvasContent::Invalid(problem)),
    };
    let system = CanvasDesignSystem::open(core, specification_id)?;
    let links = LinkScope::open(core, specification_id, None)?;
    let layout = canvas.layout(|file| {
        let side = SpecPath::parse(file)
            .ok()
            .and_then(|path| recorded.iter().find(|(recorded, _)| *recorded == path));
        match side {
            Some((path, Some(digest))) => {
                if !matches!(files::kind(path.as_str()), DocumentKind::Design) {
                    return Ok(ScreenResolution::NotADesign);
                }
                let bytes = crate::review::read_object(core.directory(), digest)?;
                Ok(ScreenResolution::Design {
                    dependencies_revision: dependencies_revision(
                        &links,
                        &links.in_root(path),
                        digest,
                        &String::from_utf8_lossy(&bytes),
                        recorded,
                        cancellation,
                    )?,
                    revision: digest.clone(),
                })
            }
            Some((_, None)) => Ok(ScreenResolution::NotFound),
            None => {
                match system.gallery_screen(core, &links, specification_id, file, cancellation)? {
                    Some(gallery) => Ok(gallery),
                    None => resolve_screen(root, &links, file, cancellation),
                }
            }
        }
    })?;
    Ok(CanvasContent::Arranged(layout))
}

impl Workbench {
    /// Opens the canvas `relative_path` of a specification (design §20): its nodes and steps with
    /// each screen resolved to a design of the specification and its revision, and the start
    /// screen; a screen naming the design system's gallery resolves to it, and the design
    /// system's Components section comes with the canvas when its screens link the system
    /// (design §23). A canvas that does not parse, exceeds the limits (200 nodes, 400 edges) or repeats
    /// an id opens as [`CanvasContent::Invalid`] with the problem and its position. Reads the
    /// canvas and its screens once each and writes nothing.
    ///
    /// Errors: `InvalidInput` for a path that is not a `.canvas` file, `Unavailable` for one
    /// outside the specification's inventory, `Limit` above 2 MiB, `InvalidEncoding` for bytes
    /// that are not UTF-8 text, `Cancelled`, and the specification's errors.
    pub fn open_canvas(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<CanvasDocument, WorkbenchError> {
        let (
            root,
            ReadCanvas {
                path,
                text,
                revision,
            },
        ) = read_canvas(&self.core, specification_id, relative_path, cancellation)?;
        let (content, components) = match Canvas::parse(&text) {
            Ok(canvas) => {
                let system = CanvasDesignSystem::open(&self.core, specification_id)?;
                let links = LinkScope::open(&self.core, specification_id, None)?;
                let layout = canvas.layout(|file| {
                    match system.gallery_screen(
                        &self.core,
                        &links,
                        specification_id,
                        file,
                        cancellation,
                    )? {
                        Some(gallery) => Ok(gallery),
                        None => resolve_screen(&root, &links, file, cancellation),
                    }
                })?;
                let components =
                    system.components(&self.core, &root, &path, &canvas, cancellation)?;
                (CanvasContent::Arranged(layout), components)
            }
            Err(problem) => (CanvasContent::Invalid(problem), None),
        };
        Ok(CanvasDocument {
            specification_id: specification_id.to_owned(),
            relative_path: path.as_str().to_owned(),
            revision,
            content,
            components,
        })
    }
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod tests;
