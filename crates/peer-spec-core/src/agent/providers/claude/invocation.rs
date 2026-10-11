//! The versioned invocation contract of a Claude Code turn (SPEC-010 REQ-066.5, SCN-196, SCN-244).
//!
//! **Contract 1** (tested with Claude Code 2.1.293): one process per turn, started without a
//! shell in the run's scratch directory with `TMPDIR`/`TEMP`/`TMP` there too (the shared process
//! owner sets them), as
//!
//! ```text
//! claude -p --input-format stream-json --output-format stream-json --verbose
//!   --include-partial-messages --permission-mode dontAsk --restricted --strict-mcp-config
//!   --model <id> --effort <level> --tools Read,Grep,Glob
//!   --add-dir <working directory> --add-dir <repository root> --add-dir <capture>
//!   --append-system-prompt <instructions> --json-schema <output schema>
//!   --settings <{"permissions":{"deny":[Read(...) for each denied location]}}>
//!   (--session-id <new uuid> | --resume <session id>)
//! ```
//!
//! with `DISABLE_TELEMETRY=1` and `DISABLE_ERROR_REPORTING=1` added to the user's environment.
//! `--restricted` removes every command-running tool and web fetch, ignores user, project and
//! local settings files (their hooks, MCP servers and `env` blocks), confines the file tools to
//! the working directories and refuses bypass permissions; `--strict-mcp-config` with no
//! `--mcp-config` starts no MCP server. The tools are read-only, so a turn cannot write anywhere
//! (E13). Managed settings still apply; what they add shows in `system/init` and refuses the turn
//! (`stream::verify_init`).
//!
//! Never passed: `--bare` (it changes authentication), `--dangerously-skip-permissions`,
//! `--no-session-persistence` (resuming depends on Claude Code's own session),
//! `--fallback-model`. No authentication or configuration-location variable is set or removed
//! (REQ-064.5).
use crate::agent::policy::ContainmentPolicy;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The version of this contract, recorded in each context's boundary.
pub(in crate::agent) const CONTRACT_VERSION: u32 = 1;
/// The tools a turn may use.
pub(in crate::agent) const TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];
/// The permission mode every turn passes explicitly: anything not allowed is denied, never asked.
pub(in crate::agent) const PERMISSION_MODE: &str = "dontAsk";

/// Which session a turn continues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Session {
    /// A new session with this identity, chosen by Peer Spec.
    New(String),
    /// The bound session of the context.
    Resume(String),
}

impl Session {
    /// The session identity `system/init` must report.
    pub(in crate::agent) fn id(&self) -> &str {
        match self {
            Self::New(id) | Self::Resume(id) => id,
        }
    }
}

/// Everything one turn's command line is built from.
pub(in crate::agent) struct Invocation<'a> {
    pub executable: &'a Path,
    pub model: &'a str,
    pub effort: &'a str,
    pub session: &'a Session,
    /// Readable directories besides the scratch working directory.
    pub readable: [&'a Path; 3],
    pub instructions: &'a str,
    pub schema: &'a Value,
    pub policy: &'a ContainmentPolicy,
}

impl Invocation<'_> {
    /// The command of the module documentation; the caller's process owner adds the working
    /// directory, the temporary-file variables and stdio.
    pub(in crate::agent) fn command(&self) -> Command {
        let tools = TOOLS.join(",");
        let mut command = Command::new(self.executable);
        command.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            PERMISSION_MODE,
            "--restricted",
            "--strict-mcp-config",
            "--model",
            self.model,
            "--effort",
            self.effort,
            "--tools",
            tools.as_str(),
        ]);
        for directory in self.readable {
            command.arg("--add-dir").arg(directory);
        }
        command
            .arg("--append-system-prompt")
            .arg(self.instructions)
            .arg("--json-schema")
            .arg(self.schema.to_string())
            .arg("--settings")
            .arg(settings(self.policy).to_string());
        match self.session {
            Session::New(id) => command.arg("--session-id").arg(id),
            Session::Resume(id) => command.arg("--resume").arg(id),
        };
        opt_out(&mut command);
        command
    }
}

/// Adds Claude Code's documented telemetry and error-reporting opt-outs (REQ-068.1, E6). Nothing
/// else in the user's environment changes.
pub(in crate::agent) fn opt_out(command: &mut Command) {
    command
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1");
}

/// The inline `--settings` of a turn: one `Read` deny rule pair per denied location of the
/// policy. Claude Code applies `Read` rules to its search tools too.
pub(in crate::agent) fn settings(policy: &ContainmentPolicy) -> Value {
    let denied: Vec<PathBuf> = match policy {
        ContainmentPolicy::Initial => Vec::new(),
        ContainmentPolicy::CredentialCatalog(catalog) => catalog.denied_reads.clone(),
    };
    let rules: Vec<String> = denied
        .iter()
        .flat_map(|path| {
            let rule = rule_path(path);
            [format!("Read({rule})"), format!("Read({rule}/**)")]
        })
        .collect();
    json!({"permissions": {"deny": rules}})
}

/// `path` in Claude Code's rule form for an absolute path: `//` then the path with forward
/// slashes; a Windows drive `C:\x` becomes `//c/x`.
fn rule_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let bytes = text.as_bytes();
    let posix = if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        format!("/{}{}", (bytes[0] as char).to_ascii_lowercase(), &text[2..])
    } else {
        text
    };
    format!("/{}", posix.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_rules_use_the_absolute_rule_form_on_every_os() {
        assert_eq!(rule_path(Path::new("/Users/a/.ssh")), "//Users/a/.ssh");
        assert_eq!(rule_path(Path::new(r"C:\Users\a\.aws")), "//c/Users/a/.aws");
        let catalog =
            ContainmentPolicy::CredentialCatalog(crate::agent::policy::CredentialCatalog {
                denied_reads: vec![PathBuf::from("/home/a/.ssh")],
            });
        assert_eq!(
            settings(&catalog),
            json!({"permissions": {"deny": ["Read(//home/a/.ssh)", "Read(//home/a/.ssh/**)"]}})
        );
        assert_eq!(
            settings(&ContainmentPolicy::Initial),
            json!({"permissions": {"deny": []}})
        );
    }
}
