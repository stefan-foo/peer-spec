//! Immutable project-discussion creation evidence. Validation and object installation run
//! without the writer; publication and decisions share the caller's serialized transaction.
use crate::agent::{AgentAction, AgentActionIntent, AgentRun, AgentRunStatus};
use crate::conversations::DiscussionOwner;
use crate::creation::PreparedCreation;
use crate::review::ProposalOrigin;
use crate::review::persistence::{StoredOrigin, stored_origin};
use crate::spec_path::{SpecPath, folded_name};
use crate::{
    CoreState, CreationPlan, DocumentKind, Workbench, WorkbenchError, WriterSection, files,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod staged;
pub(crate) use staged::{StagedFile, read_staged};

pub(crate) const SCHEMA: &str = "
CREATE TABLE creation_proposals (
 ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
 conversation_id TEXT NOT NULL REFERENCES conversations(id),
 project_id TEXT NOT NULL REFERENCES projects(id),
 run_id TEXT NOT NULL UNIQUE REFERENCES agent_runs(id),
 predecessor_id TEXT REFERENCES creation_proposals(id),
 evidence TEXT NOT NULL CHECK(json_valid(evidence)),
 status TEXT NOT NULL CHECK(status IN ('Pending','Created','Rejected','Superseded')),
 specification_id TEXT REFERENCES specifications(id), decided_at TEXT,
 digest_version INTEGER NOT NULL CHECK(digest_version=2),
 CHECK((status='Created') = (specification_id IS NOT NULL))
);
CREATE INDEX creation_proposals_conversation ON creation_proposals(conversation_id,ordinal);
CREATE UNIQUE INDEX creation_proposals_one_pending ON creation_proposals(conversation_id) WHERE status='Pending';";

/// Schema 24 → 25 (SPEC-009 design, "Persistence and compatibility"): a creation proposal's
/// origin is tagged like a change proposal's (schema 23): `local_run` (the required, unique
/// `agent_runs` reference, as before) or `peer_publication` (no run; the authenticated submitter
/// person, the claimed agent and the shared session operation that carried it). The table is
/// rebuilt because `run_id` loses its `NOT NULL`; every existing row is copied unchanged
/// (identity, ordinal, evidence, status, decision, digest version) as `local_run`, and the
/// references from creation operations, result receipts and predecessors keep naming the same
/// identities. Older builds refuse a schema 25 store.
pub(crate) fn upgrade_to_25(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE creation_proposals_v25 (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
            conversation_id TEXT NOT NULL REFERENCES conversations(id),
            project_id TEXT NOT NULL REFERENCES projects(id),
            origin TEXT NOT NULL CHECK(origin IN ('local_run','peer_publication')),
            run_id TEXT UNIQUE REFERENCES agent_runs(id),
            person_id TEXT REFERENCES people(id),
            agent_provider TEXT,
            agent_model TEXT,
            share_session TEXT,
            share_operation TEXT,
            predecessor_id TEXT REFERENCES creation_proposals(id),
            evidence TEXT NOT NULL CHECK(json_valid(evidence)),
            status TEXT NOT NULL CHECK(status IN ('Pending','Created','Rejected','Superseded')),
            specification_id TEXT REFERENCES specifications(id), decided_at TEXT,
            digest_version INTEGER NOT NULL CHECK(digest_version=2),
            CHECK((status='Created') = (specification_id IS NOT NULL)),
            CHECK(CASE origin
                WHEN 'local_run' THEN run_id IS NOT NULL AND person_id IS NULL
                    AND agent_provider IS NULL AND agent_model IS NULL
                    AND share_session IS NULL AND share_operation IS NULL
                ELSE run_id IS NULL AND person_id IS NOT NULL AND person_id<>'self'
                    AND length(agent_provider)>0 AND agent_model IS NOT NULL
                    AND length(share_session)=36 AND length(share_operation)=36
            END)
        );
        INSERT INTO creation_proposals_v25(ordinal,id,conversation_id,project_id,origin,run_id,
            predecessor_id,evidence,status,specification_id,decided_at,digest_version)
        SELECT ordinal,id,conversation_id,project_id,'local_run',run_id,predecessor_id,evidence,
            status,specification_id,decided_at,digest_version
        FROM creation_proposals;",
    )?;
    crate::storage::rebuild_table(connection, "creation_proposals", "creation_proposals_v25")?;
    connection.execute_batch(
        "CREATE INDEX creation_proposals_conversation ON creation_proposals(conversation_id,ordinal);
         CREATE UNIQUE INDEX creation_proposals_one_pending ON creation_proposals(conversation_id)
             WHERE status='Pending';
         CREATE INDEX creation_proposals_share_session ON creation_proposals(share_session,ordinal)
             WHERE share_session IS NOT NULL;",
    )?;
    Ok(())
}

