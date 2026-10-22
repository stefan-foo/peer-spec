//! Composer attachments: adding bytes to a draft, removing one, reading one back, opening one in
//! the system's default application and the native file picker. The core owns every rule (type
//! detection, limits, draft revisions, which digests are served, name sanitizing); these commands
//! move bytes across the IPC boundary and the file system.
//!
//! # Bytes over IPC
//!
//! Tauri's Isolation pattern carries raw binary bodies (the isolation frame encrypts them with the
//! content type `application/octet-stream`), so file bytes travel as bytes, never as JSON number
//! arrays or base64. A raw call has no named arguments, so the body is one **frame**:
//! `u32` big-endian length *N* of a UTF-8 JSON header, the header, then the payload. The same frame
//! carries the picker's answer. `desktop/src/ipc/attachments.ts` writes and reads it.

use std::path::{Path, PathBuf};

use peer_spec_core::attachments::{MAX_ATTACHMENTS, MAX_FILE_BYTES, MAX_TOTAL_BYTES};
use peer_spec_core::conversations::Draft;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{Runtime, State, WebviewWindow};

use super::{failure, submit, workbench};
use crate::content::read_attachment;
use crate::external_launch::ShellAction;
use crate::state::LaunchedWorkbench;

/// The longest frame header: a draft identifier, a revision and a file name.
const MAXIMUM_HEADER_BYTES: usize = 4_096;
/// Where the copies that "Open" hands to other applications live, under the system's temporary
/// directory, one folder per attachment digest.
const OPEN_DIRECTORY: &str = "peer-spec-attachments";

/// Splits a frame into its JSON header and payload.
fn split_frame<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<(T, &[u8]), WorkbenchError> {
    let malformed = |reason: &str| WorkbenchError::InvalidInput(format!("The upload {reason}."));
    let (length, rest) = body
        .split_first_chunk::<4>()
        .ok_or_else(|| malformed("has no header"))?;
    let length = usize::try_from(u32::from_be_bytes(*length))
        .map_err(|_| malformed("has a header that is too long"))?;
    if length > MAXIMUM_HEADER_BYTES || length > rest.len() {
        return Err(malformed("has a header that does not fit"));
    }
    let (header, payload) = rest.split_at(length);
    let header = serde_json::from_slice(header)
        .map_err(|error| malformed(&format!("has a damaged header ({error})")))?;
    Ok((header, payload))
}

/// A frame of `header` and the payload `parts` in order.
fn join_frame(header: &impl Serialize, parts: &[Vec<u8>]) -> Result<Vec<u8>, WorkbenchError> {
    let header = serde_json::to_vec(header)
        .map_err(|error| WorkbenchError::Io(format!("The answer could not be framed: {error}")))?;
    let length = u32::try_from(header.len())
        .map_err(|_| WorkbenchError::Io("The answer's header is too long.".into()))?;
    let mut frame =
        Vec::with_capacity(4 + header.len() + parts.iter().map(Vec::len).sum::<usize>());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&header);
    for part in parts {
        frame.extend_from_slice(part);
    }
    Ok(frame)
}

/// The JSON header of an upload frame.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UploadHeader {
    draft_id: String,
    expected_revision: i64,
    /// The file's name as the person's system gave it; the core sanitizes it.
    name: String,
}

/// Adds one file to the draft's attachments when `expected_revision` is still the draft's head,
/// and returns the new draft revision with the attachment listed. Raw call: the body is a frame
/// whose header is `{"draft_id": string, "expected_revision": number, "name": string}` and whose
/// payload is the file's bytes. The core detects the type from the bytes and refuses what exceeds
/// its limits (`limit`), an unreadable image or a name with nothing left (`invalid_input`); a stale
/// revision conflicts.
#[tauri::command]
pub async fn add_draft_attachment(
    launched: State<'_, LaunchedWorkbench>,
    request: Request<'_>,
) -> Result<Draft, WorkbenchFailure> {
    let InvokeBody::Raw(body) = request.body() else {
        return Err(failure(WorkbenchError::InvalidInput(
            "An attachment is uploaded as raw bytes.".into(),
        )));
    };
    let (header, bytes): (UploadHeader, _) = split_frame(body).map_err(failure)?;
    let bytes = bytes.to_vec();
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.add_draft_attachment(
            &header.draft_id,
            header.expected_revision,
            &header.name,
            &bytes,
        )
    })
    .await
}

