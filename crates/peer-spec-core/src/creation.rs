//! Explicit exclusive creation, guarded by the displayed parent-state plan and a durable journal
//! (design §4.1–4.2, REQ-049.3, REQ-049.7).
//!
//! Folder inspection, staging and publication run without the writer. Every filesystem step is
//! preceded by a committed `operation_steps` intent row with its project-relative path and
//! followed by a completion row with the identity it observed: `Reserved` (with the
//! `creation_operations` row), `ParentIntent`/`ParentCreated` per absent parent,
//! `StagingIntent`/`StagingCreated` (`<root>/.peer-spec-create-<id>`), `FolderIntent`/`FolderCreated`
//! for manifest subfolders, `StageIntent`/`Staged` for each object, `Verified` after rereading,
//! `PublishIntent`/`Published` (exclusive rename), then `SettleIntent`/`Settled` with registration
//! and the originating discussion's atomic move. Manual creation is a one-README manifest.
//!
//! States: `preparing` (in flight, the only state that fences its project), `complete`,
//! `failed` (needs a decision: Discard) and `abandoned`. Classification, after a failed step and
//! at startup:
//!
//! | Observation | Outcome |
//! |---|---|
//! | the destination is the journaled staging directory (published) | register, `complete` |
//! | the stage exactly matches the verified manifest and publication was journaled, destination absent | publish, register, `complete` |
//! | the stage holds only journal-owned partial or unverified entries | remove the stage, `abandoned` |
//! | neither stage nor own destination exists | `abandoned` |
//! | anything else, or the project cannot be observed | `failed`, Discard offered |
use crate::journal::{Observation, StepKind, Steps, Writer};
use crate::platform::{self, AccessMode};
use crate::spec_path::SpecPath;
use crate::{Cancellation, CoreState, catalog, domain::*, files, storage::Store};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::Path;

const README: &str = "README.md";

/// Immutable first source history of a specification created from a project discussion.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SpecificationOrigin {
    pub creation_proposal_id: String,
    pub conversation_id: String,
    /// Who proposed the specification, as on its creation proposal; a local run serializes as
    /// the original `run_id` field.
    #[serde(flatten)]
    pub origin: crate::review::ProposalOrigin,
    pub files: Vec<(String, String)>,
}

/// Publishes an origin only after the catalog, proposal decision and move have committed.
fn publish_origin(
    state: &mut crate::WriterSection<'_>,
    record: &CreationRecord,
    specification: &str,
) -> Result<(), WorkbenchError> {
    if let (Some(proposal), Some(conversation)) =
        (&record.creation_proposal_id, &record.conversation_id)
    {
        state.publish(crate::ChangeKind::CreationProposalChanged {
            conversation_id: conversation.clone(),
            proposal_id: proposal.clone(),
        })?;
        crate::conversations::publish_move(state, conversation, &record.project_id, specification)?;
    }
    Ok(())
}

/// Sorted object references used by creation and recovery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ManifestEntry {
    pub relative_path: String,
    pub digest: String,
}

/// Shared title rule for manual and proposed specifications.
pub(crate) fn validate_title(title: &str) -> Result<(), WorkbenchError> {
    if title.trim().is_empty() || title.contains(['\n', '\r', '\0']) || title.len() > 1024 {
        return Err(WorkbenchError::InvalidInput(
            "Enter a single-line title of at most 1,024 bytes.".into(),
        ));
    }
    Ok(())
}

/// Refuses skipped paths and names that alias reserved entries on either supported host.
pub(crate) fn reserved_name(name: &str) -> bool {
    let folded = crate::spec_path::folded_name(name);
    let base = folded.split('.').next().unwrap_or(&folded);
    files::skipped(&folded)
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || ":*?\"<>|".contains(c))
        || matches!(base, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        || ((base.starts_with("com") || base.starts_with("lpt"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit())
}

/// Immutable preview inputs. An existing parent must retain identity; an absent one must stay absent.
#[derive(Clone)]
pub(crate) struct PreparedCreation {
    pub plan: CreationPlan,
    pub project_id: String,
    pub root: String,
    pub folder: String,
    pub parents: Vec<(String, Option<String>)>,
    pub creation_proposal_id: Option<String>,
}

/// Inspects the destination's parents through the project root with identity `expected`.
/// File-system work only; the caller holds no lock.
pub(crate) fn preview(
    project: &ProjectRow,
    expected: &str,
    root: &str,
    folder: &str,
) -> Result<PreparedCreation, WorkbenchError> {
    if !project.roots.iter().any(|r| r == root) {
        return Err(WorkbenchError::InvalidInput(
            "Choose a configured discovery folder.".into(),
        ));
    }
    let folder_path = SpecPath::parse(folder)?;
    if folder_path.depth() != 1 || folder_path.as_str() != folder || reserved_name(folder) {
        return Err(WorkbenchError::InvalidInput(
            "Use one new folder name, without path separators or reserved names.".into(),
        ));
    }
    let root_path = SpecPath::parse(root)?;
    let mut current = files::open_root(Path::new(&project.path), Some(expected))?;
    let mut parents = Vec::new();
    let mut relative: Option<SpecPath> = None;
    let mut missing = false;
    for name in root_path.names() {
        let path = match &relative {
            None => SpecPath::name(name)?,
            Some(parent) => parent.join(name)?,
        };
        relative = Some(path.clone());
        if missing {
            parents.push((path.into_string(), None));
            continue;
        }
        match files::open_child(&current, name, true) {
            Ok(child) => {
                parents.push((path.into_string(), Some(files::identity(&child)?)));
                current = child
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing = true;
                parents.push((path.into_string(), None))
            }
            Err(error) => return Err(error.into()),
        }
    }
    if !missing {
        match files::open_child(&current, folder, false) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(WorkbenchError::Conflict(format!(
                    "The folder {root}/{folder} already exists or is a link. Choose a new folder name."
                )));
            }
        }
    }
    let destination = files::os_path(Path::new(&project.path), &root_path.join_path(&folder_path));
    let parents_to_create = parents
        .iter()
        .filter(|(_, identity)| identity.is_none())
        .map(|(path, _)| {
            files::path_string(&files::os_path(
                Path::new(&project.path),
                &SpecPath::parse(path)?,
            ))
        })
        .collect::<Result<_, _>>()?;
    Ok(PreparedCreation {
        plan: CreationPlan {
            plan_id: uuid::Uuid::new_v4().to_string(),
            destination: files::path_string(&destination)?,
            parents_to_create,
        },
        project_id: project.id.clone(),
        root: root.into(),
        folder: folder.into(),
        parents,
        creation_proposal_id: None,
    })
}

