//! Person tokens in message text (SPEC-018 design §4.1, REQ-114.3b).
//!
//! A token is a Markdown link that names a person by the device key pin, the identity that is
//! the same on every device: `[@Jana](peer-person:<pin>)`. It notifies that person and runs
//! nothing; who an agent message goes to is the composer's To (SPEC-020 D1). Message text replicates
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
//! Dependency direction: this module reads the `people` store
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

const PERSON_SCHEME: &str = "peer-person:";

/// One token in a body. The byte range covers the complete Markdown link; `words` is the link's
/// text as written (what an older reader sees).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerToken {
    pub range: Range<usize>,
    pub pin: KeyPin,
    pub words: String,
}

/// The canonical token for `pin`, written with `words` (sanitized so the link stays one link:
/// brackets, backslashes, backticks, emphasis and HTML characters and line breaks are dropped).
pub fn encode(pin: &KeyPin, words: &str) -> String {
    let words: String = words
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '[' | ']' | '\\' | '`' | '*' | '_' | '<' | '>'))
        .collect();
    format!("[{words}]({PERSON_SCHEME}{pin})")
}

/// The pin a link destination names, when it is a token.
pub(crate) fn target(destination: &str) -> Option<KeyPin> {
    KeyPin::parse(destination.strip_prefix(PERSON_SCHEME)?).ok()
}

/// The tokens of `body` in source order; see the module documentation for what counts.
pub fn decode(body: &str) -> Vec<PeerToken> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    // The words are the source between the link's first and last inner events, as for skills.
    let mut current: Option<(Range<usize>, KeyPin, Option<Range<usize>>)> = None;
    for (event, range) in Parser::new_ext(body, crate::reader::MESSAGE_MARKDOWN).into_offset_iter()
    {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) if quoted == 0 && current.is_none() => {
                if let Some(pin) = target(&dest_url) {
                    current = Some((range, pin, None));
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut source, pin, words)) = current.take() {
                    source.end = range.end;
                    result.push(PeerToken {
                        range: source,
                        pin,
                        words: words.map_or("", |words| &body[words]).to_owned(),
                    });
                }
            }
            _ => {
                if let Some((_, _, words)) = &mut current {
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
    /// "@‹Name›" for the person, the reader included.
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
    ///
    /// Reading messages does not depend on collaboration: a key that exists but cannot be used
    /// ([`IdentityError`]) only leaves the reader without its own pin, so no token is marked as
    /// naming the reader and the device's own person is not matched by pin. The key's error is
    /// reported where the key itself is needed (`Workbench::own_key_pin`, Share, Join).
    pub(crate) fn load(
        connection: &Connection,
        data_directory: &Path,
    ) -> Result<Self, WorkbenchError> {
        let own = match DeviceIdentity::load(data_directory) {
            Ok(identity) => identity.map(|identity| identity.pin()),
            Err(IdentityError::File(_) | IdentityError::StoredIdentityCorrupt) => None,
            Err(error @ IdentityError::Generation) => return Err(error.unavailable()),
        };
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
    pub(crate) fn presentation(&self, pin: &KeyPin, words: &str) -> TokenPresentation {
        let person = self.people.get(pin).cloned();
        let label = match &person {
            Some(person) if !person.is_self => format!("@{}", person.label),
            // The device's own person has no stored name: the words are the name it was tagged with.
            _ => words.to_owned(),
        };
        TokenPresentation {
            label,
            names_reader: self.own.as_ref() == Some(pin),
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
    /// The token for the local person `person_id`, as the composer inserts it. Refused for
    /// yourself and for an unknown person.
    pub fn encode_peer_token(&self, person_id: &str) -> Result<EncodedPeerToken, WorkbenchError> {
        let person = {
            let reads = self.core.reads()?;
            crate::people::person_by_id(&reads, person_id)?
        };
        if person.is_self {
            return Err(WorkbenchError::InvalidInput(
                "You cannot tag yourself in a message.".into(),
            ));
        }
        let pin = person
            .pin
            .as_deref()
            .map(KeyPin::parse)
            .transpose()
            .map_err(|_| {
                WorkbenchError::Storage("A recorded person has an invalid key pin.".into())
            })?
            .ok_or_else(|| WorkbenchError::Storage("A remote person has no key pin.".into()))?;
        let source = encode(&pin, &format!("@{}", person.label));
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
                let shown = reader.presentation(&token.pin, &token.words);
                let start_utf16 = body[..token.range.start].encode_utf16().count();
                LocatedPeerToken {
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
