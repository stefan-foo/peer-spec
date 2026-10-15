//! Typed asynchronous human-conversation boundary. Commands use the bounded native executor.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, conversations as core};

/// The specification of a value the core may own by a project (SPEC-014 DD-16). The native app
/// shows specification and block discussions only, so its records keep a required
/// `specification_id` and a project-owned value (no specification) is refused with
/// `Unavailable` instead of being shown under a made-up specification.
pub(crate) fn owning_specification(
    specification_id: Option<String>,
) -> Result<String, WorkbenchError> {
    specification_id.ok_or_else(|| {
        peer_spec_core::WorkbenchError::Unavailable(
            "Project discussions are available in the desktop app.".into(),
        )
        .into()
    })
}

/// Restored behavior for the next explicit submission; reading preferences never starts a turn.
#[derive(uniffi::Enum)]
pub enum DiscussionComposerMode {
    Comment,
    Ask,
    Agent,
}

/// Per-discussion model, effort, mode and edit approval, independent of message versions.
#[derive(uniffi::Record)]
pub struct ComposerPreferences {
    pub mode: DiscussionComposerMode,
    pub model: Option<crate::preferences::InlineChatDefaults>,
    /// None inherits app settings; true/false is a retained session override.
    pub automatically_apply_edits: Option<bool>,
    /// The action of a draft that is a request for another person's agent; None is Ask.
    pub request_action: Option<AddressedAction>,
}

impl From<core::ComposerPreferences> for ComposerPreferences {
    fn from(value: core::ComposerPreferences) -> Self {
        Self {
            automatically_apply_edits: value.automatically_apply_edits,
            request_action: value.request_action.map(|action| match action {
                core::AddressedAction::Ask => AddressedAction::Ask,
                core::AddressedAction::Edit => AddressedAction::Edit,
            }),
            mode: match value.mode {
                core::DiscussionComposerMode::Comment => DiscussionComposerMode::Comment,
                core::DiscussionComposerMode::Ask => DiscussionComposerMode::Ask,
                core::DiscussionComposerMode::Agent => DiscussionComposerMode::Agent,
            },
            model: value
                .model
                .map(|model| crate::preferences::InlineChatDefaults {
                    model: model.model.into(),
                    reasoning_effort: model.reasoning_effort,
                }),
        }
    }
}

#[uniffi::export]
impl Workbench {
    pub async fn save_composer_preferences(
        &self,
        draft_id: String,
        preferences: ComposerPreferences,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_composer_preferences(
                &draft_id,
                core::ComposerPreferences {
                    automatically_apply_edits: preferences.automatically_apply_edits,
                    request_action: preferences.request_action.map(|action| match action {
                        AddressedAction::Ask => core::AddressedAction::Ask,
                        AddressedAction::Edit => core::AddressedAction::Edit,
                    }),
                    mode: match preferences.mode {
                        DiscussionComposerMode::Comment => core::DiscussionComposerMode::Comment,
                        DiscussionComposerMode::Ask => core::DiscussionComposerMode::Ask,
                        DiscussionComposerMode::Agent => core::DiscussionComposerMode::Agent,
                    },
                    model: preferences.model.map(|model| {
                        peer_spec_core::preferences::InlineChatDefaults {
                            model: model.model.into(),
                            reasoning_effort: model.reasoning_effort,
                        }
                    }),
                },
            )
        })
        .await
    }
}

/// Specification-wide or source-anchored conversation scope.
#[derive(uniffi::Enum)]
pub enum DiscussionScope {
    Global,
    Inline,
}
impl From<core::DiscussionScope> for DiscussionScope {
    fn from(value: core::DiscussionScope) -> Self {
        match value {
            core::DiscussionScope::Global => Self::Global,
            core::DiscussionScope::Inline => Self::Inline,
        }
    }
}
impl From<DiscussionScope> for core::DiscussionScope {
    fn from(value: DiscussionScope) -> Self {
        match value {
            DiscussionScope::Global => Self::Global,
            DiscussionScope::Inline => Self::Inline,
        }
    }
}
/// The exact source selection captured by the core.
#[derive(uniffi::Enum)]
pub enum DiscussionAnchorKind {
    Passage,
    WholeDiagram,
}
impl From<DiscussionAnchorKind> for peer_spec_core::anchors::AnchorKind {
    fn from(value: DiscussionAnchorKind) -> Self {
        match value {
            DiscussionAnchorKind::Passage => Self::Passage,
            DiscussionAnchorKind::WholeDiagram => Self::WholeDiagram,
        }
    }
}
impl From<peer_spec_core::anchors::AnchorKind> for DiscussionAnchorKind {
    fn from(value: peer_spec_core::anchors::AnchorKind) -> Self {
        match value {
            peer_spec_core::anchors::AnchorKind::Passage => Self::Passage,
            peer_spec_core::anchors::AnchorKind::WholeDiagram => Self::WholeDiagram,
        }
    }
}