/// Takes the attachment `attachment_id` off the draft when `expected_revision` is still its head
/// and returns the new draft revision. The file's object stays until the storage sweep finds no
/// reference to it.
#[tauri::command(rename_all = "snake_case")]
pub async fn remove_draft_attachment(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    attachment_id: String,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.remove_draft_attachment(&draft_id, expected_revision, &attachment_id)
    })
    .await
}

/// The bytes of the attachment `digest`, as a raw answer (an `ArrayBuffer`), for the interface to
/// put an image on the clipboard: the interface cannot fetch the asset route (its policy allows no
/// connections). Served only while a message, follow-up or draft references the digest, like the
/// asset route; `not_found` otherwise.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_attachment_bytes(
    launched: State<'_, LaunchedWorkbench>,
    digest: String,
) -> Result<Response, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let (_, bytes) = submit(Lane::Interactive, move |_| {
        read_attachment(&workbench, &digest)
    })
    .await?;
    Ok(Response::new(bytes))
}

/// Opens the attachment `digest` in the system's default application, from a copy named `name`
/// (the attachment's name as the core lists it) under the temporary directory, so the stored object
/// is never opened for editing. A file type that runs programs is shown in the file manager
/// instead of being started.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_attachment(
    launched: State<'_, LaunchedWorkbench>,
    digest: String,
    name: String,
) -> Result<(), WorkbenchFailure> {
    let name = file_name(&name).map_err(failure)?.to_owned();
    let workbench = workbench(&launched)?;
    let object = submit(Lane::Interactive, move |_| {
        workbench
            .attachment_object(&digest)
            .map(|object| (digest, object))
    })
    .await?;
    // Copying and the shell call can wait on the disk and the file manager, so they run off the
    // async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        let (digest, object) = object;
        let copy = open_copy(&object.path, &digest, &name)?;
        let action = if starts_programs(&name) {
            ShellAction::Reveal(copy)
        } else {
            ShellAction::Open(copy)
        };
        action
            .perform()
            .map_err(|error| WorkbenchError::Unavailable(action.failure_message(&error)))
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The attachment could not be opened: {error}"
        )))
    })?
    .map_err(failure)
}

/// A file name the core could have produced: a single path component without separators, drive
/// markers or control characters, and nothing the system would treat as a directory entry.
fn file_name(name: &str) -> Result<&str, WorkbenchError> {
    let refused = name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control);
    if refused {
        return Err(WorkbenchError::InvalidInput(
            "This is not an attachment's file name.".into(),
        ));
    }
    Ok(name)
}

/// Extensions of files that start a program or change the system when opened; these are revealed,
/// not opened.
const PROGRAM_EXTENSIONS: &[&str] = &[
    "app",
    "appimage",
    "application",
    "appx",
    "bat",
    "bin",
    "cmd",
    "com",
    "command",
    "cpl",
    "desktop",
    "dll",
    "dmg",
    "exe",
    "gadget",
    "hta",
    "inf",
    "jar",
    "js",
    "jse",
    "library-ms",
    "lnk",
    "msi",
    "msix",
    "msp",
    "pif",
    "pkg",
    "ps1",
    "psm1",
    "reg",
    "run",
    "scf",
    "scpt",
    "scr",
    "settingcontent-ms",
    "sh",
    "terminal",
    "tool",
    "url",
    "vbe",
    "vbs",
    "workflow",
    "wsf",
    "wsh",
];

