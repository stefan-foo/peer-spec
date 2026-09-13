//! Typed asynchronous human-conversation boundary. Commands use the bounded native executor.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, conversations as core};

/// Persisted composer input with a revision token shared across native views.
#[derive(uniffi::Record)]
pub struct Draft {
    pub id: String,
    pub specification_id: String,
    pub conversation_id: Option<String>,
    pub revision: i64,
    pub title: String,
    pub body: String,
}
impl From<core::Draft> for Draft {
    fn from(value: core::Draft) -> Self {
        Self {
            id: value.id,
            specification_id: value.specification_id,
            conversation_id: value.conversation_id,
            revision: value.revision,
            title: value.title,
            body: value.body,
        }
    }
}

/// Durable chat identity with independent message and resolution versions.
#[derive(uniffi::Record)]
pub struct Conversation {
    pub id: String,
    pub specification_id: String,
    pub title: String,
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub resolved: bool,
}
impl From<core::Conversation> for Conversation {
    fn from(value: core::Conversation) -> Self {
        Self {
            id: value.id,
            specification_id: value.specification_id,
            title: value.title,
            ordinal: value.ordinal,
            message_version: value.message_version,
            resolution_version: value.resolution_version,
            resolved: value.resolved,
        }
    }
}

/// An attributed immutable version presented in submission order.
#[derive(uniffi::Record)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub ordinal: i64,
    pub version: i64,
    pub body: String,
    pub html: String,
    pub actor: String,
    pub recorded_at: String,
}
impl From<core::Message> for Message {
    fn from(value: core::Message) -> Self {
        Self {
            id: value.id,
            conversation_id: value.conversation_id,
            ordinal: value.ordinal,
            version: value.version,
            body: value.body,
            html: value.html,
            actor: value.actor,
            recorded_at: value.recorded_at,
        }
    }
}

/// A committed receipt that reconciles one captured draft submission across restart.
#[derive(uniffi::Record)]
pub struct Submission {
    pub id: String,
    pub draft_id: String,
    pub draft_revision: i64,
    pub message_id: String,
    pub conversation_id: String,
}
impl From<core::Submission> for Submission {
    fn from(value: core::Submission) -> Self {
        Self {
            id: value.id,
            draft_id: value.draft_id,
            draft_revision: value.draft_revision,
            message_id: value.message_id,
            conversation_id: value.conversation_id,
        }
    }
}

#[uniffi::export]
impl Workbench {
    pub async fn start_chat_draft(
        &self,
        specification_id: String,
        draft_id: String,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.start_chat_draft(&specification_id, &draft_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn start_reply_draft(
        &self,
        conversation_id: String,
        draft_id: String,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.start_reply_draft(&conversation_id, &draft_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn read_draft(&self, draft_id: String) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_draft(&draft_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn list_drafts(
        &self,
        specification_id: String,
        after_id: String,
    ) -> Result<Vec<Draft>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_drafts(&specification_id, &after_id)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    pub async fn save_draft(
        &self,
        draft_id: String,
        expected_revision: i64,
        title: String,
        body: String,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.save_draft(&draft_id, expected_revision, &title, &body)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn submit_message(
        &self,
        draft_id: String,
        draft_revision: i64,
        submission_id: String,
    ) -> Result<Submission, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.submit_message(&draft_id, draft_revision, &submission_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn list_conversations(
        &self,
        specification_id: String,
        after: i64,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_conversations(&specification_id, after)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    pub async fn read_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_conversation(&conversation_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn list_messages(
        &self,
        conversation_id: String,
        after: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_messages(&conversation_id, after)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    pub async fn correct_message(
        &self,
        message_id: String,
        expected_version: i64,
        body: String,
    ) -> Result<Message, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.correct_message(&message_id, expected_version, &body)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn message_history(
        &self,
        message_id: String,
        after_version: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.message_history(&message_id, after_version)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    pub async fn set_conversation_resolved(
        &self,
        conversation_id: String,
        message_version: i64,
        resolution_version: i64,
        resolved: bool,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.set_conversation_resolved(
                &conversation_id,
                message_version,
                resolution_version,
                resolved,
            )?)
        })?
        .await?;
        Ok(result.into())
    }
}

/// Exact original evidence and an explicit current location state for a native discussion.
#[derive(uniffi::Record)]
pub struct DiscussionAnchor {
    pub relative_path: String,
    pub original_revision: String,
    pub selected_source: String,
    pub before: String,
    pub after: String,
    pub original_start_utf8: u64,
    pub original_end_utf8: u64,
    pub attachment: DiscussionAttachment,
}

/// Current verified attachment or an explicit reason why the original evidence remains unattached.
#[derive(uniffi::Enum)]
pub enum DiscussionAttachment {
    Attached {
        relative_path: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    Unattached {
        reason: String,
    },
    SourceUnavailable {
        reason: String,
    },
}

impl From<peer_spec_core::discussions::DiscussionAnchor> for DiscussionAnchor {
    fn from(value: peer_spec_core::discussions::DiscussionAnchor) -> Self {
        use peer_spec_core::anchors::AnchorResolution;
        use peer_spec_core::discussions::DiscussionAttachment as CoreAttachment;
        let attachment = match value.current {
            CoreAttachment::Located(AnchorResolution::Attached(current)) => {
                DiscussionAttachment::Attached {
                    relative_path: current.relative_path().to_owned(),
                    start_utf8: current.range().start(),
                    end_utf8: current.range().end(),
                }
            }
            CoreAttachment::Located(AnchorResolution::Unattached(reason)) => {
                DiscussionAttachment::Unattached {
                    reason: format!("{reason:?}"),
                }
            }
            CoreAttachment::SourceUnavailable(reason) => {
                DiscussionAttachment::SourceUnavailable { reason }
            }
        };
        Self {
            relative_path: value.original.relative_path().to_owned(),
            original_revision: value.original.original_revision().to_owned(),
            selected_source: value.original.selected_source().to_owned(),
            before: value.original.context().before().to_owned(),
            after: value.original.context().after().to_owned(),
            original_start_utf8: value.original.range().start(),
            original_end_utf8: value.original.range().end(),
            attachment,
        }
    }
}

#[uniffi::export]
impl Workbench {
    pub async fn start_discussion_draft(
        &self,
        specification_id: String,
        draft_id: String,
        relative_path: String,
        expected_revision: String,
        start_utf16: u64,
        end_utf16: u64,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.start_discussion_draft(
                &specification_id,
                &draft_id,
                &relative_path,
                &expected_revision,
                peer_spec_core::anchors::Utf16Range::new(start_utf16, end_utf16),
            )?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn read_discussion_anchor(
        &self,
        draft_id: String,
        current_path: Option<String>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_discussion_anchor(&draft_id, current_path.as_deref())?)
        })?
        .await?;
        Ok(result.map(Into::into))
    }
}