/// Complete native request for creating one source-anchored discussion draft.
#[derive(uniffi::Record)]
pub struct InlineDiscussionDraftRequest {
    pub specification_id: String,
    pub draft_id: String,
    pub relative_path: String,
    pub expected_revision: String,
    pub start_utf16: u64,
    pub end_utf16: u64,
    pub kind: DiscussionAnchorKind,
}

/// Complete native request for attaching newer source evidence to a discussion.
#[derive(uniffi::Record)]
pub struct ReattachDiscussionRequest {
    pub conversation_id: String,
    pub request_id: String,
    pub expected_anchor_version: i64,
    pub relative_path: String,
    pub expected_revision: String,
    pub start_utf16: u64,
    pub end_utf16: u64,
    pub kind: DiscussionAnchorKind,
}

/// Persisted composer input with a revision token shared across native views.
#[derive(uniffi::Record)]
pub struct Draft {
    pub composer_preferences: ComposerPreferences,
    pub scope: DiscussionScope,
    pub id: String,
    pub specification_id: String,
    pub conversation_id: Option<String>,
    pub revision: i64,
    pub title: String,
    pub body: String,
}
impl TryFrom<core::Draft> for Draft {
    type Error = WorkbenchError;
    /// Refuses a project draft ([`owning_specification`]).
    fn try_from(value: core::Draft) -> Result<Self, Self::Error> {
        Ok(Self {
            composer_preferences: value.composer_preferences.into(),
            scope: value.scope.into(),
            id: value.id,
            specification_id: owning_specification(value.specification_id)?,
            conversation_id: value.conversation_id,
            revision: value.revision,
            title: value.title,
            body: value.body,
        })
    }
}

/// Durable chat identity with independent message and resolution versions.
#[derive(uniffi::Record)]
pub struct Conversation {
    pub scope: DiscussionScope,
    pub read_message_version: i64,
    pub id: String,
    pub specification_id: String,
    pub title: String,
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub resolved: bool,
    /// Global committed message order, independent of read and resolution changes.
    pub latest_message_ordinal: Option<i64>,
}
impl TryFrom<core::Conversation> for Conversation {
    type Error = WorkbenchError;
    /// Refuses a project discussion ([`owning_specification`]).
    fn try_from(value: core::Conversation) -> Result<Self, Self::Error> {
        Ok(Self {
            scope: value.scope.into(),
            read_message_version: value.read_message_version,
            id: value.id,
            specification_id: owning_specification(value.specification_id)?,
            title: value.title,
            ordinal: value.ordinal,
            message_version: value.message_version,
            resolution_version: value.resolution_version,
            resolved: value.resolved,
            latest_message_ordinal: value.latest_message_ordinal,
        })
    }
}

/// The observed concurrency tokens for one bulk-resolution target.
#[derive(uniffi::Record)]
pub struct ResolutionTarget {
    pub conversation_id: String,
    pub message_version: i64,
    pub resolution_version: i64,
}
impl From<ResolutionTarget> for core::ResolutionTarget {
    fn from(value: ResolutionTarget) -> Self {
        Self {
            conversation_id: value.conversation_id,
            message_version: value.message_version,
            resolution_version: value.resolution_version,
        }
    }
}