fn mkdir(parent: &File, name: &str) -> Result<(), WorkbenchError> {
    platform::create_child_directory(parent, name.as_ref(), AccessMode::SHARED_DIRECTORY)?;
    platform::sync_directory(parent)?;
    Ok(())
}

/// The plan of one `creation_operations` row. Paths are project-relative; its state and
/// diagnostic are read and written by the settling statements themselves.
#[derive(Clone, Debug)]
pub(crate) struct CreationRecord {
    pub id: String,
    pub project_id: String,
    pub target: String,
    pub stage: String,
    pub parents: Vec<(String, Option<String>)>,
    pub title: String,
    pub manifest: Vec<ManifestEntry>,
    pub creation_proposal_id: Option<String>,
    pub conversation_id: Option<String>,
}

impl CreationRecord {
    fn read(connection: &rusqlite::Connection, id: &str) -> Result<Self, WorkbenchError> {
        let row = connection
            .query_row(
                "SELECT o.id,o.project_id,o.target,o.stage,o.parents,o.title,o.manifest,o.creation_proposal_id,p.conversation_id FROM creation_operations o LEFT JOIN creation_proposals p ON p.id=o.creation_proposal_id WHERE o.id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| WorkbenchError::Unavailable("The creation is not retained.".into()))?;
        let (
            id,
            project_id,
            target,
            stage,
            parents,
            title,
            manifest,
            creation_proposal_id,
            conversation_id,
        ) = row;
        let parents = serde_json::from_str(&parents).map_err(|error| {
            WorkbenchError::RecoveryRequired(format!(
                "The creation journal's parent plan is unreadable: {error}"
            ))
        })?;
        Ok(Self {
            id,
            project_id,
            target,
            stage,
            parents,
            title,
            creation_proposal_id,
            conversation_id,
            manifest: serde_json::from_str(&manifest).map_err(|e| {
                WorkbenchError::RecoveryRequired(format!(
                    "The creation manifest is unreadable: {e}"
                ))
            })?,
        })
    }

    fn stage_name(&self) -> Result<String, WorkbenchError> {
        file_name(&self.stage)
    }
}

/// Verifies the retained operation manifest against immutable proposal evidence.
pub(crate) fn origin(
    connection: &rusqlite::Connection,
    operation: &str,
    proposal: &crate::review::creation::CreationProposal,
    specification: &str,
) -> Result<SpecificationOrigin, WorkbenchError> {
    let record = CreationRecord::read(connection, operation)?;
    let manifest = proposal
        .files
        .iter()
        .map(|f| ManifestEntry {
            relative_path: f.relative_path.clone(),
            digest: f.digest.clone(),
        })
        .collect::<Vec<_>>();
    if manifest != record.manifest
        || proposal.summary.status != crate::review::CreationProposalStatus::Created
        || proposal.summary.specification_id.as_deref() != Some(specification)
    {
        return Err(WorkbenchError::RecoveryRequired(
            "The specification origin does not match its retained proposal.".into(),
        ));
    }
    Ok(SpecificationOrigin {
        creation_proposal_id: proposal.summary.proposal_id.clone(),
        conversation_id: proposal.summary.conversation_id.clone(),
        origin: proposal.summary.origin.clone(),
        files: manifest
            .into_iter()
            .map(|f| (f.relative_path, f.digest))
            .collect(),
    })
}

fn file_name(relative: &str) -> Result<String, WorkbenchError> {
    Ok(SpecPath::parse(relative)?.file_name().to_owned())
}

/// The folder holding a journaled creation path. Stages and targets always lie in a configured
/// discovery root, so a path without a parent is a damaged journal.
fn parent_path(relative: &str) -> Result<SpecPath, WorkbenchError> {
    SpecPath::parse(relative)?.parent().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A creation path has no parent folder.".into())
    })
}

