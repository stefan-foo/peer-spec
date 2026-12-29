//! Device-local answers and other private viewer state. Only a live, opted-in document
//! can address a record. Nothing is written to the specification, change feed or replica.
//! The host supplies the displayed document identity, never a storage path from the viewer.
use crate::digest::DigestEncoder;
use crate::platform::{self, AccessMode, OpenRefusal};
use crate::{CoreState, ProjectTrust, Workbench, WorkbenchError, WriterSection, files};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::sync::Mutex;
use uuid::Uuid;

mod resources;

/// Personal data under the workbench data directory, outside the installed extension.
pub(crate) const PRIVATE_STATE_DIRECTORY: &str = "plugin-data";
const VALUE_LIMIT: usize = 8 * 1024 * 1024;
// An embedded JSON string can double in size when its quotes and escapes are encoded.
const RECORD_LIMIT: u64 = 2 * VALUE_LIMIT as u64 + 128;
const NOTE_LIMIT: u64 = 128 * 1024 * 1024;
const RESOURCE_LIMIT: u64 = 512 * 1024 * 1024;
const FILES_PER_KIND: usize = 512;

/// The data directory already has an exclusive process lease. Serialize the compare, quota
/// check and publication across windows without holding the workbench writer during a scan.
/// Enter only from a save, before taking the writer. No mutable value survives a failed save.
static SAVES: Mutex<()> = Mutex::new(());

/// Identity supplied by the host for the displayed document and installed viewer build.
/// The checksum authorizes this operation, while the storage key survives approved upgrades.
#[derive(Clone, Copy)]
pub struct ViewerPrivateTarget<'a> {
    pub specification_id: &'a str,
    pub relative_path: &'a str,
    pub revision: &'a str,
    pub plugin_id: &'a str,
    pub checksum: &'a str,
    pub private_installation: Option<&'a str>,
}

/// A private document value and the opaque version needed to replace it. A never-written
/// document has neither. Clearing keeps a new version so an older window cannot recreate it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerPrivateState {
    pub version: Option<String>,
    pub value: Option<String>,
}

// Private answers and any embedded attachments must stay out of debugging output.
impl std::fmt::Debug for ViewerPrivateState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewerPrivateState").finish_non_exhaustive()
    }
}

/// Keep the original JSON spelling. An explicit null is a tombstone, a missing field is damage.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: String,
    #[serde(deserialize_with = "Option::deserialize")]
    value: Option<String>,
}

impl From<Record> for ViewerPrivateState {
    fn from(record: Record) -> Self {
        Self {
            version: Some(record.version),
            value: record.value,
        }
    }
}

/// The extension's opaque storage folder, also used when removing its private data.
pub(crate) fn plugin_directory_name(plugin_id: &str) -> String {
    DigestEncoder::new("viewer-private-plugin-v1")
        .text(plugin_id)
        .finish()
}

fn document_name(plugin_id: &str, specification_id: &str, relative_path: &str) -> String {
    let digest = DigestEncoder::new("viewer-private-document-v1")
        .text(plugin_id)
        .text(specification_id)
        .text(relative_path)
        .finish();
    format!("{digest}.json")
}

/// Whether this specification may use device-private state. A personal standalone folder
/// has no trust decision. An accepted guest replica needs no local project or write access.
pub(crate) fn supports_private_state(
    core: &CoreState,
    specification_id: &str,
) -> Result<bool, WorkbenchError> {
    permitted(core, &*core.reads()?, specification_id)
}

fn permitted(
    core: &CoreState,
    connection: &rusqlite::Connection,
    specification_id: &str,
) -> Result<bool, WorkbenchError> {
    let catalog = core.catalog();
    let specification = crate::specification(&catalog, specification_id)?;
    if !specification.available {
        return Ok(false);
    }
    match specification.project_id {
        Some(id) => Ok(catalog
            .projects
            .iter()
            .any(|project| project.id == id && project.trust == ProjectTrust::Trusted)),
        None => crate::local_history::is_guest_replica(connection, specification_id),
    }
}