/// The person who wrote a message version, or whose agent wrote it.
#[derive(uniffi::Record)]
pub struct MessagePerson {
    pub id: String,
    /// Empty for this device's person, who is presented as "You".
    pub label: String,
    pub is_self: bool,
}
impl From<peer_spec_core::people::PersonRef> for MessagePerson {
    fn from(value: peer_spec_core::people::PersonRef) -> Self {
        Self {
            id: value.id,
            label: value.label,
            is_self: value.is_self,
        }
    }
}

/// Host-confirmed delivery state; the core owns transitions and retry eligibility.
#[derive(uniffi::Enum)]
pub enum MessageSync {
    Committed,
    Pending,
    Rejected,
}
impl From<core::MessageSync> for MessageSync {
    fn from(value: core::MessageSync) -> Self {
        match value {
            core::MessageSync::Committed => Self::Committed,
            core::MessageSync::Pending => Self::Pending,
            core::MessageSync::Rejected => Self::Rejected,
        }
    }
}

/// What a message asked its agent to do.
#[derive(uniffi::Enum)]
pub enum AddressedAction {
    Ask,
    Edit,
}

/// The agent a message was sent to: its owner and the action.
#[derive(uniffi::Record)]
pub struct MessageAddressed {
    pub action: AddressedAction,
    pub agent_owner: MessagePerson,
}
impl From<core::MessageAddressed> for MessageAddressed {
    fn from(value: core::MessageAddressed) -> Self {
        Self {
            action: match value.action {
                core::AddressedAction::Ask => AddressedAction::Ask,
                core::AddressedAction::Edit => AddressedAction::Edit,
            },
            agent_owner: value.agent_owner.into(),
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
    /// The author as a typed value derived from `actor`.
    pub author: crate::domain_rules::MessageActor,
    pub person: MessagePerson,
    pub sync: MessageSync,
    /// The agent the message was sent to and how; `None` for a plain message (SPEC-018 §4.4).
    pub addressed: Option<MessageAddressed>,
    /// Core ownership rule: this person's human message, never another person's or an agent's.
    pub is_own: bool,
    pub recorded_at: String,
}
impl From<core::Message> for Message {
    fn from(value: core::Message) -> Self {
        let is_own = value.is_own();
        Self {
            id: value.id,
            conversation_id: value.conversation_id,
            ordinal: value.ordinal,
            version: value.version,
            body: value.body,
            html: value.html,
            actor: value.actor,
            author: value.author.into(),
            person: value.person.into(),
            sync: value.sync.into(),
            addressed: value.addressed.map(Into::into),
            is_own,
            recorded_at: value.recorded_at,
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
        let result = run(Lane::Mutation, move |_| {
            inner.start_chat_draft(
                &core::DiscussionOwner::specification(specification_id),
                &draft_id,
            )
        })
        .await?;
        result.try_into()
    }
    pub async fn start_reply_draft(
        &self,
        conversation_id: String,
        draft_id: String,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.start_reply_draft(&conversation_id, &draft_id)
        })
        .await?;
        result.try_into()
    }
    pub async fn read_draft(&self, draft_id: String) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| inner.read_draft(&draft_id)).await?;
        result.try_into()
    }
    pub async fn list_drafts(
        &self,
        specification_id: String,
        after_id: String,
    ) -> Result<Vec<Draft>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.list_drafts(
                &core::DiscussionOwner::specification(specification_id),
                &after_id,
            )
        })
        .await?;
        result.into_iter().map(TryInto::try_into).collect()
    }
    pub async fn save_draft(
        &self,
        draft_id: String,
        expected_revision: i64,
        title: String,
        body: String,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.save_draft(&draft_id, expected_revision, &title, &body)
        })
        .await?;
        result.try_into()
    }
    /// Returns a complete bounded Markdown transcript for an explicit copy action.
    pub async fn export_discussion(
        &self,
        conversation_id: String,
    ) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            inner.export_discussion(&conversation_id)
        })
        .await
    }

    pub async fn read_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.read_conversation(&conversation_id)
        })
        .await?;
        result.try_into()
    }
    /// Renames a discussion after comparing the title currently shown to the user.
    pub async fn rename_conversation(
        &self,
        conversation_id: String,
        expected_title: String,
        title: String,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.rename_conversation(&conversation_id, &expected_title, &title)
        })
        .await?;
        result.try_into()
    }
    /// Reads the latest human comment for posted-thread actions without walking transcript pages.
    pub async fn latest_human_message(
        &self,
        conversation_id: String,
    ) -> Result<Option<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.latest_human_message(&conversation_id)
        })
        .await?
        .map(Into::into))
    }
    pub async fn list_messages(
        &self,
        conversation_id: String,
        after: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.list_messages(&conversation_id, after)
        })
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
        let result = run(Lane::Mutation, move |_| {
            inner.correct_message(&message_id, expected_version, &body)
        })
        .await?;
        Ok(result.into())
    }
    pub async fn message_history(
        &self,
        message_id: String,
        after_version: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.message_history(&message_id, after_version)
        })
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    /// Atomically resolves the observed posted discussions in one specification and scope.
    pub async fn resolve_discussions(
        &self,
        specification_id: String,
        scope: DiscussionScope,
        targets: Vec<ResolutionTarget>,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            let targets = targets.into_iter().map(Into::into).collect::<Vec<_>>();
            inner.resolve_discussions(&specification_id, Some(scope.into()), &targets)
        })
        .await?;
        result.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn set_conversation_resolved(
        &self,
        conversation_id: String,
        message_version: i64,
        resolution_version: i64,
        resolved: bool,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.set_conversation_resolved(
                &conversation_id,
                message_version,
                resolution_version,
                resolved,
            )
        })
        .await?;
        result.try_into()
    }
}