/// Creates the previewed folder. The journal row is inserted in a short writer section that
/// rechecks in-progress creations and running checkouts; folders and files are then created
/// without the writer, each journal row is its own short section, and the final registration
/// commits with the catalog publication. A failed step is classified at once, so the creation
/// never stays `preparing` (and never fences its project) after this returns.
pub(crate) fn create(
    core: &CoreState,
    project: &ProjectRow,
    prepared: &PreparedCreation,
    title: &str,
    manifest: Vec<ManifestEntry>,
) -> Result<String, WorkbenchError> {
    let title = title.trim();
    validate_title(title)?;
    require_no_creation_in_progress(&core.writer()?.store, &project.id)?;
    let expected = crate::storage::project_identity(&*core.reads()?, &project.id)?;
    let fresh = preview(project, &expected, &prepared.root, &prepared.folder)?;
    if fresh.parents != prepared.parents || fresh.plan.destination != prepared.plan.destination {
        return Err(WorkbenchError::Conflict("The destination or its parent folders changed after preview. Review a fresh creation plan.".into()));
    }
    let root_path = SpecPath::parse(&prepared.root)?;
    let operation = uuid::Uuid::new_v4().to_string();
    let origin = prepared
        .creation_proposal_id
        .as_deref()
        .map(|id| crate::review::creation::load(&*core.reads()?, id))
        .transpose()?;
    let record = CreationRecord {
        target: root_path.join(&prepared.folder)?.into_string(),
        stage: root_path
            .join(&format!(".peer-spec-create-{operation}"))?
            .into_string(),
        id: operation,
        project_id: project.id.clone(),
        parents: prepared.parents.clone(),
        title: title.into(),
        manifest,
        creation_proposal_id: prepared.creation_proposal_id.clone(),
        conversation_id: origin.as_ref().map(|p| p.summary.conversation_id.clone()),
    };
    {
        let state = core.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        // The project must still be open with the configuration this command started from.
        crate::projects::require_generation(&state.store, &project.id, project.catalog_generation)?;
        require_no_creation_in_progress(&state.store, &project.id)?;
        if state.store.project_identity(&project.id)? != expected {
            return Err(WorkbenchError::Conflict(
                "The project folder changed after preview. Review a fresh creation plan.".into(),
            ));
        }
        state
            .checkouts
            .require_unreserved(Path::new(&project.path))?;
        if let Some(id) = &record.creation_proposal_id {
            let proposal = crate::review::creation::load(&transaction, id)?;
            crate::review::creation::require_pending(&transaction, &proposal)?;
            let expected_manifest = proposal
                .files
                .iter()
                .map(|f| ManifestEntry {
                    relative_path: f.relative_path.clone(),
                    digest: f.digest.clone(),
                })
                .collect::<Vec<_>>();
            if proposal.summary.project_id != record.project_id
                || proposal.summary.root != prepared.root
                || proposal.summary.title.trim() != title
                || expected_manifest != record.manifest
            {
                return Err(WorkbenchError::Conflict(
                    "The creation no longer matches its reviewed proposal.".into(),
                ));
            }
            let reserved: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1)",
                [&proposal.summary.conversation_id],
                |r| r.get(0),
            )?;
            if reserved {
                return Err(WorkbenchError::Conflict("An agent run owns this discussion. Finish or stop it before creating the specification.".into()));
            }
        }
        transaction.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,manifest,creation_proposal_id) VALUES(?1,?2,?3,?4,'preparing',?5,?6,?7,?8)",params![record.id,record.project_id,record.target,record.stage,serde_json::to_string(&record.parents)?,record.title,serde_json::to_string(&record.manifest)?,record.creation_proposal_id])?;
        crate::journal::record(
            &transaction,
            &state.store.directory,
            &record.id,
            StepKind::Reserved,
            Some(&record.target),
            &Observation::default(),
        )?;
        transaction.commit()?;
        crate::journal::committed(&state.store.directory, &[StepKind::Reserved]);
    }
    let writer = Writer::Shared(core);
    let built = build(writer, project, &expected, &record);
    let outcome = match built {
        Ok(identity) => {
            let mut state = core.writer()?;
            match register(&state.store, project, &record, &identity) {
                Ok(id) => {
                    state.publish_catalog()?;
                    publish_origin(&mut state, &record, &id)?;
                    return Ok(id);
                }
                Err(error) => error,
            }
        }
        Err(error) => error,
    };
    settle_failure(core, project, &record, outcome)
}

