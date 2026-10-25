//! The design frame/host protocol (SPEC-024 design §6, ADR-005), defined once.
//!
//! A design frame runs the design's own scripts beside the probe (`renderer/design/probe.js`), so
//! everything it posts may be forged. This module holds the closed list of messages a design
//! frame may post, their payload schemas and limits, and [`parse_frame_message`], the first half
//! of the host-side check: it validates an envelope as data and classifies keys. The second half,
//! which needs the view the message came from (its revision, its project and its blocked list),
//! is [`crate::Workbench::check_design_message`] in `design::views`.
//!
//! The list is separate from the shared renderer's (`renderer_protocol`), so the renderer's
//! packaged-scripts-only frame keeps its own policy and messages. [`document`] turns the
//! constants into the checked-in `renderer/design/protocol.json`, which the probe is served
//! with; a test fails when the file differs. Regenerate it with
//! `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1 pwsh scripts/test-core.ps1 -p peer-spec-core -- design_protocol`
//! (macOS: `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core design_protocol`).
//!
//! Keys (D50): the frame forwards Esc, F6, F11 and primary-modifier shortcuts, and tool keys only
//! while a tool is active. Keys that write (Delete, Backspace, Ctrl/Cmd+D, Alt+Up/Down,
//! Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z, Ctrl+Y) are dropped here whatever the frame claims, so a design
//! can never make the app write by sending keys.
//!
//! Depends on `serde`, `serde_json` and the renderer protocol's external-link grammar only.
use crate::renderer_protocol::{FRAME_VERSION_KEY, checked_external_url};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Incremented when a message or record changes incompatibly.
pub(crate) const PROTOCOL_VERSION: u64 = 1;

/// The one envelope kind a design frame posts.
const MESSAGE_KIND: &str = "message";

/// A view id: 128 random bits as lowercase hexadecimal.
pub(crate) const VIEW_ID_LENGTH: usize = 32;
/// Longest URL a `blocked` entry or a `link` carries, in UTF-8 bytes.
pub(crate) const MAXIMUM_URL_BYTES: u64 = 2_048;
/// Most entries in one `blocked` report, and most a view lists (design §16).
pub(crate) const MAXIMUM_BLOCKED_ENTRIES: u64 = 50;
/// Longest violated directive or resource kind, in UTF-8 bytes.
pub(crate) const MAXIMUM_DIRECTIVE_BYTES: u64 = 64;
/// Longest `KeyboardEvent.key` or `code`, in UTF-8 bytes.
pub(crate) const MAXIMUM_KEY_BYTES: u64 = 32;
/// Largest reported document width or height, in CSS pixels.
pub(crate) const MAXIMUM_GEOMETRY_MAGNITUDE: u64 = 1_000_000;
/// Longest message name, in UTF-8 bytes.
const MAXIMUM_NAME_BYTES: u64 = 64;

/// The path, below a view's prefix, the probe is served at.
pub(crate) const PROBE_PATH: &str = "__peerspec/probe.js";

const LIMITS: &[(&str, u64)] = &[
    ("maximumBlockedEntries", MAXIMUM_BLOCKED_ENTRIES),
    ("maximumDirectiveBytes", MAXIMUM_DIRECTIVE_BYTES),
    ("maximumGeometryMagnitude", MAXIMUM_GEOMETRY_MAGNITUDE),
    ("maximumKeyBytes", MAXIMUM_KEY_BYTES),
    ("maximumNameBytes", MAXIMUM_NAME_BYTES),
    ("maximumUrlBytes", MAXIMUM_URL_BYTES),
    ("viewIDLength", VIEW_ID_LENGTH as u64),
];

/// What a `blocked` entry names, from the violated directive (`securitypolicyviolation`).
pub(crate) const BLOCKED_KINDS: &[&str] = &[
    "script",
    "style",
    "font",
    "image",
    "media",
    "connection",
    "frame",
    "form",
    "worker",
    "other",
];
/// What a clicked link points at, as the probe sees it: a fragment of this design, a path on the
/// design origin, or anything else.
pub(crate) const LINK_KINDS: &[&str] = &["fragment", "design", "other"];
/// Keys forwarded only while a tool is active (design §6).
pub(crate) const TOOL_KEYS: &[&str] = &["v", "r", "d", "h", "p", "[", "]", "Enter"];

