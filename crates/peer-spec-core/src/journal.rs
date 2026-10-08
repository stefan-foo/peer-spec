//! Append-only filesystem-step journal shared by proposal application and specification creation
//! (design §4.1, REQ-049.7).
//!
//! Before each filesystem step an operation commits an *intent* row naming the step and the path
//! it will create or change; after the step it commits a *completion* row with the identity (and
//! digest) it observed. Rows are never updated or deleted (enforced by triggers), so recovery can
//! classify every crash point from the rows plus an observation of the named paths.
//!
//! Paths are relative: to the specification root for proposal application and to the project
//! root for creation. An intent row is committed in its own short writer statement (autocommit,
//! `synchronous=FULL`) unless the caller records it inside the transaction that also commits the
//! matching decision (reservation, settlement).
//!
//! Test builds expose process-global fault points ([`faults`]) at every recorded step, so a test
//! can simulate a crash before or after any row and assert that the point fired (T-03).
//!
//! Dependency direction: leaf module over SQLite; used by `review` and `creation`.
use crate::{CoreState, WorkbenchError, storage::Store};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const SCHEMA: &str = "
CREATE TABLE operation_steps (
    operation_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK(sequence>0),
    kind TEXT NOT NULL,
    relative_path TEXT,
    observed TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(operation_id,sequence)
);
CREATE TRIGGER operation_steps_no_update BEFORE UPDATE ON operation_steps
BEGIN SELECT RAISE(ABORT,'Operation steps are append-only.'); END;
CREATE TRIGGER operation_steps_no_delete BEFORE DELETE ON operation_steps
BEGIN SELECT RAISE(ABORT,'Operation steps are append-only.'); END;";

/// The step names of design §4.1. Intents precede a filesystem step; completions follow it.
///
/// Proposal application uses `Reserved`, `StagingIntent`/`StagingCreated`, `StageIntent`/`Staged`,
/// `SwapIntent`/`Swapped`, `Verified` and `SettleIntent`/`Settled`; its Revert action adds
/// `RevertIntent`/`Reverted`. Where the platform has no atomic exchange (Windows, SPEC-008
/// design §4.5), each file's swap pair is replaced by `OriginalMoveIntent`/`OriginalMoved` (the
/// target moves to its original slot) and `InstallIntent`/`Installed` (the stage moves to the
/// target); these four names are additive persisted values. Creation uses `Reserved`, `ParentIntent`/`ParentCreated`, the staging
/// and stage pairs, `FolderIntent`/`FolderCreated` for manifest directories, `Verified`,
/// `PublishIntent`/`Published` and `SettleIntent`/`Settled`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum StepKind {
    Reserved,
    ParentIntent,
    ParentCreated,
    StagingIntent,
    StagingCreated,
    FolderIntent,
    FolderCreated,
    StageIntent,
    Staged,
    SwapIntent,
    Swapped,
    OriginalMoveIntent,
    OriginalMoved,
    InstallIntent,
    Installed,
    RevertIntent,
    Reverted,
    Verified,
    PublishIntent,
    Published,
    SettleIntent,
    Settled,
}

impl StepKind {
    const ALL: [Self; 22] = [
        Self::Reserved,
        Self::ParentIntent,
        Self::ParentCreated,
        Self::StagingIntent,
        Self::StagingCreated,
        Self::FolderIntent,
        Self::FolderCreated,
        Self::StageIntent,
        Self::Staged,
        Self::SwapIntent,
        Self::Swapped,
        Self::OriginalMoveIntent,
        Self::OriginalMoved,
        Self::InstallIntent,
        Self::Installed,
        Self::RevertIntent,
        Self::Reverted,
        Self::Verified,
        Self::PublishIntent,
        Self::Published,
        Self::SettleIntent,
        Self::Settled,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Reserved => "Reserved",
            Self::ParentIntent => "ParentIntent",
            Self::ParentCreated => "ParentCreated",
            Self::StagingIntent => "StagingIntent",
            Self::StagingCreated => "StagingCreated",
            Self::FolderIntent => "FolderIntent",
            Self::FolderCreated => "FolderCreated",
            Self::StageIntent => "StageIntent",
            Self::Staged => "Staged",
            Self::SwapIntent => "SwapIntent",
            Self::Swapped => "Swapped",
            Self::OriginalMoveIntent => "OriginalMoveIntent",
            Self::OriginalMoved => "OriginalMoved",
            Self::InstallIntent => "InstallIntent",
            Self::Installed => "Installed",
            Self::RevertIntent => "RevertIntent",
            Self::Reverted => "Reverted",
            Self::Verified => "Verified",
            Self::PublishIntent => "PublishIntent",
            Self::Published => "Published",
            Self::SettleIntent => "SettleIntent",
            Self::Settled => "Settled",
        }
    }

    fn parse(name: &str) -> Result<Self, WorkbenchError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired(format!(
                    "An operation journal names an unknown step \"{name}\"."
                ))
            })
    }
}