/// SQL predicate owned here, for the summary query's discussion `c`.
pub(crate) const PENDING_CREATION_PROPOSAL: &str = "EXISTS(SELECT 1 FROM creation_proposals cp WHERE cp.conversation_id=c.id AND cp.status='Pending')";

/// Durable review decision, separate from immutable creation evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CreationProposalStatus {
    Pending,
    Created,
    Rejected,
    Superseded,
}

/// A creation version's origin and review state. Ownership describes publication, even after a move.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CreationProposalSummary {
    pub ordinal: i64,
    pub proposal_id: String,
    pub predecessor_id: Option<String>,
    pub conversation_id: String,
    pub project_id: String,
    /// Who proposed it, tagged as a change proposal's origin. Flattened so that a local run's
    /// summary keeps its original `run_id` field in retained evidence and captures.
    #[serde(flatten)]
    pub origin: ProposalOrigin,
    pub rationale: String,
    pub title: String,
    pub root: String,
    pub folder: String,
    pub group_digest: String,
    pub after_message_id: Option<String>,
    pub status: CreationProposalStatus,
    pub specification_id: Option<String>,
    pub decided_at: Option<String>,
}

/// Exact object bytes in review. Markdown renders without specification-relative asset authority.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CreationProposalFile {
    pub relative_path: String,
    pub source: String,
    pub html: Option<String>,
    pub revision: String,
}

/// Retained evidence plus the current destination preview. A decided or blocked destination has
/// no actionable plan; a blocked Pending destination retains its source and diagnostic.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CreationProposalDetail {
    pub summary: CreationProposalSummary,
    pub status: CreationProposalStatus,
    pub files: Vec<CreationProposalFile>,
    pub plan: Option<CreationPlan>,
    pub diagnostic: Option<String>,
}

/// One content-addressed file, sorted by canonical path in immutable evidence.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreationFile {
    pub relative_path: String,
    pub digest: String,
    pub size: usize,
}

/// Immutable evidence; live status and decision columns are overlaid only when loading.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreationProposal {
    pub summary: CreationProposalSummary,
    pub project_identity: String,
    pub parents: Vec<(String, Option<String>)>,
    pub files: Vec<CreationFile>,
}

/// Creation-relevant fields of the verified admission capture (other fields are not authority here).
#[derive(Deserialize)]
pub(crate) struct CreationCapture {
    pub proposal_id: String,
    pub conversation_id: String,
    pub specification_id: Option<String>,
    pub project: Option<CapturedProject>,
    pub action: AgentAction,
}

/// Captured project authority and exact predecessor version visible in this turn.
#[derive(Deserialize)]
pub(crate) struct CapturedProject {
    pub project_id: String,
    pub project_identity: String,
    pub roots: Vec<String>,
    #[serde(default)]
    pub pending_creation: Option<CreationProposal>,
}

/// Validated publication carries its capture receipt into the final transaction.
pub(crate) struct PreparedProposal {
    proposal: CreationProposal,
    capture_digest: String,
}

fn invalid(check: &str, reason: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::InvalidInput(format!("Creation check {check}: {reason}"))
}

/// Reads a verified object without holding storage state.
pub(crate) fn object(directory: &std::path::Path, digest: &str) -> Result<Vec<u8>, WorkbenchError> {
    super::persistence::object(directory, digest)
}

