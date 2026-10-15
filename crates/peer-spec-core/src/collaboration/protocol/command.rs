//! Command envelopes, operation receipts and the command-input digest (protocol §4).
//!
//! A guest sends a [`CommandEnvelope`]; the host answers with a [`Receipt`] once the outcome is
//! durable (or `PendingSource` for staged source work). The authenticated member comes from the
//! transport, never from the envelope. Deduplication compares [`command_input_digest`], a
//! `digest-v2` encoding of the typed immutable input, so JSON whitespace and key order do not
//! matter and client JSON strings are never hashed.
//!
//! Per-kind input field tables are not defined yet: `input` is a strict-JSON object checked only
//! for the generic rules. Authorization (the authority matrix) belongs to the host's session
//! authority, not to the codec.
//!
//! Dependency direction: uses `scalar`, `strict_json`, `control` and `crate::digest`.
use super::control::ErrorCategory;
use super::frame::FrameKind;
use super::hello::{PROTOCOL_MAJOR, ProtocolVersion};
use super::scalar::{Sequence, Sha256Digest, WireUuid};
use super::{ControlMessage, DecodeError, strict_json};
use crate::digest::DigestEncoder;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

wire_names! {
    /// Commands a peer may submit (protocol §4 message families). Previews are local queries and
    /// Hello, replication and transient messages have their own frames, so none of them is a
    /// command. An unknown kind is refused.
    // Provisional until P0 freezes the field tables (SPEC-009 D5): the names and the split of
    // ResolveAll and AcceptProposalGroup/Block.
    pub enum CommandKind {
        CreateDiscussion,
        PublishConversation,
        PostMessage,
        CorrectOwnMessage,
        RenameDiscussion,
        ResolveDiscussion,
        ReopenDiscussion,
        ResolveAll,
        DeleteDiscussion,
        PublishAnswer,
        PublishProposal,
        RejectProposal,
        AcceptProposalGroup,
        AcceptProposalBlock,
        Restore,
        ChangeRole,
        /// An agent owner's outcome of a request or a steer (`agent-requests` only).
        ReportAgentOutcome,
        RevokeMember,
        StopSharing,
    }
}

/// One submitted command. Every field except the transport-supplied member is part of the
/// immutable input that [`command_input_digest`] covers.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order,
// `expected_version`/`expected_digest` as the domain precondition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandEnvelope {
    pub v: ProtocolVersion,
    pub session: WireUuid,
    /// The authority epoch.
    pub epoch: WireUuid,
    /// The operation ID: the deduplication key with session, epoch and authenticated member.
    pub op: WireUuid,
    pub kind: CommandKind,
    pub membership_version: Sequence,
    /// The expected version of the targeted domain object, when the command has one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub expected_version: Option<Sequence>,
    /// The expected digest of the targeted domain state, when the command has one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub expected_digest: Option<Sha256Digest>,
    /// The command's kind-specific input.
    #[serde(serialize_with = "strict_json::canonical_object")]
    pub input: Map<String, Value>,
}

impl ControlMessage for CommandEnvelope {
    const KIND: FrameKind = FrameKind::Command;
}

/// The digest of a command's immutable input, compared to detect `OperationConflict`.
///
/// `digest-v2` domain `lan-command-input-v1`, fields in this order: protocol major (number), kind
/// (text), session, epoch and op (text, canonical UUID), membership version (number), expected
/// version (absent, or a one-item list of a number), expected digest (absent, or lowercase hex
/// text), input (a JSON value as below).
///
/// A JSON value is a type tag number followed by its payload: `0` null; `1` false; `2` true;
/// `3` integer, then the number; `4` string, then the text; `5` array, then a list of values in
/// order; `6` object, then a list of (key text, value) entries in byte order of the keys; `7` any
/// other number, then its decimal text (not produced by strict decoding).
// Provisional until P0 freezes the field tables (SPEC-009 D5): the generic value encoding stands
// in for per-kind typed inputs; arrays keep their order because sets are not yet identified.
pub fn command_input_digest(command: &CommandEnvelope) -> Sha256Digest {
    let mut encoder = DigestEncoder::new("lan-command-input-v1");
    encoder
        .number(PROTOCOL_MAJOR)
        .text(command.kind.as_str())
        .text(&command.session.to_string())
        .text(&command.epoch.to_string())
        .text(&command.op.to_string())
        .number(command.membership_version.0)
        .optional_list(
            command.expected_version.as_ref().map(std::slice::from_ref),
            |encoder, version| {
                encoder.number(version.0);
            },
        )
        .optional_text(
            command
                .expected_digest
                .map(|digest| digest.to_string())
                .as_deref(),
        );
    encode_object(&mut encoder, &command.input);
    Sha256Digest(encoder.finish_bytes())
}

fn encode_object(encoder: &mut DigestEncoder, object: &Map<String, Value>) {
    encoder.number(6).list(
        &strict_json::sorted_entries(object),
        |encoder, (key, value)| {
            encoder.text(key);
            encode_value(encoder, value);
        },
    );
}

// Recursion depth is bounded by `strict_json::MAX_JSON_DEPTH` for received input.
fn encode_value(encoder: &mut DigestEncoder, value: &Value) {
    match value {
        Value::Null => {
            encoder.number(0);
        }
        Value::Bool(false) => {
            encoder.number(1);
        }
        Value::Bool(true) => {
            encoder.number(2);
        }
        Value::Number(number) => match number.as_u64() {
            Some(integer) => {
                encoder.number(3).number(integer);
            }
            None => {
                encoder.number(7).text(&number.to_string());
            }
        },
        Value::String(text) => {
            encoder.number(4).text(text);
        }
        Value::Array(items) => {
            encoder.number(5).list(items, encode_value);
        }
        Value::Object(object) => encode_object(encoder, object),
    }
}

wire_names! {
    /// The state an operation receipt reports.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum ReceiptState {
        /// Domain changes, receipt and events committed in one transaction.
        Committed,
        /// Staged source work is admitted but not settled; not success.
        PendingSource,
        /// Refused with a terminal failure; no event was produced.
        Failed,
    }
}

/// The outcome of one operation. A retry with the same key and input returns the same receipt.
///
/// `Committed` carries `through_seq` and no `failure`; `PendingSource` carries neither `result`
/// nor `failure`; `Failed` carries `failure` and neither `through_seq` nor `result`.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and the rules above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub op: WireUuid,
    pub state: ReceiptState,
    /// The host sequence through which the operation's events are committed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub through_seq: Option<Sequence>,
    /// Kind-specific result identities.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present",
        serialize_with = "strict_json::canonical_optional_object"
    )]
    pub result: Option<Map<String, Value>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub failure: Option<ErrorCategory>,
}

impl ControlMessage for Receipt {
    const KIND: FrameKind = FrameKind::Receipt;

    fn check(&self) -> Result<(), DecodeError> {
        let consistent = match self.state {
            ReceiptState::Committed => self.through_seq.is_some() && self.failure.is_none(),
            ReceiptState::PendingSource => self.result.is_none() && self.failure.is_none(),
            ReceiptState::Failed => {
                self.failure.is_some() && self.through_seq.is_none() && self.result.is_none()
            }
        };
        if consistent {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
