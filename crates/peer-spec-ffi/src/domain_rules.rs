//! Discussion lists, message authors, conversation snapshots, transcript pages and skill mentions
//! for the native app. Mapping only: the core owns ordering, filtering, unread state, paging,
//! editable-message eligibility, the author model and the skill mention codec and ranking
//! (`core::conversations`, `core::skill_mentions`).
use crate::conversations::{Conversation, DiscussionScope, Message};
use crate::skills::AgentSkill;
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent::skills as core_skills, conversations as core, skill_mentions};

/// Who authored a message, derived from the stored author. Named `MessageActor` so it does not
/// clash with Swift's `Actor` protocol.
#[derive(uniffi::Enum)]
pub enum MessageActor {
    LocalHuman,
    Provider { provider: String, model: String },
}
impl From<core::Actor> for MessageActor {
    fn from(value: core::Actor) -> Self {
        match value {
            core::Actor::LocalHuman => Self::LocalHuman,
            core::Actor::Provider { provider, model } => Self::Provider { provider, model },
        }
    }
}

/// Which discussions of a scope a page contains. Named `...ListFilter` so it does not clash with
/// the navigator's own filter while that still exists.
#[derive(uniffi::Enum)]
pub enum DiscussionListFilter {
    All,
    Open,
    Unread,
    Unattached,
    Resolved,
}
impl From<DiscussionListFilter> for core::DiscussionFilter {
    fn from(value: DiscussionListFilter) -> Self {
        match value {
            DiscussionListFilter::All => Self::All,
            DiscussionListFilter::Open => Self::Open,
            DiscussionListFilter::Unread => Self::Unread,
            DiscussionListFilter::Unattached => Self::Unattached,
            DiscussionListFilter::Resolved => Self::Resolved,
        }
    }
}

/// How discussions are ordered.
#[derive(uniffi::Enum)]
pub enum DiscussionListSort {
    LatestActivity,
    NewestCreated,
    OldestCreated,
}
impl From<DiscussionListSort> for core::DiscussionSort {
    fn from(value: DiscussionListSort) -> Self {
        match value {
            DiscussionListSort::LatestActivity => Self::LatestActivity,
            DiscussionListSort::NewestCreated => Self::NewestCreated,
            DiscussionListSort::OldestCreated => Self::OldestCreated,
        }
    }
}

/// The persisted state one discussion list row shows.
#[derive(uniffi::Record)]
pub struct DiscussionSummary {
    pub id: String,
    pub specification_id: String,
    pub scope: DiscussionScope,
    pub title: String,
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub read_message_version: i64,
    pub resolved: bool,
    pub latest_message_ordinal: Option<i64>,
    pub is_unread: bool,
    pub has_unread_agent_reply: bool,
    /// First commit time of the newest message (UTC ISO 8601); absent without a message.
    pub last_activity_at: Option<String>,
    pub preview: Option<DiscussionPreview>,
    pub attention: Option<DiscussionAttention>,
    pub group: Option<DiscussionGroup>,
}

/// The newest message of a discussion as one bounded line, with its author.
#[derive(uniffi::Record)]
pub struct DiscussionPreview {
    pub author: MessageActor,
    pub person: crate::conversations::MessagePerson,
    pub text: String,
}

/// What a discussion needs from the person, most urgent first; derived by the core.
#[derive(uniffi::Enum)]
pub enum DiscussionAttention {
    Question,
    /// Another person's request for this device's agent waits for Approve or Decline (SPEC-018).
    AgentRequest,
    Review,
    RunFailed,
    QueuePaused,
}
impl From<core::DiscussionAttention> for DiscussionAttention {
    fn from(value: core::DiscussionAttention) -> Self {
        match value {
            core::DiscussionAttention::Question => Self::Question,
            core::DiscussionAttention::AgentRequest => Self::AgentRequest,
            core::DiscussionAttention::Review => Self::Review,
            core::DiscussionAttention::RunFailed => Self::RunFailed,
            core::DiscussionAttention::QueuePaused => Self::QueuePaused,
        }
    }
}

