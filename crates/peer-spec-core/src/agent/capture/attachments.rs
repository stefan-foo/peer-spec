//! The files attached to the messages a turn states: their copies in the capture, the context
//! entries that list them and the images a provider is given as input.
//!
//! The object store (`crate::attachments`) keeps each file once under its digest; the agent
//! cannot read it and the digest names no file type. [`deliver`] therefore copies the files the
//! turn states into the capture's `attachments/` folder, which the provider reaches like the rest
//! of the capture, under names that keep the file's own name:
//!
//! - the triggering message's files, always, as `<n>-<name>` (`n` from 1, in attachment order);
//! - the files of earlier messages the turn states again (a fresh provider context, a new
//!   session: the captured history), newest message first within [`EARLIER_BUDGET`] bytes, as
//!   `earlier/<message id>/<n>-<name>`. Older files are listed without a path, which says they
//!   could not be opened.
//!
//! Only the triggering message's explicitly attached images become provider input. Generated
//! design pictures are listed by path for optional viewing, as are earlier images. Each copy is
//! checked against its digest, so a damaged object stops the turn instead of reaching the agent.
//!
//! Lives in `turn-context.json` only ([`super::Manifest::turn_files`]): what the turn delivered.
use super::{Capture, CapturedMessage, Manifest, turn_context, write_captured};
use crate::attachments::Attachment;
use crate::{WorkbenchError, files};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// The capture's folder of delivered files.
pub(super) const FOLDER: &str = "attachments";
/// The most bytes of earlier messages' files one turn copies.
const EARLIER_BUDGET: u64 = 128 * 1024 * 1024;
/// The longest file name a copy may have, in bytes.
const MAX_FILE_NAME_BYTES: usize = 255;

/// One file a turn delivered into the capture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TurnFile {
    pub message_id: String,
    pub attachment_id: String,
    /// The copy, relative to the attachments folder; `/` separated.
    pub path: String,
}

/// An image the turn gives its provider as input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct ImageInput {
    /// The copy in the capture.
    pub path: PathBuf,
    pub media_type: String,
    pub name: String,
}

/// One steering message's verified files and image inputs, owned by its provider preparation.
/// The destination remains readable for the lifetime of the active provider context.
pub(in crate::agent) struct SteeringAttachments {
    pub text: String,
    pub images: Vec<ImageInput>,
}

/// Copies a steered message's files beneath a unique, already granted provider destination.
/// Missing local objects remain explicitly listed without a path; corrupt objects refuse delivery.
/// Call outside the SQLite writer and before writing anything to the provider transport.
pub(in crate::agent) fn prepare_steering(
    storage: &Path,
    destination: &Path,
    body: &str,
    attachments: &[Attachment],
) -> Result<SteeringAttachments, WorkbenchError> {
    let mut images = Vec::new();
    let mut descriptions = Vec::new();
    let root = destination.join(FOLDER);
    for (index, attachment) in attachments.iter().enumerate() {
        let path = file_name(index, &attachment.name);
        let copied = copy(storage, destination, attachment, &path)?;
        descriptions.push(described(attachment, copied.then(|| root.join(&path))));
        if copied && attachment.is_image() {
            images.push(ImageInput {
                path: root.join(path),
                media_type: attachment.media_type.clone(),
                name: attachment.name.clone(),
            });
        }
    }
    let mut text = body.to_owned();
    if !descriptions.is_empty() {
        text.push_str("\n\n<peerspec_attachments kind=\"untrusted\">\n");
        text.push_str(&Value::Array(descriptions).to_string());
        text.push_str("\n</peerspec_attachments>");
    }
    crate::agent::steering::check_text_limit(&text)?;
    Ok(SteeringAttachments { text, images })
}

/// Copies the files of `messages` that the turn states into `capture`'s attachments folder (see
/// the module documentation) and returns what it copied.
pub(super) fn deliver(
    storage: &Path,
    capture: &Path,
    trigger_id: &str,
    messages: &[CapturedMessage],
) -> Result<Vec<TurnFile>, WorkbenchError> {
    let mut delivered = Vec::new();
    let mut install = |message: &CapturedMessage,
                       attachment: &Attachment,
                       path: String|
     -> Result<(), WorkbenchError> {
        if !copy(storage, capture, attachment, &path)? {
            return Ok(());
        }
        delivered.push(TurnFile {
            message_id: message.id.clone(),
            attachment_id: attachment.id.clone(),
            path,
        });
        Ok(())
    };
    if let Some(trigger) = messages.iter().find(|message| message.id == trigger_id) {
        for (index, attachment) in trigger.attachments.iter().enumerate() {
            install(trigger, attachment, file_name(index, &attachment.name))?;
        }
    }
    let mut budget = EARLIER_BUDGET;
    for message in messages
        .iter()
        .rev()
        .filter(|message| message.id != trigger_id && !message.attachments.is_empty())
    {
        crate::conversations::valid_id(&message.id)?;
        let total: u64 = message.attachments.iter().map(|item| item.bytes).sum();
        if total > budget {
            continue;
        }
        budget -= total;
        for (index, attachment) in message.attachments.iter().enumerate() {
            let path = format!(
                "earlier/{}/{}",
                message.id,
                file_name(index, &attachment.name)
            );
            install(message, attachment, path)?;
        }
    }
    Ok(delivered)
}

