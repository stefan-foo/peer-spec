//! The canvas picture cache (SPEC-024 D41, REQ-232.3, design §20): a picture of a screen's last
//! render, shown for screens out of view or smaller than a readable size so a canvas never runs
//! more live design frames than it may.
//!
//! A picture is keyed by what it shows ([`ScreenPictureKey`]: the design, its dependencies
//! revision, the state fragment, the node's size and whether scripts ran), so a changed design,
//! linked file (stylesheet, script, image, the design system's tokens or components), state or size
//! never shows an old picture. The core computes the dependencies revision when it opens a canvas
//! ([`super::canvas::dependencies_revision`]); what a stylesheet imports or a script fetches is not
//! covered. The pictures live in `cache/design-pictures/` of the data directory, one file per
//! key named by the key's `digest-v2`; they are a cache only: never evidence, never synced, never
//! referenced by the store, and the oldest (by last use) are removed once the folder holds more than
//! [`PICTURE_CACHE_LIMIT`] bytes. Writing a picture is the only write a canvas view makes (SCN-579).
//!
//! The host captures the pictures from the window (`picture_screen`) and serves them through the
//! asset protocol; this module owns the folder, the names, the checks and the eviction. Depends on
//! `digest` for names and `attachments` for the image header only.
use crate::attachments::{self, MAX_IMAGE_BYTES};
use crate::digest::DigestEncoder;
use crate::{Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Most bytes the picture folder keeps (design §16); the oldest pictures go first above it.
pub const PICTURE_CACHE_LIMIT: u64 = 256 * 1024 * 1024;
/// Longest text field of a key, in UTF-8 bytes (a project-relative path's limit).
const MAXIMUM_KEY_TEXT_BYTES: usize = 4_096;
/// Largest node side a picture is kept for, in CSS pixels.
const MAXIMUM_NODE_SIDE: u32 = 20_000;
/// The bytes read from a picture to learn its size.
const HEADER_BYTES: usize = 64 * 1024;
/// The data directory's folder of the cache.
const FOLDER: [&str; 2] = ["cache", "design-pictures"];

/// What one canvas picture shows: the design `relative_path` of a specification with the files it
/// links at `dependencies_revision` (as the screen's `ScreenResolution` gives it), in the state
/// `state` (the node's subpath without `#`), at the node's size, with or without its scripts (an
/// untrusted project renders without, D24).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ScreenPictureKey {
    pub specification_id: String,
    pub relative_path: String,
    pub dependencies_revision: String,
    pub state: Option<String>,
    pub width: u32,
    pub height: u32,
    pub scripts: bool,
}

impl ScreenPictureKey {
    /// The file name of this key's picture: its `digest-v2` in lowercase hexadecimal. Errors:
    /// `InvalidInput` for an empty or over-long text field, a dependencies revision that is not a
    /// digest, or a size of 0 or above 20 000.
    fn name(&self) -> Result<String, WorkbenchError> {
        let texts = [
            self.specification_id.as_str(),
            self.relative_path.as_str(),
            self.state.as_deref().unwrap_or("-"),
        ];
        if texts
            .iter()
            .any(|text| text.is_empty() || text.len() > MAXIMUM_KEY_TEXT_BYTES)
        {
            return Err(WorkbenchError::InvalidInput(
                "A canvas picture names an empty or over-long design, specification or state."
                    .into(),
            ));
        }
        if !is_name(&self.dependencies_revision) {
            return Err(WorkbenchError::InvalidInput(
                "A canvas picture names a revision that is not a content digest.".into(),
            ));
        }
        if !(1..=MAXIMUM_NODE_SIDE).contains(&self.width)
            || !(1..=MAXIMUM_NODE_SIDE).contains(&self.height)
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "A canvas picture is for a screen from 1 to {MAXIMUM_NODE_SIDE} pixels on each side."
            )));
        }
        Ok(DigestEncoder::new("canvas-picture")
            .text(&self.specification_id)
            .text(&self.relative_path)
            .text(&self.dependencies_revision)
            .optional_text(self.state.as_deref())
            .number(u64::from(self.width))
            .number(u64::from(self.height))
            .number(u64::from(self.scripts))
            .finish())
    }
}

