//! The identity of a provider's installed program, which provider caches key their results by
//! (REQ-054.4, SPEC-021 REQ-140.1).
//!
//! **Identity** is the configured path, size, modification time and a SHA-256 digest of the
//! file's contents. The digest is computed once per file-system identity (device, inode, size,
//! modification and change time) and memoized, so an unchanged program is not re-read for each
//! turn while a replaced one (new inode or change time) is hashed again.
//!
//! Ownership: each provider cache owns one [`ProgramDigests`]. Its map lock is a leaf held only to
//! read or insert a digest, never while a file is read.
use crate::WorkbenchError;
use crate::agent::unavailable;
use crate::platform;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Digests kept; a full map is cleared before the next insert.
const ENTRY_LIMIT: usize = 32;

/// The program a cached result belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::agent) struct ProgramIdentity {
    path: PathBuf,
    size: u64,
    modified_ns: i128,
    content: String,
}

/// Memoized content digests by file-system identity; see the module documentation.
#[derive(Default)]
pub(in crate::agent) struct ProgramDigests {
    contents: Mutex<HashMap<FileStat, String>>,
}

/// File-system identity used to memoize the content digest.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FileStat {
    path: PathBuf,
    device: u64,
    inode: u128,
    size: u64,
    modified_ns: i128,
    changed_ns: i128,
}

impl ProgramDigests {
    /// The identity of the program at `path`, hashing it unless its digest is memoized. A file
    /// that changes while it is hashed is refused naming `provider`.
    pub(in crate::agent) fn identity(
        &self,
        path: &Path,
        provider: &str,
    ) -> Result<ProgramIdentity, WorkbenchError> {
        let stat = file_stat(path)?;
        let memoized = self.lock().get(&stat).cloned();
        let content = match memoized {
            Some(content) => content,
            None => {
                let content = content_digest(path)?;
                // The file changed while it was read: the digest belongs to neither identity.
                if file_stat(path)? != stat {
                    return Err(unavailable(&format!(
                        "The {provider} executable changed while it was verified. Try again."
                    )));
                }
                let mut contents = self.lock();
                if contents.len() >= ENTRY_LIMIT {
                    contents.clear();
                }
                contents.insert(stat.clone(), content.clone());
                content
            }
        };
        Ok(stat.identity(content))
    }

    /// The identity of the program at `path` from an already memoized digest, reading only its
    /// metadata; `None` when it was not hashed in its current form.
    pub(in crate::agent) fn memoized(&self, path: &Path) -> Option<ProgramIdentity> {
        let stat = file_stat(path).ok()?;
        let content = self.lock().get(&stat).cloned()?;
        Some(stat.identity(content))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<FileStat, String>> {
        // Every entry is a completed digest; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.contents)
    }
}

impl FileStat {
    fn identity(self, content: String) -> ProgramIdentity {
        ProgramIdentity {
            path: self.path,
            size: self.size,
            modified_ns: self.modified_ns,
            content,
        }
    }
}

/// Follows symbolic links: the identity is that of the file the provider process executes.
fn file_stat(path: &Path) -> Result<FileStat, WorkbenchError> {
    // Read without opening the file's data, so an execute-only executable is checked too.
    let stat = platform::path_stat(path)?;
    Ok(FileStat {
        path: path.to_owned(),
        device: stat.index.device,
        inode: stat.index.file,
        size: stat.size,
        modified_ns: stat.modified.as_nanoseconds(),
        changed_ns: stat.changed.as_nanoseconds(),
    })
}

fn content_digest(path: &Path) -> Result<String, WorkbenchError> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
