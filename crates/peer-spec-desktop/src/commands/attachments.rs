//! Composer attachments: adding bytes to a draft, removing one, reading one back and opening one
//! in the system's default application. The core owns every rule (type detection, limits, draft
//! revisions, which digests are served, name sanitizing, which types are only revealed); these
//! commands move bytes across the IPC boundary and the file system.
//!
//! # Bytes over IPC
//!
//! Tauri's Isolation pattern carries raw binary bodies (the isolation frame encrypts them with the
//! content type `application/octet-stream`), so file bytes travel as bytes, never as JSON number
//! arrays or base64. A raw call has no named arguments, so the body is one **frame**:
//! `u32` big-endian length *N* of a UTF-8 JSON header, the header, then the payload.
//! `desktop/src/ipc/attachments.ts` writes it.

use std::path::{Path, PathBuf};

use peer_spec_core::conversations::Draft;
use peer_spec_core::references::is_reveal_only;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::Deserialize;
use tauri::State;
use tauri::ipc::{InvokeBody, Request, Response};

use super::{failure, submit, workbench};
use crate::content::{attachment_object, read_attachment};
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
    let (_, bytes) = read_attachment(workbench(&launched)?, digest)
        .await
        .map_err(failure)?;
    Ok(Response::new(bytes))
}

/// Opens the attachment `digest` in the system's default application, from a copy named like the
/// attachment (the core's sanitized name) under the temporary directory, so the stored object is
/// never opened for editing. A file type that runs programs ([`is_reveal_only`]) is shown in the
/// file manager instead of being started.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_attachment(
    launched: State<'_, LaunchedWorkbench>,
    digest: String,
) -> Result<(), WorkbenchFailure> {
    let object = attachment_object(&workbench(&launched)?, &digest)
        .await
        .map_err(failure)?;
    // Copying and the shell call can wait on the disk and the file manager, so they run off the
    // async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        let copy = open_copy(&object.path, &digest, &object.name)?;
        let action = if is_reveal_only(Path::new(&object.name)) {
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
}