/// Exact original evidence and an explicit current location state for a native discussion.
#[derive(uniffi::Record)]
pub struct DiscussionAnchor {
    pub attachment_version: i64,
    pub kind: DiscussionAnchorKind,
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
        revision: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    Unattached {
        reason: UnattachedReason,
    },
    SourceUnavailable {
        reason: String,
    },
}

/// Why no safe current attachment exists; the original evidence is retained in every case.
#[derive(uniffi::Enum)]
pub enum UnattachedReason {
    UnverifiedFileIdentity,
    DifferentFileIdentity,
    InvalidCurrentSource,
    OriginalRangeInvalid,
    RemovedContent,
    DuplicateMatch { occurrences: u64 },
    ContextMismatch,
    RelocationLimit,
}
impl From<peer_spec_core::anchors::UnattachedReason> for UnattachedReason {
    fn from(value: peer_spec_core::anchors::UnattachedReason) -> Self {
        use peer_spec_core::anchors::UnattachedReason as Core;
        match value {
            Core::UnverifiedFileIdentity => Self::UnverifiedFileIdentity,
            Core::DifferentFileIdentity => Self::DifferentFileIdentity,
            Core::InvalidCurrentSource => Self::InvalidCurrentSource,
            Core::OriginalRangeInvalid => Self::OriginalRangeInvalid,
            Core::RemovedContent => Self::RemovedContent,
            Core::DuplicateMatch { occurrences } => Self::DuplicateMatch {
                occurrences: occurrences as u64,
            },
            Core::ContextMismatch => Self::ContextMismatch,
            Core::RelocationLimit => Self::RelocationLimit,
        }
    }
}

impl From<peer_spec_core::discussions::DiscussionAnchor> for DiscussionAnchor {
    fn from(value: peer_spec_core::discussions::DiscussionAnchor) -> Self {
        use peer_spec_core::anchors::AnchorResolution;
        use peer_spec_core::discussions::DiscussionAttachment as CoreAttachment;
        let attachment = match value.current {
            CoreAttachment::Located(AnchorResolution::Attached(current)) => {
                DiscussionAttachment::Attached {
                    relative_path: current.relative_path().to_owned(),
                    revision: current.revision().to_owned(),
                    start_utf8: current.range().start(),
                    end_utf8: current.range().end(),
                }
            }
            CoreAttachment::Located(AnchorResolution::Unattached(reason)) => {
                DiscussionAttachment::Unattached {
                    reason: reason.into(),
                }
            }
            CoreAttachment::SourceUnavailable(reason) => {
                DiscussionAttachment::SourceUnavailable { reason }
            }
        };
        Self {
            attachment_version: value.attachment_version,
            kind: value.original.kind().into(),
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
        let result = run(Lane::Mutation, move |_| {
            inner.start_discussion_draft(
                &specification_id,
                &draft_id,
                &relative_path,
                &expected_revision,
                peer_spec_core::anchors::Utf16Range::new(start_utf16, end_utf16),
            )
        })
        .await?;
        result.try_into()
    }
    pub async fn read_discussion_anchor(
        &self,
        draft_id: String,
        current_path: Option<String>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.read_discussion_anchor(&draft_id, current_path.as_deref())
        })
        .await?;
        Ok(result.map(Into::into))
    }
}