/// Verifies captured owner and intent before any result is materialized.
pub(crate) fn capture(
    core: &CoreState,
    run: &AgentRun,
) -> Result<(CreationCapture, String), WorkbenchError> {
    let (manifest, digest): (String, String) = core.reads()?.query_row(
        "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
        [&run.run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if files::digest(manifest.as_bytes()) != digest || digest != run.capture.digest()? {
        return Err(WorkbenchError::RecoveryRequired(
            "Creation check 1 (run): capture digest differs.".into(),
        ));
    }
    let captured: CreationCapture = serde_json::from_str(&manifest)?;
    let project = captured
        .project
        .as_ref()
        .ok_or_else(|| invalid("1 (run)", "a project capture is required"))?;
    if captured.specification_id.is_some()
        || run.specification_id.is_some()
        || run.project_id.as_deref() != Some(&project.project_id)
        || captured.conversation_id != run.conversation_id
        || captured.action.intent != AgentActionIntent::RequestEdit
    {
        return Err(invalid(
            "1 (run)",
            "owner or action differs from project RequestEdit",
        ));
    }
    crate::conversations::deletion::require_live(&*core.reads()?, &run.conversation_id)?;
    Ok((captured, digest))
}

/// Checks every path, kind and byte limit before installing any object. No canonical file is written.
pub(crate) fn prepare_publication(
    core: &CoreState,
    run: &AgentRun,
    predecessor_id: Option<String>,
    rationale: &str,
    title: &str,
    root: &str,
    folder: &str,
    sources: Vec<(String, String)>,
) -> Result<PreparedProposal, WorkbenchError> {
    let (capture, capture_digest) = capture(core, run)?;
    let captured = capture
        .project
        .as_ref()
        .ok_or_else(|| invalid("1 (run)", "a project capture is required"))?;
    crate::creation::validate_title(title).map_err(|error| invalid("2 (title)", error))?;
    if rationale.trim().is_empty() || rationale.len() > 64 * 1024 {
        return Err(invalid("1 (rationale)", "use text within 64 KiB"));
    }
    let project = crate::project(&core.catalog(), &captured.project_id)?;
    if !captured.roots.iter().any(|r| r == root) || !project.roots.iter().any(|r| r == root) {
        return Err(invalid(
            "3 (root)",
            "choose a captured and currently configured root",
        ));
    }
    let plan = crate::creation::preview(&project, &captured.project_identity, root, folder)
        .map_err(|error| error.with_diagnostic("Creation check 4 (folder)."))?;
    if sources.is_empty() || sources.len() > files::INVENTORY_LIMIT {
        return Err(WorkbenchError::Limit(
            "Creation check 5 (files): use 1–2,000 files.".into(),
        ));
    }
    let mut paths = BTreeSet::new();
    let mut total = 0usize;
    let mut markdown = false;
    for (relative, source) in &sources {
        let path = SpecPath::parse(relative).map_err(|error| invalid("5 (path)", error))?;
        if path.as_str() != relative
            || path.depth() > 20
            || path.names().any(crate::creation::reserved_name)
        {
            return Err(invalid(
                "5 (path)",
                format!("invalid or reserved path {relative}"),
            ));
        }
        if !paths.insert(folded_name(relative)) {
            return Err(invalid(
                "5 (duplicate)",
                format!("duplicate path {relative}"),
            ));
        }
        match files::kind(relative) {
            DocumentKind::Markdown => markdown = true,
            DocumentKind::SourceText => {}
            _ => {
                return Err(invalid(
                    "5 (kind)",
                    format!("unsupported text kind {relative}"),
                ));
            }
        }
        if source.contains('\0') {
            return Err(invalid("5 (text)", "NUL bytes are forbidden"));
        }
        if source.len() as u64 > files::TEXT_LIMIT {
            return Err(WorkbenchError::Limit(
                "Creation check 5 (file size): a file exceeds 2 MiB.".into(),
            ));
        }
        total += source.len();
        if total > 4 * 1024 * 1024 {
            return Err(WorkbenchError::Limit(
                "Creation check 5 (total size): files exceed 4 MiB.".into(),
            ));
        }
    }
    for path in &paths {
        let mut parent = SpecPath::parse(path)?.parent();
        while let Some(folder) = parent {
            if paths.contains(folder.as_str()) {
                return Err(invalid("5 (file/folder clash)", path));
            }
            parent = folder.parent();
        }
    }
    if !markdown {
        return Err(invalid(
            "5 (Markdown)",
            "at least one Markdown file is required",
        ));
    }
    if predecessor_id.as_ref().is_some_and(|id| {
        captured
            .pending_creation
            .as_ref()
            .map(|p| &p.summary.proposal_id)
            != Some(id)
    }) {
        return Err(invalid(
            "7 (predecessor)",
            "the predecessor was not captured in this discussion",
        ));
    }
    check_predecessor(
        &*core.reads()?,
        &run.conversation_id,
        predecessor_id.as_deref(),
    )?;
    let mut entries = Vec::new();
    for (relative_path, source) in sources {
        let digest = files::digest(source.as_bytes());
        core.objects().install(&digest, source.as_bytes())?;
        entries.push(CreationFile {
            relative_path,
            digest,
            size: source.len(),
        });
    }
    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let mut proposal = CreationProposal {
        summary: CreationProposalSummary {
            ordinal: 0,
            proposal_id: capture.proposal_id,
            predecessor_id,
            conversation_id: run.conversation_id.clone(),
            project_id: captured.project_id.clone(),
            origin: ProposalOrigin::LocalRun {
                run_id: run.run_id.clone(),
            },
            rationale: rationale.into(),
            title: title.trim().into(),
            root: root.into(),
            folder: folder.into(),
            group_digest: String::new(),
            after_message_id: Some(run.run_id.clone()),
            status: CreationProposalStatus::Pending,
            specification_id: None,
            decided_at: None,
        },
        project_identity: captured.project_identity.clone(),
        parents: plan.parents,
        files: entries,
    };
    proposal.summary.group_digest = group_digest(&proposal)?;
    Ok(PreparedProposal {
        proposal,
        capture_digest,
    })
}

/// `digest-v2` of immutable creation evidence. A local run keeps the original
/// `creation-proposal-group` encoding; a peer publication has its own
/// `peer-creation-proposal-group` domain, so the two origins never share a digest and retained
/// local digests are unchanged. A creation is never a revert; that origin is refused.
fn group_digest(proposal: &CreationProposal) -> Result<String, WorkbenchError> {
    let s = &proposal.summary;
    let mut encoder = match &s.origin {
        ProposalOrigin::LocalRun { run_id } => {
            let mut encoder = crate::digest::DigestEncoder::new("creation-proposal-group");
            encoder
                .text(&s.proposal_id)
                .optional_text(s.predecessor_id.as_deref())
                .text(run_id);
            encoder
        }
        ProposalOrigin::PeerPublication { publication } => {
            let mut encoder = crate::digest::DigestEncoder::new("peer-creation-proposal-group");
            encoder
                .text(&s.proposal_id)
                .optional_text(s.predecessor_id.as_deref())
                .text(&publication.person_id)
                .text(&publication.person_label)
                .text(&publication.agent_provider)
                .text(&publication.agent_model)
                .text(&publication.session)
                .text(&publication.operation);
            encoder
        }
        ProposalOrigin::Revert { .. } => {
            return Err(WorkbenchError::RecoveryRequired(
                "A creation proposal cannot be a revert.".into(),
            ));
        }
    };
    encoder
        .text(&s.conversation_id)
        .text(&s.project_id)
        .text(&proposal.project_identity)
        .text(&s.title)
        .text(&s.rationale)
        .text(&s.root)
        .text(&s.folder)
        .list(&proposal.files, |encoder, file| {
            encoder.text(&file.relative_path).text(&file.digest);
        });
    Ok(encoder.finish())
}

/// Loads immutable evidence, checking its column origin and digest before overlaying live decisions.
pub(crate) fn load(connection: &Connection, id: &str) -> Result<CreationProposal, WorkbenchError> {
    let (ordinal, evidence, status, version, specification_id, decided_at, conversation, project, predecessor, origin):
        (i64,String,String,i64,Option<String>,Option<String>,String,String,Option<String>,StoredOrigin) = connection.query_row(
        &format!("SELECT ordinal,evidence,status,digest_version,specification_id,decided_at,conversation_id,project_id,predecessor_id,{} FROM creation_proposals WHERE id=?1", StoredOrigin::COLUMNS), [id],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,StoredOrigin::read(r, 9)?)))
        .optional()?.ok_or_else(|| WorkbenchError::Unavailable("The creation proposal is not retained.".into()))?;
    let mut proposal: CreationProposal = serde_json::from_str(&evidence)?;
    let s = &proposal.summary;
    if version != crate::digest::DIGEST_VERSION
        || s.proposal_id != id
        || s.conversation_id != conversation
        || s.project_id != project
        || !origin.states(&s.origin)
        || s.predecessor_id != predecessor
        || group_digest(&proposal).ok().as_ref() != Some(&s.group_digest)
    {
        return Err(WorkbenchError::RecoveryRequired(
            "Creation proposal evidence failed its immutable digest check.".into(),
        ));
    }
    proposal.summary.ordinal = ordinal;
    proposal.summary.status = serde_json::from_value(serde_json::Value::String(status))?;
    proposal.summary.specification_id = specification_id;
    proposal.summary.decided_at = decided_at;
    Ok(proposal)
}

