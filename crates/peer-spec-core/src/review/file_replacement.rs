//! One existing file replaced through the filesystem-step journal, without a proposal: the
//! writing half of a person's own change (SPEC-024 design §22, ADR-008).
//!
//! The steps are acceptance's for one `Modified` file (see `source_changes`): the caller journals
//! `Reserved` with its reservation, then [`FileReplacement::apply`] journals
//! `StagingIntent`/`StagingCreated`, `StageIntent`/`Staged` and either `SwapIntent`/`Swapped`
//! (atomic exchange) or `OriginalMoveIntent`/`OriginalMoved` and `InstallIntent`/`Installed`
//! (move-aside, Windows), staging in `.peer-spec/<operation>/`. The caller journals `Verified`,
//! and [`FileReplacement::remove_staging`] journals `SettleIntent`/`Settled` around removing the
//! staging folder. Revert adds `RevertIntent`/`Reverted`. The only objects a replacement names
//! are the file's before and after bytes.
//!
//! The plan is serialized into the owner's operation record (`own_change_operations.journal`);
//! the steps themselves are the append-only `operation_steps` rows of the operation.
//!
//! Dependency direction: uses `source_changes`' per-file steps and `staging`; used by
//! `crate::own_changes` only.
use super::source_changes::{self, ExchangeState};
use super::{staging, types::*};
use crate::journal::{Observation, StepKind, Steps, Writer as Journal};
use crate::platform::{self, SourceReplacement};
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;

/// The planned replacement of one existing text file: the exchange (its path, parent folder
/// identity and private stage name), the file as it was read (identity and digest) and the digest
/// of the bytes that replace it.
///
/// Invariant: `exchange.kind` is `Modified` and `exchange.stage_name` and
/// `exchange.parent_identity` are set.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct FileReplacement {
    exchange: Exchange,
    before: SourceEntry,
    after_digest: String,
}

/// Where an interrupted or failed replacement stands, from its steps and the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReplacementState {
    /// The file was not changed (or was put back): it can be released without a decision.
    Unchanged,
    /// The new bytes are installed and verify; the staging folder still holds the original.
    Installed,
    /// The new bytes are installed and verify, and the staging folder was removed after settling
    /// `Applied`: only recording the settlement remains. The original is no longer kept, so the
    /// change cannot be reverted.
    Settled,
    /// Move-aside only: the original was moved into the staging folder and the new bytes were not
    /// installed, so the file's name holds nothing.
    MovedAside,
    /// The files cannot be classified (the staging folder is gone or changed, or the file was
    /// edited after it was written); only Abandon applies.
    Unobservable(String),
}

impl FileReplacement {
    /// Plans replacing `relative`, read as `current`, with the bytes of `after_digest`. The file
    /// must be an ordinary single-link file; its parent folder's identity is recorded.
    pub(crate) fn plan(
        root: &File,
        operation_id: &str,
        relative: &SpecPath,
        current: &files::VerifiedFile,
        after_digest: String,
    ) -> Result<Self, WorkbenchError> {
        let (parent, name) = source_changes::parent(root, relative.as_str())?;
        let source = files::open_child(&parent, &name, false)?;
        if platform::link_count(&source)? != 1 {
            return Err(WorkbenchError::Conflict(
                "A hard-linked file cannot be changed in the app.".into(),
            ));
        }
        Ok(Self {
            exchange: Exchange {
                relative_path: relative.as_str().to_owned(),
                kind: EntryKind::Modified,
                parent_identity: Some(files::identity(&parent)?),
                stage_name: Some(format!(".peer-spec-apply-{operation_id}-0")),
            },
            before: SourceEntry {
                relative_path: relative.as_str().to_owned(),
                digest: files::digest(&current.bytes),
                identity: current.identity.clone(),
                size: current.bytes.len(),
            },
            after_digest,
        })
    }

    pub(crate) fn relative_path(&self) -> &str {
        &self.exchange.relative_path
    }

    pub(crate) fn before_digest(&self) -> &str {
        &self.before.digest
    }