/// What a row records besides its kind and path. Every field is optional; each step documents
/// which fields it sets. Absent fields are omitted from the stored JSON.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Observation {
    /// Identity of the entry the step created or observed (`files::identity`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// Content digest of the bytes written or observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// For `Swapped`/`Reverted`: identity of the entry that the exchange moved into staging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displaced_identity: Option<String>,
    /// For `StageIntent`: the private stage entry name inside the staging directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_name: Option<String>,
    /// For `OriginalMoveIntent`: the original slot's entry name inside the staging directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    /// For `SettleIntent`/`Settled`: the outcome name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

impl Observation {
    pub(crate) fn identity(identity: impl Into<String>) -> Self {
        Self {
            identity: Some(identity.into()),
            ..Self::default()
        }
    }

    pub(crate) fn outcome(outcome: &str) -> Self {
        Self {
            outcome: Some(outcome.into()),
            ..Self::default()
        }
    }
}

/// One stored row, in sequence order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub sequence: i64,
    pub kind: StepKind,
    pub relative_path: Option<String>,
    pub observed: Observation,
}

/// How an operation reaches the store for its journal rows and decisions.
///
/// Startup recovery runs before the core is shared and owns the store (`Held`). Live operations
/// and resolve actions never hold the writer across file work: each step enters the shared writer
/// for one short section (`Shared`); the operation's durable reservation fences its folder in
/// between.
#[derive(Clone, Copy)]
pub(crate) enum Writer<'a> {
    Held(&'a Store),
    Shared(&'a CoreState),
}

impl Writer<'_> {
    /// Runs one short database step with the store.
    pub(crate) fn with_store<T>(
        self,
        step: impl FnOnce(&Store) -> Result<T, WorkbenchError>,
    ) -> Result<T, WorkbenchError> {
        match self {
            Self::Held(store) => step(store),
            Self::Shared(core) => step(&core.writer()?.store),
        }
    }

    /// Commits one row in its own statement; see [`record`].
    pub(crate) fn record(
        self,
        operation_id: &str,
        kind: StepKind,
        relative_path: Option<&str>,
        observed: &Observation,
    ) -> Result<(), WorkbenchError> {
        self.with_store(|store| {
            record(
                &store.connection,
                &store.directory,
                operation_id,
                kind,
                relative_path,
                observed,
            )
        })
    }

    pub(crate) fn steps(self, operation_id: &str) -> Result<Steps, WorkbenchError> {
        self.with_store(|store| Steps::read(&store.connection, operation_id))
    }
}

/// Fault-point phases around one recorded row (test builds only act on them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Before the row is written: for a completion row, after its filesystem step.
    BeforeRecord,
    /// After the row is durable: for an intent row, before its filesystem step.
    AfterRecord,
}

/// Appends one row for `operation_id` on `connection`, inside the caller's transaction when one
/// is open, otherwise as its own committed statement. `directory` is the data directory, which
/// scopes test fault points to one workbench.
pub(crate) fn record(
    connection: &Connection,
    directory: &Path,
    operation_id: &str,
    kind: StepKind,
    relative_path: Option<&str>,
    observed: &Observation,
) -> Result<(), WorkbenchError> {
    reach(directory, kind, Phase::BeforeRecord);
    connection.execute(
        "INSERT INTO operation_steps(operation_id,sequence,kind,relative_path,observed)
         SELECT ?1,COALESCE(MAX(sequence),0)+1,?2,?3,?4 FROM operation_steps WHERE operation_id=?1",
        params![
            operation_id,
            kind.name(),
            relative_path,
            serde_json::to_string(observed)?
        ],
    )?;
    if connection.is_autocommit() {
        reach(directory, kind, Phase::AfterRecord);
    }
    Ok(())
}

/// Signals that a transaction which recorded `kinds` committed; the after-record fault points of
/// rows written inside a transaction fire here.
pub(crate) fn committed(directory: &Path, kinds: &[StepKind]) {
    for kind in kinds {
        reach(directory, *kind, Phase::AfterRecord);
    }
}

/// Every row of `operation_id`, in sequence order.
pub(crate) fn steps(
    connection: &Connection,
    operation_id: &str,
) -> Result<Vec<Step>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT sequence,kind,relative_path,observed FROM operation_steps WHERE operation_id=?1 ORDER BY sequence",
    )?;
    let rows = query
        .query_map([operation_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(sequence, kind, relative_path, observed)| {
            Ok(Step {
                sequence,
                kind: StepKind::parse(&kind)?,
                relative_path,
                observed: serde_json::from_str(&observed)?,
            })
        })
        .collect()
}