impl Workbench {
    /// Reads this viewer's device-local state for the displayed revision. An absent record
    /// is empty. Refuses stale or unauthorized requests and never repairs unreadable state.
    pub fn plugin_private_state(
        &self,
        target: ViewerPrivateTarget<'_>,
    ) -> Result<ViewerPrivateState, WorkbenchError> {
        let (generation, name, _) = self.private_state_claim(target)?;
        let directory = plugin_directory(self.core.directory(), target.plugin_id, false)?;
        let saved = load(directory.as_ref(), &name)?;
        let _current = self.current_private_document(target, generation)?;
        Ok(saved)
    }

    /// Atomically replaces the displayed document's private JSON object, or clears it for
    /// a null value. A changed source, extension or saved version requires a fresh read.
    /// A successful write creates no source edit, history entry or collaboration event.
    pub fn save_plugin_private_state(
        &self,
        target: ViewerPrivateTarget<'_>,
        expected: Option<&str>,
        value: Option<String>,
    ) -> Result<ViewerPrivateState, WorkbenchError> {
        if let Some(text) = &value {
            require_object(text)?;
        }
        let _save = crate::execution::recover_lock(&SAVES);
        let (generation, name, _) = self.private_state_claim(target)?;
        let directory = {
            // An uninstall can move the folder and then roll back. Do not recreate its
            // active name between those two operations.
            let _current = self.current_private_state_scope(target.specification_id, generation)?;
            plugin_directory(self.core.directory(), target.plugin_id, expected.is_none())?
        };
        let current = load(directory.as_ref(), &name)?;
        if current.version.as_deref() != expected {
            return Err(changed());
        }
        let directory = directory.ok_or_else(changed)?;
        let record = Record {
            version: Uuid::new_v4().to_string(),
            value,
        };
        let bytes = serde_json::to_vec(&record)?;
        require_capacity(&directory, &name, bytes.len() as u64)?;
        publish(&directory, &name, &bytes, expected.is_some(), || {
            self.current_private_document(target, generation)
        })?;
        Ok(record.into())
    }

    /// A live document resolves the winning viewer, its manifest capability and trust.
    /// Capture the generation first so a concurrent registry update invalidates the result.
    /// The source comes from that same verified revision for document-bound resource checks.
    fn private_state_claim(
        &self,
        target: ViewerPrivateTarget<'_>,
    ) -> Result<(u64, String, String), WorkbenchError> {
        let generation = self.core.plugin_claims_cache().lock().generation;
        let document = self.read_document(target.specification_id, target.relative_path)?;
        let Some(viewer) = document
            .viewer
            .filter(|viewer| viewer.plugin_id == target.plugin_id && viewer.private_state)
        else {
            return Err(WorkbenchError::Unavailable(
                "This viewer cannot keep private data for this document.".into(),
            ));
        };
        if target.checksum.is_empty()
            || viewer.checksum != target.checksum
            || viewer.private_installation.as_deref() != target.private_installation
            || document.revision != target.revision
        {
            return Err(changed());
        }
        // The inventory gives redundant paths such as "./Board.cards.json" one identity.
        Ok((
            generation,
            document_name(
                target.plugin_id,
                target.specification_id,
                &document.relative_path,
            ),
            document.source,
        ))
    }

    /// A large upload or read may outlive the document revision that authorized it.
    /// Recheck the source before entering the writer for the final permission check.
    fn current_private_document(
        &self,
        target: ViewerPrivateTarget<'_>,
        generation: u64,
    ) -> Result<WriterSection<'_>, WorkbenchError> {
        if self.document_revision(target.specification_id, target.relative_path)? != target.revision
        {
            return Err(changed());
        }
        self.current_private_state_scope(target.specification_id, generation)
    }

    /// Hold the registry and trust decision stable through the final read or rename.
    fn current_private_state_scope(
        &self,
        specification_id: &str,
        generation: u64,
    ) -> Result<WriterSection<'_>, WorkbenchError> {
        let writer = self.writer()?;
        let current_generation = self.core.plugin_claims_cache().lock().generation;
        if current_generation != generation
            || !permitted(&self.core, &writer.store.connection, specification_id)?
        {
            return Err(changed());
        }
        Ok(writer)
    }
}

fn changed() -> WorkbenchError {
    WorkbenchError::Conflict(
        "The extension, document or private data changed. Reload before trying again.".into(),
    )
}

fn invalid_record() -> WorkbenchError {
    WorkbenchError::InvalidInput("The saved private document data is invalid.".into())
}