    pub(crate) fn after_digest(&self) -> &str {
        &self.after_digest
    }

    /// Journals the file's `Reserved` row inside the caller's open transaction, which also takes
    /// the reservation.
    pub(crate) fn record_reserved(
        &self,
        connection: &rusqlite::Connection,
        directory: &std::path::Path,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        crate::journal::record(
            connection,
            directory,
            operation_id,
            StepKind::Reserved,
            Some(&self.exchange.relative_path),
            &Observation {
                identity: Some(self.before.identity.clone()),
                digest: Some(self.before.digest.clone()),
                ..Observation::default()
            },
        )
    }

    /// Journals `Verified` with the after digest, as its own committed row.
    pub(crate) fn record_verified(
        &self,
        journal: Journal<'_>,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        journal.record(
            operation_id,
            StepKind::Verified,
            Some(&self.exchange.relative_path),
            &Observation {
                digest: Some(self.after_digest.clone()),
                ..Observation::default()
            },
        )
    }

    /// Stages `after_bytes` (whose digest is the plan's) and installs them, journaling each step.
    /// Fails, with nothing installed, when the file is no longer the one read for the plan.
    pub(crate) fn apply(
        &self,
        journal: Journal<'_>,
        root: &File,
        operation_id: &str,
        after_bytes: &[u8],
    ) -> Result<(), WorkbenchError> {
        if files::digest(after_bytes) != self.after_digest {
            return Err(WorkbenchError::RecoveryRequired(
                "The bytes to write differ from the planned change.".into(),
            ));
        }
        let staging = staging::create(journal, root, operation_id)?;
        let (parent, name) = self.checked_parent(root)?;
        let mode = platform::access_mode(&files::open_child(&parent, &name, false)?.metadata()?);
        let stage_name = self.exchange.stage()?;
        let path = Some(self.exchange.relative_path.as_str());
        journal.record(
            operation_id,
            StepKind::StageIntent,
            path,
            &Observation {
                stage_name: Some(stage_name.to_owned()),
                ..Observation::default()
            },
        )?;
        // The exclusive create refuses collisions with the private name.
        let mut stage = platform::create_new_child_file(&staging, stage_name.as_ref(), mode)?;
        stage.write_all(after_bytes)?;
        platform::set_file_access_mode(&stage, mode)?;
        stage.sync_all()?;
        platform::sync_directory(&staging)?;
        journal.record(
            operation_id,
            StepKind::Staged,
            path,
            &Observation {
                identity: Some(files::identity(&stage)?),
                digest: Some(self.after_digest.clone()),
                ..Observation::default()
            },
        )?;
        let steps = journal.steps(operation_id)?;
        let staged = source_changes::staged_identity(&steps, &self.exchange)?;
        source_changes::require_file(&parent, &name, &self.before.identity, &self.before.digest)
            .map_err(|_| {
                WorkbenchError::Conflict(format!(
                    "{} changed while it was being written; nothing was changed.",
                    self.exchange.relative_path
                ))
            })?;
        self.install_from_stage(journal, operation_id, &parent, &name, &staging, false)?;
        source_changes::require_file(&parent, &name, &staged, &self.after_digest)
    }

    /// Classifies the replacement from its steps and the files. A replacement that never started
    /// changing the file is `Unchanged` without opening anything.
    pub(crate) fn classify(
        &self,
        journal: Journal<'_>,
        root: Result<File, WorkbenchError>,
        operation_id: &str,
    ) -> ReplacementState {
        let steps = match journal.steps(operation_id) {
            Ok(steps) => steps,
            Err(error) => {
                return ReplacementState::Unobservable(format!(
                    "Its journal cannot be read: {error}"
                ));
            }
        };
        if !source_changes::replacement_attempted(&steps, &self.exchange) {
            return ReplacementState::Unchanged;
        }
        let root = match root {
            Ok(root) => root,
            Err(error) => {
                return ReplacementState::Unobservable(format!(
                    "The specification folder cannot be observed: {error}"
                ));
            }
        };
        match self.observe(&root, operation_id, &steps) {
            Ok(state) => state,
            Err(error) => ReplacementState::Unobservable(format!(
                "{} cannot be classified: {error}",
                self.exchange.relative_path
            )),
        }
    }

    fn observe(
        &self,
        root: &File,
        operation_id: &str,
        steps: &Steps,
    ) -> Result<ReplacementState, WorkbenchError> {
        let Some(staging) = staging::find_directory(root, operation_id, steps)? else {
            return self.observe_settled(root, operation_id, steps);
        };
        Ok(
            match source_changes::replacement_state(&staging, &self.exchange, steps)? {
                ExchangeState::NotExchanged => ReplacementState::Unchanged,
                ExchangeState::MovedAside => ReplacementState::MovedAside,
                ExchangeState::Exchanged => match self.verify(root, &staging, steps) {
                    Ok(()) => ReplacementState::Installed,
                    Err(error) => ReplacementState::Unobservable(format!(
                        "{} changed after it was written ({error}).",
                        self.exchange.relative_path
                    )),
                },
            },
        )
    }

    /// Without its staging folder, a replacement is classified only when the folder was removed
    /// after settling (`SettleIntent`): by the file holding the after bytes it installed (applied,
    /// `Settled`) or the before bytes (failed or reverted, `Unchanged`).
    fn observe_settled(
        &self,
        root: &File,
        operation_id: &str,
        steps: &Steps,
    ) -> Result<ReplacementState, WorkbenchError> {
        let outcome = steps
            .last(StepKind::SettleIntent, None)
            .and_then(|step| step.observed.outcome.as_deref());
        let (parent, name) = self.checked_parent(root)?;
        match outcome {
            Some(APPLIED) => {
                let staged = source_changes::staged_identity(steps, &self.exchange)?;
                source_changes::require_file(&parent, &name, &staged, &self.after_digest)?;
                Ok(ReplacementState::Settled)
            }
            Some(FAILED | REVERTED) => {
                source_changes::require_file(
                    &parent,
                    &name,
                    &self.before.identity,
                    &self.before.digest,
                )?;
                Ok(ReplacementState::Unchanged)
            }
            _ => Ok(ReplacementState::Unobservable(format!(
                "The private staging directory {} was removed.",
                staging::relative_path(operation_id)
            ))),
        }
    }

    /// Recovery's Complete: installs the new bytes if they are not installed yet, then verifies.
    /// Refused, with nothing changed, when the file changed since it was read or its name was
    /// taken again after the original moved aside.
    pub(crate) fn complete(
        &self,
        journal: Journal<'_>,
        root: &File,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        let steps = journal.steps(operation_id)?;
        let staging = staging::directory(root, operation_id, &steps)?;
        let state = source_changes::replacement_state(&staging, &self.exchange, &steps)?;
        let (parent, name) = self.checked_parent(root)?;
        if state != ExchangeState::Exchanged {
            let staged = source_changes::staged_identity(&steps, &self.exchange)?;
            source_changes::require_file(
                &staging,
                self.exchange.stage()?,
                &staged,
                &self.after_digest,
            )?;
            if state == ExchangeState::MovedAside {
                source_changes::require_absent_except(&parent, &name, None).map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} was created again after its original was moved aside. Choose Abandon (keep files).",
                        self.exchange.relative_path
                    ))
                })?;
                source_changes::require_file(
                    &staging,
                    &source_changes::original_slot(&steps, &self.exchange)?,
                    &self.before.identity,
                    &self.before.digest,
                )?;
            } else {
                source_changes::require_file(
                    &parent,
                    &name,
                    &self.before.identity,
                    &self.before.digest,
                )
                .map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} changed since. Choose Revert or Abandon.",
                        self.exchange.relative_path
                    ))
                })?;
            }
            self.install_from_stage(
                journal,
                operation_id,
                &parent,
                &name,
                &staging,
                state == ExchangeState::MovedAside,
            )?;
        }
        let steps = journal.steps(operation_id)?;
        self.verify(root, &staging, &steps)
    }

    /// Recovery's Revert: puts the original back if the new bytes (or the move aside) changed the
    /// file. Refused, with nothing changed, when the file was edited after it was written or its
    /// name was taken again after the original moved aside.
    pub(crate) fn revert(
        &self,
        journal: Journal<'_>,
        root: &File,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        let steps = journal.steps(operation_id)?;
        let staging = staging::directory(root, operation_id, &steps)?;
        let state = source_changes::replacement_state(&staging, &self.exchange, &steps)?;
        let (parent, name) = self.checked_parent(root)?;
        match state {
            ExchangeState::NotExchanged => {}
            ExchangeState::Exchanged => {
                let staged = source_changes::staged_identity(&steps, &self.exchange)?;
                source_changes::require_file(&parent, &name, &staged, &self.after_digest).map_err(
                    |_| {
                        WorkbenchError::Conflict(format!(
                            "{} was edited after it was written. Choose Complete or Abandon.",
                            self.exchange.relative_path
                        ))
                    },
                )?;
                match platform::SOURCE_REPLACEMENT {
                    SourceReplacement::Exchange => source_changes::swap(
                        journal,
                        operation_id,
                        &self.exchange,
                        &parent,
                        &name,
                        &staging,
                        StepKind::RevertIntent,
                    )?,
                    SourceReplacement::MoveAsideThenInstall => source_changes::restore_original(
                        journal,
                        operation_id,
                        &self.exchange,
                        &parent,
                        &name,
                        &staging,
                        Some(source_changes::original_slot(&steps, &self.exchange)?.as_str()),
                        true,
                    )?,
                }
            }
            ExchangeState::MovedAside => {
                source_changes::require_absent_except(&parent, &name, None).map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} was created again after its original was moved aside. Choose Abandon (keep files).",
                        self.exchange.relative_path
                    ))
                })?;
                source_changes::restore_original(
                    journal,
                    operation_id,
                    &self.exchange,
                    &parent,
                    &name,
                    &staging,
                    Some(source_changes::original_slot(&steps, &self.exchange)?.as_str()),
                    false,
                )?;
            }
        }
        source_changes::require_file(&parent, &name, &self.before.identity, &self.before.digest)
    }

    /// Journals `SettleIntent` and `Settled` with the outcome `Abandoned` inside the caller's open
    /// transaction, which also releases the reservation: every file, including the staging folder,
    /// is kept as found.
    pub(crate) fn record_abandoned(
        connection: &rusqlite::Connection,
        directory: &std::path::Path,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        let path = staging::relative_path(operation_id);
        for kind in [StepKind::SettleIntent, StepKind::Settled] {
            crate::journal::record(
                connection,
                directory,
                operation_id,
                kind,
                Some(&path),
                &Observation::outcome("Abandoned"),
            )?;
        }
        Ok(())
    }

    /// Journals `SettleIntent` with `outcome`, removes the private staging folder (only entries
    /// this replacement journaled that hold its before or after bytes) and journals `Settled`.
    /// Any other entry is kept and the removal fails as a conflict.
    pub(crate) fn remove_staging(
        &self,
        journal: Journal<'_>,
        root: &File,
        operation_id: &str,
        outcome: Outcome,
    ) -> Result<(), WorkbenchError> {
        let path = staging::relative_path(operation_id);
        journal.record(
            operation_id,
            StepKind::SettleIntent,
            Some(&path),
            &Observation::outcome(outcome.name()),
        )?;
        let steps = journal.steps(operation_id)?;
        if let Some(staging) = staging::find_directory(root, operation_id, &steps)? {
            self.reclaim(root, &staging, &steps, operation_id)?;
        }
        journal.record(
            operation_id,
            StepKind::Settled,
            Some(&path),
            &Observation::outcome(outcome.name()),
        )
    }

    fn reclaim(
        &self,
        root: &File,
        staging: &File,
        steps: &Steps,
        operation_id: &str,
    ) -> Result<(), WorkbenchError> {
        let journaled: Vec<String> = [
            self.exchange.stage_name.clone(),
            steps
                .last(
                    StepKind::OriginalMoveIntent,
                    Some(&self.exchange.relative_path),
                )
                .and_then(|step| step.observed.original_name.clone()),
        ]
        .into_iter()
        .flatten()
        .collect();
        for name in files::names_with_cancellation(staging, &Cancellation::new())? {
            if !journaled.contains(&name) {
                return Err(WorkbenchError::Conflict(format!(
                    "The private staging directory contains an unexpected entry \"{name}\"; it is retained."
                )));
            }
            let file = files::open_child(staging, &name, false)?;
            if !file.metadata()?.is_file() || platform::link_count(&file)? != 1 {
                return Err(WorkbenchError::Conflict(format!(
                    "Staging entry \"{name}\" is not a private ordinary file; it is retained."
                )));
            }
            let held = files::read_verified_file_with_cancellation(
                staging,
                &SpecPath::name(&name)?,
                files::ASSET_LIMIT,
                &Cancellation::new(),
            )?;
            let digest = files::digest(&held.bytes);
            if digest != self.before.digest && digest != self.after_digest {
                return Err(WorkbenchError::Conflict(format!(
                    "Staging entry \"{name}\" holds bytes this change did not write or displace; it is retained."
                )));
            }
            files::remove_entry(staging, &name, false)?;
        }
        platform::sync_directory(staging)?;
        let container = files::open_child(root, staging::CONTAINER, true)?;
        files::remove_entry(&container, operation_id, true)?;
        platform::sync_directory(&container)?;
        Ok(())
    }

    /// The parent folder and name of the file, checked against the folder read for the plan.
    fn checked_parent(&self, root: &File) -> Result<(File, String), WorkbenchError> {
        let (parent, name) = source_changes::parent(root, &self.exchange.relative_path)?;
        if Some(files::identity(&parent)?) != self.exchange.parent_identity {
            return Err(WorkbenchError::Conflict(format!(
                "The folder of {} was replaced.",
                self.exchange.relative_path
            )));
        }
        Ok((parent, name))
    }

    /// Installs the staged file at the file's name: an exchange, or the move aside (skipped when
    /// `moved_aside`, it already happened) and the install. The original stays in the staging
    /// folder until it is removed.
    fn install_from_stage(
        &self,
        journal: Journal<'_>,
        operation_id: &str,
        parent: &File,
        name: &str,
        staging: &File,
        moved_aside: bool,
    ) -> Result<(), WorkbenchError> {
        match platform::SOURCE_REPLACEMENT {
            SourceReplacement::Exchange => source_changes::swap(
                journal,
                operation_id,
                &self.exchange,
                parent,
                name,
                staging,
                StepKind::SwapIntent,
            ),
            SourceReplacement::MoveAsideThenInstall => {
                if !moved_aside {
                    source_changes::move_original(
                        journal,
                        operation_id,
                        &self.exchange,
                        parent,
                        name,
                        staging,
                        &staging::original_name(0),
                    )?;
                }
                source_changes::install(
                    journal,
                    operation_id,
                    &self.exchange,
                    parent,
                    name,
                    staging,
                )
            }
        }
    }

    /// The installed file holds the staged file with the after bytes, and the original entry in
    /// the staging folder the original with the before bytes.
    fn verify(&self, root: &File, staging: &File, steps: &Steps) -> Result<(), WorkbenchError> {
        let (parent, name) = self.checked_parent(root)?;
        let staged = source_changes::staged_identity(steps, &self.exchange)?;
        source_changes::require_file(&parent, &name, &staged, &self.after_digest)?;
        source_changes::require_file(
            staging,
            &source_changes::original_entry(&self.exchange, steps)?,
            &self.before.identity,
            &self.before.digest,
        )
    }
}

const APPLIED: &str = "Applied";
const FAILED: &str = "Failed";
const REVERTED: &str = "Reverted";

/// How a replacement settled, as journaled on its `SettleIntent` and `Settled` rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The new bytes are installed.
    Applied,
    /// Nothing was changed.
    Failed,
    /// The original was put back.
    Reverted,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Applied => APPLIED,
            Self::Failed => FAILED,
            Self::Reverted => REVERTED,
        }
    }
}
