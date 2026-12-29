//! Who can read a discussion (SPEC-018 REQ-116, SPEC-009 REQ-044.1–2).
//!
//! A discussion is visible to everyone who shares its specification, or only to the person who
//! started it ("Only me"). The choice belongs to an unposted discussion
//! ([`Workbench::set_draft_visibility`]); posting copies it to the discussion, which keeps it for
//! good (there is no Make public yet). Discussions of older builds and those received from a host
//! are visible to everyone.
//!
//! The owner-only rule is enforced where something could leave this device: a host never
//! discloses an owner-only discussion to its session (`collaboration::hosting::disclosure`), a
//! guest never sends one to its host (`collaboration::replica::outbox`), a turn in a discussion
//! visible to everyone does not capture owner-only discussions (`agent::review_comments`), and a
//! guest's owner-only discussion refuses agent edits ([`require_edit_allowed`]), because an edit
//! of a replica reaches its host with the discussion behind it.
//!
//! Dependency direction: used by `conversations`, `agent`, `review` presentation callers and
//! `collaboration`; reads the replica binding through `collaboration::replica`.
use super::{Conversation, Draft, conflict, deletion, load_draft};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, params};

/// Who can read a discussion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionVisibility {
    /// Everyone who shares the specification (and only this person while it is not shared).
    #[default]
    Everyone,
    /// Only the person who started it: it never leaves this device.
    OnlyMe,
}

impl DiscussionVisibility {
    /// Whether a discussion with this visibility may leave this device: be disclosed to a
    /// session, sent to a host or captured by a turn others can read. [`VISIBLE_TO_EVERYONE`] is
    /// the same rule in SQL.
    pub(crate) fn leaves_device(self) -> bool {
        self == Self::Everyone
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Everyone => "everyone",
            Self::OnlyMe => "only_me",
        }
    }
}

impl rusqlite::types::FromSql for DiscussionVisibility {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "everyone" => Ok(Self::Everyone),
            "only_me" => Ok(Self::OnlyMe),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "Invalid discussion visibility".into(),
            )),
        }
    }
}

/// Who reads a discussion's messages besides you: decides the tag a new message starts with
/// (SPEC-018 REQ-114.4, REQ-116.2) and whether typing is reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionAudience {
    /// Only you: a project discussion, a specification that is neither shared now nor joined,
    /// or a discussion only you can see.
    Solo,
    /// Other people too: a discussion visible to everyone of a specification that is shared now
    /// or joined.
    Shared,
}

/// Why the composer does not offer agent edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentModeUnavailableReason {
    /// An owner-only discussion of a joined specification: its edits would reach the host with
    /// the discussion behind them (REQ-116.5). Ask stays available.
    SharedDiscussionRequired,
    /// A copy of a joined specification in the checkout on its host's code (SPEC-009 D16): the
    /// specification is the host's, so it is read only here. Ask stays available.
    SharedSpecificationCopy,
    /// The selected model connection can answer questions only.
    ProviderAnswersOnly,
}

/// Schema 29 → 30 (SPEC-018 T7): the visibility of discussions and of unposted drafts. Every
/// existing row stays visible to everyone, so what was shared stays shared and what was never
/// disclosed still follows the share's own inclusion choice. Adds columns only; a schema 29 build
/// refuses the upgraded store as newer.
pub(crate) fn upgrade_to_30(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE conversations ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
             CHECK(visibility IN ('everyone','only_me'));
         ALTER TABLE drafts ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
             CHECK(visibility IN ('everyone','only_me'));",
    )?;
    Ok(())
}

/// Why agent edits are unavailable in a discussion of `specification_id` with `visibility`;
/// `None` when they are available. A project discussion is never a replica's.
pub(crate) fn agent_mode_unavailable(
    connection: &Connection,
    specification_id: Option<&str>,
    visibility: DiscussionVisibility,
) -> Result<Option<AgentModeUnavailableReason>, WorkbenchError> {
    let Some(specification_id) = specification_id else {
        return Ok(None);
    };
    if crate::collaboration::replica::checkout::shared_copy(connection, specification_id)?.is_some()
    {
        return Ok(Some(AgentModeUnavailableReason::SharedSpecificationCopy));
    }
    if visibility.leaves_device() {
        return Ok(None);
    }
    Ok(matches!(
        crate::collaboration::replica::authority(connection, specification_id)?,
        crate::collaboration::replica::Authority::Replica { .. }
    )
    .then_some(AgentModeUnavailableReason::SharedDiscussionRequired))
}

/// Refuses an agent edit in `conversation` while [`agent_mode_unavailable`] says so, with
/// [`WorkbenchError::SharedDiscussionRequired`]. Called by every admission of an edit turn
/// (started, queued or delivered as a follow-up), inside the caller's transaction that read
/// `conversation`.
pub(crate) fn require_edit_allowed(
    connection: &Connection,
    conversation: &Conversation,
) -> Result<(), WorkbenchError> {
    match agent_mode_unavailable(
        connection,
        conversation.specification_id.as_deref(),
        conversation.visibility,
    )? {
        None => Ok(()),
        Some(AgentModeUnavailableReason::SharedDiscussionRequired) => {
            Err(WorkbenchError::SharedDiscussionRequired(
                "Edits need a shared discussion. Ask your agent here, or start a discussion visible to everyone."
                    .into(),
            ))
        }
        Some(AgentModeUnavailableReason::ProviderAnswersOnly) => Err(WorkbenchError::InvalidInput("Choose a model that can edit.".into())),
        Some(AgentModeUnavailableReason::SharedSpecificationCopy) => {
            match conversation.specification_id.as_deref() {
                Some(specification_id) => {
                    crate::collaboration::replica::checkout::require_not_shared_copy(
                        connection,
                        specification_id,
                    )
                }
                None => Ok(()),
            }
        }
    }
}

