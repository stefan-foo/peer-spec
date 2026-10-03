//! Typed asynchronous human-conversation boundary. Commands use the bounded native executor.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, conversations as core};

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
}

impl From<core::ComposerPreferences> for ComposerPreferences {
    fn from(value: core::ComposerPreferences) -> Self {
        Self {
            automatically_apply_edits: value.automatically_apply_edits,
            mode: match value.mode {
                core::DiscussionComposerMode::Comment => DiscussionComposerMode::Comment,
                core::DiscussionComposerMode::Ask => DiscussionComposerMode::Ask,
                core::DiscussionComposerMode::Agent => DiscussionComposerMode::Agent,
            },
            model: value
                .model
                .map(|model| crate::preferences::InlineChatDefaults {
                    model: model.model,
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
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.save_composer_preferences(
                &draft_id,
                core::ComposerPreferences {
                    automatically_apply_edits: preferences.automatically_apply_edits,
                    mode: match preferences.mode {
                        DiscussionComposerMode::Comment => core::DiscussionComposerMode::Comment,
                        DiscussionComposerMode::Ask => core::DiscussionComposerMode::Ask,
                        DiscussionComposerMode::Agent => core::DiscussionComposerMode::Agent,
                    },
                    model: preferences.model.map(|model| {
                        peer_spec_core::preferences::InlineChatDefaults {
                            model: model.model,
                            reasoning_effort: model.reasoning_effort,
                        }
                    }),
                },
            )?)
        })?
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
impl From<core::Draft> for Draft {
    fn from(value: core::Draft) -> Self {
        Self {
            composer_preferences: value.composer_preferences.into(),
            scope: value.scope.into(),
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
impl From<core::Conversation> for Conversation {
    fn from(value: core::Conversation) -> Self {
        Self {
            scope: value.scope.into(),
            read_message_version: value.read_message_version,
            id: value.id,
            specification_id: value.specification_id,
            title: value.title,
            ordinal: value.ordinal,
            message_version: value.message_version,
            resolution_version: value.resolution_version,
            resolved: value.resolved,
            latest_message_ordinal: value.latest_message_ordinal,
        }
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
    /// Returns a complete bounded Markdown transcript for an explicit copy action.
    pub async fn export_discussion(
        &self,
        conversation_id: String,
    ) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.export_discussion(&conversation_id)?)
        })?
        .await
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
    /// Renames a discussion after comparing the title currently shown to the user.
    pub async fn rename_conversation(
        &self,
        conversation_id: String,
        expected_title: String,
        title: String,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.rename_conversation(&conversation_id, &expected_title, &title)?)
        })?
        .await?;
        Ok(result.into())
    }
    /// Reads the latest human comment for posted-thread actions without walking transcript pages.
    pub async fn latest_human_message(
        &self,
        conversation_id: String,
    ) -> Result<Option<Message>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.latest_human_message(&conversation_id)?)
        })?
        .await?
        .map(Into::into))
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
    /// Atomically resolves the observed posted discussions in one specification and scope.
    pub async fn resolve_discussions(
        &self,
        specification_id: String,
        scope: DiscussionScope,
        targets: Vec<ResolutionTarget>,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            let targets = targets.into_iter().map(Into::into).collect::<Vec<_>>();
            Ok(inner.resolve_discussions(&specification_id, scope.into(), &targets)?)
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
                    revision: current.revision().to_owned(),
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

/// An attributed immutable explicit attachment, retained independently of current source.
#[derive(uniffi::Record)]
pub struct DiscussionReattachment {
    pub request_id: String,
    pub conversation_id: String,
    pub version: i64,
    pub relative_path: String,
    pub source_revision: String,
    pub selected_source: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub kind: DiscussionAnchorKind,
    pub actor: String,
    pub recorded_at: String,
}
impl From<peer_spec_core::discussions::DiscussionReattachment> for DiscussionReattachment {
    fn from(value: peer_spec_core::discussions::DiscussionReattachment) -> Self {
        Self {
            request_id: value.request_id,
            conversation_id: value.conversation_id,
            version: value.version,
            relative_path: value.anchor.relative_path().to_owned(),
            source_revision: value.anchor.original_revision().to_owned(),
            selected_source: value.anchor.selected_source().to_owned(),
            start_utf8: value.anchor.range().start(),
            end_utf8: value.anchor.range().end(),
            kind: value.anchor.kind().into(),
            actor: value.actor,
            recorded_at: value.recorded_at,
        }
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
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_discussions(&specification_id, scope.into(), after)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
    pub async fn mark_conversation_read(
        &self,
        conversation_id: String,
        observed_message_version: i64,
    ) -> Result<Conversation, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.mark_conversation_read(&conversation_id, observed_message_version)?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn start_inline_discussion_draft(
        &self,
        request: InlineDiscussionDraftRequest,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.start_inline_discussion_draft(
                &request.specification_id,
                &request.draft_id,
                &request.relative_path,
                &request.expected_revision,
                peer_spec_core::anchors::Utf16Range::new(request.start_utf16, request.end_utf16),
                request.kind.into(),
            )?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn read_conversation_anchor(
        &self,
        conversation_id: String,
        current_path: Option<String>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_conversation_anchor(&conversation_id, current_path.as_deref())?)
        })?
        .await?;
        Ok(result.map(Into::into))
    }
    pub async fn reattach_discussion(
        &self,
        request: ReattachDiscussionRequest,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.reattach_discussion(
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
            )?)
        })?
        .await?;
        Ok(result.into())
    }
    pub async fn list_reattachments(
        &self,
        conversation_id: String,
        after_version: i64,
    ) -> Result<Vec<DiscussionReattachment>, WorkbenchError> {
        let inner = self.inner.clone();
        let result = dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_reattachments(&conversation_id, after_version)?)
        })?
        .await?;
        Ok(result.into_iter().map(Into::into).collect())
    }
}
