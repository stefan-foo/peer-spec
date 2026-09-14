//! Stable product values; provider-private thread identifiers never enter native presentation.
use serde::{Deserialize, Serialize};

/// Explicit discussion actions separate answering from authoring immutable review suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentActionIntent {
    Answer,
    RequestEdit,
}

/// Retained action metadata names the exact posted human message version in an immutable capture.
/// Absence on an older capture preserves the legacy optional-proposal Ask contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAction {
    pub intent: AgentActionIntent,
    pub trigger_message_id: String,
    pub trigger_message_version: i64,
}

/// Explicit personal provider selection, persisted independently of discussion drafts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfiguration {
    pub executable_path: String,
    pub model: String,
    pub reasoning_effort: String,
}
/// One supported model and its exact advertised reasoning choices.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentModel {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: String,
}
/// Explicit setup result; absence or verification failure never starts a turn.
#[derive(Clone, Debug)]
pub struct AgentSetup {
    pub executable_path: String,
    pub available: bool,
    pub diagnostic: Option<String>,
    pub models: Vec<AgentModel>,
    pub configuration: Option<AgentConfiguration>,
}
/// Durable execution state. Terminal states cannot accept clarification answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentRunStatus {
    Preparing,
    Running,
    WaitingForAnswers,
    Completed,
    Stopped,
    Failed,
    Interrupted,
}
impl AgentRunStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::WaitingForAnswers
        )
    }
}
/// A provider option is untrusted text presented without executing it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentQuestionOption {
    pub label: String,
    pub description: String,
}
/// A bounded clarification question with its provider-owned identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<AgentQuestionOption>,
    pub is_secret: bool,
}
/// A live request belongs to exactly one originating run and provider turn.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentQuestionRequest {
    pub request_id: String,
    pub questions: Vec<AgentQuestion>,
}
/// Explicit submitted text; empty or stale answers are never inferred as consent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAnswer {
    pub question_id: String,
    pub answers: Vec<String>,
}
/// Versioned local input for one immutable question request; submission is a separate operation.
#[derive(Clone, Debug)]
pub struct AgentQuestionDraft {
    pub run_id: String,
    pub request: AgentQuestionRequest,
    pub revision: i64,
    pub answers: Vec<AgentAnswer>,
    pub submitted: bool,
}
/// Capture publication is separate from admission; Pending never supplies source evidence to a provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentCaptureState {
    Pending,
    Ready { digest: String },
}
impl AgentCaptureState {
    /// Only published captures can supply a digest to source review or provider result verification.
    pub fn digest(&self) -> Result<&str, crate::WorkbenchError> {
        match self {
            Self::Ready { digest } => Ok(digest),
            Self::Pending => Err(crate::WorkbenchError::Conflict(
                "The run capture has not been published.".into(),
            )),
        }
    }
}
/// Legacy snapshots stored a digest string under capture_digest; current snapshots use a typed state.
fn decode_capture<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<AgentCaptureState, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum SavedCapture {
        Current(AgentCaptureState),
        Legacy(String),
    }
    Ok(match SavedCapture::deserialize(decoder)? {
        SavedCapture::Current(value) => value,
        SavedCapture::Legacy(digest) => AgentCaptureState::Ready { digest },
    })
}

/// Native snapshot retains its originating identities through navigation and provider loss.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentRun {
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: String,
    pub captured_message_version: i64,
    pub context_id: String,
    pub status: AgentRunStatus,
    pub requested_model: String,
    pub requested_reasoning_effort: String,
    pub effective_model: Option<String>,
    pub effective_reasoning_effort: Option<String>,
    pub provisional_text: String,
    pub error: Option<String>,
    pub question_request: Option<AgentQuestionRequest>,
    #[serde(alias = "capture_digest", deserialize_with = "decode_capture")]
    pub capture: AgentCaptureState,
}
