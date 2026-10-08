//! Explicit exclusive creation, guarded by the displayed parent-state plan and a durable journal
//! (design §4.1–4.2, REQ-049.3, REQ-049.7).
//!
//! Folder inspection, staging and publication run without the writer. Every filesystem step is
//! preceded by a committed `operation_steps` intent row with its project-relative path and
//! followed by a completion row with the identity it observed: `Reserved` (with the
//! `creation_operations` row), `ParentIntent`/`ParentCreated` per absent parent,
//! `StagingIntent`/`StagingCreated` (`<root>/.peer-spec-create-<id>`), `StageIntent`/`Staged`
//! (its `README.md`), `PublishIntent`/`Published` (exclusive rename to the destination), then
//! `SettleIntent`/`Settled` with the catalog registration.
//!
//! States: `preparing` (in flight, the only state that fences its project), `complete`,
//! `failed` (needs a decision: Discard) and `abandoned`. Classification, after a failed step and
//! at startup:
//!
//! | Observation | Outcome |
//! |---|---|
//! | the destination is the journaled staging directory (published) | register, `complete` |
//! | the stage holds only the expected README (OS metadata ignored) and publication was journaled, destination absent | publish, register, `complete` |
//! | the stage holds only an unpublished, partial or unexpected-for-publication README | remove the stage, `abandoned` |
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

/// Sorted object references used by creation and recovery.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
}