/// Performs the journaled steps up to publication. Returns the published folder's identity.
fn build(
    writer: Writer<'_>,
    project: &ProjectRow,
    expected: &str,
    record: &CreationRecord,
) -> Result<String, WorkbenchError> {
    let mut parent = files::open_root(Path::new(&project.path), Some(expected))?;
    let mut recorded = Vec::new();
    for (relative, expected_identity) in &record.parents {
        let name = file_name(relative)?;
        let child = match expected_identity {
            Some(expected_identity) => {
                let child = files::open_child(&parent, &name, true)?;
                if &files::identity(&child)? != expected_identity {
                    return Err(WorkbenchError::Conflict(
                        "A parent folder changed during creation.".into(),
                    ));
                }
                child
            }
            None => {
                writer.record(
                    &record.id,
                    StepKind::ParentIntent,
                    Some(relative),
                    &Observation::default(),
                )?;
                mkdir(&parent, &name)?;
                let child = files::open_child(&parent, &name, true)?;
                writer.record(
                    &record.id,
                    StepKind::ParentCreated,
                    Some(relative),
                    &Observation::identity(files::identity(&child)?),
                )?;
                child
            }
        };
        recorded.push((relative.clone(), files::identity(&child)?));
        parent = child;
    }
    verify_parents(project, expected, &recorded)?;
    let stage_name = record.stage_name()?;
    writer.record(
        &record.id,
        StepKind::StagingIntent,
        Some(&record.stage),
        &Observation::default(),
    )?;
    mkdir(&parent, &stage_name)?;
    let stage = files::open_child(&parent, &stage_name, true)?;
    let stage_identity = files::identity(&stage)?;
    writer.record(
        &record.id,
        StepKind::StagingCreated,
        Some(&record.stage),
        &Observation::identity(stage_identity.clone()),
    )?;
    for relative in manifest_folders(record)? {
        let path = SpecPath::parse(&relative)?;
        let containing = match path.parent() {
            Some(parent) => files::open_relative(&stage, &parent, true)?,
            None => stage.try_clone()?,
        };
        let journal_path = format!("{}/{relative}", record.stage);
        writer.record(
            &record.id,
            StepKind::FolderIntent,
            Some(&journal_path),
            &Observation::default(),
        )?;
        mkdir(&containing, path.file_name())?;
        let directory = files::open_child(&containing, path.file_name(), true)?;
        writer.record(
            &record.id,
            StepKind::FolderCreated,
            Some(&journal_path),
            &Observation::identity(files::identity(&directory)?),
        )?;
    }
    let objects = writer.with_store(|store| Ok(store.directory.clone()))?;
    for entry in &record.manifest {
        let path = SpecPath::parse(&entry.relative_path)?;
        let containing = match path.parent() {
            Some(parent) => files::open_relative(&stage, &parent, true)?,
            None => stage.try_clone()?,
        };
        let bytes = crate::review::creation::object(&objects, &entry.digest)?;
        let journal_path = format!("{}/{}", record.stage, entry.relative_path);
        writer.record(
            &record.id,
            StepKind::StageIntent,
            Some(&journal_path),
            &Observation::default(),
        )?;
        let mut file = platform::create_new_child_file(
            &containing,
            path.file_name().as_ref(),
            AccessMode::SHARED_FILE,
        )?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        platform::sync_directory(&containing)?;
        let identity = files::identity(&file)?;
        // Windows requires every staged file to be closed before the directory rename.
        drop(file);
        writer.record(
            &record.id,
            StepKind::Staged,
            Some(&journal_path),
            &Observation {
                identity: Some(identity),
                digest: Some(entry.digest.clone()),
                ..Observation::default()
            },
        )?;
    }
    let steps = writer.steps(&record.id)?;
    for entry in &record.manifest {
        if !file_matches(&stage, record, entry, &steps)? {
            return Err(WorkbenchError::Conflict(
                "A staged creation file changed before verification.".into(),
            ));
        }
    }
    writer.record(
        &record.id,
        StepKind::Verified,
        Some(&record.stage),
        &Observation::identity(stage_identity.clone()),
    )?;
    verify_parents(project, expected, &recorded)?;
    publish(writer, &parent, record, &stage_identity)?;
    verify_parents(project, expected, &recorded)?;
    Ok(stage_identity)
}

/// Journals `PublishIntent`, renames the stage to the destination without replacing anything,
/// and journals `Published` with the destination identity, which must be the stage's.
fn publish(
    writer: Writer<'_>,
    parent: &File,
    record: &CreationRecord,
    stage_identity: &str,
) -> Result<(), WorkbenchError> {
    let from = record.stage_name()?;
    let folder = file_name(&record.target)?;
    writer.record(
        &record.id,
        StepKind::PublishIntent,
        Some(&record.target),
        &Observation::default(),
    )?;
    // Both single-component names use the verified parent; publication refuses replacement.
    platform::rename_no_replace(parent, from.as_ref(), parent, folder.as_ref()).map_err(
        |error| {
            WorkbenchError::Conflict(format!("The exclusive destination move failed: {error}."))
        },
    )?;
    platform::sync_directory(parent)?;
    let destination = files::open_child(parent, &folder, true)?;
    let identity = files::identity(&destination)?;
    writer.record(
        &record.id,
        StepKind::Published,
        Some(&record.target),
        &Observation::identity(identity.clone()),
    )?;
    if identity != stage_identity {
        return Err(WorkbenchError::Conflict(
            "The new folder changed before registration.".into(),
        ));
    }
    Ok(())
}