/// The JSON type of one payload field.
#[derive(Clone, Copy)]
enum Kind {
    String,
    /// A finite number.
    Number,
    Boolean,
    /// An array of objects described by the named record.
    Records(&'static str),
}

/// One payload field: its type, the limit that bounds it and, for a string, its allowed values.
struct Field {
    name: &'static str,
    kind: Kind,
    /// Name of the entry in [`LIMITS`]: the longest string in bytes (exactly this many for
    /// `viewIDLength`), the largest absolute number, or the most records.
    limit: Option<&'static str>,
    non_negative: bool,
    one_of: Option<&'static [&'static str]>,
}

impl Field {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            limit: None,
            non_negative: false,
            one_of: None,
        }
    }
    const fn limited(mut self, limit: &'static str) -> Self {
        self.limit = Some(limit);
        self
    }
    const fn non_negative(mut self) -> Self {
        self.non_negative = true;
        self
    }
    const fn one_of(mut self, values: &'static [&'static str]) -> Self {
        self.one_of = Some(values);
        self
    }
    fn describe(&self) -> Value {
        let mut description = match self.kind {
            Kind::String => json!({ "type": "string" }),
            Kind::Number => json!({ "type": "number" }),
            Kind::Boolean => json!({ "type": "boolean" }),
            Kind::Records(record) => json!({ "type": "array", "items": record }),
        };
        let object = description
            .as_object_mut()
            .expect("kinds describe themselves as objects");
        if let Some(limit) = self.limit {
            object.insert("limit".into(), json!(limit));
        }
        if self.non_negative {
            object.insert("minimum".into(), json!(0));
        }
        if let Some(values) = self.one_of {
            object.insert("values".into(), json!(values));
        }
        description
    }
}

struct Record {
    name: &'static str,
    fields: &'static [Field],
}

struct Message {
    name: &'static str,
    purpose: &'static str,
    fields: &'static [Field],
}

const RECORDS: &[Record] = &[Record {
    name: "blockedRequest",
    fields: &[
        Field::new("kind", Kind::String)
            .limited("maximumDirectiveBytes")
            .one_of(BLOCKED_KINDS),
        Field::new("url", Kind::String).limited("maximumUrlBytes"),
        Field::new("directive", Kind::String).limited("maximumDirectiveBytes"),
    ],
}];

const MESSAGES: &[Message] = &[
    Message {
        name: "ready",
        purpose: "The design loaded in its view: the view id the probe was served for, the document's size in CSS pixels, and whether its fonts finished loading. Sent again when the fonts finish.",
        fields: &[
            Field::new("viewID", Kind::String).limited("viewIDLength"),
            Field::new("width", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("fontsReady", Kind::Boolean),
        ],
    },
    Message {
        name: "blocked",
        purpose: "Loads the frame's content security policy refused (securitypolicyviolation), in the order they happened. The host adds them to the view's blocked list.",
        fields: &[
            Field::new("entries", Kind::Records("blockedRequest")).limited("maximumBlockedEntries")
        ],
    },
    Message {
        name: "key",
        purpose: "A key the frame does not keep: Esc, F6, F11, a Ctrl or Cmd shortcut, or a tool key while a tool is active. Keys that write are dropped by the host (D50).",
        fields: &[
            Field::new("key", Kind::String).limited("maximumKeyBytes"),
            Field::new("code", Kind::String).limited("maximumKeyBytes"),
            Field::new("shift", Kind::Boolean),
            Field::new("alt", Kind::Boolean),
            Field::new("control", Kind::Boolean),
            Field::new("meta", Kind::Boolean),
        ],
    },
    Message {
        name: "link",
        purpose: "A link the probe kept from navigating the frame: a design path on the design origin (with its fragment), or any other URL. The host decides what it opens.",
        fields: &[
            Field::new("url", Kind::String).limited("maximumUrlBytes"),
            Field::new("kind", Kind::String)
                .limited("maximumNameBytes")
                .one_of(LINK_KINDS),
        ],
    },
];

fn fields_object(fields: &[Field]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|field| (field.name.to_owned(), field.describe()))
            .collect(),
    )
}

