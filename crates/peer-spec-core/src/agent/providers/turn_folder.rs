//! A long-lived provider process needs a stable scratch and read-only turn folder.
//! Keep them private to one provider and context. Each run retains its own evidence.
//!
//! Layout: `<data dir>/agent-workspaces/<context id>/<provider>-turn/`, beside the context's other
//! workspaces:
//!
//! - `scratch/`: the turns' scratch (D3): `TMPDIR`/`TEMP`/`TMP`, an added folder and an `Edit`
//!   allow rule. Kept between turns and removed with the context's workspace folder. Nothing
//!   reads it: it is never walked as part of a copy or a `new-specification` folder, so nothing
//!   in it becomes part of a proposal.
//! - `context/turn-context.json`: a copy of the current run's `turn-context.json`, written before
//!   each turn from the run's capture. The folder is added for reading only.
//! - `context/attachments/<run id>/`: a copy of the run's delivered attachments (the capture's
//!   `attachments/` folder), so the provider's file tools can open the files the turn lists. A
//!   turn's copy stays with the context, because the session may open an earlier turn's file
//!   later.
//!
//! Storage maintenance may remove the folder of a context without a workspace record between
//! turns; [`prepare`] makes it again with the same canonical paths, so a live process keeps
//! working.
use crate::WorkbenchError;
use crate::{files, platform};
use std::path::{Path, PathBuf};

/// Separate roots keep a provider switch from carrying over scratch files.
pub(super) enum Provider {
    Claude,
    Codex,
}
/// The turn context file's name, in the capture and in `context/`.
const TURN_CONTEXT: &str = "turn-context.json";
/// The folder of delivered attachments, in the capture and in `context/`.
const ATTACHMENTS: &str = "attachments";

/// The stable paths of one context's turns, canonical.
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
pub(super) fn folder(
    provider: Provider,
    data_directory: &Path,
    context_id: &str,
) -> Result<TurnFolder, WorkbenchError> {
    let name = match provider {
        Provider::Claude => "claude-turn",
        Provider::Codex => "codex-turn",
    };
    let root = crate::agent::workspace::context_directory(data_directory, context_id)?.join(name);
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
/// run's thread before the provider gets the turn. The capture's file is read-only and a copied
/// file keeps that access on Unix, so the previous turn's copy is replaced, never written into.
///
/// Errors: filesystem errors, and a capture without its turn context.
pub(super) fn prepare(
    mut folder: TurnFolder,
    capture: &Path,
) -> Result<TurnFolder, WorkbenchError> {
    files::replace_file(
        &files::open_root(&folder.context, None)?,
        TURN_CONTEXT,
        &std::fs::read(capture.join(TURN_CONTEXT))?,
    )?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::capture::write_captured;

    /// Every later turn of a context replaces the turn context the turn before it left, also a
    /// read-only copy that an earlier version made.
    #[test]
    fn a_later_turn_replaces_the_read_only_turn_context() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-turn-folder-{}", uuid::Uuid::new_v4()));
        let context_id = uuid::Uuid::new_v4().to_string();
        let turn = |run: &str, text: &str| {
            let capture = base.join("agent-runs").join(run).join("capture");
            std::fs::create_dir_all(&capture).unwrap();
            write_captured(&capture.join(TURN_CONTEXT), text.as_bytes()).unwrap();
            let folder = folder(Provider::Codex, &base, &context_id).unwrap();
            prepare(folder, &capture).unwrap().turn_context
        };
        let shared = turn("first", "first turn");
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), "first turn");
        assert_eq!(turn("second", "second turn"), shared);
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), "second turn");

        std::fs::remove_file(&shared).unwrap();
        write_captured(&shared, b"copy of an earlier version").unwrap();
        turn("third", "third turn");
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), "third turn");
        std::fs::remove_dir_all(base).unwrap();
    }
}