/// Exclusive inbox group derived by the core; resolved discussions have none.
#[derive(uniffi::Enum)]
pub enum DiscussionGroup {
    NeedsInput,
    ReadyForReview,
    Working,
    Unread,
    Recent,
}
impl From<core::DiscussionGroup> for DiscussionGroup {
    fn from(value: core::DiscussionGroup) -> Self {
        match value {
            core::DiscussionGroup::NeedsInput => Self::NeedsInput,
            core::DiscussionGroup::ReadyForReview => Self::ReadyForReview,
            core::DiscussionGroup::Working => Self::Working,
            core::DiscussionGroup::Unread => Self::Unread,
            core::DiscussionGroup::Recent => Self::Recent,
        }
    }
}
impl TryFrom<core::DiscussionSummary> for DiscussionSummary {
    type Error = crate::WorkbenchError;
    /// Refuses a project discussion ([`crate::conversations::owning_specification`]).
    fn try_from(value: core::DiscussionSummary) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id,
            specification_id: crate::conversations::owning_specification(value.specification_id)?,
            scope: value.scope.into(),
            title: value.title,
            ordinal: value.ordinal,
            message_version: value.message_version,
            resolution_version: value.resolution_version,
            read_message_version: value.read_message_version,
            resolved: value.resolved,
            latest_message_ordinal: value.latest_message_ordinal,
            is_unread: value.is_unread,
            has_unread_agent_reply: value.has_unread_agent_reply,
            last_activity_at: value.last_activity_at,
            preview: value.preview.map(|preview| DiscussionPreview {
                author: preview.author.into(),
                person: preview.person.into(),
                text: preview.text,
            }),
            attention: value.attention.map(Into::into),
            group: value.group.map(Into::into),
        })
    }
}

/// One page of discussions. `next_cursor` is opaque, present exactly when `has_more` is true, and
/// is passed back unchanged with the same sort.
#[derive(uniffi::Record)]
pub struct DiscussionPage {
    pub items: Vec<DiscussionSummary>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}
impl TryFrom<core::DiscussionPage> for DiscussionPage {
    type Error = crate::WorkbenchError;
    fn try_from(value: core::DiscussionPage) -> Result<Self, Self::Error> {
        Ok(Self {
            items: value
                .items
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            next_cursor: value.next_cursor.map(|cursor| cursor.as_str().to_owned()),
            has_more: value.has_more,
        })
    }
}

/// A conversation with the message a person may still correct and its personal runs: the newest in
/// progress and the newest of any status. A Single worker's runs are never either.
///
/// `newer_containment_policy` is present when the discussion's agent context runs under an older
/// containment policy than a new context would (D20); starting a new agent context applies it.
#[derive(uniffi::Record)]
pub struct ConversationSnapshot {
    pub conversation: Conversation,
    pub editable_message_id: Option<String>,
    pub active_run_id: Option<String>,
    pub latest_run_id: Option<String>,
    pub newer_containment_policy: Option<crate::agent::ContainmentPolicyNotice>,
}
impl TryFrom<core::ConversationSnapshot> for ConversationSnapshot {
    type Error = crate::WorkbenchError;
    fn try_from(value: core::ConversationSnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            conversation: value.conversation.try_into()?,
            editable_message_id: value.editable_message_id,
            active_run_id: value.active_run_id,
            latest_run_id: value.latest_run_id,
            newer_containment_policy: value.newer_containment_policy.map(Into::into),
        })
    }
}

/// One transcript page; `after` is the cursor that produced it (0 for the first page).
#[derive(uniffi::Record)]
pub struct MessagePage {
    pub after: i64,
    pub messages: Vec<Message>,
    pub has_more: bool,
}
impl From<core::MessagePage> for MessagePage {
    fn from(value: core::MessagePage) -> Self {
        Self {
            after: value.after,
            messages: value.messages.into_iter().map(Into::into).collect(),
            has_more: value.has_more,
        }
    }
}

/// One active skill mention of a body. Byte offsets index the UTF-8 text, the others UTF-16 code
/// units (TextKit ranges); the path is already decoded.
#[derive(uniffi::Record)]
pub struct SkillMention {
    pub name: String,
    pub path: String,
    pub digest: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub start_utf16: u64,
    pub end_utf16: u64,
}

