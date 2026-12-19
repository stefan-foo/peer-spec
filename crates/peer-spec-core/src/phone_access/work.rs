//! Paired-phone activity and read-only review. Only live discussions in available, open
//! specifications are addressable. File reads use retained change evidence, never a supplied
//! filesystem path, a working tree, or a turn's out-of-specification diagnostics.
use super::api::{VISIBLE_SPEC, pending_question, require_path};
use crate::agent::submission::SubmissionAdmission;
use crate::agent::{self, AgentRun, AgentRunStatus};
use crate::review::{self, EntryKind, ProposalStatus, ProposalSummary};
use crate::source_diff::{self, ProposalDiffLineEnding, ProposalDiffRowKind};
use crate::{Cancellation, Workbench, WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::fmt::Write;

#[cfg(test)]
mod tests;

const MAX_WORK: usize = 100;
const MAX_CHANGES: usize = 50;
const MAX_FILES: usize = 256;
const MAX_DIFF_BYTES: usize = 256 * 1024;

const LIVE_DISCUSSION: &str =
    "NOT EXISTS(SELECT 1 FROM discussion_deletions x WHERE x.conversation_id=c.id)";

/// The same public state in the overview and thread. Never expose a provider's error,
/// approval payload or private question text.
pub(super) fn activity(run: &AgentRun, dismissed: bool) -> Option<(&'static str, &'static str)> {
    let phase = match run.status {
        AgentRunStatus::Queued => "queued",
        AgentRunStatus::Preparing => "preparing",
        AgentRunStatus::Running if run.capacity_retry.is_some() => "retrying",
        AgentRunStatus::Running => "running",
        AgentRunStatus::Applying => "applying",
        AgentRunStatus::WaitingForAnswers => {
            if run
                .question_request
                .as_ref()
                .is_some_and(|request| request.approval.is_some())
            {
                "waiting_for_approval"
            } else {
                "waiting_for_answer"
            }
        }
        AgentRunStatus::Failed if !dismissed => "failed",
        AgentRunStatus::Interrupted if !dismissed => "interrupted",
        AgentRunStatus::Stopped => "stopped",
        AgentRunStatus::Completed | AgentRunStatus::Failed | AgentRunStatus::Interrupted => {
            return None;
        }
    };
    let model = run.effective_model.as_ref().unwrap_or(&run.requested_model);
    Some((phase, model.provider.display_name()))
}

/// Start from live reservations and outstanding asynchronous requests, not every archived run
/// or every conversation in every specification. Reuse the thread's ordinary-question policy.
pub(super) fn overview(
    app: &Workbench,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    cancellation.check()?;
    let candidates = {
        let db = app.core.reads()?;
        let mut query = db.prepare(&format!(
            "WITH candidates AS (
                 SELECT run_id FROM agent_reservations WHERE editing_worker=0
                 UNION SELECT d.run_id FROM agent_question_drafts d
                    WHERE {awaiting} AND json_extract(d.request,'$.is_async_message')=1
             )
             SELECT s.id,s.title,c.id,c.title
               FROM candidates a JOIN agent_runs r ON r.id=a.run_id
               JOIN conversations c ON c.id=r.conversation_id
               JOIN specifications s ON s.id=c.specification_id
              WHERE {VISIBLE_SPEC} AND {LIVE_DISCUSSION} AND {turn} AND NOT {worker}
                AND json_extract(r.snapshot,'$.specification_id')=s.id
              GROUP BY c.id ORDER BY MAX(r.ordinal) DESC LIMIT ?1",
            awaiting = agent::AWAITING_ANSWER,
            turn = agent::DISCUSSION_TURN,
            worker = agent::WORKER_RUN,
        ))?;
        query
            .query_map([MAX_WORK as i64 + 1], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let truncated = candidates.len() > MAX_WORK;
    let mut items = Vec::new();
    for (spec, spec_title, id, title) in candidates.into_iter().take(MAX_WORK) {
        cancellation.check()?;
        let (run, stop) = {
            let db = app.core.reads()?;
            let tx = db.unchecked_transaction()?;
            let (active, _) = agent::personal_run_ids(&tx, &id)?;
            if let Some(run_id) = active
                && let Some(requested) = reservation(&tx, &spec, &id, &run_id)?
            {
                (agent::load_run(&tx, &run_id)?, requested)
            } else {
                (None, false)
            }
        };
        let question = pending_question(app, &spec, &id, run.as_ref())?;
        if run.is_none() && question.is_none() {
            continue;
        }
        let state = run.as_ref().and_then(|run| activity(run, false));
        items.push(json!({
            "spec": spec, "spec_title": spec_title, "id": id, "title": title,
            "phase": state.map(|(phase, _)| phase),
            "provider": state.map(|(_, provider)| provider),
            "question_run_id": question.map(|draft| draft.run_id),
            "run_id": run.as_ref().map(|run| &run.run_id),
            "stop_requested": stop,
        }));
    }
    Ok(json!({ "items": items, "truncated": truncated }))
}

/// A matching active personal reservation is required even for a run named by a thread read.
/// Its absence means Stop is unavailable; a committed stop remains visible until settlement.
fn reservation(
    db: &Connection,
    spec: &str,
    id: &str,
    run_id: &str,
) -> Result<Option<bool>, WorkbenchError> {
    Ok(db
        .query_row(
            &format!(
                "SELECT a.cancel_requested FROM agent_reservations a
         JOIN agent_runs r ON r.id=a.run_id AND r.conversation_id=a.conversation_id
         JOIN conversations c ON c.id=a.conversation_id AND c.specification_id=a.specification_id
         JOIN specifications s ON s.id=c.specification_id
         WHERE s.id=?1 AND c.id=?2 AND a.run_id=?3 AND a.editing_worker=0
           AND json_extract(r.snapshot,'$.specification_id')=s.id
           AND {VISIBLE_SPEC} AND {LIVE_DISCUSSION} AND {active} AND {turn} AND NOT {worker}",
                active = agent::ACTIVE_RUN,
                turn = agent::DISCUSSION_TURN,
                worker = agent::WORKER_RUN,
            ),
            params![spec, id, run_id],
            |row| row.get(0),
        )
        .optional()?)
}

pub(super) fn control<'a>(
    app: &Workbench,
    spec: &str,
    id: &str,
    active: Option<&'a str>,
) -> Result<Option<(&'a str, bool)>, WorkbenchError> {
    let Some(run_id) = active else {
        return Ok(None);
    };
    Ok(reservation(&*app.core.reads()?, spec, id, run_id)?.map(|requested| (run_id, requested)))
}

pub(super) fn stop(
    app: &Workbench,
    spec: &str,
    id: &str,
    run_id: &str,
    admission: Option<&dyn SubmissionAdmission>,
) -> Result<Value, WorkbenchError> {
    app.request_agent_stop(run_id, admission, |tx| {
        if reservation(tx, spec, id, run_id)?.is_none()
            || agent::personal_run_ids(tx, id)?.0.as_deref() != Some(run_id)
        {
            return Err(WorkbenchError::Conflict(
                "This turn is no longer active in this discussion.".into(),
            ));
        }
        Ok(())
    })?;
    Ok(json!({ "stop_requested": true }))
}

fn require_discussion(db: &Connection, spec: &str, id: &str) -> Result<(), WorkbenchError> {
    let allowed: bool = db.query_row(&format!(
        "SELECT EXISTS(SELECT 1 FROM conversations c JOIN specifications s ON s.id=c.specification_id
         WHERE s.id=?1 AND c.id=?2 AND {VISIBLE_SPEC} AND {LIVE_DISCUSSION})"
    ), params![spec, id], |row| row.get(0))?;
    if !allowed {
        return Err(WorkbenchError::Unavailable(
            "The discussion is unavailable.".into(),
        ));
    }
    Ok(())
}

