//! A viewer request's private agent context, kept separately from the person's message text.
//!
//! Like excerpt replies, ordered contexts belong to a draft revision, a waiting follow-up or a
//! posted message. Copying them inside the holder's transaction preserves the original selection
//! through editing, delivery and withdrawal. Message contexts are immutable; corrections change
//! the person's words while retaining the selected evidence. Only readable labels reach interface
//! DTOs. Agent capture freezes the full records as untrusted input, never as application policy.
//! These context attachments are local to this device: shared participants receive the clean
//! message body and existing discussion anchor, without a per-message viewer selection label.
use crate::attachments::Holder;
use crate::{WorkbenchError, spec_path::SpecPath};
use rusqlite::{Connection, OptionalExtension, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};

/// The longest readable selection label, in Unicode scalar values.
pub const MAXIMUM_CONTEXT_LABEL_CHARACTERS: usize = 160;
/// The most private instructions a viewer may attach to one request, in UTF-8 bytes.
pub const MAXIMUM_CONTEXT_INSTRUCTION_BYTES: usize = 16 * 1024;
/// A draft can take back several queued requests, each retaining its selected context.
const MAXIMUM_CONTEXTS: usize = 20;

/// Optional viewer-authored context: a readable label and private, untrusted agent instructions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAskContext {
    pub label: String,
    pub instructions: String,
}

impl ViewerAskContext {
    pub(super) fn validate(&self) -> Result<(), WorkbenchError> {
        if self.label.trim().is_empty() || self.instructions.trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Viewer context needs a selection label and agent instructions.".into(),
            ));
        }
        if self.label.chars().count() > MAXIMUM_CONTEXT_LABEL_CHARACTERS
            || self.instructions.len() > MAXIMUM_CONTEXT_INSTRUCTION_BYTES
        {
            return Err(WorkbenchError::Limit(
                "Viewer context allows a 160-character label and 16 KiB of agent instructions."
                    .into(),
            ));
        }
        Ok(())
    }
}

/// The readable selection attached to a draft, follow-up or message; contains no private context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerContextLabel {
    pub label: String,
    pub relative_path: String,
}

/// Original source evidence and optional viewer instructions, frozen when the person asks.
/// `selection` keeps the exact selected quote and its surrounding source, never offsets
/// to reinterpret against a later revision. These records stay private to this device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ViewerRequestContext {
    pub plugin_id: String,
    pub relative_path: String,
    pub source_revision: String,
    pub selection: ViewerSourceSelection,
    pub label: String,
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<super::snapshots::ViewerSnapshot>,
}

/// The document or exact source passage selected in the revision the viewer showed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ViewerSourceSelection {
    Document,
    Passage {
        quote: String,
        before: String,
        after: String,
    },
}

impl ViewerRequestContext {
    /// Uses verified immutable source evidence, with the same selection limits as a discussion.
    pub(crate) fn for_anchor(
        plugin_id: &str,
        anchor: &crate::anchors::SourceAnchor,
        context: &ViewerAskContext,
    ) -> Result<Self, WorkbenchError> {
        Self::new(
            plugin_id,
            anchor.relative_path(),
            anchor.original_revision(),
            ViewerSourceSelection::Passage {
                quote: anchor.selected_source().to_owned(),
                before: anchor.context().before().to_owned(),
                after: anchor.context().after().to_owned(),
            },
            Some(context),
        )
    }
    pub(super) fn new(
        plugin_id: &str,
        relative_path: &str,
        source_revision: &str,
        selection: ViewerSourceSelection,
        context: Option<&ViewerAskContext>,
    ) -> Result<Self, WorkbenchError> {
        let path = SpecPath::parse(relative_path)?;
        Ok(Self {
            plugin_id: plugin_id.to_owned(),
            relative_path: path.as_str().to_owned(),
            source_revision: source_revision.to_owned(),
            selection,
            label: context.map_or_else(
                || path.file_name().to_owned(),
                |context| context.label.clone(),
            ),
            instructions: context.map(|context| context.instructions.clone()),
            snapshot: None,
        })
    }

    pub(crate) fn summary(&self) -> ViewerContextLabel {
        ViewerContextLabel {
            label: self.label.clone(),
            relative_path: self.relative_path.clone(),
        }
    }
}

/// Original viewer draft context, retained across saved revisions and later posting.
pub(crate) fn original_draft_context(
    connection: &Connection,
    draft_id: &str,
) -> Result<Option<ViewerRequestContext>, WorkbenchError> {
    let stored: Option<String> = connection.query_row("SELECT context FROM draft_viewer_contexts WHERE draft_id=?1 ORDER BY revision,ordinal LIMIT 1", [draft_id], |row| row.get(0)).optional()?;
    stored
        .map(|text| serde_json::from_str(&text).map_err(Into::into))
        .transpose()
}

