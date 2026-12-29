//! An extension prepares JSON in an isolated import surface. Only the project UI can confirm
//! its destination. It never passes a filesystem path or an execution permission to a viewer.

use super::Claims;
use crate::collaboration::replica;
use crate::own_changes::{self, OwnChangeKind, OwnChangeRecord};
use crate::{
    DocumentSnapshot, ProjectTrust, SpecificationRow, Workbench, WorkbenchError, creation, files,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

/// A currently active importer. Matching the complete descriptor at commit also rejects
/// a different extension build that took over the same suffix while the dialog was open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginImporter {
    pub plugin_id: String,
    pub plugin_name: String,
    pub checksum: String,
    /// Distinguishes a new install of the same archive from the one that opened the dialog.
    #[serde(default)]
    pub private_installation: Option<String>,
    pub entry: String,
    pub label: String,
    pub file: String,
    /// Only a viewer with device-private storage can receive local originals.
    pub private_state: bool,
}

/// The host owns both choices. A new folder needs a current creation preview. An existing
/// folder can change only the importer's declared root file at its displayed revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PluginImportDestination {
    New {
        root: String,
        folder: String,
        plan_id: String,
    },
    Existing {
        specification_id: String,
        revision: String,
    },
}

/// A single confirmation. The source is the complete user-reviewed result, never a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginImportRequest {
    pub project_id: String,
    pub importer: PluginImporter,
    pub destination: PluginImportDestination,
    pub source: String,
}

impl Claims {
    fn importer(&self, file: &str) -> Option<&PluginImporter> {
        self.claim(file)?
            .importer
            .as_ref()
            .filter(|entry| entry.file == file)
    }
}

impl Workbench {
    /// Menu entries only. Listing them never opens a file or runs extension code.
    pub fn plugin_importers(&self) -> Result<Vec<PluginImporter>, WorkbenchError> {
        let claims = self.core.plugin_claims()?;
        let mut entries: Vec<_> = claims
            .viewers
            .iter()
            .filter_map(|claim| claim.importer.as_ref())
            .filter(|importer| claims.importer(&importer.file) == Some(*importer))
            .cloned()
            .collect();
        entries.sort_by(|a, b| {
            a.label
                .cmp(&b.label)
                .then_with(|| a.plugin_id.cmp(&b.plugin_id))
        });
        Ok(entries)
    }

    /// Authorizes the selected import page before it receives any source. A new destination
    /// needs only the project and importer check. Do not hold the writer during a file read.
    pub fn plugin_import_source(
        &self,
        project_id: &str,
        importer: &PluginImporter,
        specification_id: Option<&str>,
    ) -> Result<Option<DocumentSnapshot>, WorkbenchError> {
        let generation = self.import_generation(importer)?;
        let source = if let Some(id) = specification_id {
            self.require_import_target(&*self.core.reads()?, project_id, Some(id), generation)?;
            let document = self.read_document(id, &importer.file)?;
            if document.specification_id != id
                || document.relative_path != importer.file
                || !document.viewer.as_ref().is_some_and(|viewer| {
                    viewer.plugin_id == importer.plugin_id
                        && viewer.checksum == importer.checksum
                        && viewer.private_installation == importer.private_installation
                })
            {
                return Err(importer_changed());
            }
            Some(document)
        } else {
            None
        };
        // Serialize disclosure with trust and registry changes, just as a write reservation does.
        let writer = self.writer()?;
        self.require_import_target(
            &writer.store.connection,
            project_id,
            specification_id,
            generation,
        )?;
        Ok(source)
    }

    /// Confirms one bounded JSON import into a trusted local project. New documents follow the
    /// exclusive creation journal. Replacements are undoable own changes, including in a host's
    /// shared specification. Guest projects and read-only checkout copies are excluded.
    pub fn import_plugin_document(
        &self,
        request: &PluginImportRequest,
    ) -> Result<SpecificationRow, WorkbenchError> {
        self.check_plugin_import(request)?.commit()
    }