fn record(
    db: &Connection,
    spec: &str,
    id: &str,
    change_id: &str,
) -> Result<(ProposalSummary, Vec<review::Entry>), WorkbenchError> {
    let (summary, entries) = review::proposal_record(db, change_id)?;
    if summary.conversation_id != id || summary.specification_id != spec {
        return Err(WorkbenchError::Unavailable(
            "The change is not in this discussion.".into(),
        ));
    }
    Ok((summary, entries))
}

fn status(summary: &ProposalSummary) -> &'static str {
    if summary.reverted_by.is_some() {
        return "Undone";
    }
    if summary.applied_in_place {
        return if summary.undone_paths.is_empty() {
            "Applied"
        } else {
            "Partly undone"
        };
    }
    match summary.status {
        ProposalStatus::Pending => "In review",
        ProposalStatus::Accepted => "Accepted",
        ProposalStatus::Rejected => "Rejected",
        ProposalStatus::Conflicted => "Conflict",
    }
}

fn portable_path(path: &str) -> bool {
    require_path(path).is_ok() && !path.split('/').any(files::skipped)
}

pub(super) fn changes(
    app: &Workbench,
    spec: &str,
    id: &str,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let db = app.core.reads()?;
    let tx = db.unchecked_transaction()?;
    require_discussion(&tx, spec, id)?;
    let mut query = tx.prepare(
        "SELECT id FROM proposals WHERE conversation_id=?1 AND specification_id=?2
         ORDER BY ordinal DESC LIMIT ?3",
    )?;
    let keys = query.query_map(params![id, spec, MAX_CHANGES as i64 + 1], |row| {
        row.get::<_, String>(0)
    })?;
    let mut changes = Vec::new();
    let mut remaining = MAX_FILES;
    let mut truncated = false;
    for key in keys {
        cancellation.check()?;
        if changes.len() == MAX_CHANGES || remaining == 0 {
            truncated = true;
            break;
        }
        let key = key?;
        let (summary, entries) = record(&tx, spec, id, &key)?;
        let mut files = Vec::new();
        for entry in entries {
            if !portable_path(&entry.relative_path) || remaining == 0 {
                truncated = true;
                continue;
            }
            files.push(entry.relative_path);
            remaining -= 1;
        }
        if !files.is_empty() {
            changes.push(json!({
                "change_id": key, "ordinal": summary.ordinal,
                "status": status(&summary), "files": files,
            }));
        }
    }
    Ok(json!({ "changes": changes, "truncated": truncated }))
}