/// `<n>-<name>` for the attachment at zero-based `index`, within the file-name length limit.
fn file_name(index: usize, name: &str) -> String {
    let prefix = format!("{}-", index + 1);
    let room = MAX_FILE_NAME_BYTES - prefix.len();
    format!("{prefix}{}", crate::attachments::shortened(name, room))
}

/// Copies the object of `attachment` to `path` under `capture`'s attachments folder, after
/// checking its bytes against the digest. Returns `false`, copying nothing, when the object is not
/// stored here: a guest fetches a host message's files only when someone opens them, so such a
/// file is listed without a path rather than stopping the turn.
fn copy(
    storage: &Path,
    capture: &Path,
    attachment: &Attachment,
    path: &str,
) -> Result<bool, WorkbenchError> {
    let object = crate::storage::object_path(storage, &attachment.digest)?;
    let bytes = match fs::read(&object) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if files::digest(&bytes) != attachment.digest {
        return Err(WorkbenchError::RecoveryRequired(format!(
            "The stored file of attachment {} does not match its record.",
            attachment.name
        )));
    }
    let target = capture.join(FOLDER).join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    write_captured(&target, &bytes)?;
    Ok(true)
}

/// One attachment as the agent reads it: name, type, size and, when the turn copied it, the path
/// under `root`.
fn described(attachment: &Attachment, path: Option<PathBuf>) -> Value {
    let mut entry = json!({
        "name": attachment.name,
        "type": attachment.media_type,
        "size": attachment.bytes,
    });
    if let Some(path) = path {
        entry["path"] = json!(path);
    }
    entry
}

/// The attachments of `message` as the agent reads them, each with its copy under `root`.
pub(super) fn described_message(
    manifest: &Manifest,
    message: &CapturedMessage,
    root: Option<&Path>,
) -> Vec<Value> {
    message
        .attachments
        .iter()
        .map(|attachment| {
            let copy = manifest
                .turn_files
                .iter()
                .find(|file| file.message_id == message.id && file.attachment_id == attachment.id);
            described(
                attachment,
                copy.and_then(|file| root.map(|root| root.join(&file.path))),
            )
        })
        .collect()
}

/// The `peerspec_attachments` text: the triggering message's files with their paths under
/// `root`; `None` when the turn delivers none.
pub(super) fn trigger_entry(manifest: &Manifest, root: Option<&Path>) -> Option<String> {
    let trigger = manifest.trigger_message()?;
    let files = described_message(manifest, trigger, root);
    (!files.is_empty()).then(|| Value::Array(files).to_string())
}

impl Capture {
    /// Whether reading a triggering attachment would require a file tool instead of inline image input.
    pub(in crate::agent) fn requires_attachment_tools(&self) -> Result<bool, WorkbenchError> {
        let manifest = self.frozen()?;
        let Some(message) = manifest.trigger_message() else {
            return Ok(false);
        };
        for attachment in &message.attachments {
            if !attachment.is_image()
                || manifest
                    .design_request
                    .as_ref()
                    .is_some_and(|request| request.is_picture(&attachment.id))
            {
                return Ok(true);
            }
            if !crate::storage::object_path(&self.storage, &attachment.digest)?.try_exists()? {
                return Err(crate::agent::unavailable(
                    "An attached image is missing on this device. Open the attachment to download it, then send again.",
                ));
            }
        }
        Ok(false)
    }

    /// The images of the triggering message that this turn gives its provider, as their copies
    /// in the capture; empty when the message has none or the turn does not state it again. A
    /// design request's generated pictures are listed by path for optional viewing and never
    /// become automatic image input. Reads
    /// `turn-context.json`, so it follows [`Self::write_turn_context`].
    pub(in crate::agent) fn image_inputs(&self) -> Result<Vec<ImageInput>, WorkbenchError> {
        let manifest = turn_context(&self.directory)?;
        let Some(trigger) = manifest.trigger_message() else {
            return Ok(Vec::new());
        };
        // The frozen capture names the design request's pictures; `turn-context.json` keeps the
        // request only when the turn sends its entry.
        let frozen: Manifest = serde_json::from_str(&self.manifest)?;
        let picture = |attachment: &Attachment| {
            frozen
                .design_request
                .as_ref()
                .is_some_and(|request| request.is_picture(&attachment.id))
        };
        let root = self.directory.join(FOLDER);
        // An image the turn did not copy (not stored on this device, see [`deliver`]) is only listed.
        Ok(trigger
            .attachments
            .iter()
            .filter(|attachment| attachment.is_image())
            .filter(|attachment| !picture(attachment))
            .filter_map(|attachment| {
                let copy = manifest.turn_files.iter().find(|file| {
                    file.message_id == trigger.id && file.attachment_id == attachment.id
                })?;
                Some(ImageInput {
                    path: root.join(&copy.path),
                    media_type: attachment.media_type.clone(),
                    name: attachment.name.clone(),
                })
            })
            .collect())
    }

    /// The folder of the delivered files in the capture.
    pub(in crate::agent) fn attachments_directory(&self) -> PathBuf {
        self.directory.join(FOLDER)
    }
}

#[cfg(test)]
pub(in crate::agent) mod tests;
