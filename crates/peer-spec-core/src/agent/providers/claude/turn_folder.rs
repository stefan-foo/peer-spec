//! The per-context folder of Claude Code turns (SPEC-026 D10): what a long-lived process is
//! started with must outlive one run, so a Claude Code context gets stable paths instead of the
//! run's own scratch and capture.
//!
//! Layout: `<data dir>/agent-workspaces/<context id>/claude-turn/`, beside the context's other
//! workspaces:
//!
//! - `scratch/`: the turns' scratch (D3): `TMPDIR`/`TEMP`/`TMP`, an added folder and an `Edit`
//!   allow rule. Kept between turns and removed with the context's workspace folder. Nothing
//!   reads it: it is never walked as part of a copy or a `new-specification` folder, so nothing
//!   in it becomes part of a proposal.
//! - `context/turn-context.json`: a copy of the current run's `turn-context.json`, written before
//!   each turn from the run's capture, which stays the run's evidence and is not given to Claude
//!   Code. The folder is added for reading only.
//! - `context/attachments/<run id>/`: a copy of the run's delivered attachments (the capture's
//!   `attachments/` folder), so Claude Code's file tools can open the files the turn lists. A
//!   turn's copy stays with the context, because the session may open an earlier turn's file
//!   later.
//!
//! Storage maintenance may remove the folder of a context without a workspace record between
//! turns; [`prepare`] makes it again with the same canonical paths, so a live process keeps
//! working.
use crate::WorkbenchError;
use crate::platform;
use std::path::{Path, PathBuf};

/// The folder's name inside the context's workspace folder.
const FOLDER: &str = "claude-turn";
/// The turn context file's name, in the capture and in `context/`.
const TURN_CONTEXT: &str = "turn-context.json";
/// The folder of delivered attachments, in the capture and in `context/`.
const ATTACHMENTS: &str = "attachments";

/// The stable paths of one context's Claude Code turns, canonical.
pub(in crate::agent) struct TurnFolder {
    pub scratch: PathBuf,
    /// The folder added for reading that holds [`Self::turn_context`].
    pub context: PathBuf,
    pub turn_context: PathBuf,
    /// This turn's copy of the delivered attachments; may not exist (a turn without any, or no
    /// turn).
    pub attachments: PathBuf,
}

/// The context's folder, made when it is missing: its scratch and the folder added for reading,
/// without a turn's context (Compact now sends no turn).
///
/// Errors: filesystem errors.
pub(in crate::agent) fn folder(
    data_directory: &Path,
    context_id: &str,
) -> Result<TurnFolder, WorkbenchError> {
    let root = crate::agent::workspace::context_directory(data_directory, context_id)?.join(FOLDER);
    let scratch = root.join("scratch");
    let context = root.join("context");
    std::fs::create_dir_all(&scratch)?;
    std::fs::create_dir_all(&context)?;
    let scratch = platform::canonicalize(&scratch)?;
    let context = platform::canonicalize(&context)?;
    Ok(TurnFolder {
        turn_context: context.join(TURN_CONTEXT),
        attachments: context.join(ATTACHMENTS),
        scratch,
        context,
    })
}

/// Makes the context's [`folder`] and copies `capture`'s `turn-context.json` into it. Runs on the
/// run's thread before the provider gets the turn.
///
/// Errors: filesystem errors, and a capture without its turn context.
pub(in crate::agent) fn prepare(
    data_directory: &Path,
    context_id: &str,
    capture: &Path,
) -> Result<TurnFolder, WorkbenchError> {
    let mut folder = folder(data_directory, context_id)?;
    std::fs::copy(capture.join(TURN_CONTEXT), &folder.turn_context)?;
    let run = capture
        .parent()
        .and_then(Path::file_name)
        .ok_or_else(|| WorkbenchError::RecoveryRequired("The capture has no run folder.".into()))?;
    folder.attachments = folder.context.join(ATTACHMENTS).join(run);
    let delivered = capture.join(ATTACHMENTS);
    if delivered.is_dir() {
        copy_tree(&delivered, &folder.attachments)?;
    }
    Ok(folder)
}

/// Copies the files below `from` to `to`, keeping their layout. Existing copies (a turn that
/// prepares again) are left as they are: delivered files never change.
fn copy_tree(from: &Path, to: &Path) -> Result<(), WorkbenchError> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if !target.try_exists()? {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
