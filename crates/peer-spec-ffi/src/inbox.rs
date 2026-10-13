//! Catalog-wide discussion status for the native Home and agent status surfaces. The core owns
//! membership, groups, ordering, pagination and observed-version read acknowledgements.
use crate::conversations::DiscussionScope;
use crate::domain_rules::{DiscussionAttention, DiscussionGroup, DiscussionPreview, MessageActor};
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, conversations as core};

/// One catalog discussion. Project discussions retain their real owner even while their native
/// thread editor is unavailable; no synthetic specification identity is created.
#[derive(uniffi::Record)]
pub struct InboxDiscussion {
    pub conversation_id: String,
    pub title: String,
    pub scope: DiscussionScope,
    pub specification_id: Option<String>,
    pub specification_title: Option<String>,
    pub project_id: Option<String>,
    pub project_title: Option<String>,
    pub message_version: i64,
    pub group: Option<DiscussionGroup>,
    pub attention: Option<DiscussionAttention>,
    pub is_unread: bool,
    pub has_unread_agent_reply: bool,
    pub last_activity_at: Option<String>,
    pub preview: Option<DiscussionPreview>,
}
impl From<core::DiscussionInboxRow> for InboxDiscussion {
    fn from(row: core::DiscussionInboxRow) -> Self {
        let discussion = row.discussion;
        Self {
            conversation_id: discussion.id,
            title: discussion.title,
            scope: discussion.scope.into(),
            specification_id: row.specification_id,
            specification_title: row.specification_title,
            project_id: row.project_id,
            project_title: row.project_title,
            message_version: discussion.message_version,
            group: discussion.group.map(Into::into),
            attention: discussion.attention.map(Into::into),
            is_unread: discussion.is_unread,
            has_unread_agent_reply: discussion.has_unread_agent_reply,
            last_activity_at: discussion.last_activity_at,
            preview: discussion.preview.map(|value| DiscussionPreview {
                author: MessageActor::from(value.author),
                person: value.person.into(),
                text: value.text,
            }),
        }
    }
}

/// One consistent page plus catalog-wide counts. Continuations are opaque core-issued tokens.
#[derive(uniffi::Record)]
pub struct InboxPage {
    pub items: Vec<InboxDiscussion>,
    pub waiting_for_you_count: u64,
    pub working_count: u64,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}
/// Durable attention and unread agent replies, without acknowledging anything by reading.
#[derive(uniffi::Record)]
pub struct NativeBellPage {
    pub items: Vec<InboxDiscussion>,
    pub attention_count: u64,
}
/// A message version actually displayed to the person; later messages remain unread.
#[derive(uniffi::Record)]
pub struct DiscussionReadTarget {
    pub conversation_id: String,
    pub message_version: i64,
}

#[uniffi::export]
impl Workbench {
    /// Reads open discussions over the published catalog; starts no source scan or provider.
    pub async fn discussion_inbox(
        &self,
        cursor: Option<String>,
    ) -> Result<InboxPage, WorkbenchError> {
        let inner = self.inner.clone();
        let cursor = cursor.map(core::DiscussionInboxCursor::new);
        let page = run(Lane::Interactive, move |_| {
            inner.discussion_inbox(None, core::DiscussionInboxFilter::Open, cursor.as_ref())
        })
        .await?;
        Ok(InboxPage {
            items: page.items.into_iter().map(Into::into).collect(),
            waiting_for_you_count: page.waiting_for_you_count,
            working_count: page.counts.working,
            next_cursor: page.next_cursor.map(|value| value.as_str().to_owned()),
            has_more: page.has_more,
        })
    }
    /// Reads durable attention and unread provider replies. `limit` bounds only the rows.
    pub async fn bell(&self, limit: u32) -> Result<NativeBellPage, WorkbenchError> {
        let inner = self.inner.clone();
        let page = run(Lane::Interactive, move |_| inner.bell(limit)).await?;
        Ok(NativeBellPage {
            items: page.items.into_iter().map(Into::into).collect(),
            attention_count: page.attention_count,
        })
    }
    /// Atomically acknowledges exactly the displayed versions, with the core's all-or-none rules.
    pub async fn mark_discussions_read(
        &self,
        targets: Vec<DiscussionReadTarget>,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.mark_discussions_read(
                targets
                    .into_iter()
                    .map(|target| core::ReadTarget {
                        conversation_id: target.conversation_id,
                        message_version: target.message_version,
                    })
                    .collect(),
            )
        })
        .await
    }
}