/// The checked-in `renderer/design/protocol.json`: pretty-printed JSON with sorted keys and a
/// final newline.
pub fn document() -> String {
    let limits: Map<_, _> = LIMITS
        .iter()
        .map(|(name, value)| ((*name).to_owned(), json!(value)))
        .collect();
    let records: Map<_, _> = RECORDS
        .iter()
        .map(|record| (record.name.to_owned(), fields_object(record.fields)))
        .collect();
    let messages: Map<_, _> = MESSAGES
        .iter()
        .map(|message| {
            (
                message.name.to_owned(),
                json!({ "purpose": message.purpose, "fields": fields_object(message.fields) }),
            )
        })
        .collect();
    let document = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "frame": {
            "versionKey": FRAME_VERSION_KEY,
            "toHost": {
                MESSAGE_KIND: {
                    "purpose": "A design-frame message (`messages`) and its payload.",
                    "fields": {
                        "name": { "type": "string", "limit": "maximumNameBytes" },
                        "payload": { "type": "record" },
                    },
                },
            },
        },
        "probe": {
            "path": PROBE_PATH,
            "offsetAttribute": crate::design::source_map::SERVED_OFFSET_ATTRIBUTE,
        },
        "keys": { "tool": TOOL_KEYS },
        "limits": limits,
        "records": records,
        "messages": messages,
    });
    let mut text = serde_json::to_string_pretty(&document)
        .expect("a document built from constants always serializes");
    text.push('\n');
    text
}

/// What the host makes of one envelope a design frame posted (REQ-189.1).
///
/// Produced by [`crate::Workbench::check_design_message`]. Every variant is view state only: no
/// message starts a capture, a request, a navigation of the app, a file access or a write.
/// [`DesignMessage::Dropped`] and [`DesignMessage::Rejected`] name their reason, which the
/// interface may report on the console but never acts on.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignMessage {
    /// The design loaded; its document size in CSS pixels.
    Ready {
        width: f64,
        height: f64,
        fonts_ready: bool,
    },
    /// Policy refusals were added to the view's blocked list: how many the list now holds (at
    /// most 50) and how many were counted in all.
    Blocked { listed: u32, count: u32 },
    /// A forwarded key the interface may treat as pressed in the app; never a key that writes.
    Key {
        key: String,
        code: String,
        shift: bool,
        alt: bool,
        control: bool,
        meta: bool,
    },
    /// A link click, resolved against the view.
    Link { link: DesignLink },
    /// A well-formed message the host never acts on: a key that writes (D50).
    Dropped { name: String, reason: String },
    /// The envelope breaks the protocol; `name` is the message name when known.
    Rejected {
        name: Option<String>,
        reason: String,
    },
}

/// Where a clicked link in a design points (REQ-173.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignLink {
    /// A fragment of the design itself, without its `#`.
    Fragment { fragment: String },
    /// Another design of the same specification, by its specification-relative path, with the
    /// fragment (state) it names. The interface opens it in the reader.
    Design {
        relative_path: String,
        fragment: Option<String>,
    },
    /// A web page (`http` or `https`) that the external-link check accepted: shown with Open in
    /// browser.
    External { url: String },
    /// Anything else (another file of the project, another scheme): its target is shown, nothing
    /// opens.
    NotOpenable { url: String },
}

/// A key press as the frame reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyPress {
    pub(crate) key: String,
    pub(crate) code: String,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) control: bool,
    pub(crate) meta: bool,
}

/// One `blocked` entry as the frame reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportedBlock {
    pub(crate) kind: String,
    pub(crate) url: String,
    pub(crate) directive: String,
}