/// The steps of one operation, with lookups used by recovery classification.
pub(crate) struct Steps(pub Vec<Step>);

impl Steps {
    pub(crate) fn read(
        connection: &Connection,
        operation_id: &str,
    ) -> Result<Self, WorkbenchError> {
        Ok(Self(steps(connection, operation_id)?))
    }

    /// The last row of `kind`, optionally restricted to `relative_path`.
    pub(crate) fn last(&self, kind: StepKind, relative_path: Option<&str>) -> Option<&Step> {
        self.0.iter().rev().find(|step| {
            step.kind == kind
                && relative_path.is_none_or(|path| step.relative_path.as_deref() == Some(path))
        })
    }

    pub(crate) fn has(&self, kind: StepKind, relative_path: Option<&str>) -> bool {
        self.last(kind, relative_path).is_some()
    }

    /// The last row among `kinds` for `relative_path`.
    pub(crate) fn latest_of(&self, kinds: &[StepKind], relative_path: &str) -> Option<&Step> {
        self.0.iter().rev().find(|step| {
            kinds.contains(&step.kind) && step.relative_path.as_deref() == Some(relative_path)
        })
    }
}

fn reach(directory: &Path, kind: StepKind, phase: Phase) {
    #[cfg(test)]
    faults::reach(directory, kind, phase);
    #[cfg(not(test))]
    let _ = (directory, kind, phase);
}

/// Process-global crash simulation at recorded steps (test builds only).
///
/// A test arms a point for one data directory, step kind, phase and occurrence; when an operation
/// of that workbench reaches it, the point records that it fired and panics, which the test
/// catches as the crash. Restart is dropping the workbench and opening it again. Points are
/// process-global (not thread-local) because commands run on lane and worker threads.
#[cfg(test)]
pub(crate) mod faults {
    use super::{Phase, StepKind};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    type Action = Box<dyn FnOnce() + Send>;

    struct Armed {
        directory: PathBuf,
        kind: StepKind,
        phase: Phase,
        remaining: u32,
        /// Runs instead of the crash, for example a racing external edit.
        action: Option<Action>,
        fired: Arc<AtomicBool>,
    }

    static ARMED: Mutex<Vec<Armed>> = Mutex::new(Vec::new());

    /// An armed fault point; [`Self::fired`] reports whether it was reached.
    pub(crate) struct Fault {
        fired: Arc<AtomicBool>,
    }

    impl Fault {
        pub(crate) fn fired(&self) -> bool {
            self.fired.load(Ordering::SeqCst)
        }
    }

    /// Arms a crash at the `occurrence`-th (1-based) time `kind` reaches `phase` in the workbench
    /// whose data directory is `directory`.
    pub(crate) fn arm(directory: &Path, kind: StepKind, phase: Phase, occurrence: u32) -> Fault {
        push(directory, kind, phase, occurrence, None)
    }

    /// Arms `action` (instead of a crash) at the given point.
    pub(crate) fn arm_action(
        directory: &Path,
        kind: StepKind,
        phase: Phase,
        occurrence: u32,
        action: impl FnOnce() + Send + 'static,
    ) -> Fault {
        push(directory, kind, phase, occurrence, Some(Box::new(action)))
    }

    fn push(
        directory: &Path,
        kind: StepKind,
        phase: Phase,
        occurrence: u32,
        action: Option<Action>,
    ) -> Fault {
        let fired = Arc::new(AtomicBool::new(false));
        ARMED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Armed {
                directory: directory.to_owned(),
                kind,
                phase,
                remaining: occurrence.max(1),
                action,
                fired: fired.clone(),
            });
        Fault { fired }
    }

    pub(super) fn reach(directory: &Path, kind: StepKind, phase: Phase) {
        let fired = {
            let mut armed = ARMED
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let index = armed.iter().position(|point| {
                point.directory == directory && point.kind == kind && point.phase == phase
            });
            match index {
                Some(index) => {
                    armed[index].remaining -= 1;
                    if armed[index].remaining == 0 {
                        let point = armed.remove(index);
                        point.fired.store(true, Ordering::SeqCst);
                        Some(point.action)
                    } else {
                        None
                    }
                }
                None => None,
            }
        };
        // The registry lock is released before acting or unwinding so it is never poisoned.
        match fired {
            Some(Some(action)) => action(),
            Some(None) => panic!("injected crash at {} ({phase:?})", kind.name()),
            None => {}
        }
    }
}