impl Workbench {
    /// Who reads a discussion of `specification_id` with `visibility` besides you
    /// ([`DiscussionAudience`]). A project discussion (`None`) is never shared.
    pub(crate) fn audience(
        &self,
        connection: &Connection,
        specification_id: Option<&str>,
        visibility: DiscussionVisibility,
    ) -> Result<DiscussionAudience, WorkbenchError> {
        let shared = match specification_id {
            Some(id) if visibility.leaves_device() => self.is_collaborating(connection, id)?,
            _ => false,
        };
        Ok(if shared {
            DiscussionAudience::Shared
        } else {
            DiscussionAudience::Solo
        })
    }

    /// Whether starting a discussion of this draft offers "Visible to: Everyone / Only me": an
    /// unposted specification draft while the specification is shared now or joined
    /// (REQ-116.1, .6).
    pub(crate) fn offers_visibility_choice(
        &self,
        connection: &Connection,
        draft: &Draft,
    ) -> Result<bool, WorkbenchError> {
        match (&draft.conversation_id, &draft.specification_id) {
            (None, Some(specification_id)) => {
                if draft.visibility == DiscussionVisibility::OnlyMe
                    && draft.scope == super::DiscussionScope::Inline
                    && !draft.viewer_contexts.is_empty()
                {
                    // Only a reviewed private question was created with BOTH a message and
                    // viewer context. A manual refinement started empty. Use the original
                    // revision so editing the words in another window cannot widen consent.
                    let reviewed: bool = connection.query_row(
                        "SELECT EXISTS(
                            SELECT 1 FROM draft_versions v
                            JOIN draft_viewer_contexts c USING(draft_id,revision)
                            WHERE v.draft_id=?1 AND v.revision=1 AND v.body<>''
                        )",
                        [&draft.id],
                        |row| row.get(0),
                    )?;
                    if reviewed {
                        return Ok(false);
                    }
                }
                self.is_collaborating(connection, specification_id)
            }
            _ => Ok(false),
        }
    }

    /// Chooses who can read the discussion an unposted draft starts (REQ-116.1). The draft's
    /// composer takes the default of its new audience (REQ-114.4, .116.2): an owner-only
    /// discussion starts with your agent tagged with Ask, one visible to everyone starts plain.
    /// Choosing the current visibility changes nothing. A side chat's composer keeps its choices
    /// (SPEC-033 D10).
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] for a posted discussion's draft (its visibility is fixed) and
    /// [`WorkbenchError::InvalidInput`] when the choice is not offered: a project draft, or a
    /// specification that is neither shared nor joined; also for Everyone on a side chat of a
    /// discussion visible to you only.
    pub fn set_draft_visibility(
        &self,
        draft_id: &str,
        visibility: DiscussionVisibility,
    ) -> Result<Draft, WorkbenchError> {
        super::valid_id(draft_id)?;
        let mut state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        deletion::require_draft_identity(&transaction, draft_id)?;
        let transient = state.transient_drafts.get(draft_id).cloned();
        let draft = match &transient {
            Some(transient) => {
                if load_draft(&transaction, draft_id)?.map(|draft| draft.revision)
                    != transient.durable_revision
                {
                    return Err(conflict(
                        "The draft changed in another workbench. Reload before choosing who can see it.",
                    ));
                }
                transient.draft.clone()
            }
            None => super::required_draft(&transaction, draft_id)?,
        };
        if draft.conversation_id.is_some() {
            return Err(conflict(
                "A posted discussion keeps who can see it. Start a new discussion instead.",
            ));
        }
        if !self.offers_visibility_choice(&transaction, &draft)? {
            return Err(WorkbenchError::InvalidInput(
                "This draft has a fixed audience. Start a new discussion to choose who can see it."
                    .into(),
            ));
        }
        if let Some(link) = &draft.side_chat_parent {
            super::side_chats::require_visibility(&transaction, link, visibility)?;
        }
        if draft.visibility == visibility {
            return Ok(draft);
        }
        let side_chat = draft.side_chat_parent.is_some();
        let mut changed = Draft {
            visibility,
            ..draft
        };
        // A side chat keeps its recipient, model and inherited access choices when visibility changes.
        if !side_chat {
            changed.composer_preferences = self.new_draft_preferences(&transaction, &changed)?;
        }
        // A live composer without a saved row keeps its choice in the writer state only.
        if transient
            .as_ref()
            .is_none_or(|transient| transient.durable_revision.is_some())
        {
            transaction.execute(
                "UPDATE drafts SET visibility=?2,composer_preferences=?3 WHERE id=?1 AND conversation_id IS NULL",
                params![
                    draft_id,
                    visibility.as_str(),
                    serde_json::to_string(&changed.composer_preferences)?
                ],
            )?;
        }
        transaction.commit()?;
        if let Some(transient) = state.transient_drafts.get_mut(draft_id) {
            transient.draft = changed.clone();
        }
        Ok(changed)
    }
}

/// The SQL condition, over `conversations c`, that a discussion may leave this device
/// ([`DiscussionVisibility::leaves_device`]).
pub(crate) const VISIBLE_TO_EVERYONE: &str = "c.visibility='everyone'";
