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
