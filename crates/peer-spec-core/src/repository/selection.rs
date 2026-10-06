//! Durable per-project sidebar selections. Relative paths select presentation only; verified
//! folder identities still own discussions and source authority, including after a branch merge.
use crate::spec_path::SpecPath;
use crate::{Workbench, WorkbenchError, project, storage};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::Read, path::Path};

const FILENAME: &str = "project-specifications.json";
const FILE_LIMIT: u64 = 1024 * 1024;

/// An explicit subset for one registered project; no record means all discovered specifications.
/// An empty subset intentionally shows no specifications. Missing selected paths stay retained.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectSpecificationSelection {
    pub project_id: String,
    pub relative_paths: Vec<String>,
}

impl Workbench {
    /// Reads core-owned sidebar selections without affecting source, catalog membership or history.
    ///
    /// The file is replaced atomically by [`Self::save_project_specification_selection`], so this
    /// read needs no writer section and runs on the interactive lane.
    pub fn project_specification_selections(
        &self,
    ) -> Result<Vec<ProjectSpecificationSelection>, WorkbenchError> {
        Ok(read(self.core.directory())?
            .into_iter()
            .map(
                |(project_id, relative_paths)| ProjectSpecificationSelection {
                    project_id,
                    relative_paths,
                },
            )
            .collect())
    }

    /// None restores all specifications; Some(empty) explicitly hides all. Path choices survive
    /// branch changes; a newly recreated source folder still receives its own verified identity.
    pub fn save_project_specification_selection(
        &self,
        project_id: &str,
        relative_paths: Option<Vec<String>>,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        project(&state.catalog(), project_id)?;
        if let Some(paths) = &relative_paths {
            validate(project_id, paths)?;
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut selections = read(&state.store.directory)?;
        if let Some(paths) = relative_paths {
            selections.insert(project_id.into(), paths);
        } else {
            selections.remove(project_id);
        }
        let bytes = serde_json::to_vec_pretty(&selections)?;
        if bytes.len() as u64 > FILE_LIMIT {
            return Err(WorkbenchError::Limit(
                "Specification selections exceeded 1 MiB.".into(),
            ));
        }
        // Written inside the open transaction, so no settings notice is published: a notice may
        // be appended only once the transaction committed. This file has never had a notice.
        storage::write_personal_settings(&state.store.directory, FILENAME, &bytes)?;
        transaction.commit()?;
        Ok(())
    }
}

fn read(directory: &Path) -> Result<BTreeMap<String, Vec<String>>, WorkbenchError> {
    let file = match std::fs::File::open(directory.join(FILENAME)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "Specification selections exceeded 1 MiB.".into(),
        ));
    }
    let selections: BTreeMap<String, Vec<String>> = serde_json::from_slice(&bytes)?;
    if selections.len() > 100 {
        return Err(WorkbenchError::Limit("Too many project selections.".into()));
    }
    for (id, paths) in &selections {
        validate(id, paths)?;
    }
    Ok(selections)
}

pub(super) fn validate(id: &str, paths: &[String]) -> Result<(), WorkbenchError> {
    crate::conversations::valid_id(id)?;
    if paths.len() > 10_000 {
        return Err(WorkbenchError::Limit(
            "Too many selected specifications.".into(),
        ));
    }
    let mut unique = std::collections::HashSet::new();
    for path in paths {
        if path.len() > 4096 || SpecPath::parse(path).is_err() || !unique.insert(path) {
            return Err(WorkbenchError::InvalidInput(
                "Select unique project-relative specification paths.".into(),
            ));
        }
    }
    Ok(())
}
