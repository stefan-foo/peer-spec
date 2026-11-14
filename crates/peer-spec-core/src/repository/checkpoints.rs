//! App-owned Git snapshots, isolated from the project's index, configuration and branches.
//!
//! Git retains exact file bytes and compares trees. Peer Spec's source digests remain the
//! authority for optimistic writes; content refs map those digests to Git blobs. Local history
//! and older immutable evidence can continue using the original object store independently.
use super::process::Git;
use crate::{Cancellation, WorkbenchError, files, review::SourceEntry};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// One private bare repository per data directory; no project repository is required.
pub(crate) const DIRECTORY: &str = "git-checkpoints";
const CONTENT: &str = "refs/content/";

/// Local Git and its app-owned repository. Holds no database connection or source file lock.
pub(crate) struct Checkpoints {
    git: Git,
    directory: PathBuf,
    cancellation: Cancellation,
}

/// Temporary stdin and index files belong to one synchronous operation and are never reused.
struct Input {
    file: File,
    path: PathBuf,
}

impl Drop for Input {
    fn drop(&mut self) {
        // A failed cleanup is harmless; the private input is never used by another operation.
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(self.path.with_extension("index"));
        let _ = std::fs::remove_file(self.path.with_extension("index.lock"));
    }
}

impl Checkpoints {
    /// Opens or initializes the private repository. Missing Git prevents an editing turn from
    /// starting; it is never replaced by an incomplete snapshot.
    pub(crate) fn open(data: &Path, cancellation: &Cancellation) -> Result<Self, WorkbenchError> {
        let git = Git::open(data)?;
        let directory = std::path::absolute(data.join(DIRECTORY))?;
        std::fs::create_dir_all(&directory)?;
        if !std::fs::symlink_metadata(&directory)?.is_dir() {
            return Err(WorkbenchError::RecoveryRequired(
                "The Git checkpoint repository must be an ordinary directory.".into(),
            ));
        }
        let store = Self {
            git,
            directory,
            cancellation: cancellation.clone(),
        };
        if !store.directory.join("HEAD").is_file() {
            store.run(&["init", "--bare", "--quiet"], None, None)?;
        }
        Ok(store)
    }

    fn run(
        &self,
        args: &[&str],
        input: Option<File>,
        index: Option<&Path>,
    ) -> Result<Vec<u8>, WorkbenchError> {
        self.git.checkpoint(
            &self.directory,
            &args
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
            input,
            index,
            &self.cancellation,
        )
    }

