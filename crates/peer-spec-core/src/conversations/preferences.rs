//! Composer choices belong to a discussion independently of its message/draft versions.
use super::{conflict, deletion, load_draft, required_conversation, required_draft};
use crate::{Workbench, WorkbenchError, preferences::InlineChatDefaults};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

/// Who the next message of a discussion goes to (SPEC-020 D1, the composer's To chip). Restoring
/// it never starts an agent; it is kept per discussion until the person changes it (REQ-128.3).
///
/// Stored and sent as `{"kind": ...}` (`chat`, `own_agent`, or `person_agent` with its
/// `person_id`). A value naming no known person is refused when saved; the interface judges
/// whether another person's agent can be reached now (owner present, agent brought in).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ComposerRecipient {
    /// The people in the discussion ("Note" while only you read it): no agent runs (REQ-128.2).
    /// The default of a constructed value, so nothing runs unless chosen.
    #[default]
    Chat,
    /// Your own agent: the message is sent as a Request edit turn, `/ask` as an Answer turn.
    OwnAgent,
    /// Another person's agent (SPEC-018 REQ-115.2): the message is posted for that agent and
    /// runs nothing on this device.
    PersonAgent { person_id: String },
}

/// Durable discussion choices. An absent model uses the saved provider defaults until selected.
/// `to` is required in the stored JSON: a missing or unknown recipient makes the stored value
/// unreadable (a typed error), never a silent default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComposerPreferences {
    pub to: ComposerRecipient,
    pub model: Option<InlineChatDefaults>,
    /// None follows app settings; an explicit choice survives changes to those defaults.
    #[serde(default)]
    pub automatically_apply_edits: Option<bool>,
}

impl ComposerPreferences {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if let Some(model) = &self.model {
            model.validate()?;
        }
        if let ComposerRecipient::PersonAgent { person_id } = &self.to
            && (person_id.is_empty() || person_id == crate::people::SELF_PERSON_ID)
        {
            return Err(WorkbenchError::InvalidInput(
                "Another person's agent must name another person.".into(),
            ));
        }
        Ok(())
    }

    /// The stored encoding, for rows the core creates.
    pub(crate) fn encoded(&self) -> Result<String, WorkbenchError> {
        Ok(serde_json::to_string(self)?)
    }
}

impl rusqlite::types::FromSql for ComposerPreferences {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        let preferences: Self = serde_json::from_str(value.as_str()?)
            .map_err(|error| rusqlite::types::FromSqlError::Other(Box::new(error)))?;
        preferences
            .validate()
            .map_err(|error| rusqlite::types::FromSqlError::Other(Box::new(error)))?;
        Ok(preferences)
    }
}

pub(crate) fn for_conversation(
    connection: &Connection,
    id: &str,
) -> Result<ComposerPreferences, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT composer_preferences FROM conversations WHERE id=?1",
        [id],
        |row| row.get(0),
    )?)
}

impl Workbench {
    /// The choices the unposted `draft` starts with (SPEC-020 D3), by its audience
    /// ([`Workbench::audience`]): your agent while only you read it, Chat when others do. A
    /// posted discussion's reply keeps the discussion's stored choices.
    pub(crate) fn new_draft_preferences(
        &self,
        connection: &Connection,
        draft: &super::Draft,
    ) -> Result<ComposerPreferences, WorkbenchError> {
        let audience = self.audience(
            connection,
            draft.specification_id.as_deref(),
            draft.visibility,
        )?;
        Ok(ComposerPreferences {
            to: match audience {
                super::DiscussionAudience::Shared => ComposerRecipient::Chat,
                super::DiscussionAudience::Solo => ComposerRecipient::OwnAgent,
            },
            ..ComposerPreferences::default()
        })
    }
}

impl Workbench {
    /// Saves choices without changing message/draft revisions or making an empty draft durable.
    /// Posted replies share their conversation's preferences even when the reply itself is transient.
    pub fn save_composer_preferences(
        &self,
        draft_id: &str,
        preferences: ComposerPreferences,
    ) -> Result<(), WorkbenchError> {
        preferences.validate()?;
        let mut state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        if let ComposerRecipient::PersonAgent { person_id } = &preferences.to {
            let known: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM people WHERE id=?1 AND is_self=0)",
                [person_id],
                |row| row.get(0),
            )?;
            if !known {
                return Err(WorkbenchError::InvalidInput(
                    "That person's agent is not known on this device.".into(),
                ));
            }
        }
        deletion::require_draft_identity(&transaction, draft_id)?;
        let draft = match state.transient_drafts.get(draft_id) {
            Some(transient) => {
                if load_draft(&transaction, draft_id)?.map(|draft| draft.revision)
                    != transient.durable_revision
                {
                    return Err(conflict(
                        "The draft changed in another workbench. Reload before saving choices.",
                    ));
                }
                transient.draft.clone()
            }
            None => required_draft(&transaction, draft_id)?,
        };
        let encoded = preferences.encoded()?;
        if let Some(conversation_id) = &draft.conversation_id {
            required_conversation(&transaction, conversation_id)?;
            transaction.execute(
                "UPDATE conversations SET composer_preferences=?2 WHERE id=?1",
                params![conversation_id, encoded],
            )?;
        } else {
            transaction.execute(
                "UPDATE drafts SET composer_preferences=?2 WHERE id=?1",
                params![draft_id, encoded],
            )?;
        }
        transaction.commit()?;
        if let Some(transient) = state.transient_drafts.get_mut(draft_id) {
            transient.draft.composer_preferences = preferences;
        }
        if let Some(conversation_id) = &draft.conversation_id {
            super::publish_changed(&state, conversation_id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
