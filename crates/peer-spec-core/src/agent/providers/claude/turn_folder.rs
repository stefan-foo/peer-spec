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

/// The stable paths of one context's Claude Code turns, canonical.
pub(in crate::agent) struct TurnFolder {
    pub scratch: PathBuf,
    /// The folder added for reading that holds [`Self::turn_context`].
    pub context: PathBuf,
    pub turn_context: PathBuf,
}

/// Makes the context's folder and copies `capture`'s `turn-context.json` into it. Runs on the
/// run's thread before the provider gets the turn.
///
/// Errors: filesystem errors, and a capture without its turn context.
pub(in crate::agent) fn prepare(
    data_directory: &Path,
    context_id: &str,
    capture: &Path,
) -> Result<TurnFolder, WorkbenchError> {
    let root = crate::agent::workspace::context_directory(data_directory, context_id)?.join(FOLDER);
    let scratch = root.join("scratch");
    let context = root.join("context");
    std::fs::create_dir_all(&scratch)?;
    std::fs::create_dir_all(&context)?;
    let scratch = platform::canonicalize(&scratch)?;
    let context = platform::canonicalize(&context)?;
    let turn_context = context.join(TURN_CONTEXT);
    std::fs::copy(capture.join(TURN_CONTEXT), &turn_context)?;
    Ok(TurnFolder {
        scratch,
        context,
        turn_context,
    })
}