fn starts_programs(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            PROGRAM_EXTENSIONS
                .iter()
                .any(|program| program.eq_ignore_ascii_case(extension))
        })
}

/// Copies the object into `<temporary directory>/peer-spec-attachments/<digest>/<name>`. An
/// earlier copy that cannot be replaced (another application keeps it open) is reused.
fn open_copy(object: &Path, digest: &str, name: &str) -> Result<PathBuf, WorkbenchError> {
    let io = |error: std::io::Error| {
        WorkbenchError::Io(format!(
            "The attachment could not be copied for opening: {error}"
        ))
    };
    let folder = std::env::temp_dir().join(OPEN_DIRECTORY).join(digest);
    std::fs::create_dir_all(&folder).map_err(io)?;
    let copy = folder.join(name);
    match std::fs::copy(object, &copy) {
        Ok(_) => Ok(copy),
        Err(_) if copy.is_file() => Ok(copy),
        Err(error) => Err(io(error)),
    }
}

/// One chosen file in the picker's answer header.
#[derive(Serialize)]
struct PickedFile {
    name: String,
    /// The number of payload bytes that belong to this file, in header order.
    size: u64,
}

/// Shows the native file dialog, attached to the calling window, and answers the chosen files'
/// names and bytes as a raw frame whose header is `[{"name": string, "size": number}]` and whose
/// payload is the files' bytes one after another; an empty list when the person cancelled. This is
/// the fallback for a window that cannot open the web file dialog. Refuses with `limit` a choice
/// that exceeds the attachment limits before reading any file; the core still validates what the
/// interface then adds.
#[tauri::command(rename_all = "snake_case")]
pub async fn pick_attachment_files<R: Runtime>(
    window: WebviewWindow<R>,
    title: Option<String>,
) -> Result<Response, WorkbenchFailure> {
    let chosen = rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Attach files"))
        .set_parent(&window)
        .pick_files()
        .await
        .unwrap_or_default();
    let paths: Vec<PathBuf> = chosen
        .into_iter()
        .map(|file| file.path().to_path_buf())
        .collect();
    tauri::async_runtime::spawn_blocking(move || read_chosen(&paths))
        .await
        .map_err(|error| {
            failure(WorkbenchError::Unavailable(format!(
                "The chosen files could not be read: {error}"
            )))
        })?
        .map(Response::new)
        .map_err(failure)
}

