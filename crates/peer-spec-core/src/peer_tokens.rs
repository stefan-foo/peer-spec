//! Agent and person tokens in message text (SPEC-018 design §4.1, REQ-114.3b).
//!
//! A token is a Markdown link that names a person's agent or a person by the device key pin, the
//! identity that is the same on every device: `[@agent](peer-agent:<pin>)`,
//! `[@Jana's agent](peer-agent:<pin>)` and `[@Jana](peer-person:<pin>)`. Message text replicates
//! byte for byte and is never rewritten, so device-local person identities (`self`, local UUIDs)
//! never appear in it. The words in the link are only what an older reader sees; every interface
//! draws the label per reader ([`PeerTokenReader::presentation`]).
//!
//! - [`encode`] builds a token; [`Workbench::encode_peer_token`] encodes one for a local person.
//! - [`decode`] finds the tokens of a body. Like skill mentions, only real Markdown links outside
//!   block quotes count; code spans, fenced code and quoted text stay ordinary text. A link with a
//!   token scheme but no valid pin is ordinary text too: a token grants nothing (unlike a pinned
//!   skill), and received text must never fail to render.
//! - [`Workbench::locate_peer_tokens`] locates them for the composer with the person each names.
//!
//! The agent token is presentation only: whether an agent runs comes from the tag at submission
//! (`SubmitMode`), never from the text. Dependency direction: this module reads the `people` store
//! and the device key (`collaboration::identity`); `reader` renders tokens through it.
use crate::collaboration::identity::{DeviceIdentity, IdentityError, KeyPin};
use crate::people::PersonRef;
use crate::{Workbench, WorkbenchError};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use rusqlite::Connection;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

#[cfg(test)]
mod tests;

const AGENT_SCHEME: &str = "peer-agent:";
const PERSON_SCHEME: &str = "peer-person:";
/// The words of the own agent's token, and its label for its owner.
const OWN_AGENT_WORDS: &str = "@agent";

/// What a token names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PeerTokenKind {
    /// The agent of the person whose pin the token carries.
    Agent,
    /// The person whose pin the token carries; it notifies them and runs nothing.
    Person,
}

impl PeerTokenKind {
    fn scheme(self) -> &'static str {
        match self {
            Self::Agent => AGENT_SCHEME,
            Self::Person => PERSON_SCHEME,
        }
    }
}

/// One token in a body. The byte range covers the complete Markdown link; `words` is the link's
/// text as written (what an older reader sees).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerToken {
    pub range: Range<usize>,
    pub kind: PeerTokenKind,
    pub pin: KeyPin,
    pub words: String,
}

/// The canonical token of `kind` for `pin`, written with `words` (sanitized so the link stays
/// one link: brackets, backslashes, backticks, emphasis and HTML characters and line breaks are
/// dropped).
pub fn encode(kind: PeerTokenKind, pin: &KeyPin, words: &str) -> String {
    let words: String = words
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '[' | ']' | '\\' | '`' | '*' | '_' | '<' | '>'))
        .collect();
    format!("[{words}]({}{pin})", kind.scheme())
}

/// The kind and pin a link destination names, when it is a token.
pub(crate) fn target(destination: &str) -> Option<(PeerTokenKind, KeyPin)> {
    let (kind, pin) = if let Some(pin) = destination.strip_prefix(AGENT_SCHEME) {
        (PeerTokenKind::Agent, pin)
    } else {
        (
            PeerTokenKind::Person,
            destination.strip_prefix(PERSON_SCHEME)?,
        )
    };
    KeyPin::parse(pin).ok().map(|pin| (kind, pin))
}

/// The tokens of `body` in source order; see the module documentation for what counts.
pub fn decode(body: &str) -> Vec<PeerToken> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    // The words are the source between the link's first and last inner events, as for skills.
    let mut current: Option<(Range<usize>, PeerTokenKind, KeyPin, Option<Range<usize>>)> = None;
    for (event, range) in Parser::new_ext(body, crate::reader::MESSAGE_MARKDOWN).into_offset_iter()
    {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) if quoted == 0 && current.is_none() => {
                if let Some((kind, pin)) = target(&dest_url) {
                    current = Some((range, kind, pin, None));
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut source, kind, pin, words)) = current.take() {
                    source.end = range.end;
                    result.push(PeerToken {
                        range: source,
                        kind,
                        pin,
                        words: words.map_or("", |words| &body[words]).to_owned(),
                    });
                }
            }
            _ => {
                if let Some((_, _, _, words)) = &mut current {
                    let span = words.get_or_insert_with(|| range.clone());
                    span.start = span.start.min(range.start);
                    span.end = span.end.max(range.end);
                }
            }
        }
    }
    result
}

/// A token as one reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenPresentation {
    /// "@agent" for the reader's own agent, "@‹Name›'s agent" for another person's, "@‹Name›" for
    /// a person, the reader included.
    pub label: String,
    /// The token names the reader as a person (highlighted for them).
    pub names_reader: bool,
    /// The local person the pin names; `None` when this device knows nobody with it.
    pub person: Option<PersonRef>,
}

/// Who reads tokens on this device: its own pin and the people it knows by pin. Loaded once per
/// read (a page of messages), never cached across reads, so a new key or person shows at once.
pub(crate) struct PeerTokenReader {
    own: Option<KeyPin>,
    people: HashMap<KeyPin, PersonRef>,
}