/// A kept picture: its file name (what the asset protocol serves it by) and its pixel size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasPicture {
    /// 64 lowercase hexadecimal digits.
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Whether `name` is a picture name (and a content digest): 64 lowercase hexadecimal digits.
fn is_name(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The cache folder of one data directory.
struct PictureFolder {
    path: PathBuf,
}

impl PictureFolder {
    fn of(data_directory: &Path) -> Self {
        Self {
            path: FOLDER
                .iter()
                .fold(data_directory.to_owned(), |path, part| path.join(part)),
        }
    }

    /// The kept picture `name` with its size, marked as used now so eviction keeps it longest;
    /// `None` when there is none (or what is there is not a picture, which is removed).
    fn lookup(&self, name: &str) -> Result<Option<CanvasPicture>, WorkbenchError> {
        let path = self.path.join(name);
        let mut header = Vec::with_capacity(HEADER_BYTES);
        match File::open(&path) {
            Ok(file) => file
                .take(HEADER_BYTES as u64)
                .read_to_end(&mut header)
                .map_err(|error| io("read", &error))?,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io("open", &error)),
        };
        let Some((_, width, height)) = attachments::image_header(&header) else {
            // Not a picture (a write cut short before its rename cannot leave one; another program
            // could): it is dropped so it is captured again.
            remove(&path)?;
            return Ok(None);
        };
        File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .map_err(|error| io("mark as used", &error))?;
        Ok(Some(CanvasPicture {
            name: name.to_owned(),
            width,
            height,
        }))
    }

    /// Keeps `bytes` as picture `name`, written to a temporary file and renamed over any earlier
    /// one, then removes the oldest pictures above the limit (never the one just written).
    fn store(&self, name: &str, bytes: &[u8]) -> Result<CanvasPicture, WorkbenchError> {
        let Some(("image/png" | "image/jpeg", width, height)) = attachments::image_header(bytes)
        else {
            return Err(WorkbenchError::InvalidInput(
                "A canvas picture must be a PNG or JPEG image.".into(),
            ));
        };
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(WorkbenchError::Limit(
                "A canvas picture is larger than 3.75 MiB.".into(),
            ));
        }
        fs::create_dir_all(&self.path).map_err(|error| io("create the folder of", &error))?;
        // A unique name per store, so concurrent stores of one key never write the same file;
        // the last rename wins with a whole picture either way.
        let temporary = self
            .path
            .join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
        let written = fs::write(&temporary, bytes)
            .and_then(|()| fs::rename(&temporary, self.path.join(name)));
        if let Err(error) = written {
            // The temporary file is ours and holds nothing anyone else reads.
            let _ = fs::remove_file(&temporary);
            return Err(io("write", &error));
        }
        self.evict(name, PICTURE_CACHE_LIMIT)?;
        Ok(CanvasPicture {
            name: name.to_owned(),
            width,
            height,
        })
    }

    /// The bytes of picture `name`. Errors: `InvalidInput` for a name that is not one, `NotFound`
    /// when it is not kept (never captured, or evicted).
    fn read(&self, name: &str) -> Result<Vec<u8>, WorkbenchError> {
        if !is_name(name) {
            return Err(WorkbenchError::InvalidInput(
                "That is not the name of a canvas picture.".into(),
            ));
        }
        fs::read(self.path.join(name)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => {
                WorkbenchError::NotFound("The canvas picture is no longer kept.".into())
            }
            _ => io("read", &error),
        })
    }

    /// Removes the least recently used pictures until the folder holds at most `limit` bytes,
    /// keeping `kept` whatever its size.
    fn evict(&self, kept: &str, limit: u64) -> Result<(), WorkbenchError> {
        let entries = fs::read_dir(&self.path).map_err(|error| io("list", &error))?;
        let mut pictures = Vec::new();
        let mut total = 0_u64;
        for entry in entries {
            let entry = entry.map_err(|error| io("list", &error))?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| is_name(name)) else {
                continue;
            };
            let metadata = match entry.metadata() {
                Ok(metadata) if metadata.is_file() => metadata,
                Ok(_) => continue,
                // Removed by another eviction meanwhile.
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(io("inspect", &error)),
            };
            total += metadata.len();
            if name != kept {
                let used = metadata.modified().map_err(|error| io("inspect", &error))?;
                pictures.push((used, metadata.len(), entry.path()));
            }
        }
        pictures.sort_by_key(|(used, _, _)| *used);
        for (_, size, path) in pictures {
            if total <= limit {
                break;
            }
            remove(&path)?;
            total = total.saturating_sub(size);
        }
        Ok(())
    }
}

/// Removes a picture file; one already gone is fine (another eviction removed it).
fn remove(path: &Path) -> Result<(), WorkbenchError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io("remove", &error)),
    }
}

fn io(action: &str, error: &std::io::Error) -> WorkbenchError {
    WorkbenchError::Io(format!("Couldn’t {action} a canvas picture: {error}"))
}

impl Workbench {
    /// The kept picture of each screen of `keys`, in order, or `None` for a screen that has none
    /// yet; each one found is marked as used now. Reads the cache folder only.
    ///
    /// Errors: `InvalidInput` for a malformed key, `Io` when the folder cannot be read.
    pub fn canvas_pictures(
        &self,
        keys: &[ScreenPictureKey],
    ) -> Result<Vec<Option<CanvasPicture>>, WorkbenchError> {
        let folder = PictureFolder::of(self.data_directory());
        keys.iter().map(|key| folder.lookup(&key.name()?)).collect()
    }

    /// Keeps `bytes` (a PNG or JPEG the host captured from the window) as the picture of `key`,
    /// replacing an earlier one, and removes the least recently used pictures above 256 MiB.
    /// Writes the cache folder only, never the project or the store.
    ///
    /// Errors: `InvalidInput` for a malformed key or bytes that are not a PNG or JPEG, `Limit`
    /// above 3.75 MiB, `Io` when the folder cannot be written.
    pub fn store_canvas_picture(
        &self,
        key: &ScreenPictureKey,
        bytes: &[u8],
    ) -> Result<CanvasPicture, WorkbenchError> {
        PictureFolder::of(self.data_directory()).store(&key.name()?, bytes)
    }

    /// The bytes of the kept picture `name` for the asset protocol.
    ///
    /// Errors: `InvalidInput` for a name that is not a picture name, `NotFound` when it is not
    /// kept, `Io` when it cannot be read.
    pub fn canvas_picture_bytes(&self, name: &str) -> Result<Vec<u8>, WorkbenchError> {
        PictureFolder::of(self.data_directory()).read(name)
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