#[uniffi::export]
impl Workbench {
    pub async fn list_discussions(
        &self,
        specification_id: String,
        scope: DiscussionScope,
        after: i64,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.list_discussions(&specification_id, scope.into(), after)
        })
        .await?;
        result.into_iter().map(TryInto::try_into).collect()
    }
    pub async fn mark_conversation_read(
        &self,
        conversation_id: String,
        observed_message_version: i64,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.mark_conversation_read(&conversation_id, observed_message_version)
        })
        .await?;
        result.try_into()
    }
    pub async fn start_inline_discussion_draft(
        &self,
        request: InlineDiscussionDraftRequest,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.start_inline_discussion_draft(
                &request.specification_id,
                &request.draft_id,
                &request.relative_path,
                &request.expected_revision,
                peer_spec_core::anchors::Utf16Range::new(request.start_utf16, request.end_utf16),
                request.kind.into(),
            )
        })
        .await?;
        result.try_into()
    }
    pub async fn reattach_discussion(
        &self,
        request: ReattachDiscussionRequest,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Mutation, move |_| {
            inner.reattach_discussion(
                &request.conversation_id,
                &request.request_id,
                peer_spec_core::discussions::ReattachmentRequest {
                    expected_anchor_version: request.expected_anchor_version,
                    relative_path: &request.relative_path,
                    expected_revision: &request.expected_revision,
                    selection: peer_spec_core::anchors::Utf16Range::new(
                        request.start_utf16,
                        request.end_utf16,
                    ),
                    kind: request.kind.into(),
                },
            )
        })
        .await?;
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(specification_id: Option<&str>, project_id: Option<&str>) -> core::Draft {
        core::Draft {
            composer_preferences: core::ComposerPreferences::default(),
            scope: core::DiscussionScope::Global,
            visibility: core::DiscussionVisibility::Everyone,
            id: "d".into(),
            specification_id: specification_id.map(str::to_owned),
            project_id: project_id.map(str::to_owned),
            conversation_id: None,
            revision: 1,
            title: String::new(),
            body: String::new(),
        }
    }

    fn conversation(
        specification_id: Option<&str>,
        project_id: Option<&str>,
    ) -> core::Conversation {
        core::Conversation {
            scope: core::DiscussionScope::Global,
            visibility: core::DiscussionVisibility::Everyone,
            may_delete: true,
            read_message_version: 0,
            id: "c".into(),
            specification_id: specification_id.map(str::to_owned),
            project_id: project_id.map(str::to_owned),
            title: "t".into(),
            ordinal: 1,
            message_version: 0,
            resolution_version: 0,
            resolved: false,
            latest_message_ordinal: None,
        }
    }

    fn assert_refused_as_project_discussion<T>(result: Result<T, WorkbenchError>) {
        match result {
            Err(WorkbenchError::Unavailable { message, .. }) => {
                assert!(message.contains("Project discussions"), "{message}")
            }
            Err(other) => panic!("expected Unavailable, got {other}"),
            Ok(_) => panic!("a project-owned value must be refused"),
        }
    }

    #[test]
    fn specification_values_convert_and_project_values_are_refused() {
        let converted = Draft::try_from(draft(Some("s"), None)).unwrap();
        assert_eq!(converted.specification_id, "s");
        let converted = Conversation::try_from(conversation(Some("s"), None)).unwrap();
        assert_eq!(converted.specification_id, "s");
        assert_refused_as_project_discussion(Draft::try_from(draft(None, Some("p"))));
        assert_refused_as_project_discussion(Conversation::try_from(conversation(None, Some("p"))));
    }
}