impl PeerTokenReader {
    /// Reads this device's pin (never creating the key) and its people.
    pub(crate) fn load(
        connection: &Connection,
        data_directory: &Path,
    ) -> Result<Self, WorkbenchError> {
        let own = DeviceIdentity::load(data_directory)
            .map_err(IdentityError::unavailable)?
            .map(|identity| identity.pin());
        let mut people = HashMap::new();
        let mut query = connection.prepare("SELECT id,label,is_self,pin FROM people")?;
        for person in query.query_map([], |row| crate::people::person_ref(row, 0))? {
            let person = person?;
            let pin = match (&person.pin, own) {
                (Some(pin), _) => KeyPin::parse(pin).map_err(|_| {
                    WorkbenchError::Storage("A recorded person has an invalid key pin.".into())
                })?,
                (None, Some(own)) => own,
                (None, None) => continue,
            };
            people.insert(pin, person);
        }
        Ok(Self { own, people })
    }

    /// The label of a token for this reader; `words` is the link's text as written.
    pub(crate) fn presentation(
        &self,
        kind: PeerTokenKind,
        pin: &KeyPin,
        words: &str,
    ) -> TokenPresentation {
        let person = self.people.get(pin).cloned();
        let own = self.own.as_ref() == Some(pin);
        let label = match (kind, &person) {
            (PeerTokenKind::Agent, _) if own => OWN_AGENT_WORDS.to_owned(),
            (PeerTokenKind::Agent, Some(person)) => format!("@{}'s agent", person.label),
            // The words of another device's own agent read "@agent", which would read as yours.
            (PeerTokenKind::Agent, None) => "@another person's agent".to_owned(),
            // The device's own person has no stored name: the words are the name it was tagged with.
            (PeerTokenKind::Person, Some(person)) if !person.is_self => {
                format!("@{}", person.label)
            }
            (PeerTokenKind::Person, _) => words.to_owned(),
        };
        TokenPresentation {
            label,
            names_reader: kind == PeerTokenKind::Person && own,
            person,
        }
    }
}

/// A token chosen in the composer: the canonical link to save, the label it shows and what it
/// names.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EncodedPeerToken {
    pub source: String,
    pub label: String,
    pub kind: PeerTokenKind,
    /// The key pin the token carries (lowercase hex).
    pub pin: String,
}

/// One token of a body as an interface receives it, with its label for this reader. The `utf8`
/// offsets index the body's bytes and the `utf16` offsets its UTF-16 code units; both cover the
/// complete Markdown link.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocatedPeerToken {
    pub kind: PeerTokenKind,
    /// The key pin the token carries (lowercase hex).
    pub pin: String,
    pub label: String,
    pub names_reader: bool,
    /// The local person the pin names; `null` when this device knows nobody with it.
    pub person: Option<PersonRef>,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub start_utf16: u64,
    pub end_utf16: u64,
}

impl Workbench {
    /// The token of `kind` for the local person `person_id`, as the composer inserts it. Your own
    /// agent's token carries this device's pin; the device key is created here when none exists
    /// yet (it only writes the key file). A person token for yourself is refused, and so is an
    /// unknown person.
    pub fn encode_peer_token(
        &self,
        kind: PeerTokenKind,
        person_id: &str,
    ) -> Result<EncodedPeerToken, WorkbenchError> {
        let person = {
            let reads = self.core.reads()?;
            crate::people::person_by_id(&reads, person_id)?
        };
        let (pin, words) = match (kind, person.is_self) {
            (PeerTokenKind::Person, true) => {
                return Err(WorkbenchError::InvalidInput(
                    "You cannot tag yourself in a message.".into(),
                ));
            }
            (PeerTokenKind::Agent, true) => (
                DeviceIdentity::load_or_create(self.data_directory())
                    .map_err(IdentityError::unavailable)?
                    .pin(),
                OWN_AGENT_WORDS.to_owned(),
            ),
            (kind, false) => {
                let pin = person
                    .pin
                    .as_deref()
                    .map(KeyPin::parse)
                    .transpose()
                    .map_err(|_| {
                        WorkbenchError::Storage("A recorded person has an invalid key pin.".into())
                    })?;
                let pin = pin.ok_or_else(|| {
                    WorkbenchError::Storage("A remote person has no key pin.".into())
                })?;
                let words = match kind {
                    PeerTokenKind::Agent => format!("@{}'s agent", person.label),
                    PeerTokenKind::Person => format!("@{}", person.label),
                };
                (pin, words)
            }
        };
        let source = encode(kind, &pin, &words);
        // The label is what the author reads, which the stored words already are.
        let label = decode(&source)
            .pop()
            .map(|token| token.words)
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("The token could not be encoded.".into())
            })?;
        Ok(EncodedPeerToken {
            source,
            label,
            kind,
            pin: pin.to_string(),
        })
    }

    /// The tokens of `body` in source order with their labels for this reader. Reads the store
    /// and the device key only when the body holds a token; never creates the key.
    pub fn locate_peer_tokens(&self, body: &str) -> Result<Vec<LocatedPeerToken>, WorkbenchError> {
        let tokens = decode(body);
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let reader = {
            let reads = self.core.reads()?;
            PeerTokenReader::load(&reads, self.data_directory())?
        };
        Ok(tokens
            .into_iter()
            .map(|token| {
                let shown = reader.presentation(token.kind, &token.pin, &token.words);
                let start_utf16 = body[..token.range.start].encode_utf16().count();
                LocatedPeerToken {
                    kind: token.kind,
                    pin: token.pin.to_string(),
                    label: shown.label,
                    names_reader: shown.names_reader,
                    person: shown.person,
                    start_utf8: token.range.start as u64,
                    end_utf8: token.range.end as u64,
                    start_utf16: start_utf16 as u64,
                    end_utf16: (start_utf16 + body[token.range].encode_utf16().count()) as u64,
                }
            })
            .collect())
    }
}
