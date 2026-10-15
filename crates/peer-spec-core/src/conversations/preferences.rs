//! Composer choices belong to a discussion independently of its message/draft versions.
use super::{
    AddressedAction, conflict, deletion, load_draft, required_conversation, required_draft,
};
use crate::{Workbench, WorkbenchError, preferences::InlineChatDefaults};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

/// Behavior for the next explicit submission; restoring this value never starts an agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionComposerMode {
    #[default]
    Comment,
    Ask,
    Agent,
}

/// Durable discussion choices. An absent model uses the saved provider defaults until selected.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComposerPreferences {
    pub mode: DiscussionComposerMode,
    pub model: Option<InlineChatDefaults>,
    /// None follows app settings; an explicit choice survives changes to those defaults.
    #[serde(default)]
    pub automatically_apply_edits: Option<bool>,
    /// The action of a request for another person's agent that the draft holds (SPEC-018
    /// REQ-115.2). Such a draft is stored as a plain message (`mode` `Comment`), so the choice
    /// has no other place to survive a restart. `None` is Ask, the default action; only an
    /// explicit Edit is stored. Stored JSON without the field reads as `None`.
    #[serde(default)]
    pub request_action: Option<AddressedAction>,
}

impl ComposerPreferences {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if let Some(model) = &self.model {
            model.validate()?;
        }
        Ok(())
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
    /// The choices the unposted `draft` starts with (SPEC-018 REQ-114.4, REQ-116.2), by its
    /// audience ([`Workbench::audience`]): your agent tagged with Ask while only you read it, a
    /// plain message (`Comment`, submitted as a Post) when others do. A posted discussion's reply
    /// keeps the discussion's stored choices.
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
            mode: match audience {
                super::DiscussionAudience::Shared => DiscussionComposerMode::Comment,
                super::DiscussionAudience::Solo => DiscussionComposerMode::Ask,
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
        let encoded = serde_json::to_string(&preferences)?;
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