fn initial_readme(title: &str) -> Vec<u8> {
    let escaped: String = title
        .chars()
        .flat_map(|c| {
            if "\\`*_{}[]<>()#+-.!|".contains(c) {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect();
    format!("# {escaped}\n").into_bytes()
}

/// Installs the manual creation's escaped README before the common journal starts.
pub(crate) fn readme_manifest(
    core: &CoreState,
    title: &str,
) -> Result<Vec<ManifestEntry>, WorkbenchError> {
    validate_title(title.trim())?;
    let bytes = initial_readme(title.trim());
    let digest = files::digest(&bytes);
    core.objects().install(&digest, &bytes)?;
    Ok(vec![ManifestEntry {
        relative_path: README.into(),
        digest,
    }])
}

/// Validates retained paths and returns their directories in parent-first order.
fn manifest_folders(record: &CreationRecord) -> Result<Vec<String>, WorkbenchError> {
    let mut paths = std::collections::BTreeSet::new();
    let mut folders = std::collections::BTreeSet::new();
    if record.manifest.is_empty() || record.manifest.len() > 2000 {
        return Err(WorkbenchError::RecoveryRequired(
            "The creation manifest has an invalid file count.".into(),
        ));
    }
    for entry in &record.manifest {
        let path = SpecPath::parse(&entry.relative_path)?;
        if path.as_str() != entry.relative_path
            || path.depth() > 20
            || path.names().any(reserved_name)
            || !paths.insert(crate::spec_path::folded_name(path.as_str()))
        {
            return Err(WorkbenchError::RecoveryRequired(
                "The creation manifest has an invalid or duplicate path.".into(),
            ));
        }
        let mut parent = path.parent();
        while let Some(path) = parent {
            folders.insert(path.as_str().to_owned());
            parent = path.parent();
        }
    }
    if folders
        .iter()
        .any(|f| paths.contains(&crate::spec_path::folded_name(f)))
    {
        return Err(WorkbenchError::RecoveryRequired(
            "The creation manifest has a file/folder clash.".into(),
        ));
    }
    let mut folders = folders.into_iter().collect::<Vec<_>>();
    folders.sort_by_key(|f| (f.split('/').count(), f.clone()));
    Ok(folders)
}

/// Reopens every recorded parent through the project root with identity `expected`.
fn verify_parents(
    project: &ProjectRow,
    expected: &str,
    parents: &[(String, String)],
) -> Result<(), WorkbenchError> {
    let root = files::open_root(Path::new(&project.path), Some(expected))?;
    for (relative, expected) in parents {
        let current = files::open_relative(&root, &SpecPath::parse(relative)?, true)?;
        let expected = files::identity::RecordedIdentity::require_stable(expected)?.to_string();
        if files::identity(&current)? != expected {
            return Err(WorkbenchError::Conflict(
                "A creation parent moved or changed; the recorded files are retained for inspection."
                    .into(),
            ));
        }
    }
    Ok(())
}

/// Registers the published folder and completes the journal in one transaction: catalog row,
/// manual title, `SettleIntent`/`Settled` and state `complete`. No filesystem work occurs here.
fn register(
    store: &Store,
    project: &ProjectRow,
    record: &CreationRecord,
    identity: &str,
) -> Result<String, WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let target = SpecPath::parse(&record.target)?;
    let path = files::os_path(Path::new(&project.path), &target);
    let id = catalog::register_spec(store, &path, identity, Some(&project.id), target.as_str())?;
    store.connection.execute(
        "UPDATE specifications SET title=?1,title_is_manual=1 WHERE id=?2",
        params![record.title, id],
    )?;
    if let (Some(proposal), Some(conversation)) =
        (&record.creation_proposal_id, &record.conversation_id)
    {
        let evidence = crate::review::creation::load(&transaction, proposal)?;
        let expected_manifest = evidence
            .files
            .iter()
            .map(|f| ManifestEntry {
                relative_path: f.relative_path.clone(),
                digest: f.digest.clone(),
            })
            .collect::<Vec<_>>();
        if evidence.summary.conversation_id != *conversation
            || evidence.summary.project_id != record.project_id
            || expected_manifest != record.manifest
            || evidence.summary.title.trim() != record.title
            || parent_path(&record.target)?.as_str() != evidence.summary.root
        {
            return Err(WorkbenchError::RecoveryRequired(
                "The creation origin does not match its discussion.".into(),
            ));
        }
        crate::conversations::move_to_specification(
            &transaction,
            conversation,
            &record.project_id,
            &id,
        )?;
        if transaction.execute("UPDATE creation_proposals SET status='Created',specification_id=?2,decided_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?1 AND status='Pending'", params![proposal,id])? != 1 {
            return Err(WorkbenchError::RecoveryRequired("The creation proposal is no longer Pending; the published folder is retained.".into()));
        }
    } else if record.creation_proposal_id.is_some() || record.conversation_id.is_some() {
        return Err(WorkbenchError::RecoveryRequired(
            "The creation origin is incomplete.".into(),
        ));
    }
    for kind in [StepKind::SettleIntent, StepKind::Settled] {
        crate::journal::record(
            &transaction,
            &store.directory,
            &record.id,
            kind,
            Some(&record.target),
            &Observation::outcome("Complete"),
        )?;
    }
    store.connection.execute(
        "UPDATE creation_operations SET state='complete',diagnostic=NULL,specification_id=?2 WHERE id=?1",
        params![record.id,id],
    )?;
    transaction.commit()?;
    crate::journal::committed(
        &store.directory,
        &[StepKind::SettleIntent, StepKind::Settled],
    );
    Ok(id)
}

/// Only a creation in progress fences its project (new creation, project removal, checkout and
/// worktree deletion). A failed or abandoned creation never blocks (REQ-049.3).
pub(crate) fn require_no_creation_in_progress(
    store: &Store,
    project_id: &str,
) -> Result<(), WorkbenchError> {
    let pending: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM creation_operations WHERE project_id=? AND state='preparing')",
        [project_id],
        |r| r.get(0),
    )?;
    if pending {
        return Err(WorkbenchError::RecoveryRequired(
            "A specification is being created in this project. Try again after it finishes.".into(),
        ));
    }
    Ok(())
}

/// How classification settled a creation.
enum Settled {
    Registered(String),
    Abandoned(String),
    Failed(String),
}

/// Disk facts used to settle a bounded manifest tree.
enum Observed {
    Published(String),
    ReadyToPublish(String),
    RemovableStage,
    Nothing,
    Blocked(String),
}