impl CreationRecord {
    fn read(connection: &rusqlite::Connection, id: &str) -> Result<Self, WorkbenchError> {
        let row = connection
            .query_row(
                "SELECT id,project_id,target,stage,parents,title,manifest FROM creation_operations WHERE id=?1",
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
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| WorkbenchError::Unavailable("The creation is not retained.".into()))?;
        let (id, project_id, target, stage, parents, title, manifest) = row;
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
    let record = CreationRecord {
        target: root_path.join(&prepared.folder)?.into_string(),
        stage: root_path
            .join(&format!(".peer-spec-create-{operation}"))?
            .into_string(),
        id: operation,
        project_id: project.id.clone(),
        parents: prepared.parents.clone(),
        title: title.into(),
        manifest: vec![ManifestEntry {
            relative_path: README.into(),
            digest: files::digest(&initial_readme(title)),
        }],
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
        transaction.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,manifest) VALUES(?1,?2,?3,?4,'preparing',?5,?6,?7)",params![record.id,record.project_id,record.target,record.stage,serde_json::to_string(&record.parents)?,record.title,serde_json::to_string(&record.manifest)?])?;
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
    let readme_path = format!("{}/{README}", record.stage);
    writer.record(
        &record.id,
        StepKind::StageIntent,
        Some(&readme_path),
        &Observation::default(),
    )?;
    // Exclusively creates a fixed ordinary filename in the owned staging directory.
    let mut file =
        platform::create_new_child_file(&stage, README.as_ref(), AccessMode::SHARED_FILE)?;
    file.write_all(&initial_readme(&record.title))?;
    file.sync_all()?;
    platform::sync_directory(&stage)?;
    writer.record(
        &record.id,
        StepKind::Staged,
        Some(&readme_path),
        &Observation {
            identity: Some(files::identity(&file)?),
            digest: Some(record.manifest[0].digest.clone()),
            ..Observation::default()
        },
    )?;
    // Close the README before the stage moves: Windows refuses to rename a directory while a
    // file inside it is open.
    drop(file);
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
        "UPDATE creation_operations SET state='complete',diagnostic=NULL WHERE id=?1",
        [&record.id],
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

/// What an observation of the destination and stage found.
enum Observed {
    /// The destination is the journaled stage folder.
    Published(String),
    /// The stage holds only the expected README and publication was journaled.
    ReadyToPublish {
        identity: String,
        metadata_names: Vec<String>,
    },
    /// The stage is app-owned and holds only an unpublishable README (or nothing).
    RemovableStage {
        has_readme: bool,
        metadata_names: Vec<String>,
    },
    /// Neither the stage nor an own destination exists.
    Nothing,
    Blocked(String),
}

/// Observes a creation from its journal and the project folder. Never writes.
fn observe(record: &CreationRecord, steps: &Steps, root: Result<File, WorkbenchError>) -> Observed {
    let root = match root {
        Ok(root) => root,
        Err(error) => {
            return Observed::Blocked(format!("The project folder cannot be observed: {error}"));
        }
    };
    let staged = steps
        .last(StepKind::StagingCreated, None)
        .and_then(|step| step.observed.identity.clone());
    let target = match SpecPath::parse(&record.target)
        .and_then(|target| files::open_relative(&root, &target, true))
    {
        Ok(target) => Some(target),
        Err(WorkbenchError::NotFound(_)) => None,
        Err(error) => {
            return Observed::Blocked(format!("The destination cannot be observed: {error}"));
        }
    };
    if let (Some(target), Some(staged)) = (&target, &staged) {
        match files::identity(target) {
            Ok(identity) if &identity == staged => return Observed::Published(identity),
            Ok(_) => {}
            Err(error) => {
                return Observed::Blocked(format!("The destination cannot be observed: {error}"));
            }
        }
    }
    let stage = match SpecPath::parse(&record.stage)
        .and_then(|stage| files::open_relative(&root, &stage, true))
    {
        Ok(stage) => stage,
        Err(WorkbenchError::NotFound(_)) => return Observed::Nothing,
        Err(error) => {
            return Observed::Blocked(format!("The private stage cannot be observed: {error}"));
        }
    };
    match (&staged, files::identity(&stage)) {
        (Some(staged), Ok(identity)) if &identity != staged => {
            return Observed::Blocked(
                "The private stage folder was replaced; its contents are retained.".into(),
            );
        }
        (None, Ok(_)) if !steps.has(StepKind::StagingIntent, None) => {
            return Observed::Blocked("A stage folder exists without its journaled intent.".into());
        }
        (_, Err(error)) => {
            return Observed::Blocked(format!("The private stage cannot be observed: {error}"));
        }
        _ => {}
    }
    let names = match files::names_with_cancellation(&stage, &Cancellation::new()) {
        Ok(names) => names,
        Err(error) => {
            return Observed::Blocked(format!("The private stage cannot be read: {error}"));
        }
    };
    let metadata_names = names
        .iter()
        .filter(|name| platform::is_os_metadata(name))
        .cloned()
        .collect();
    let has_readme = names.iter().any(|name| name == README);
    if names
        .iter()
        .any(|name| name != README && !platform::is_os_metadata(name))
    {
        return Observed::Blocked(
            "The private stage folder contains files the creation did not write; they are retained."
                .into(),
        );
    }
    let complete_readme = has_readme && readme_matches(&stage, record, steps);
    if let (true, Some(identity), None) = (
        complete_readme && steps.has(StepKind::PublishIntent, None),
        staged,
        &target,
    ) {
        return Observed::ReadyToPublish {
            identity,
            metadata_names,
        };
    }
    Observed::RemovableStage {
        has_readme,
        metadata_names,
    }
}

/// The stage README is the creation's own complete file: its journaled identity (when recorded)
/// and the expected digest.
fn readme_matches(stage: &File, record: &CreationRecord, steps: &Steps) -> bool {
    let Ok(current) = SpecPath::name(README).and_then(|readme| {
        files::read_verified_file_with_cancellation(
            stage,
            &readme,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )
    }) else {
        return false;
    };
    let recorded = steps
        .last(StepKind::Staged, None)
        .and_then(|step| step.observed.identity.as_deref());
    record.manifest.first().is_some_and(|entry| {
        entry.relative_path == README && files::digest(&current.bytes) == entry.digest
    }) && recorded.is_none_or(|identity| identity == current.identity)
}

/// Settles one creation from its observation: registers a published folder, publishes a ready
/// stage, removes an app-owned stage, or records `failed` with a diagnostic.
fn classify(
    writer: Writer<'_>,
    project: &ProjectRow,
    record: &CreationRecord,
) -> Result<Settled, WorkbenchError> {
    let steps = writer.steps(&record.id)?;
    let expected = writer.with_store(|store| store.project_identity(&project.id))?;
    let open = || files::open_root(Path::new(&project.path), Some(&expected));
    let settled = match observe(record, &steps, open()) {
        Observed::Published(identity) => {
            let id = writer.with_store(|store| register(store, project, record, &identity))?;
            Settled::Registered(id)
        }
        Observed::ReadyToPublish { identity, .. } => {
            let root = open()?;
            let parent = files::open_relative(&root, &parent_path(&record.stage)?, true)?;
            match publish(writer, &parent, record, &identity) {
                Ok(()) => {
                    let id =
                        writer.with_store(|store| register(store, project, record, &identity))?;
                    Settled::Registered(id)
                }
                Err(error) => fail(
                    writer,
                    &record.id,
                    format!("Publishing the new folder failed: {error}"),
                )?,
            }
        }
        Observed::RemovableStage {
            has_readme,
            metadata_names,
        } => match remove_stage(open()?, record, has_readme, &metadata_names) {
            Ok(()) => abandon(
                writer,
                &record.id,
                &UNSETTLED,
                "The interrupted creation was cleaned up; nothing was published.".into(),
            )?,
            Err(error) => fail(
                writer,
                &record.id,
                format!("The private stage could not be removed: {error}"),
            )?,
        },
        Observed::Nothing => abandon(
            writer,
            &record.id,
            &UNSETTLED,
            "The interrupted creation left no folder; nothing was published.".into(),
        )?,
        Observed::Blocked(diagnostic) => fail(writer, &record.id, diagnostic)?,
    };
    Ok(settled)
}

/// Removes the app-owned stage: its README and observed OS metadata, then the empty folder.
fn remove_stage(
    root: File,
    record: &CreationRecord,
    has_readme: bool,
    metadata_names: &[String],
) -> Result<(), WorkbenchError> {
    let parent = files::open_relative(&root, &parent_path(&record.stage)?, true)?;
    let stage = files::open_child(&parent, &record.stage_name()?, true)?;
    if has_readme {
        files::remove_entry(&stage, README, false)?;
    }
    for name in metadata_names {
        files::remove_entry(&stage, name, false)?;
    }
    platform::sync_directory(&stage)?;
    files::remove_entry(&parent, &record.stage_name()?, true)?;
    platform::sync_directory(&parent)?;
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
            core.writer()?.publish_catalog()?;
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

/// Discards a failed creation (REQ-049.3): its private stage is removed when it still holds only
/// the creation's own README (and Finder metadata); anything else is kept as found. The creation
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
    let contents = match observe(&record, &steps, open()) {
        Observed::RemovableStage {
            has_readme,
            metadata_names,
        } => Some((has_readme, metadata_names)),
        Observed::ReadyToPublish { metadata_names, .. } => Some((true, metadata_names)),
        Observed::Published(_) | Observed::Nothing | Observed::Blocked(_) => None,
    };
    let removal = contents.and_then(|(has_readme, metadata_names)| {
        open()
            .and_then(|root| remove_stage(root, &record, has_readme, &metadata_names))
            .err()
            .map(|error| format!(" The private stage was kept: {error}."))
    });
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
mod tests;
