//! Native deletion commands preview exact scope and retain opaque core concurrency tokens.
use crate::{Workbench, WorkbenchError, conversations::DiscussionScope, dispatch};
use peer_spec_core::{Cancellation, conversations as core};

/// Live records to remove and immutable provenance that remains after discussion deletion.
#[derive(uniffi::Record)]
pub struct DiscussionDeletionPreview {
    pub conversation_id: String,
    pub specification_id: String,
    pub title: String,
    pub scope: DiscussionScope,
    pub message_count: i64,
    pub draft_count: i64,
    pub retained_run_count: i64,
    pub retained_proposal_count: i64,
    pub retained_source_operation_count: i64,
    pub revision_token: String,
}
impl From<core::DiscussionDeletionPreview> for DiscussionDeletionPreview {
    fn from(value: core::DiscussionDeletionPreview) -> Self {
        Self {
            conversation_id: value.conversation_id,
            specification_id: value.specification_id,
            title: value.title,
            scope: value.scope.into(),
            message_count: value.message_count,
            draft_count: value.draft_count,
            retained_run_count: value.retained_run_count,
            retained_proposal_count: value.retained_proposal_count,
            retained_source_operation_count: value.retained_source_operation_count,
            revision_token: value.revision_token,
        }
    }
}

/// One saved unposted draft; the core refuses using this narrower command for a posted discussion.
#[derive(uniffi::Record)]
pub struct DraftDeletionPreview {
    pub draft_id: String,
    pub specification_id: String,
    pub title: String,
    pub scope: DiscussionScope,
    pub revision: i64,
    pub revision_token: String,
}
impl From<core::DraftDeletionPreview> for DraftDeletionPreview {
    fn from(value: core::DraftDeletionPreview) -> Self {
        Self {
            draft_id: value.draft_id,
            specification_id: value.specification_id,
            title: value.title,
            scope: value.scope.into(),
            revision: value.revision,
            revision_token: value.revision_token,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Returns confirmed retirement only; a missing draft is not evidence of deletion.
    pub async fn is_draft_deleted(&self, draft_id: String) -> Result<bool, WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.is_draft_deleted(&draft_id)?)
        })?
        .await
    }

    pub async fn preview_discussion_deletion(
        &self,
        conversation_id: String,
    ) -> Result<DiscussionDeletionPreview, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.preview_discussion_deletion(&conversation_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn delete_discussion(
        &self,
        conversation_id: String,
        expected_revision_token: String,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.delete_discussion(&conversation_id, &expected_revision_token)?)
        })?
        .await
    }
    pub async fn preview_draft_deletion(
        &self,
        draft_id: String,
    ) -> Result<DraftDeletionPreview, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.preview_draft_deletion(&draft_id)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn delete_draft(
        &self,
        draft_id: String,
        expected_revision_token: String,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.delete_draft(&draft_id, &expected_revision_token)?)
        })?
        .await
    }
}