/// An envelope that passed the data checks, before the view resolves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FrameMessage {
    Ready {
        view_id: String,
        width: f64,
        height: f64,
        fonts_ready: bool,
    },
    Blocked(Vec<ReportedBlock>),
    Key(KeyPress),
    /// A link of kind `fragment` (the URL is `#…`), `design` (a path on the design origin) or
    /// `other`.
    Link {
        url: String,
        kind: String,
    },
    /// A message the host refuses to act on, with its name and reason.
    Dropped {
        name: String,
        reason: String,
    },
    Rejected {
        name: Option<String>,
        reason: String,
    },
}

fn rejected(name: Option<&str>, reason: impl Into<String>) -> FrameMessage {
    FrameMessage::Rejected {
        name: name.map(str::to_owned),
        reason: reason.into(),
    }
}

/// Validates an envelope a design frame posted as data: the protocol version, the envelope, the
/// message name, its payload's fields, types and limits, and for a key whether it may be
/// forwarded at all. `tool_active` is the interface's own state (never the frame's): tool keys
/// pass only while it holds a tool. Unknown and missing fields are rejected.
pub(crate) fn parse_frame_message(envelope: &Value, tool_active: bool) -> FrameMessage {
    let Some(object) = envelope.as_object() else {
        return rejected(None, "it is not an object");
    };
    if object.get(FRAME_VERSION_KEY) != Some(&json!(PROTOCOL_VERSION)) {
        return rejected(
            None,
            format!("it does not carry {FRAME_VERSION_KEY} {PROTOCOL_VERSION}"),
        );
    }
    if object.get("kind").and_then(Value::as_str) != Some(MESSAGE_KIND) {
        return rejected(None, format!("its kind is not {MESSAGE_KIND:?}"));
    }
    if let Some(unknown) = object
        .keys()
        .find(|key| ![FRAME_VERSION_KEY, "kind", "name", "payload"].contains(&key.as_str()))
    {
        return rejected(None, format!("it has the unknown field {unknown:?}"));
    }
    let Some(name) = object.get("name").and_then(Value::as_str) else {
        return rejected(None, "it has no name");
    };
    if name.len() as u64 > MAXIMUM_NAME_BYTES {
        return rejected(None, "its name is too long");
    }
    let Some(message) = MESSAGES.iter().find(|message| message.name == name) else {
        return rejected(Some(name), "it is not defined in the design protocol");
    };
    let Some(payload) = object.get("payload").and_then(Value::as_object) else {
        return rejected(Some(name), "its payload is not an object");
    };
    if let Err(reason) = check_fields(payload, message.fields) {
        return rejected(Some(name), reason);
    }
    let text = |field: &str| payload[field].as_str().unwrap_or_default().to_owned();
    let flag = |field: &str| payload[field].as_bool().unwrap_or_default();
    let number = |field: &str| payload[field].as_f64().unwrap_or_default();
    match name {
        "ready" => FrameMessage::Ready {
            view_id: text("viewID"),
            width: number("width"),
            height: number("height"),
            fonts_ready: flag("fontsReady"),
        },
        "blocked" => FrameMessage::Blocked(
            payload["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| ReportedBlock {
                    kind: entry["kind"].as_str().unwrap_or_default().to_owned(),
                    url: entry["url"].as_str().unwrap_or_default().to_owned(),
                    directive: entry["directive"].as_str().unwrap_or_default().to_owned(),
                })
                .collect(),
        ),
        "key" => classify_key(
            KeyPress {
                key: text("key"),
                code: text("code"),
                shift: flag("shift"),
                alt: flag("alt"),
                control: flag("control"),
                meta: flag("meta"),
            },
            tool_active,
        ),
        _ => FrameMessage::Link {
            url: text("url"),
            kind: text("kind"),
        },
    }
}