pub(super) fn diff(
    app: &Workbench,
    spec: &str,
    id: &str,
    change_id: &str,
    path: &str,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    cancellation.check()?;
    let entry = {
        let db = app.core.reads()?;
        let tx = db.unchecked_transaction()?;
        require_discussion(&tx, spec, id)?;
        let (_, entries) = record(&tx, spec, id, change_id)?;
        entries
            .into_iter()
            .find(|entry| entry.relative_path == path && portable_path(path))
            .ok_or_else(|| WorkbenchError::Unavailable("The file is not in this change.".into()))?
    };
    let kind = match entry.kind {
        EntryKind::Added => "added",
        EntryKind::Deleted => "deleted",
        EntryKind::Modified => "modified",
    };
    let unavailable =
        |reason: &str| json!({ "path": path, "kind": kind, "diff": null, "reason": reason });
    if !files::kind(path).is_text() {
        return Ok(unavailable("Review this file type on your computer."));
    }
    let read = |digest: &str| review::read_object(app.core.directory(), digest);
    let before = entry.before_digest.as_deref().map(read).transpose()?;
    cancellation.check()?;
    let after = entry.after_digest.as_deref().map(read).transpose()?;
    // Only the structurally absent side of a creation or deletion represents zero lines.
    let (before, after) = match (entry.kind, before.as_deref(), after.as_deref()) {
        (EntryKind::Added, None, Some(after)) => (&[][..], after),
        (EntryKind::Deleted, Some(before), None) => (before, &[][..]),
        (EntryKind::Modified, Some(before), Some(after)) => (before, after),
        _ => {
            return Err(WorkbenchError::RecoveryRequired(
                "Missing change evidence.".into(),
            ));
        }
    };
    let (Some(before), Some(after)) = (files::review_text(before), files::review_text(after))
    else {
        return Ok(unavailable(
            "Text comparison is unavailable. Review this file on your computer.",
        ));
    };
    cancellation.check()?;
    let Some(text) = format_diff(before, after) else {
        return Ok(unavailable(
            "This comparison is too large for the phone. Review it on your computer.",
        ));
    };
    Ok(json!({ "path": path, "kind": kind, "diff": text, "reason": null }))
}

/// Use the desktop's line comparison and context, with a tighter mobile rendering budget.
/// Refuse the entire comparison instead of dropping changes from a partial result.
fn format_diff(before: &str, after: &str) -> Option<String> {
    if before.len() + after.len() > MAX_DIFF_BYTES
        || before.lines().chain(after.lines()).take(10_001).count() > 10_000
    {
        return None;
    }
    let mut text = String::new();
    for hunk in source_diff::proposal_diff(before, after).hunks? {
        let old = hunk
            .rows
            .iter()
            .find_map(|row| row.before_line_number)
            .unwrap_or(0);
        let new = hunk
            .rows
            .iter()
            .find_map(|row| row.after_line_number)
            .unwrap_or(0);
        writeln!(text, "@@ -{old} +{new} @@").ok()?;
        for row in hunk.rows {
            text.push(match row.kind {
                ProposalDiffRowKind::Added => '+',
                ProposalDiffRowKind::Removed => '-',
                ProposalDiffRowKind::Context => ' ',
            });
            text.push_str(&row.source);
            match row.line_ending {
                ProposalDiffLineEnding::Lf => text.push('\n'),
                ProposalDiffLineEnding::Crlf => text.push_str("\r\n"),
                ProposalDiffLineEnding::None => text.push_str("\n\\ No newline at end of file\n"),
            }
        }
        if text.len() > MAX_DIFF_BYTES {
            return None;
        }
    }
    Some(text)
}