impl From<AgentSkill> for core_skills::AgentSkill {
    fn from(value: AgentSkill) -> Self {
        Self {
            name: value.name,
            description: value.description,
            path: value.path,
            origin: value.origin,
            is_project: value.is_project,
            mention: value.mention,
        }
    }
}
impl From<core_skills::AgentSkill> for AgentSkill {
    fn from(value: core_skills::AgentSkill) -> Self {
        Self {
            name: value.name,
            description: value.description,
            path: value.path,
            origin: value.origin,
            is_project: value.is_project,
            mention: value.mention,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// One page of the posted discussions of a specification in one scope, filtered and ordered by
    /// the core. Continue with `next_cursor` and the same sort.
    pub async fn discussion_summaries(
        &self,
        specification_id: String,
        scope: DiscussionScope,
        filter: DiscussionListFilter,
        sort: DiscussionListSort,
        cursor: Option<String>,
    ) -> Result<DiscussionPage, WorkbenchError> {
        let inner = self.inner.clone();
        let cursor = cursor.map(core::DiscussionCursor::new);
        run(Lane::Interactive, move |_| {
            inner.discussion_summaries(
                &specification_id,
                Some(scope.into()),
                filter.into(),
                sort.into(),
                cursor.as_ref(),
            )
        })
        .await?
        .try_into()
    }

    /// A conversation with its editable message, read in one consistent snapshot.
    pub async fn conversation_snapshot(
        &self,
        conversation_id: String,
    ) -> Result<ConversationSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            inner.conversation_snapshot(&conversation_id)
        })
        .await?
        .try_into()
    }

    /// One transcript page after the message with ordinal `after` (0 for the first page).
    pub async fn message_page(
        &self,
        conversation_id: String,
        after: i64,
    ) -> Result<MessagePage, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.message_page(&conversation_id, after)
        })
        .await?
        .into())
    }

    /// The transcript page that holds the newest message; use it after posting.
    pub async fn latest_message_page(
        &self,
        conversation_id: String,
    ) -> Result<MessagePage, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.latest_message_page(&conversation_id)
        })
        .await?
        .into())
    }

    /// The transcript page that holds one message, for revealing a search result or an answer.
    pub async fn message_page_containing(
        &self,
        conversation_id: String,
        message_id: String,
    ) -> Result<MessagePage, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.message_page_containing(&conversation_id, &message_id)
        })
        .await?
        .into())
    }

    /// The active skill mentions of a body in source order; a damaged selection is an error.
    pub async fn decode_skill_mentions(
        &self,
        body: String,
    ) -> Result<Vec<SkillMention>, WorkbenchError> {
        run(Lane::Interactive, move |_| {
            Ok(skill_mentions::decode(&body)?
                .into_iter()
                .map(|mention| {
                    let utf16 = mention.utf16_range(&body);
                    SkillMention {
                        start_utf8: mention.range.start as u64,
                        end_utf8: mention.range.end as u64,
                        start_utf16: utf16.start as u64,
                        end_utf16: utf16.end as u64,
                        name: mention.name,
                        path: mention.path,
                        digest: mention.digest,
                    }
                })
                .collect())
        })
        .await
    }

    /// The discovered skills that match a completion query, best first.
    pub async fn rank_skills(
        &self,
        skills: Vec<AgentSkill>,
        query: String,
    ) -> Result<Vec<AgentSkill>, WorkbenchError> {
        run(Lane::Interactive, move |_| {
            let skills: Vec<core_skills::AgentSkill> = skills.into_iter().map(Into::into).collect();
            Ok(skill_mentions::rank(&skills, &query)
                .into_iter()
                .cloned()
                .map(Into::into)
                .collect())
        })
        .await
    }
}

/// Validates a heading anchor against the core's one grammar (`h-<offset>` or `md-<slug>`, slug
/// limits in Unicode scalar values) and returns it unchanged. The native outline request and any
/// anchor handed to the renderer must pass through here; no interface keeps its own rule.
#[uniffi::export]
pub async fn validate_heading_anchor(anchor: String) -> Result<String, WorkbenchError> {
    run(Lane::Interactive, move |_| {
        peer_spec_core::heading_anchor::HeadingAnchor::parse(&anchor)
            .map(|parsed| parsed.to_string())
    })
    .await
}