    fn input(&self, bytes: &[u8]) -> Result<Input, WorkbenchError> {
        let path = self
            .directory
            .join(format!("input-{}", uuid::Uuid::new_v4()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let mut input = Input { file, path };
        input.file.write_all(bytes)?;
        input.file.seek(SeekFrom::Start(0))?;
        Ok(input)
    }

    /// Retains bytes without Git attributes, filters or newline conversion. The source digest
    /// is verified before publishing its durable content reference.
    pub(crate) fn retain(&self, digest: &str, bytes: &[u8]) -> Result<(), WorkbenchError> {
        require_digest(digest)?;
        if files::digest(bytes) != digest {
            return Err(WorkbenchError::RecoveryRequired(
                "Invalid checkpoint source digest.".into(),
            ));
        }
        let input = self.input(bytes)?;
        let blob = self.run(
            &["hash-object", "-w", "--no-filters", "--stdin"],
            Some(input.file.try_clone()?),
            None,
        )?;
        let blob = object_id(&blob)?;
        self.run(
            &["update-ref", &format!("{CONTENT}{digest}"), &blob],
            None,
            None,
        )?;
        crate::platform::set_modified_time(
            &self.directory.join(CONTENT).join(digest),
            std::time::SystemTime::now(),
        )?;
        Ok(())
    }

    /// Builds a tree through a disposable index. The paths are literal NUL-delimited names;
    /// nothing reads or changes the person's staging area or working tree.
    pub(crate) fn tree(&self, files: &[SourceEntry]) -> Result<String, WorkbenchError> {
        let mut references = String::new();
        for file in files {
            require_digest(&file.digest)?;
            references.push_str(&format!("{CONTENT}{}\n", file.digest));
        }
        let request = self.input(references.as_bytes())?;
        let response = self.run(
            &["cat-file", "--batch-check=%(objectname)"],
            Some(request.file.try_clone()?),
            None,
        )?;
        let response = std::str::from_utf8(&response).map_err(|_| {
            WorkbenchError::RecoveryRequired("Invalid Git checkpoint object listing.".into())
        })?;
        let blobs: Vec<_> = response.lines().collect();
        if blobs.len() != files.len() {
            return Err(WorkbenchError::RecoveryRequired(
                "The Git checkpoint is incomplete.".into(),
            ));
        }
        let mut entries = Vec::new();
        for (file, blob) in files.iter().zip(blobs) {
            crate::spec_path::SpecPath::parse(&file.relative_path)?;
            require_oid(blob)?;
            entries
                .extend_from_slice(format!("100644 {blob}\t{}\0", file.relative_path).as_bytes());
        }
        let input = self.input(&entries)?;
        let index = input.path.with_extension("index");
        self.run(&["read-tree", "--empty"], None, Some(&index))?;
        self.run(
            &["update-index", "-z", "--index-info"],
            Some(input.file.try_clone()?),
            Some(&index),
        )?;
        object_id(&self.run(&["write-tree"], None, Some(&index))?)
    }

    /// The paths changed between exact snapshots, including binary files and deletions.
    pub(crate) fn changed(&self, before: &str, after: &str) -> Result<Vec<String>, WorkbenchError> {
        require_oid(before)?;
        require_oid(after)?;
        let bytes = self.run(
            &[
                "diff-tree",
                "-r",
                "--name-only",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                before,
                after,
            ],
            None,
            None,
        )?;
        bytes
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| {
                String::from_utf8(path.to_vec()).map_err(|_| {
                    WorkbenchError::RecoveryRequired("Invalid Git checkpoint path.".into())
                })
            })
            .collect()
    }

    /// Reads an exact blob by the application's source digest, and verifies it again.
    pub(crate) fn read(&self, digest: &str) -> Result<Vec<u8>, WorkbenchError> {
        require_digest(digest)?;
        let bytes = self.run(
            &["cat-file", "blob", &format!("{CONTENT}{digest}")],
            None,
            None,
        )?;
        if files::digest(&bytes) != digest {
            return Err(WorkbenchError::RecoveryRequired(
                "Git checkpoint bytes failed verification.".into(),
            ));
        }
        Ok(bytes)
    }

    /// Content refs and their on-disk object sizes, used by retention and tree construction.
    pub(crate) fn content(&self) -> Result<BTreeMap<String, (String, u64)>, WorkbenchError> {
        let bytes = self.run(
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname) %(objectsize:disk)",
                CONTENT,
            ],
            None,
            None,
        )?;
        let text = String::from_utf8(bytes).map_err(|_| {
            WorkbenchError::RecoveryRequired("Invalid Git content references.".into())
        })?;
        text.lines()
            .map(|line| {
                let mut fields = line.split(' ');
                let digest = fields
                    .next()
                    .and_then(|name| name.strip_prefix(CONTENT))
                    .ok_or_else(|| {
                        WorkbenchError::RecoveryRequired("Invalid Git content reference.".into())
                    })?;
                require_digest(digest)?;
                let blob = fields.next().ok_or_else(|| {
                    WorkbenchError::RecoveryRequired("Missing Git object identity.".into())
                })?;
                require_oid(blob)?;
                let size = fields
                    .next()
                    .and_then(|size| size.parse::<u64>().ok())
                    .ok_or_else(|| {
                        WorkbenchError::RecoveryRequired("Invalid Git object size.".into())
                    })?;
                Ok((digest.to_owned(), (blob.to_owned(), size)))
            })
            .collect()
    }

    pub(crate) fn modified(
        &self,
        digest: &str,
    ) -> Result<Option<std::time::SystemTime>, WorkbenchError> {
        require_digest(digest)?;
        match std::fs::metadata(self.directory.join(CONTENT).join(digest)) {
            Ok(metadata) => Ok(Some(metadata.modified()?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Prunes only unreachable, old objects; called under the object store's exclusive fence.
    pub(crate) fn prune(&self) -> Result<(), WorkbenchError> {
        self.run(&["prune", "--expire=24.hours.ago"], None, None)?;
        Ok(())
    }

    /// Removes only the unreferenced content ref. Git's object pruning uses its own grace
    /// period, so a concurrent snapshot never loses a blob it has just written.
    pub(crate) fn remove(&self, digest: &str) -> Result<(), WorkbenchError> {
        require_digest(digest)?;
        self.run(
            &["update-ref", "-d", &format!("{CONTENT}{digest}")],
            None,
            None,
        )?;
        Ok(())
    }
}

/// Measures the private repository without following links, including compression and Git
/// metadata. It reads no source folder and needs no Git process when history is displayed.
pub(crate) fn usage(data: &Path, cancellation: &Cancellation) -> Result<u64, WorkbenchError> {
    let root = data.join(DIRECTORY);
    if !root.exists() {
        return Ok(0);
    }
    let mut pending = vec![root];
    let mut bytes = 0;
    while let Some(path) = pending.pop() {
        cancellation.check()?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if metadata.is_file() {
            bytes += metadata.len();
        } else if metadata.is_dir() {
            for entry in std::fs::read_dir(path)? {
                pending.push(entry?.path());
            }
        } else {
            return Err(WorkbenchError::RecoveryRequired(
                "Git history contains a non-regular entry.".into(),
            ));
        }
    }
    Ok(bytes)
}

pub(crate) fn exists(data: &Path, digest: &str) -> Result<bool, WorkbenchError> {
    require_digest(digest)?;
    Ok(data.join(DIRECTORY).join(CONTENT).join(digest).is_file())
}

fn require_digest(digest: &str) -> Result<(), WorkbenchError> {
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(WorkbenchError::RecoveryRequired(
            "Invalid checkpoint content reference.".into(),
        ));
    }
    Ok(())
}

fn require_oid(oid: &str) -> Result<(), WorkbenchError> {
    if ![40, 64].contains(&oid.len()) || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(WorkbenchError::RecoveryRequired(
            "Invalid Git checkpoint identity.".into(),
        ));
    }
    Ok(())
}

fn object_id(bytes: &[u8]) -> Result<String, WorkbenchError> {
    let oid = std::str::from_utf8(bytes)
        .map_err(|_| WorkbenchError::RecoveryRequired("Invalid Git checkpoint response.".into()))?
        .trim();
    require_oid(oid)?;
    Ok(oid.to_owned())
}