    /// Inspect the claim outside the writer. An intervening registry write invalidates this
    /// decision even if the same ID is enabled again by the time the write is reserved.
    pub(super) fn check_plugin_import<'a>(
        &'a self,
        request: &'a PluginImportRequest,
    ) -> Result<CheckedImport<'a>, WorkbenchError> {
        if request.source.len() as u64 > files::TEXT_LIMIT {
            return Err(WorkbenchError::Limit(
                "The imported document exceeds 2 MiB. Import fewer files at once.".into(),
            ));
        }
        if !matches!(
            serde_json::from_str::<serde_json::Value>(&request.source),
            Ok(serde_json::Value::Object(_))
        ) {
            return Err(WorkbenchError::InvalidInput(
                "The importer must prepare a JSON object.".into(),
            ));
        }
        let checked = CheckedImport {
            app: self,
            request,
            generation: self.import_generation(&request.importer)?,
        };
        checked.require_current(&*self.core.reads()?)?;
        Ok(checked)
    }

    /// Bind the complete importer descriptor to one registry generation before any file read.
    fn import_generation(&self, importer: &PluginImporter) -> Result<u64, WorkbenchError> {
        let generation = self.core.plugin_claims_cache().lock().generation;
        if self.core.plugin_claims()?.importer(&importer.file) != Some(importer) {
            return Err(importer_changed());
        }
        Ok(generation)
    }

    /// Both source disclosure and write admission use the caller's connection and leaf cache lock.
    fn require_import_target(
        &self,
        connection: &Connection,
        project: &str,
        specification_id: Option<&str>,
        generation: u64,
    ) -> Result<(), WorkbenchError> {
        if self.core.plugin_claims_cache().lock().generation != generation {
            return Err(importer_changed());
        }
        let local: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects p WHERE p.id=?1 AND p.opened=1 AND p.trust=?2
             AND NOT EXISTS(SELECT 1 FROM replica_bindings b WHERE b.project_id=p.id))",
            params![project, crate::storage::stored_trust(ProjectTrust::Trusted)],
            |row| row.get(0),
        )?;
        if !local {
            return Err(WorkbenchError::Conflict(
                "Imports require a trusted local project.".into(),
            ));
        }
        if let Some(specification_id) = specification_id {
            let available: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM specifications
                 WHERE id=?1 AND project_id=?2 AND available=1)",
                params![specification_id, project],
                |row| row.get(0),
            )?;
            if !available || replica::is_joined(connection, specification_id)? {
                return Err(WorkbenchError::Conflict(
                    "Choose an available, writable folder in this project.".into(),
                ));
            }
        }
        Ok(())
    }
}

fn importer_changed() -> WorkbenchError {
    WorkbenchError::Conflict(
        "The importer changed or is no longer available. Reopen the import dialog.".into(),
    )
}

/// Binds a reviewed request to one activation of its importer. The filesystem work between the
/// first check and reservation runs without the writer. No authorization survives that gap.
pub(super) struct CheckedImport<'a> {
    app: &'a Workbench,
    request: &'a PluginImportRequest,
    generation: u64,
}

impl CheckedImport<'_> {
    fn require_current(&self, connection: &Connection) -> Result<(), WorkbenchError> {
        let specification_id = match &self.request.destination {
            PluginImportDestination::New { .. } => None,
            PluginImportDestination::Existing {
                specification_id, ..
            } => Some(specification_id.as_str()),
        };
        self.app.require_import_target(
            connection,
            &self.request.project_id,
            specification_id,
            self.generation,
        )
    }

    pub(super) fn commit(self) -> Result<SpecificationRow, WorkbenchError> {
        let PluginImportRequest {
            project_id,
            importer,
            source,
            destination,
        } = self.request;
        match destination {
            PluginImportDestination::New {
                root,
                folder,
                plan_id,
            } => self.app.create_with_manifest(
                project_id,
                root,
                folder,
                folder,
                plan_id,
                || {
                    let digest = files::digest(source.as_bytes());
                    self.app
                        .core
                        .objects()
                        .install(&digest, source.as_bytes())?;
                    Ok(vec![creation::ManifestEntry {
                        relative_path: importer.file.clone(),
                        digest,
                    }])
                },
                |connection, path| {
                    self.require_current(connection)?;
                    if replica::checkout::shared_copy_at(connection, path)?.is_some() {
                        return Err(WorkbenchError::Conflict(
                            "That folder belongs to a shared specification. Choose another name."
                                .into(),
                        ));
                    }
                    Ok(())
                },
            ),
            PluginImportDestination::Existing {
                specification_id,
                revision,
            } => {
                let target = crate::specification(&self.app.core.catalog(), specification_id)?;
                let summary = crate::local_history::bounded_summary(&format!(
                    "Imported with {}",
                    importer.plugin_name
                ));
                own_changes::write_own_change_with_admission(
                    &self.app.core,
                    &target.id,
                    &importer.file,
                    revision,
                    source.as_bytes(),
                    OwnChangeRecord {
                        kind: OwnChangeKind::OwnChange,
                        summary,
                        undoes: None,
                    },
                    |connection| self.require_current(connection),
                )?;
                Ok(target)
            }
        }
    }
}