pub(crate) fn pending(
    connection: &Connection,
    conversation: &str,
) -> Result<Option<CreationProposal>, WorkbenchError> {
    let id: Option<String> = connection
        .query_row(
            "SELECT id FROM creation_proposals WHERE conversation_id=?1 AND status='Pending'",
            [conversation],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| load(connection, &id)).transpose()
}

fn check_predecessor(
    connection: &Connection,
    conversation: &str,
    predecessor: Option<&str>,
) -> Result<(), WorkbenchError> {
    let pending = pending(connection, conversation)?;
    if pending.as_ref().map(|p| p.summary.proposal_id.as_str()) != predecessor {
        return Err(WorkbenchError::Conflict("Creation check 7 (predecessor): name the captured Pending creation proposal, or null when none exists.".into()));
    }
    if let Some(pending) = pending {
        require_pending(connection, &pending)?;
    }
    Ok(())
}

/// Decision/admission fence while the creation journal owns the originating discussion.
pub(crate) fn require_no_preparing(
    connection: &Connection,
    conversation: &str,
) -> Result<(), WorkbenchError> {
    let preparing: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM creation_operations o JOIN creation_proposals p ON p.id=o.creation_proposal_id WHERE p.conversation_id=?1 AND o.state='preparing')", [conversation], |r| r.get(0))?;
    if preparing {
        return Err(WorkbenchError::Conflict(
            "A specification creation owns this discussion until it settles.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn require_pending(
    connection: &Connection,
    proposal: &CreationProposal,
) -> Result<(), WorkbenchError> {
    crate::conversations::deletion::require_live(connection, &proposal.summary.conversation_id)?;
    require_no_preparing(connection, &proposal.summary.conversation_id)?;
    let conversation =
        crate::conversations::required_conversation(connection, &proposal.summary.conversation_id)?;
    if proposal.summary.status != CreationProposalStatus::Pending
        || conversation.owner()? != DiscussionOwner::project(&proposal.summary.project_id)
    {
        return Err(WorkbenchError::Conflict("Only a Pending creation proposal in its originating project discussion can be decided.".into()));
    }
    Ok(())
}

/// Publishes within the terminal-answer transaction, rechecking capture, owner and predecessor.
pub(crate) fn publish_prepared(
    connection: &Connection,
    prepared: PreparedProposal,
) -> Result<String, WorkbenchError> {
    let p = prepared.proposal;
    let s = &p.summary;
    let run_id = s
        .origin
        .run_id()
        .ok_or_else(|| invalid("1 (run)", "a local run is required"))?;
    let run = crate::agent::load_run(connection, run_id)?
        .ok_or_else(|| invalid("1 (run)", "run not retained"))?;
    if !matches!(
        run.status,
        AgentRunStatus::Completed | AgentRunStatus::Applying
    ) {
        return Err(invalid("1 (run)", "confirmed completion is required"));
    }
    let digest: String = connection.query_row(
        "SELECT digest FROM agent_captures WHERE run_id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    if digest != prepared.capture_digest || digest != run.capture.digest()? {
        return Err(WorkbenchError::RecoveryRequired(
            "Creation check 1 (run): capture changed before publication.".into(),
        ));
    }
    check_predecessor(connection, &s.conversation_id, s.predecessor_id.as_deref())?;
    crate::conversations::deletion::require_live(connection, &s.conversation_id)?;
    require_no_preparing(connection, &s.conversation_id)?;
    let conversation = crate::conversations::required_conversation(connection, &s.conversation_id)?;
    if conversation.owner()? != DiscussionOwner::project(&s.project_id) {
        return Err(invalid("1 (run)", "discussion owner changed"));
    }
    if let Some(id) = &s.predecessor_id {
        if connection.execute("UPDATE creation_proposals SET status='Superseded',decided_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?1 AND status='Pending'", [id])? != 1 {
            return Err(WorkbenchError::Conflict("Creation check 7 (predecessor): predecessor is no longer Pending.".into()));
        }
    }
    insert(connection, &p)?;
    load(connection, &s.proposal_id)?;
    Ok(s.proposal_id.clone())
}

/// Inserts sealed Pending evidence with its origin columns, inside the caller's transaction.
fn insert(connection: &Connection, proposal: &CreationProposal) -> Result<(), WorkbenchError> {
    let s = &proposal.summary;
    let publication = s.origin.publication();
    connection.execute(
        "INSERT INTO creation_proposals(id,conversation_id,project_id,origin,run_id,person_id,
            agent_provider,agent_model,share_session,share_operation,predecessor_id,evidence,
            status,digest_version)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'Pending',?13)",
        params![
            s.proposal_id,
            s.conversation_id,
            s.project_id,
            stored_origin(&s.origin),
            s.origin.run_id(),
            publication.map(|p| &p.person_id),
            publication.map(|p| &p.agent_provider),
            publication.map(|p| &p.agent_model),
            publication.map(|p| &p.session),
            publication.map(|p| &p.operation),
            s.predecessor_id,
            serde_json::to_string(proposal)?,
            crate::digest::DIGEST_VERSION
        ],
    )?;
    Ok(())
}