fn require_object(text: &str) -> Result<(), WorkbenchError> {
    if text.len() > VALUE_LIMIT {
        return Err(WorkbenchError::Limit(
            "Private document data exceeds 8 MiB.".into(),
        ));
    }
    if !matches!(
        serde_json::from_str::<serde_json::Value>(text),
        Ok(serde_json::Value::Object(_))
    ) {
        return Err(WorkbenchError::InvalidInput(
            "Private document data must be a JSON object.".into(),
        ));
    }
    Ok(())
}

/// Walk each component relative to a held directory. Only a missing entry means absent.
fn plugin_directory(
    root: &std::path::Path,
    plugin_id: &str,
    create: bool,
) -> Result<Option<File>, WorkbenchError> {
    let root = platform::open_directory(root)?;
    let Some(data) = child_directory(&root, PRIVATE_STATE_DIRECTORY, create)? else {
        return Ok(None);
    };
    child_directory(&data, &plugin_directory_name(plugin_id), create)
}

fn child_directory(
    parent: &File,
    name: &str,
    create: bool,
) -> Result<Option<File>, WorkbenchError> {
    match files::open_child(parent, name, true) {
        Ok(folder) => Ok(Some(folder)),
        Err(error) if platform::open_refusal(&error) == Some(OpenRefusal::NotFound) => {
            if !create {
                return Ok(None);
            }
            platform::create_child_directory(
                parent,
                name.as_ref(),
                AccessMode::OWNER_ONLY_DIRECTORY,
            )?;
            platform::sync_directory(parent)?;
            Ok(Some(files::open_child(parent, name, true)?))
        }
        Err(error) => Err(error.into()),
    }
}

/// The caller holds the registry writer throughout uninstall. Move the extension's private
/// folder to an unaddressable sibling before removing the registry entry. A reinstall starts
/// empty even after a crash. If the registry still contains the old entry after a failure,
/// restore its original folder without ever overwriting another folder.
pub(crate) fn quarantine_on_uninstall(
    data_directory: &std::path::Path,
    plugin_id: &str,
    commit: impl FnOnce() -> Result<(), WorkbenchError>,
) -> Result<(), WorkbenchError> {
    let root = platform::open_directory(data_directory)?;
    let Some(data) = child_directory(&root, PRIVATE_STATE_DIRECTORY, false)? else {
        return commit();
    };
    let name = plugin_directory_name(plugin_id);
    if child_directory(&data, &name, false)?.is_none() {
        return commit();
    }
    let backup = format!(".removed-{name}-{}", Uuid::new_v4());
    platform::rename_no_replace(&data, name.as_ref(), &data, backup.as_ref())?;
    let result = platform::sync_directory(&data)
        .map_err(WorkbenchError::from)
        .and_then(|()| commit());
    if let Err(error) = result {
        // Publishing the settings notice can fail after the registry is already on disk.
        // Never relink the backup if we cannot verify the old registration remains.
        let still_installed = super::registry::load(data_directory)
            .is_ok_and(|registry| registry.entry(plugin_id).is_some());
        if !still_installed
            || platform::rename_no_replace(&data, backup.as_ref(), &data, name.as_ref()).is_err()
        {
            return Err(WorkbenchError::RecoveryRequired(format!(
                "{error}. Private document data was retained in {PRIVATE_STATE_DIRECTORY}/{backup}."
            )));
        }
        platform::sync_directory(&data)?;
        return Err(error);
    }
    Ok(())
}

fn regular_file_size(file: &File) -> Result<u64, WorkbenchError> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || platform::link_count(file)? != 1 {
        return Err(invalid_record());
    }
    Ok(metadata.len())
}