fn file_matches(
    stage: &File,
    record: &CreationRecord,
    entry: &ManifestEntry,
    steps: &Steps,
) -> Result<bool, WorkbenchError> {
    let file = files::read_verified_file_with_cancellation(
        stage,
        &SpecPath::parse(&entry.relative_path)?,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    let path = format!("{}/{}", record.stage, entry.relative_path);
    Ok(steps.last(StepKind::Staged, Some(&path)).is_some_and(|s| {
        s.observed.identity.as_deref() == Some(file.identity.as_str())
            && s.observed.digest.as_deref() == Some(entry.digest.as_str())
    }) && files::digest(&file.bytes) == entry.digest)
}

/// Observes only expected directories, rejecting unknown or replaced entries.
fn inspect_tree(
    stage: &File,
    record: &CreationRecord,
    steps: &Steps,
) -> Result<bool, WorkbenchError> {
    let folders = manifest_folders(record)?;
    let mut complete = true;
    let mut pending = vec![String::new()];
    let (mut file_count, mut folder_count) = (0, 0);
    while let Some(relative) = pending.pop() {
        let directory = if relative.is_empty() {
            stage.try_clone()?
        } else {
            files::open_relative(stage, &SpecPath::parse(&relative)?, true)?
        };
        for name in files::names_with_cancellation(&directory, &Cancellation::new())? {
            if platform::is_os_metadata(&name) {
                continue;
            }
            let child = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            let journal_path = format!("{}/{}", record.stage, child);
            let entry = record.manifest.iter().find(|f| f.relative_path == child);
            let directory = folders.contains(&child);
            if !directory && entry.is_none() {
                return Err(WorkbenchError::RecoveryRequired(
                    "The stage contains an unjournaled entry; it is retained.".into(),
                ));
            }
            let (intent, done) = if directory {
                (StepKind::FolderIntent, StepKind::FolderCreated)
            } else {
                (StepKind::StageIntent, StepKind::Staged)
            };
            if !steps.has(intent, Some(&journal_path)) {
                return Err(WorkbenchError::RecoveryRequired(
                    "A stage entry has no journaled intent; it is retained.".into(),
                ));
            }
            let file = files::open_relative(stage, &SpecPath::parse(&child)?, directory)?;
            let identity = files::identity(&file)?;
            if let Some(done) = steps.last(done, Some(&journal_path)) {
                if done.observed.identity.as_deref() != Some(identity.as_str()) {
                    return Err(WorkbenchError::RecoveryRequired(
                        "A stage entry was replaced; it is retained.".into(),
                    ));
                }
            } else {
                complete = false;
            }
            drop(file);
            if directory {
                folder_count += 1;
                pending.push(child);
            } else if let Some(entry) = entry {
                file_count += 1;
                complete &= file_matches(stage, record, entry, steps)?;
            }
        }
    }
    Ok(complete && file_count == record.manifest.len() && folder_count == folders.len())
}

/// Publication is recognized by identity, never by timing or a rename intent alone.
fn observe(record: &CreationRecord, steps: &Steps, root: Result<File, WorkbenchError>) -> Observed {
    let observe = || -> Result<Observed, WorkbenchError> {
        let root = root?;
        let staged = steps
            .last(StepKind::StagingCreated, None)
            .and_then(|s| s.observed.identity.as_deref());
        match files::open_relative(&root, &SpecPath::parse(&record.target)?, true) {
            Ok(target) => {
                let identity = files::identity(&target)?;
                return Ok(if staged == Some(identity.as_str()) {
                    Observed::Published(identity)
                } else {
                    Observed::Blocked(
                        "The destination has another identity; its files are retained.".into(),
                    )
                });
            }
            Err(WorkbenchError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
        let stage = match files::open_relative(&root, &SpecPath::parse(&record.stage)?, true) {
            Ok(stage) => stage,
            Err(WorkbenchError::NotFound(_)) => return Ok(Observed::Nothing),
            Err(error) => return Err(error),
        };
        let identity = files::identity(&stage)?;
        if staged.is_some_and(|s| s != identity)
            || (staged.is_none() && !steps.has(StepKind::StagingIntent, Some(&record.stage)))
        {
            return Ok(Observed::Blocked(
                "The private stage was replaced or has no intent; it is retained.".into(),
            ));
        }
        let complete = inspect_tree(&stage, record, steps)?;
        // Legacy manual README journals predate Verified. Recovery rereads their complete bytes;
        // proposal creations always require Verified before publication.
        let legacy = record.creation_proposal_id.is_none()
            && record.manifest.len() == 1
            && record.manifest[0].relative_path == README;
        if complete
            && staged.is_some()
            && (steps.has(StepKind::Verified, Some(&record.stage)) || legacy)
            && steps.has(StepKind::PublishIntent, Some(&record.target))
        {
            Ok(Observed::ReadyToPublish(identity))
        } else {
            Ok(Observed::RemovableStage)
        }
    };
    match observe() {
        Ok(observed) => observed,
        Err(error) => Observed::Blocked(format!("The creation cannot be safely observed: {error}")),
    }
}

/// Registers published content and its origin atomically, or removes owned partial staging.
fn classify(
    writer: Writer<'_>,
    project: &ProjectRow,
    record: &CreationRecord,
) -> Result<Settled, WorkbenchError> {
    let steps = writer.steps(&record.id)?;
    let expected = writer.with_store(|s| s.project_identity(&project.id))?;
    let open = || files::open_root(Path::new(&project.path), Some(&expected));
    match observe(record, &steps, open()) {
        Observed::Published(identity) => Ok(Settled::Registered(
            writer.with_store(|s| register(s, project, record, &identity))?,
        )),
        Observed::ReadyToPublish(identity) => {
            let root = open()?;
            let parent = files::open_relative(&root, &parent_path(&record.stage)?, true)?;
            match publish(writer, &parent, record, &identity) {
                Ok(()) => Ok(Settled::Registered(
                    writer.with_store(|s| register(s, project, record, &identity))?,
                )),
                Err(e) => fail(writer, &record.id, format!("Publishing failed: {e}")),
            }
        }
        Observed::RemovableStage => match remove_owned_stage(open()?, record, &steps) {
            Ok(()) => abandon(
                writer,
                &record.id,
                &UNSETTLED,
                "The interrupted creation was cleaned up; nothing was published.".into(),
            ),
            Err(e) => fail(writer, &record.id, format!("Stage cleanup failed: {e}")),
        },
        Observed::Nothing => abandon(
            writer,
            &record.id,
            &UNSETTLED,
            "The interrupted creation left no folder; nothing was published.".into(),
        ),
        Observed::Blocked(diagnostic) => fail(writer, &record.id, diagnostic),
    }
}

/// Rechecks journaled ancestor identities before cleanup touches a descendant.
fn owned_parent(
    stage: &File,
    record: &CreationRecord,
    steps: &Steps,
    path: &SpecPath,
) -> Result<Option<File>, WorkbenchError> {
    let mut current = stage.try_clone()?;
    if let Some(parent) = path.parent() {
        let mut relative = String::new();
        for name in parent.names() {
            relative = if relative.is_empty() {
                name.into()
            } else {
                format!("{relative}/{name}")
            };
            let journal_path = format!("{}/{}", record.stage, relative);
            if !steps.has(StepKind::FolderIntent, Some(&journal_path)) {
                return Ok(None);
            }
            let next = match files::open_child(&current, name, true) {
                Ok(next) => next,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            if let Some(done) = steps.last(StepKind::FolderCreated, Some(&journal_path)) {
                if done.observed.identity.as_deref() != Some(files::identity(&next)?.as_str()) {
                    return Ok(None);
                }
            }
            current = next;
        }
    }
    Ok(Some(current))
}

/// Deletes only journal-owned entries; unknown/replaced files and nonempty folders remain.
fn remove_owned_stage(
    root: File,
    record: &CreationRecord,
    steps: &Steps,
) -> Result<(), WorkbenchError> {
    let parent = files::open_relative(&root, &parent_path(&record.stage)?, true)?;
    let stage = match files::open_child(&parent, &record.stage_name()?, true) {
        Ok(stage) => stage,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if let Some(done) = steps.last(StepKind::StagingCreated, Some(&record.stage)) {
        if done.observed.identity.as_deref() != Some(files::identity(&stage)?.as_str()) {
            return Ok(());
        }
    } else if !steps.has(StepKind::StagingIntent, Some(&record.stage)) {
        return Ok(());
    }
    let mut entries = record
        .manifest
        .iter()
        .map(|f| (f.relative_path.clone(), false))
        .collect::<Vec<_>>();
    entries.extend(
        manifest_folders(record)?
            .into_iter()
            .rev()
            .map(|f| (f, true)),
    );
    for (relative, directory) in entries {
        let path = SpecPath::parse(&relative)?;
        let journal_path = format!("{}/{}", record.stage, relative);
        let (intent, done) = if directory {
            (StepKind::FolderIntent, StepKind::FolderCreated)
        } else {
            (StepKind::StageIntent, StepKind::Staged)
        };
        if !steps.has(intent, Some(&journal_path)) {
            continue;
        }
        let Some(parent) = owned_parent(&stage, record, steps, &path)? else {
            continue;
        };
        let file = match files::open_child(&parent, path.file_name(), directory) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => continue,
        };
        if let Some(done) = steps.last(done, Some(&journal_path)) {
            if done.observed.identity.as_deref() != Some(files::identity(&file)?.as_str()) {
                continue;
            }
        }
        if directory {
            remove_metadata(&file)?;
            if !files::names_with_cancellation(&file, &Cancellation::new())?.is_empty() {
                continue;
            }
        }
        drop(file);
        files::remove_entry(&parent, path.file_name(), directory)?;
        platform::sync_directory(&parent)?;
    }
    remove_metadata(&stage)?;
    if files::names_with_cancellation(&stage, &Cancellation::new())?.is_empty() {
        drop(stage);
        files::remove_entry(&parent, &record.stage_name()?, true)?;
        platform::sync_directory(&parent)?;
    }
    Ok(())
}
fn remove_metadata(directory: &File) -> Result<(), WorkbenchError> {
    for name in files::names_with_cancellation(directory, &Cancellation::new())? {
        if platform::is_os_metadata(&name) {
            files::remove_entry(directory, &name, false)?;
        }
    }
    platform::sync_directory(directory)?;
    Ok(())
}

/// The states a settlement may leave: an interrupted or in-flight creation, or a failed one.
const UNSETTLED: [&str; 2] = ["preparing", "failed"];

/// Records `abandoned` with its settle rows, provided the creation is still in one of `from`.
fn abandon(
    writer: Writer<'_>,
    operation_id: &str,
    from: &[&str],
    diagnostic: String,
) -> Result<Settled, WorkbenchError> {
    writer.with_store(|store| {
        let transaction = rusqlite::Transaction::new_unchecked(
            &store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let state: String = transaction.query_row(
            "SELECT state FROM creation_operations WHERE id=?1",
            [operation_id],
            |r| r.get(0),
        )?;
        if !from.contains(&state.as_str()) {
            return Err(WorkbenchError::Conflict(
                "This creation no longer needs a decision.".into(),
            ));
        }
        for kind in [StepKind::SettleIntent, StepKind::Settled] {
            crate::journal::record(
                &transaction,
                &store.directory,
                operation_id,
                kind,
                None,
                &Observation::outcome("Abandoned"),
            )?;
        }
        transaction.execute(
            "UPDATE creation_operations SET state='abandoned',diagnostic=?2 WHERE id=?1",
            params![operation_id, diagnostic],
        )?;
        transaction.commit()?;
        crate::journal::committed(
            &store.directory,
            &[StepKind::SettleIntent, StepKind::Settled],
        );
        Ok(())
    })?;
    Ok(Settled::Abandoned(diagnostic))
}

/// Records `failed` with its diagnostic; Discard is then offered.
fn fail(
    writer: Writer<'_>,
    operation_id: &str,
    diagnostic: String,
) -> Result<Settled, WorkbenchError> {
    writer.with_store(|store| {
        store.connection.execute(
            "UPDATE creation_operations SET state='failed',diagnostic=?2 WHERE id=?1",
            params![operation_id, diagnostic],
        )?;
        Ok(())
    })?;
    Ok(Settled::Failed(diagnostic))
}

/// Classifies a creation whose live step failed with `error`. Returns the new specification when
/// classification could still register it; otherwise the primary error with the outcome appended.
fn settle_failure(
    core: &CoreState,
    project: &ProjectRow,
    record: &CreationRecord,
    error: WorkbenchError,
) -> Result<String, WorkbenchError> {
    let writer = Writer::Shared(core);
    match classify(writer, project, record) {
        Ok(Settled::Registered(id)) => {
            let mut state = core.writer()?;
            state.publish_catalog()?;
            publish_origin(&mut state, record, &id)?;
            Ok(id)
        }
        Ok(Settled::Abandoned(diagnostic)) => Err(error.with_diagnostic(&diagnostic)),
        Ok(Settled::Failed(diagnostic)) => {
            core.writer()?.publish_catalog()?;
            Err(error.with_diagnostic(&format!(
                "{diagnostic} The creation can be discarded; it does not block other work."
            )))
        }
        Err(settlement) => {
            // Never leave the project fenced: record the failure, keeping the primary error.
            let recorded = fail(writer, &record.id, format!("{error} ({settlement})"));
            Err(error.with_diagnostic(&match recorded {
                Ok(_) => format!("Its outcome could not be classified: {settlement}."),
                Err(record) => format!(
                    "Its outcome could not be classified ({settlement}) or recorded ({record}); it is classified again on restart."
                ),
            }))
        }
    }
}

/// A creation startup recovery could not settle or even mark failed.
pub(crate) struct UnrecordedCreation {
    pub project_id: String,
    pub operation_id: String,
    pub diagnostic: String,
}

/// Startup recovery of every unsettled creation of `project`, each independently (design §4.3).
/// `preparing` creations were interrupted; `failed` ones are observed again and may now settle.
pub(crate) fn recover(
    store: &Store,
    project: &ProjectRow,
) -> Result<Vec<UnrecordedCreation>, WorkbenchError> {
    let ids = store
        .connection
        .prepare("SELECT id FROM creation_operations WHERE project_id=?1 AND state IN ('preparing','failed') ORDER BY rowid")?
        .query_map([&project.id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let writer = Writer::Held(store);
    let mut unrecorded = Vec::new();
    for id in ids {
        let result = CreationRecord::read(&store.connection, &id)
            .and_then(|record| classify(writer, project, &record));
        if let Err(error) = result {
            let marked = store.connection.execute(
                "UPDATE creation_operations SET state='failed',diagnostic=?2 WHERE id=?1",
                params![
                    id,
                    format!("Recovery could not classify this creation: {error}")
                ],
            );
            if let Err(mark) = marked {
                unrecorded.push(UnrecordedCreation {
                    project_id: project.id.clone(),
                    operation_id: id,
                    diagnostic: format!("{error} The failure could not be recorded: {mark}."),
                });
            }
        }
    }
    Ok(unrecorded)
}

/// Discards a failed creation (REQ-049.3): only journal-owned manifest entries are removed;
/// anything else is kept as found. The creation
/// is then `abandoned`. A creation in progress or already settled is refused.
pub(crate) fn discard(
    core: &CoreState,
    operation_id: &str,
    interrupted: bool,
) -> Result<(), WorkbenchError> {
    // A `preparing` creation is in flight unless startup could not record it (`interrupted`).
    let from: &[&str] = if interrupted { &UNSETTLED } else { &["failed"] };
    let writer = Writer::Shared(core);
    let (state, read) = {
        let reads = core.reads()?;
        let state: String = reads
            .query_row(
                "SELECT state FROM creation_operations WHERE id=?1",
                [operation_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| WorkbenchError::Unavailable("The creation is not retained.".into()))?;
        let read = CreationRecord::read(&reads, operation_id).and_then(|record| {
            let (path, identity): (String, String) = reads.query_row(
                "SELECT path,identity FROM projects WHERE id=?1",
                [&record.project_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok((record, path, identity))
        });
        (state, read)
    };
    if !from.contains(&state.as_str()) {
        return Err(WorkbenchError::Conflict(
            "Only a failed creation can be discarded.".into(),
        ));
    }
    let (record, project_path, expected) = match read {
        Ok(read) => read,
        // A journal that cannot be read is released without touching any file.
        Err(error) => {
            abandon(
                writer,
                operation_id,
                from,
                format!(
                    "Discarded by the user; its journal was unreadable ({error}) and every file was kept as found."
                ),
            )?;
            return Ok(());
        }
    };
    let steps = writer.steps(&record.id)?;
    let open = || files::open_root(Path::new(&project_path), Some(&expected));
    let removal = open()
        .and_then(|root| remove_owned_stage(root, &record, &steps))
        .err()
        .map(|error| format!(" The private stage was kept: {error}."));
    let diagnostic = format!(
        "Discarded by the user; any files that remain were kept as found.{}",
        removal.unwrap_or_default()
    );
    abandon(writer, operation_id, from, diagnostic)?;
    Ok(())
}

/// One failed creation, for the recovery blocker list.
pub(crate) struct CreationBlocker {
    pub project_id: String,
    pub operation_id: String,
    pub destination: String,
    pub diagnostic: String,
}

/// Failed creations of opened projects.
pub(crate) fn blockers(
    connection: &rusqlite::Connection,
) -> Result<Vec<CreationBlocker>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT c.project_id,c.id,c.target,c.diagnostic FROM creation_operations c JOIN projects p ON p.id=c.project_id
         WHERE c.state='failed' AND p.opened=1 ORDER BY c.rowid",
    )?;
    let rows = query
        .query_map([], |r| {
            Ok(CreationBlocker {
                project_id: r.get(0)?,
                operation_id: r.get(1)?,
                destination: r.get(2)?,
                diagnostic: r
                    .get::<_, Option<String>>(3)?
                    .unwrap_or_else(|| "The creation needs a decision.".into()),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod proposal_tests;
#[cfg(test)]
mod tests;