/// Announces committed evidence and both affected versions when a revision superseded one.
pub(crate) fn publish(
    state: &WriterSection<'_>,
    proposal: &CreationProposal,
) -> Result<(), WorkbenchError> {
    let s = &proposal.summary;
    for id in s
        .predecessor_id
        .iter()
        .chain(std::iter::once(&s.proposal_id))
    {
        state.publish(crate::ChangeKind::CreationProposalChanged {
            conversation_id: s.conversation_id.clone(),
            proposal_id: id.clone(),
        })?;
    }
    crate::conversations::publish_groups(
        state,
        &DiscussionOwner::project(&s.project_id),
        Some(&s.conversation_id),
    )
}

impl Workbench {
    /// Returns retained versions in publication order, including rejected and superseded evidence.
    pub fn list_creation_proposals(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<CreationProposalSummary>, WorkbenchError> {
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let mut query = reads.prepare(
            "SELECT id FROM creation_proposals WHERE conversation_id=?1 ORDER BY ordinal",
        )?;
        let ids = query
            .query_map([conversation_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| Ok(load(&reads, &id)?.summary))
            .collect()
    }

    /// Reads and verifies exact retained bytes; a destination conflict never hides the proposed files.
    pub fn read_creation_proposal(
        &self,
        id: &str,
    ) -> Result<CreationProposalDetail, WorkbenchError> {
        let proposal = load(&*self.core.reads()?, id)?;
        let mut proposed_files = Vec::new();
        for file in &proposal.files {
            let bytes = super::persistence::object(self.core.directory(), &file.digest)?;
            if bytes.len() != file.size {
                return Err(WorkbenchError::RecoveryRequired(
                    "Creation file size differs from evidence.".into(),
                ));
            }
            let source = String::from_utf8(bytes)
                .map_err(|e| WorkbenchError::InvalidEncoding(e.to_string()))?;
            let html = matches!(files::kind(&file.relative_path), DocumentKind::Markdown)
                .then(|| crate::reader::render_message(&source));
            proposed_files.push(CreationProposalFile {
                relative_path: file.relative_path.clone(),
                source,
                html,
                revision: file.digest.clone(),
            });
        }
        let (plan, diagnostic) = if proposal.summary.status == CreationProposalStatus::Pending {
            match self.preview_creation_proposal(id, None) {
                Ok(plan) => (Some(plan), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, None)
        };
        Ok(CreationProposalDetail {
            status: proposal.summary.status,
            summary: proposal.summary,
            files: proposed_files,
            plan,
            diagnostic,
        })
    }

    /// Rechecks the live project and remembers a plan bound to this proposal and selected folder.
    pub fn preview_creation_proposal(
        &self,
        id: &str,
        folder: Option<String>,
    ) -> Result<CreationPlan, WorkbenchError> {
        let proposal = {
            let reads = self.core.reads()?;
            let p = load(&reads, id)?;
            require_pending(&reads, &p)?;
            p
        };
        let project = crate::project(&self.core.catalog(), &proposal.summary.project_id)?;
        let folder = folder.as_deref().unwrap_or(&proposal.summary.folder);
        let mut prepared: PreparedCreation = crate::creation::preview(
            &project,
            &proposal.project_identity,
            &proposal.summary.root,
            folder,
        )?;
        prepared.creation_proposal_id = Some(id.into());
        let plan = prepared.plan.clone();
        let mut state = self.writer()?;
        require_pending(&state.store.connection, &load(&state.store.connection, id)?)?;
        if state.creation_previews.len() >= 64 {
            state.creation_previews.clear();
        }
        state
            .creation_previews
            .insert(plan.plan_id.clone(), prepared);
        Ok(plan)
    }

    /// Records Reject without writing any canonical source; evidence stays immutable.
    pub fn reject_creation_proposal(&self, id: &str) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let tx = state.store.connection.unchecked_transaction()?;
        let proposal = load(&tx, id)?;
        require_pending(&tx, &proposal)?;
        tx.execute("UPDATE creation_proposals SET status='Rejected',decided_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?1 AND status='Pending'", [id])?;
        tx.commit()?;
        publish(&state, &proposal)
    }
}

#[cfg(test)]
pub(crate) mod tests;