/// Whether `key` may reach the app (design §6, D50). A key that writes is dropped whatever its
/// other modifiers; a key the frame should have kept is rejected.
fn classify_key(key: KeyPress, tool_active: bool) -> FrameMessage {
    let primary = key.control || key.meta;
    let letter = key.key.to_ascii_lowercase();
    let writes = matches!(key.key.as_str(), "Delete" | "Backspace")
        || (primary && matches!(letter.as_str(), "d" | "z" | "y"))
        || (key.alt && matches!(key.key.as_str(), "ArrowUp" | "ArrowDown"));
    if writes {
        return FrameMessage::Dropped {
            name: "key".into(),
            reason: format!(
                "{} changes files and acts only with the keyboard focus in the app",
                key.key
            ),
        };
    }
    let unmodified = !key.shift && !key.alt && !primary;
    let forwarded = match key.key.as_str() {
        "Escape" | "F11" => unmodified,
        "F6" => !key.alt && !primary,
        _ if primary => true,
        tool if TOOL_KEYS.contains(&tool) && !key.alt && !primary => {
            if !tool_active {
                return rejected(
                    Some("key"),
                    "tool keys are forwarded only while a tool is active",
                );
            }
            true
        }
        _ => false,
    };
    if forwarded {
        FrameMessage::Key(key)
    } else {
        rejected(
            Some("key"),
            format!("{} is not a key the frame forwards", key.key),
        )
    }
}

/// The external link a design's `other` link may open: `http` or `https` only (REQ-173.6),
/// through the one external-link grammar.
pub(crate) fn web_link(url: &str) -> Option<&str> {
    let accepted = checked_external_url(url).ok()?;
    let scheme = accepted.split_once(':')?.0;
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        .then_some(accepted)
}

fn limit(name: &str) -> u64 {
    LIMITS
        .iter()
        .find(|(limit, _)| *limit == name)
        .map(|(_, value)| *value)
        .expect("field limits name declared limits (checked by a test)")
}

fn check_fields(object: &Map<String, Value>, fields: &[Field]) -> Result<(), String> {
    if let Some(unknown) = object
        .keys()
        .find(|key| !fields.iter().any(|field| field.name == *key))
    {
        return Err(format!("it has the unknown field {unknown:?}"));
    }
    for field in fields {
        let value = object
            .get(field.name)
            .ok_or_else(|| format!("{} is missing", field.name))?;
        check_value(field, value)?;
    }
    Ok(())
}

fn check_value(field: &Field, value: &Value) -> Result<(), String> {
    let name = field.name;
    let bound = field.limit.map(limit);
    match field.kind {
        Kind::String => {
            let text = value
                .as_str()
                .ok_or_else(|| format!("{name} is not a string"))?;
            let length = text.len() as u64;
            match (field.limit, bound) {
                (Some("viewIDLength"), Some(exact)) if length != exact => {
                    return Err(format!("{name} is not {exact} bytes long"));
                }
                (_, Some(maximum)) if length > maximum => {
                    return Err(format!("{name} is {length} bytes, more than {maximum}"));
                }
                _ => {}
            }
            if let Some(values) = field.one_of
                && !values.contains(&text)
            {
                return Err(format!("{name} is not one of {}", values.join(", ")));
            }
            Ok(())
        }
        Kind::Number => {
            let number = value
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("{name} is not a finite number"))?;
            if field.non_negative && number < 0.0 {
                return Err(format!("{name} is {number}, less than 0"));
            }
            match bound {
                Some(maximum) if number.abs() > maximum as f64 => {
                    Err(format!("{name} is {number}, beyond {maximum}"))
                }
                _ => Ok(()),
            }
        }
        Kind::Boolean => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| format!("{name} is not a boolean")),
        Kind::Records(record) => {
            let items = value
                .as_array()
                .ok_or_else(|| format!("{name} is not an array"))?;
            if let Some(maximum) = bound
                && items.len() as u64 > maximum
            {
                return Err(format!(
                    "{name} has {} items, more than {maximum}",
                    items.len()
                ));
            }
            let fields = RECORDS
                .iter()
                .find(|candidate| candidate.name == record)
                .expect("record kinds name declared records (checked by a test)")
                .fields;
            items.iter().try_for_each(|item| {
                let object = item
                    .as_object()
                    .ok_or_else(|| format!("{name} has an item that is not an object"))?;
                check_fields(object, fields).map_err(|reason| format!("{name}: {reason}"))
            })
        }
    }
}

#[cfg(test)]
#[path = "design_protocol_tests.rs"]
mod tests;