fn load(directory: Option<&File>, name: &str) -> Result<ViewerPrivateState, WorkbenchError> {
    let empty = ViewerPrivateState {
        version: None,
        value: None,
    };
    let Some(directory) = directory else {
        return Ok(empty);
    };
    let file = match files::open_child(directory, name, false) {
        Ok(file) => file,
        Err(error) if platform::open_refusal(&error) == Some(OpenRefusal::NotFound) => {
            return Ok(empty);
        }
        Err(error) => return Err(error.into()),
    };
    if regular_file_size(&file)? > RECORD_LIMIT {
        return Err(invalid_record());
    }
    let mut bytes = Vec::new();
    file.take(RECORD_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > RECORD_LIMIT {
        return Err(invalid_record());
    }
    let saved: Record = serde_json::from_slice(&bytes).map_err(|_| invalid_record())?;
    if !Uuid::parse_str(&saved.version).is_ok_and(|id| {
        id.get_version_num() == 4
            && id.get_variant() == uuid::Variant::RFC4122
            && id.to_string() == saved.version
    }) {
        return Err(invalid_record());
    }
    if let Some(text) = &saved.value {
        require_object(text).map_err(|_| invalid_record())?;
    }
    Ok(saved.into())
}

/// Both document identifiers and resource hashes are canonical lowercase SHA-256 strings.
fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Independent allowances let a full resource collection continue to take written answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrivateFile {
    Note,
    Resource,
}

impl PrivateFile {
    /// Only a canonical record or its named stage can claim one allowance exclusively.
    fn classify(name: &str) -> Option<Self> {
        let name = if let Some(stage) = name.strip_prefix('.') {
            let (nonce, leaf) = stage.strip_suffix(".tmp")?.split_once('.')?;
            Uuid::parse_str(nonce).ok()?;
            leaf
        } else {
            name
        };
        if name.strip_suffix(".json").is_some_and(is_digest) {
            return Some(Self::Note);
        }
        let (document, digest) = name.strip_suffix(".resource")?.split_once('-')?;
        (is_digest(document) && is_digest(digest)).then_some(Self::Resource)
    }
}

/// Charge replacements once. Unrecognized files, including old anonymous stages, count
/// against both budgets. Bound the full directory walk even when looking at just one kind.
fn require_capacity(directory: &File, name: &str, mut bytes: u64) -> Result<(), WorkbenchError> {
    let kind = PrivateFile::classify(name).ok_or_else(invalid_record)?;
    let mut entries = platform::read_directory(directory)?;
    let mut count = 1;
    let mut total = 1;
    while let Some(entry) = entries.next_name()? {
        if entry == "." || entry == ".." || entry == name {
            continue;
        }
        total += 1;
        if total > FILES_PER_KIND * 2 {
            return Err(WorkbenchError::Limit(
                "This extension's private storage has too many files.".into(),
            ));
        }
        let file = platform::open_child_metadata(directory, &entry)?;
        let size = regular_file_size(&file)?;
        if entry
            .to_str()
            .and_then(PrivateFile::classify)
            .is_some_and(|other| other != kind)
        {
            continue;
        }
        count += 1;
        bytes = bytes.saturating_add(size);
    }
    match kind {
        PrivateFile::Note if count > FILES_PER_KIND || bytes > NOTE_LIMIT => {
            Err(WorkbenchError::Limit(
                "Private notes for this extension are limited to 512 documents and 128 MiB.".into(),
            ))
        }
        PrivateFile::Resource if count > FILES_PER_KIND || bytes > RESOURCE_LIMIT => {
            Err(WorkbenchError::Limit(
                "Local originals for this extension are limited to 512 files and 512 MiB.".into(),
            ))
        }
        _ => Ok(()),
    }
}

/// Stage with owner-only access, then recheck authorization just before atomic publication.
/// A refusal discards only this operation's temporary file, preserving the prior record.
fn publish<'a>(
    directory: &File,
    name: &str,
    bytes: &[u8],
    replace: bool,
    authorize: impl FnOnce() -> Result<WriterSection<'a>, WorkbenchError>,
) -> Result<(), WorkbenchError> {
    let stage = format!(".{}.{name}.tmp", Uuid::new_v4());
    let mut file =
        platform::create_new_child_file(directory, stage.as_ref(), AccessMode::OWNER_READ_WRITE)?;
    let result = (|| -> Result<(), WorkbenchError> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let _writer = authorize()?;
        if replace {
            platform::rename_replace(directory, stage.as_ref(), directory, name.as_ref())?;
        } else {
            platform::rename_no_replace(directory, stage.as_ref(), directory, name.as_ref())?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _removed = files::remove_entry(directory, &stage, false);
        return Err(error);
    }
    platform::sync_directory(directory)?;
    Ok(())
}

#[cfg(test)]
#[path = "private_state_tests.rs"]
mod tests;