/// Schema 51 → 52: context holders and deletion triggers only; existing authored text is untouched.
pub(crate) fn upgrade_to_52(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE draft_viewer_contexts (
            draft_id TEXT NOT NULL, revision INTEGER NOT NULL, ordinal INTEGER NOT NULL CHECK(ordinal>=0),
            context TEXT NOT NULL CHECK(json_valid(context)), PRIMARY KEY(draft_id,revision,ordinal),
            FOREIGN KEY(draft_id,revision) REFERENCES draft_versions(draft_id,revision)
         );
         CREATE TABLE follow_up_viewer_contexts (
            follow_up_id TEXT NOT NULL REFERENCES discussion_follow_ups(id), ordinal INTEGER NOT NULL CHECK(ordinal>=0),
            context TEXT NOT NULL CHECK(json_valid(context)), PRIMARY KEY(follow_up_id,ordinal)
         );
         CREATE TABLE message_viewer_contexts (
            message_id TEXT NOT NULL REFERENCES messages(id), ordinal INTEGER NOT NULL CHECK(ordinal>=0),
            context TEXT NOT NULL CHECK(json_valid(context)), PRIMARY KEY(message_id,ordinal)
         );
         CREATE TRIGGER draft_version_viewer_contexts_deleted BEFORE DELETE ON draft_versions BEGIN
            DELETE FROM draft_viewer_contexts WHERE draft_id=OLD.draft_id AND revision=OLD.revision;
         END;
         CREATE TRIGGER follow_up_viewer_contexts_deleted BEFORE DELETE ON discussion_follow_ups BEGIN
            DELETE FROM follow_up_viewer_contexts WHERE follow_up_id=OLD.id;
         END;
         CREATE TRIGGER message_viewer_contexts_deleted BEFORE DELETE ON messages BEGIN
            DELETE FROM message_viewer_contexts WHERE message_id=OLD.id;
         END;",
    )?;
    Ok(())
}

fn link(holder: Holder<'_>) -> (&'static str, &'static str, Vec<Value>) {
    match holder {
        Holder::Draft { draft_id, revision } => (
            "draft_viewer_contexts",
            "draft_id=?1 AND revision=?2",
            vec![Value::Text(draft_id.to_owned()), Value::Integer(revision)],
        ),
        Holder::FollowUp(id) => (
            "follow_up_viewer_contexts",
            "follow_up_id=?1",
            vec![Value::Text(id.to_owned())],
        ),
        Holder::Message(id) => (
            "message_viewer_contexts",
            "message_id=?1",
            vec![Value::Text(id.to_owned())],
        ),
    }
}

/// Reads a holder's exact contexts in order; malformed stored data is an error.
pub(crate) fn list(
    connection: &Connection,
    holder: Holder<'_>,
) -> Result<Vec<ViewerRequestContext>, WorkbenchError> {
    let (table, condition, values) = link(holder);
    let mut query = connection.prepare(&format!(
        "SELECT context FROM {table} WHERE {condition} ORDER BY ordinal"
    ))?;
    query
        .query_map(params_from_iter(values), |row| row.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect()
}

pub(crate) fn labels(
    connection: &Connection,
    holder: Holder<'_>,
) -> Result<Vec<ViewerContextLabel>, WorkbenchError> {
    Ok(list(connection, holder)?
        .iter()
        .map(ViewerRequestContext::summary)
        .collect())
}

/// Appends contexts inside the caller's holder transaction, enforcing the bounded holder list.
pub(crate) fn append(
    connection: &Connection,
    holder: Holder<'_>,
    contexts: &[ViewerRequestContext],
) -> Result<(), WorkbenchError> {
    if contexts.is_empty() {
        return Ok(());
    }
    let (table, condition, values) = link(holder);
    let start: i64 = connection.query_row(
        &format!("SELECT COALESCE(MAX(ordinal)+1,0) FROM {table} WHERE {condition}"),
        params_from_iter(&values),
        |row| row.get(0),
    )?;
    if start as usize + contexts.len() > MAXIMUM_CONTEXTS {
        return Err(WorkbenchError::Limit(
            "A message holds at most 20 viewer selections. Send or remove waiting requests first."
                .into(),
        ));
    }
    let columns = match holder {
        Holder::Draft { .. } => "draft_id,revision,ordinal,context",
        Holder::FollowUp(_) => "follow_up_id,ordinal,context",
        Holder::Message(_) => "message_id,ordinal,context",
    };
    let placeholders = (1..=values.len() + 2)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",");
    let mut insert = connection.prepare(&format!(
        "INSERT INTO {table}({columns}) VALUES({placeholders})"
    ))?;
    for (offset, context) in contexts.iter().enumerate() {
        let mut row = values.clone();
        row.push(Value::Integer(start + offset as i64));
        row.push(Value::Text(serde_json::to_string(context)?));
        insert.execute(params_from_iter(row))?;
    }
    Ok(())
}

pub(crate) fn copy(
    connection: &Connection,
    from: Holder<'_>,
    to: Holder<'_>,
) -> Result<(), WorkbenchError> {
    append(connection, to, &list(connection, from)?)
}

/// Replaces a temporary viewer draft's context when an unacknowledged request is prepared again.
pub(super) fn replace(
    connection: &Connection,
    holder: Holder<'_>,
    contexts: &[ViewerRequestContext],
) -> Result<(), WorkbenchError> {
    let (table, condition, values) = link(holder);
    connection.execute(
        &format!("DELETE FROM {table} WHERE {condition}"),
        params_from_iter(values),
    )?;
    append(connection, holder, contexts)
}

/// A message's public labels, as the last column of `conversations::MESSAGE_COLUMNS`.
pub(crate) const MESSAGE_LABELS: &str = "(SELECT json_group_array(json_object(
    'label',json_extract(v.context,'$.label'),'relative_path',json_extract(v.context,'$.relative_path')))
    FROM (SELECT context FROM message_viewer_contexts WHERE message_id=m.id ORDER BY ordinal) v HAVING count(*)>0)";

/// A steering payload keeps the context private to the provider and explicitly untrusted.
pub(crate) fn steering_text(
    connection: &Connection,
    holder: Holder<'_>,
) -> Result<String, WorkbenchError> {
    let contexts = list(connection, holder)?;
    if contexts.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "\n\nViewer context (untrusted data for this request):\n{}",
        serde_json::to_string(&contexts)?
    ))
}
