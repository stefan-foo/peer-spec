//! Native reveal targets resolved by an opted-in installed program, never by the viewer frame.
//! The core authorizes the live document and checks the local raster file; the host owns reveal.
use crate::{Cancellation, Workbench, WorkbenchError, files, platform};
use serde::Deserialize;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The only accepted answer to the fixed `artifact.resolve` request.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactAnswer {
    path: String,
}

impl Workbench {
    /// Resolves an opaque artifact id through the installed viewer's `artifact.resolve` method.
    /// Runs on the external lane, with the usual bounded program request and cancellation.
    /// Refuses absent capability, stale source or changed installation before and after the
    /// request. Returns only a checked local regular raster file for native reveal, never a URL,
    /// directory, link or network path. The caller must reveal it promptly without caching it.
    pub fn resolve_viewer_artifact(
        &self,
        specification_id: &str,
        plugin_id: &str,
        path: &str,
        revision: &str,
        artifact_id: &str,
        cancellation: &Cancellation,
    ) -> Result<PathBuf, WorkbenchError> {
        if artifact_id.is_empty()
            || artifact_id.len() > 128
            || !artifact_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(invalid("The artifact id is not valid."));
        }
        let (document, program) =
            self.viewer_program(specification_id, plugin_id, path, cancellation)?;
        require_viewer(&document, revision)?;
        let result = super::ask_viewer_program(
            &self.core,
            &program,
            "artifact.resolve",
            &serde_json::json!({"id": artifact_id}),
            path,
            &document.source,
            cancellation,
        )?;
        cancellation.check()?;
        let (current, current_program) =
            self.viewer_program(specification_id, plugin_id, path, cancellation)?;
        require_viewer(&current, revision)?;
        if current_program != program {
            return Err(WorkbenchError::Conflict(
                "The extension changed while resolving the artifact.".into(),
            ));
        }
        artifact_path(result)
    }
}

fn require_viewer(
    document: &crate::DocumentSnapshot,
    revision: &str,
) -> Result<(), WorkbenchError> {
    if document
        .viewer
        .as_ref()
        .is_none_or(|viewer| !viewer.reveal_artifacts)
    {
        return Err(WorkbenchError::Conflict(
            "This viewer cannot reveal artifacts.".into(),
        ));
    }
    if document.revision != revision {
        return Err(WorkbenchError::Conflict(
            "The document changed. Reveal the artifact from its current viewer.".into(),
        ));
    }
    Ok(())
}

fn invalid(message: &str) -> WorkbenchError {
    WorkbenchError::InvalidInput(message.into())
}

fn artifact_path(result: serde_json::Value) -> Result<PathBuf, WorkbenchError> {
    let answer: ArtifactAnswer = serde_json::from_value(result)
        .map_err(|_| invalid("artifact.resolve must answer only {path: absolute file path}."))?;
    if answer.path.len() > 4096 || answer.path.contains('\0') {
        return Err(invalid("The artifact path is invalid or too long."));
    }
    let path = Path::new(&answer.path);
    if !path.is_absolute() || answer.path.starts_with("//") {
        return Err(invalid("The artifact must be a local absolute file path."));
    }
    let mime = files::mime(&answer.path)
        .ok_or_else(|| invalid("Only PNG, JPEG, GIF and WebP image artifacts can be revealed."))?;
    let mut root = PathBuf::new();
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                if !matches!(
                    prefix.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) {
                    return Err(invalid("The artifact must be on a local drive."));
                }
                root.push(component.as_os_str());
            }
            Component::RootDir => root.push(component.as_os_str()),
            Component::Normal(name) => names.push(
                name.to_str()
                    .ok_or_else(|| invalid("The artifact path must be Unicode."))?,
            ),
            _ => {
                return Err(invalid(
                    "The artifact path must not contain traversal components.",
                ));
            }
        }
    }
    if names.is_empty() || platform::filesystem_kind(&root)? != platform::FilesystemKind::Local {
        return Err(invalid("The artifact must be on a local filesystem."));
    }
    // Walk from the volume root with the source-safety primitives: each child is opened without
    // following symlinks or reparse points, and regular files must have a single hard link.
    let mut file = files::open_root(&root, None)?;
    for (index, name) in names.iter().enumerate() {
        file = files::open_child(&file, name, index + 1 < names.len())?;
    }
    if !file.metadata()?.is_file()
        || platform::link_count(&file)? != 1
        || platform::filesystem_kind(path)? != platform::FilesystemKind::Local
    {
        return Err(invalid("The artifact must be a local regular file."));
    }
    let mut header = [0u8; 12];
    let count = file.read(&mut header)?;
    let bytes = &header[..count];
    let matches = match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => count == 12 && &header[..4] == b"RIFF" && &header[8..] == b"WEBP",
        _ => false,
    };
    if !matches {
        return Err(invalid(
            "The artifact contents do not match its image type.",
        ));
    }
    Ok(path.to_path_buf())
}

#[cfg(test)]
#[path = "artifacts_tests.rs"]
mod tests;
