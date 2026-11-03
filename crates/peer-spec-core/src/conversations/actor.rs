//! Message authorship (REQ-047.1; design §6, "Actor identity").
//!
//! The store keeps each message's author as a short string: `local-human`, or
//! `<provider>:<model>` for provider output, where `<provider>` is the identifier of a registered
//! [`ProviderKind`] (`codex` in release builds). The native app used to
//! compare and split those strings itself (`ConversationSession.actorLabel`, the `"local-human"`
//! and `"codex:"` checks in the transcript and in comment selection). [`Actor`] is the typed form
//! derived from the same stored value, so no stored format changes and no interface parses it.
//! Peer Spec's own messages (posted by the look-again pass of SPEC-024 REQ-185, removed by
//! SPEC-035 D6; no new one is posted) are stored as `peer-spec`.
use crate::agent::ProviderKind;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};

/// The stored author of a local person's messages.
pub(crate) const LOCAL_HUMAN: &str = "local-human";
/// The stored author of the app's own messages ([`Actor::PeerSpec`]).
pub(crate) const PEER_SPEC: &str = "peer-spec";

/// What authored one message version: a person or a provider's model. Which person wrote it, or
/// whose agent, is the message's separate person ([`crate::people::PersonRef`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Actor {
    /// A person wrote the message: the person using this app or, in a shared specification, a
    /// remote person. The stored name `local-human` predates sharing and is kept unchanged. Only
    /// the own person's messages can be corrected ([`super::is_own_human_message`]).
    LocalHuman,
    /// A provider-owned message, attributed to the model that produced it. `provider` is the
    /// registered provider's [`ProviderKind::id`].
    Provider { provider: String, model: String },
    /// The app itself: a message the removed look-again pass posted with the pictures of the
    /// agent's copy, or the reason it could not look (SPEC-024 REQ-185.6); stored ones stay.
    /// Neither a person nor an agent, so it is never editable and never counts as the own agent's
    /// answer.
    PeerSpec,
}

impl Actor {
    /// Decodes a stored author. A value that is neither `local-human`, `peer-spec` nor
    /// `<registered provider>:<model>` is reported instead of being shown as an author it is not.
    pub(crate) fn from_stored(stored: &str) -> Result<Self, String> {
        if stored == LOCAL_HUMAN {
            return Ok(Self::LocalHuman);
        }
        if stored == PEER_SPEC {
            return Ok(Self::PeerSpec);
        }
        match stored.split_once(':') {
            Some((provider, model)) if !model.is_empty() => match ProviderKind::from_id(provider) {
                Some(kind) => Ok(Self::Provider {
                    provider: kind.id().to_owned(),
                    model: model.to_owned(),
                }),
                None => Err(format!("Unrecognized message author {stored:?}.")),
            },
            _ => Err(format!("Unrecognized message author {stored:?}.")),
        }
    }

    /// Whether a person (of any device) wrote the message, the precondition of every message
    /// action; whether it is the own person's message is [`super::is_own_human_message`].
    pub fn is_local_human(&self) -> bool {
        matches!(self, Self::LocalHuman)
    }

    /// The stored author string this value decodes from.
    pub(crate) fn to_stored(&self) -> String {
        match self {
            Self::LocalHuman => LOCAL_HUMAN.to_owned(),
            Self::Provider { provider, model } => format!("{provider}:{model}"),
            Self::PeerSpec => PEER_SPEC.to_owned(),
        }
    }
}

impl FromSql for Actor {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Self::from_stored(value.as_str()?).map_err(|message| FromSqlError::Other(message.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_authors_map_to_typed_actors_and_unknown_values_are_refused() {
        assert_eq!(Actor::from_stored("local-human"), Ok(Actor::LocalHuman));
        assert_eq!(Actor::LocalHuman.to_stored(), "local-human");
        assert!(Actor::LocalHuman.is_local_human());
        let provider = Actor::from_stored("codex:gpt-5.1-codex").unwrap();
        assert_eq!(
            provider,
            Actor::Provider {
                provider: "codex".into(),
                model: "gpt-5.1-codex".into()
            }
        );
        assert!(!provider.is_local_human());
        assert_eq!(Actor::from_stored("peer-spec"), Ok(Actor::PeerSpec));
        assert_eq!(Actor::PeerSpec.to_stored(), "peer-spec");
        assert!(!Actor::PeerSpec.is_local_human());
        assert_eq!(provider.to_stored(), "codex:gpt-5.1-codex");
        // Only the first colon separates the provider; the model keeps any later ones.
        assert_eq!(
            Actor::from_stored("codex:org:model"),
            Ok(Actor::Provider {
                provider: "codex".into(),
                model: "org:model".into()
            })
        );
        for stored in [
            "",
            "codex:",
            "codex",
            "Local-Human",
            "other:model",
            "Codex:model",
            "Peer-Spec",
            "peer-spec:model",
        ] {
            assert!(Actor::from_stored(stored).is_err(), "{stored:?}");
        }
        // Every registered provider is accepted, the test-only fake included (SCN-235).
        assert_eq!(
            Actor::from_stored("fake:fake-model"),
            Ok(Actor::Provider {
                provider: "fake".into(),
                model: "fake-model".into()
            })
        );
    }
}