/// Reads the chosen files into one answer frame, after checking their count and sizes.
fn read_chosen(paths: &[PathBuf]) -> Result<Vec<u8>, WorkbenchError> {
    if paths.len() > MAX_ATTACHMENTS {
        return Err(WorkbenchError::Limit(format!(
            "A message holds at most {MAX_ATTACHMENTS} attachments."
        )));
    }
    let mut total = 0_u64;
    for path in paths {
        let metadata = std::fs::metadata(path).map_err(|error| {
            WorkbenchError::Io(format!("{} could not be read: {error}", path.display()))
        })?;
        if !metadata.is_file() {
            return Err(WorkbenchError::InvalidInput(format!(
                "{} is not a file.",
                path.display()
            )));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(WorkbenchError::Limit(format!(
                "{} is larger than the {} MB an attachment can be.",
                path.display(),
                MAX_FILE_BYTES / (1024 * 1024)
            )));
        }
        total += metadata.len();
    }
    if total > MAX_TOTAL_BYTES {
        return Err(WorkbenchError::Limit(format!(
            "The files together are more than the {} MB a message can carry.",
            MAX_TOTAL_BYTES / (1024 * 1024)
        )));
    }
    let mut header = Vec::with_capacity(paths.len());
    let mut contents = Vec::with_capacity(paths.len());
    for path in paths {
        let bytes = std::fs::read(path).map_err(|error| {
            WorkbenchError::Io(format!("{} could not be read: {error}", path.display()))
        })?;
        header.push(PickedFile {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| {
                    WorkbenchError::InvalidInput(format!("{} has no file name.", path.display()))
                })?,
            size: bytes.len() as u64,
        });
        contents.push(bytes);
    }
    join_frame(&header, &contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(header: &str, payload: &[u8]) -> Vec<u8> {
        let mut bytes = u32::try_from(header.len()).unwrap().to_be_bytes().to_vec();
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    #[test]
    fn an_upload_frame_carries_its_header_and_every_payload_byte() {
        let body = frame(
            r#"{"draft_id":"d-1","expected_revision":3,"name":"shot é.png"}"#,
            &[0, 255, 7],
        );
        let (header, payload): (UploadHeader, _) = split_frame(&body).unwrap();
        assert_eq!(header.draft_id, "d-1");
        assert_eq!(header.expected_revision, 3);
        assert_eq!(header.name, "shot é.png");
        assert_eq!(payload, [0, 255, 7]);
    }

    #[test]
    fn a_damaged_upload_frame_is_refused_not_guessed() {
        let header = r#"{"draft_id":"d","expected_revision":1,"name":"a"}"#;
        let mut oversized = frame(header, &[]);
        oversized[..4].copy_from_slice(&u32::MAX.to_be_bytes());
        for body in [
            Vec::new(),
            vec![0, 0],
            oversized,
            frame("not json", &[1]),
            frame(r#"{"draft_id":"d","expected_revision":1}"#, &[1]),
            frame(
                r#"{"draft_id":"d","expected_revision":1,"name":"a","extra":1}"#,
                &[1],
            ),
        ] {
            assert!(
                matches!(
                    split_frame::<UploadHeader>(&body),
                    Err(WorkbenchError::InvalidInput(_))
                ),
                "{body:?}"
            );
        }
    }

    #[test]
    fn the_picker_answer_lists_each_file_before_their_bytes() {
        let directory = std::env::temp_dir().join(format!("ps-pick-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let (first, second) = (directory.join("a.txt"), directory.join("b.bin"));
        std::fs::write(&first, b"hello").unwrap();
        std::fs::write(&second, [9, 8]).unwrap();
        let answer = read_chosen(&[first, second]).unwrap();
        let (header, payload): (serde_json::Value, _) = split_frame(&answer).unwrap();
        assert_eq!(
            header,
            serde_json::json!([{"name": "a.txt", "size": 5}, {"name": "b.bin", "size": 2}])
        );
        assert_eq!(payload, b"hello\x09\x08");
        assert_eq!(
            split_frame::<serde_json::Value>(&read_chosen(&[]).unwrap()).unwrap(),
            (serde_json::json!([]), &[][..])
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_choice_over_the_limits_is_refused_before_reading() {
        let missing = |count: usize| vec![PathBuf::from("missing"); count];
        assert!(matches!(
            read_chosen(&missing(MAX_ATTACHMENTS + 1)),
            Err(WorkbenchError::Limit(_))
        ));
    }

    #[test]
    fn only_the_names_the_core_produces_are_opened() {
        for accepted in [
            "shot.png",
            "résumé (2).pdf",
            "a b",
            "archive.tar.gz",
            "_CON.txt",
        ] {
            assert_eq!(file_name(accepted).unwrap(), accepted);
        }
        for refused in [
            "", ".", "..", "..\\x", "a/b", "a\\b", "C:x", "x.", "x ", "x\u{7}", "x\u{0}",
        ] {
            assert!(file_name(refused).is_err(), "{refused:?}");
        }
        assert!(file_name(&"a".repeat(256)).is_err());
    }

    #[test]
    fn program_files_are_revealed_not_started() {
        for program in [
            "setup.EXE",
            "run.Bat",
            "x.lnk",
            "tool.app",
            "a.b.ps1",
            "x.jar",
        ] {
            assert!(starts_programs(program), "{program}");
        }
        for document in [
            "shot.png",
            "notes.txt",
            "a.pdf",
            "exe",
            "readme",
            "archive.zip",
        ] {
            assert!(!starts_programs(document), "{document}");
        }
    }
}
