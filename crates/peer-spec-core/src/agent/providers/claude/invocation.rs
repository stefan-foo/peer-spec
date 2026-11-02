//! The versioned invocation contract of a Claude Code turn (SPEC-010 REQ-066.5, SPEC-016 DD-08).
//!
//! **Contract 2** (proven with Claude Code 2.1.296 on Windows, SPEC-016 evidence "T7"): one
//! process per agent context that serves its turns (SPEC-026 D10, `live`), started without a
//! shell in the turn's working directory (the context's workspace when the run holds one, else
//! the repository context's working directory) with `TMPDIR`/`TEMP`/`TMP` in the context's
//! stable scratch (`turn_folder`; the shared process owner sets them), as
//!
//! ```text
//! claude -p --input-format stream-json --output-format stream-json --verbose
//!   --include-partial-messages --permission-mode (default | auto) --restricted --strict-mcp-config
//!   [--mcp-config <the extensions' MCP servers>]
//!   --model <id> --effort <level> --tools <the turn's tools>
//!   --permission-prompt-tool stdio
//!   --add-dir <repository root> --add-dir <turn context folder> --add-dir <scratch>
//!   [--add-dir <new-specification>] [--add-dir <each file system root> (full access)]
//!   --append-system-prompt <instructions> --settings <the turn's settings>
//!   (--session-id <new uuid> | --resume <session id>)
//! ```
//!
//! with `DISABLE_TELEMETRY=1` and `DISABLE_ERROR_REPORTING=1` added to the user's environment.
//! The final answer is the `result` line's plain Markdown `result` text; no output schema is
//! passed (SPEC-026 D1). The [`Grant`] decides the tools and the settings; every turn also names
//! `AskUserQuestion`, and `WebSearch` and `WebFetch` with allow rules while web access is on
//! ([`turn_tools`], SPEC-026 D5, D6). The turn admits `AskUserQuestion` through a PreToolUse hook
//! it registers on stdin (`turn`, probe 3). The permission mode follows the auto review setting
//! ([`PermissionMode`]): `default` asks through `--permission-prompt-tool stdio` for every call no
//! rule allows, and the turn shows that request to the person as an approval
//! (`agent::approvals`); `auto` lets Claude Code's classifier decide it instead. Every grant
//! denies the policy's credential locations with `Read` rules (Claude Code applies them to its
//! search tools too). One `Edit` allow rule per writable folder (the workspace or
//! the selected project, or historical `new-specification`, and scratch in every grant) lets Edit and Write
//! change them without asking. `Edit` and `Write` deny rules for the repository and the turn
//! context folder keep the canonical specification out of reach in specification discussions: deny rules win
//! over an approval and over the classifier, so canonical files change only through reviewed
//! acceptance. A turn whose writable folder lies inside one of them cannot be protected that way
//! and is refused ([`Invocation::verify_protected`]). Under the former `dontAsk` contract a
//! junction inside the workspace, another case, an 8.3 short name or another separator spelling
//! of a path outside it was refused (proven); the deny rules use the same rule form.
//! `--restricted` stays in every grant: it removes the command-running tools that `--tools` does
//! not name, ignores user, project and local settings files (their hooks, MCP servers and `env`
//! blocks), confines the file tools to the working directories and refuses bypass permissions;
//! under full access every file system root is a working directory, so the file tools read
//! anywhere but the denied locations, while an edit outside the writable folders is refused by the
//! turn (`turn`), so the canonical files still change only through reviewed acceptance;
//! `--strict-mcp-config` starts no MCP server besides those of `--mcp-config`, which is passed only
//! when an active extension gives agents tools (SPEC-031 §5): `{"mcpServers": {...}}` with one stdio
//! server `peerspec-<id>` per such extension, whose tools the settings allow
//! (`mcp__peerspec-<id>__*`). Without one, no `--mcp-config` is passed and no MCP server starts.
//! Managed settings still apply; what they add shows in `system/init` and refuses the turn
//! (`stream::verify_init`).
//!
//! **Model discovery** (SPEC-021 D7) starts the same program with the same environment and the
//! same leading arguments, without what belongs to one turn (`--model`, `--effort`, `--add-dir`,
//! `--append-system-prompt`, `--settings`, the session), with the read tools
//! ([`discovery_command`]). The program's model list depends on that environment
//! (`DISABLE_TELEMETRY` switches it), so discovery lists what a turn can use.
//!
//! Never passed: `--bare` (it changes authentication), `--dangerously-skip-permissions`,
//! `--no-session-persistence` (resuming depends on Claude Code's own session),
//! `--fallback-model`. No authentication or configuration-location variable is set or removed
//! (REQ-064.5).
use crate::agent::extensions::McpServer;
use crate::agent::policy::ContainmentPolicy;
use crate::agent::providers::EditingMeans;
use crate::platform::{self, CommandSandbox};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// The version of this contract, recorded in each context's boundary.
pub(in crate::agent) const CONTRACT_VERSION: u32 = 2;
/// The permission mode a Claude Code process is started with, passed explicitly and verified in
/// `system/init` (`stream::verify_init`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum PermissionMode {
    /// `dontAsk`: anything no rule allows is refused without asking. Model discovery, which runs
    /// no turn.
    DontAsk,
    /// `default`: anything no rule allows is asked through the permission prompt tool, and the
    /// person decides it in the discussion. A turn in the ask approval mode.
    Default,
    /// `default` with every file system root added as a working directory, so the file tools
    /// read anywhere but the denied locations; Peer Spec allows what no rule allows. A turn in
    /// the full access approval mode. Switching to or from it starts the process again.
    FullAccess,
    /// `auto`: Claude Code's classifier decides what no rule allows. A turn in the auto review
    /// approval mode; it needs a plan and model that offer auto mode.
    Auto,
}

impl PermissionMode {
    /// The mode of a discussion turn with Claude Code's approval `mode`.
    pub(in crate::agent) fn for_turn(mode: crate::agent::ApprovalMode) -> Self {
        match mode {
            crate::agent::ApprovalMode::AutoReview => Self::Auto,
            crate::agent::ApprovalMode::Ask => Self::Default,
            crate::agent::ApprovalMode::FullAccess => Self::FullAccess,
        }
    }

    /// The value of `--permission-mode` and of `system/init`'s `permissionMode`.
    pub(in crate::agent) fn as_str(self) -> &'static str {
        match self {
            Self::DontAsk => "dontAsk",
            Self::Default | Self::FullAccess => "default",
            Self::Auto => "auto",
        }
    }
}
/// The question tool every turn names (SPEC-026 D5).
pub(in crate::agent) const ASK_USER_QUESTION: &str = "AskUserQuestion";
/// The web tools a turn names while web access is on (SPEC-026 D6).
const WEB_TOOLS: [&str; 2] = ["WebSearch", "WebFetch"];

/// The exact tools a turn names in `--tools` and `system/init` must report: `grant`'s, the
/// question tool, and the web tools when `web` is on.
pub(in crate::agent) fn turn_tools(grant: Grant<'_>, web: bool) -> Vec<&'static str> {
    let mut tools = grant.tools().to_vec();
    tools.push(ASK_USER_QUESTION);
    if web {
        tools.extend(WEB_TOOLS);
    }
    tools
}

/// Which session a turn continues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Session {
    /// A new session with this identity, chosen by Peer Spec.
    New(String),
    /// The bound session of the context.
    Resume(String),
    /// A copy of the session `parent` under the new identity `new`, chosen by Peer Spec: a side
    /// chat's first context (SPEC-033 REQ-255, D18). The parent session is left unchanged.
    Fork { parent: String, new: String },
}

impl Session {
    /// The session identity `system/init` must report: for a fork, the copy's.
    pub(in crate::agent) fn id(&self) -> &str {
        match self {
            Self::New(id) | Self::Resume(id) | Self::Fork { new: id, .. } => id,
        }
    }
}

/// The tools of a model discovery, which changes nothing.
const READ_TOOLS: &[&str] = &["Read", "Grep", "Glob"];

/// What a Claude Code turn may change (SPEC-016 DD-08, SPEC-026 D2, D3). Chosen per turn from the
/// run's writable folder (its private copy, selected project or historical creation folder)
/// and the user's "Allow Claude Code to run commands" setting, so a changed setting applies from
/// the next turn: a session resumes with another tool set (proven), and the grant is not part of
/// the context's boundary. Every grant may write the run's scratch with the edit tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Grant<'a> {
    /// A run without a writable folder: Edit and Write confined to scratch.
    ScratchOnly { scratch: &'a Path },
    /// Edit and Write confined to the writable folder and scratch; no command can delete or
    /// rename a file.
    EditTools {
        workspace: &'a Path,
        scratch: &'a Path,
    },
    /// The edit tools and Bash. `sandbox` confines Bash's writes to the workspace and temporary
    /// folders; without one (Windows) Bash runs unconfined, as the user accepted.
    Commands {
        workspace: &'a Path,
        scratch: &'a Path,
        sandbox: Option<CommandSandbox>,
    },
}

impl<'a> Grant<'a> {
    /// The grant of a turn that may write `workspace` (if any) and `scratch`, with the commands
    /// setting `commands`, on this OS. `readable` are the folders added for reading only (the
    /// repository and the turn context folder).
    pub(in crate::agent) fn for_turn(
        workspace: Option<&'a Path>,
        scratch: &'a Path,
        commands: bool,
        readable: [&Path; 2],
    ) -> Self {
        Self::with_sandbox(
            workspace,
            scratch,
            commands,
            platform::command_sandbox(),
            readable,
        )
    }

    /// [`Self::for_turn`] with the platform's command sandbox given. A sandbox denies writes to
    /// the readable folders as a whole, so it cannot confine commands to a workspace that lies
    /// inside one of them (a data directory inside the repository): such a turn keeps the edit
    /// tools only, rather than leave the rest of that folder writable for commands.
    fn with_sandbox(
        workspace: Option<&'a Path>,
        scratch: &'a Path,
        commands: bool,
        sandbox: Option<CommandSandbox>,
        readable: [&Path; 2],
    ) -> Self {
        match workspace {
            None => Self::ScratchOnly { scratch },
            Some(workspace)
                if commands
                    && (sandbox.is_none()
                        || !readable.iter().any(|folder| workspace.starts_with(folder))) =>
            {
                Self::Commands {
                    workspace,
                    scratch,
                    sandbox,
                }
            }
            Some(workspace) => Self::EditTools { workspace, scratch },
        }
    }

    /// The exact tools `--tools` names and `system/init` must report.
    pub(in crate::agent) fn tools(self) -> &'static [&'static str] {
        match self {
            Self::ScratchOnly { .. } | Self::EditTools { .. } => {
                &["Read", "Grep", "Glob", "Edit", "Write"]
            }
            Self::Commands { .. } => &["Read", "Grep", "Glob", "Edit", "Write", "Bash"],
        }
    }

    /// How the turn's agent can change its workspace. A scratch-only grant has no workspace, so
    /// its means are never stated; it reports the narrowest.
    pub(in crate::agent) fn editing_means(self) -> EditingMeans {
        match self {
            Self::ScratchOnly { .. } | Self::EditTools { .. } => EditingMeans::EditTools,
            Self::Commands {
                sandbox: Some(_), ..
            } => EditingMeans::ConfinedCommands,
            Self::Commands { sandbox: None, .. } => EditingMeans::UnconfinedCommands,
        }
    }

    /// The folders the edit tools may write: the workspace, if any, and scratch.
    pub(in crate::agent) fn writable(self) -> Vec<&'a Path> {
        match self {
            Self::ScratchOnly { scratch } => vec![scratch],
            Self::EditTools { workspace, scratch }
            | Self::Commands {
                workspace, scratch, ..
            } => {
                vec![workspace, scratch]
            }
        }
    }
}

/// Everything one turn's command line is built from.
pub(in crate::agent) struct Invocation<'a> {
    pub executable: &'a Path,
    pub model: &'a str,
    pub effort: &'a str,
    pub session: &'a Session,
    /// The repository root, readable besides the working directory.
    pub repository: &'a Path,
    /// The context's folder holding the current turn's `turn-context.json`, readable besides the
    /// working directory (`turn_folder`). No run's capture is added: it changes every run.
    pub context: &'a Path,
    /// The context's scratch, writable under every grant (D3).
    pub scratch: &'a Path,
    /// A project discussion's `new-specification` folder, added besides the working directory
    /// (D2); `None` in a specification discussion, whose workspace is the working directory.
    pub new_specification: Option<&'a Path>,
    /// Direct project turns omit the enclosing repository from edit grants and added folders.
    pub project_directory: Option<&'a Path>,
    pub instructions: &'a str,
    pub policy: &'a ContainmentPolicy,
    pub grant: Grant<'a>,
    /// Whether the turn gets the web tools and, where a command sandbox confines Bash, the
    /// network for its commands (SPEC-026 D6).
    pub web: bool,
    /// The turn's permission mode: who decides what no rule allows.
    pub permission_mode: PermissionMode,
    /// The extensions' MCP servers (SPEC-031 §5); none without an extension that has agent tools.
    pub mcp_servers: &'a [McpServer],
    /// A side chat's parent's private workspace, denied to the edit tools and, where a command
    /// sandbox confines Bash, to its writes (SPEC-033 REQ-255.6); `None` outside a side chat.
    pub parent_workspace: Option<&'a Path>,
}

impl Invocation<'_> {
    /// The command of the module documentation; the caller's process owner adds the working
    /// directory, the temporary-file variables and stdio.
    pub(in crate::agent) fn command(&self) -> Command {
        let tools = turn_tools(self.grant, self.web).join(",");
        let mut command = headless(self.executable, self.permission_mode);
        if !self.mcp_servers.is_empty() {
            command
                .arg("--mcp-config")
                .arg(mcp_config(self.mcp_servers).to_string());
        }
        command.args([
            "--model",
            self.model,
            "--effort",
            self.effort,
            "--tools",
            tools.as_str(),
            "--permission-prompt-tool",
            "stdio",
        ]);
        for directory in self
            .project_directory
            .is_none()
            .then_some(self.repository)
            .into_iter()
            .chain([self.context, self.scratch])
            .chain(self.new_specification)
        {
            command.arg("--add-dir").arg(directory);
        }
        if self.permission_mode == PermissionMode::FullAccess {
            for root in platform::filesystem_roots() {
                command.arg("--add-dir").arg(root);
            }
        }
        command
            .arg("--append-system-prompt")
            .arg(self.instructions)
            .arg("--settings")
            .arg(self.settings().to_string());
        match self.session {
            Session::New(id) => command.arg("--session-id").arg(id),
            Session::Resume(id) => command.arg("--resume").arg(id),
            Session::Fork { parent, new } => command
                .arg("--resume")
                .arg(parent)
                .arg("--fork-session")
                .arg("--session-id")
                .arg(new),
        };
        opt_out(&mut command);
        command
    }

    /// The arguments of [`Self::command`] without `--model` and the session (also a fork's
    /// `--fork-session`), which a running process keeps across turns (`live::LaunchIdentity`):
    /// the model changes with `set_model`, and a process runs one session.
    pub(in crate::agent) fn launch_arguments(&self) -> Vec<std::ffi::OsString> {
        let command = self.command();
        let mut arguments = Vec::new();
        let mut skip = false;
        for argument in command.get_args() {
            if std::mem::take(&mut skip) {
                continue;
            }
            if argument == "--fork-session" {
                continue;
            }
            if ["--model", "--session-id", "--resume"]
                .map(std::ffi::OsStr::new)
                .contains(&argument)
            {
                skip = true;
                continue;
            }
            arguments.push(argument.to_owned());
        }
        arguments
    }

    /// Refuses a writable folder inside a protected context or, for specification turns, the
    /// canonical repository. Project turns deliberately edit their selected project instead.
    pub(in crate::agent) fn verify_protected(&self) -> Result<(), crate::WorkbenchError> {
        let protected = self.protected_directories();
        if self
            .grant
            .writable()
            .into_iter()
            .any(|folder| protected.iter().any(|root| folder.starts_with(root)))
        {
            return Err(crate::WorkbenchError::Unavailable(
                "Peer Spec's data folder is inside the repository, so Claude Code could not be kept from changing the repository. Move the data folder outside the repository. No agent turn was started.".into(),
            ));
        }
        Ok(())
    }

    /// A project turn edits its selected directory directly. Only its stable context stays
    /// protected; other turns also protect the canonical repository. A side chat's turn also
    /// protects its parent's private workspace.
    fn protected_directories(&self) -> Vec<&Path> {
        self.project_directory
            .is_none()
            .then_some(self.repository)
            .into_iter()
            .chain(std::iter::once(self.context))
            .chain(self.parent_workspace)
            .collect()
    }

    /// The inline `--settings` of the turn: [`Self::grant_settings`], with `WebSearch` and
    /// `WebFetch` allowed while web access is on (the person or the classifier would decide them
    /// otherwise, probe 4). With web access on and Claude Code's command sandbox confining Bash
    /// (macOS), `WebFetch(domain:*)` also lets sandboxed commands reach every host: the sandbox
    /// pre-allows the domains of `WebFetch` allow rules, and a bare `*` matches every host (Claude
    /// Code 2.1.186 or later). Unverified on macOS here. The extensions' MCP tools are allowed
    /// by server (`mcp__<server>__*`), so their read-only calls never wait for a decision.
    fn settings(&self) -> Value {
        let mut settings = self.grant_settings();
        if let Value::Array(rules) = &mut settings["permissions"]["allow"] {
            rules.extend(
                self.mcp_servers
                    .iter()
                    .map(|server| json!(format!("mcp__{}__*", server.name))),
            );
        }
        if self.web {
            let allow = settings["permissions"]
                .as_object_mut()
                .expect("the grant's settings hold permissions")
                .entry("allow")
                .or_insert_with(|| json!([]));
            if let Value::Array(rules) = allow {
                rules.extend(WEB_TOOLS.map(Value::from));
                if let Grant::Commands {
                    sandbox: Some(CommandSandbox::Seatbelt),
                    ..
                } = self.grant
                {
                    rules.push(json!("WebFetch(domain:*)"));
                }
            }
        }
        settings
    }

    /// The grant's part of the turn's settings: the policy's `Read` deny rules and `Edit` and
    /// `Write` deny rules for the repository and the turn context folder; one `Edit` allow rule
    /// per writable folder (the workspace, if any, and scratch), so Edit and Write change them
    /// without asking (an `Edit` rule covers Write, proven); without a command sandbox, `Bash`
    /// allowed outright; with one, Claude Code's sandbox, required, allowing sandboxed commands
    /// only, with the repository and the turn context folder (added only for reading) denied for writes;
    /// [`Grant::for_turn`] never gives commands to a workspace inside them.
    fn grant_settings(&self) -> Value {
        let mut deny = read_rules(self.policy);
        for folder in self.protected_directories() {
            let rule = rule_path(folder);
            deny.extend([format!("Edit({rule}/**)"), format!("Write({rule}/**)")]);
        }
        if self.project_directory.is_some() {
            for folder in &self.policy.denied_reads {
                let rule = rule_path(folder);
                deny.extend([
                    format!("Edit({rule})"),
                    format!("Edit({rule}/**)"),
                    format!("Write({rule})"),
                    format!("Write({rule}/**)"),
                ]);
            }
        }
        let mut permissions = json!({ "deny": deny });
        let mut allow: Vec<String> = self
            .grant
            .writable()
            .into_iter()
            .map(|folder| format!("Edit({}/**)", rule_path(folder)))
            .collect();
        if let Grant::Commands { sandbox: None, .. } = self.grant {
            allow.push("Bash".into());
        }
        permissions["allow"] = json!(allow);
        let mut settings = json!({ "permissions": permissions });
        if let Grant::Commands {
            sandbox: Some(CommandSandbox::Seatbelt),
            ..
        } = self.grant
        {
            let mut filesystem = json!({"denyWrite": self.protected_directories()});
            if self.project_directory.is_some() {
                filesystem["allowWrite"] = json!(self.grant.writable());
            }
            settings["sandbox"] = json!({
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": true,
                "allowUnsandboxedCommands": false,
                "filesystem": filesystem,
            });
        }
        settings
    }
}

/// The inline `--mcp-config` of `servers`: one stdio server per extension, named as given.
fn mcp_config(servers: &[McpServer]) -> Value {
    let servers: serde_json::Map<String, Value> = servers
        .iter()
        .map(|server| {
            (
                server.name.clone(),
                json!({"type": "stdio", "command": server.command, "args": server.args}),
            )
        })
        .collect();
    json!({ "mcpServers": servers })
}

/// The command of a model discovery: see the module documentation. The caller's process owner adds
/// the working directory, the temporary-file variables and stdio.
pub(in crate::agent) fn discovery_command(executable: &Path) -> Command {
    let mut command = headless(executable, PermissionMode::DontAsk);
    command.arg("--tools").arg(READ_TOOLS.join(","));
    opt_out(&mut command);
    command
}

/// `executable` with the leading arguments every Claude Code process Peer Spec starts shares:
/// headless stream-json on stdio, the explicit permission `mode`, `--restricted` and no MCP
/// server.
fn headless(executable: &Path, mode: PermissionMode) -> Command {
    let mut command = Command::new(executable);
    command.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-mode",
        mode.as_str(),
        "--restricted",
        "--strict-mcp-config",
    ]);
    command
}

/// Adds Claude Code's documented telemetry and error-reporting opt-outs (REQ-068.1, E6). Nothing
/// else in the user's environment changes.
pub(in crate::agent) fn opt_out(command: &mut Command) {
    command
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1");
}

/// One `Read` deny rule pair per denied location of the policy. They are the part of a turn's
/// settings that the context's boundary keeps.
pub(in crate::agent) fn read_rules(policy: &ContainmentPolicy) -> Vec<String> {
    policy
        .denied_reads
        .iter()
        .flat_map(|path| {
            let rule = rule_path(path);
            [format!("Read({rule})"), format!("Read({rule}/**)")]
        })
        .collect()
}

/// `path` in Claude Code's rule form for an absolute path: `//` then the path with forward
/// slashes; a Windows drive `C:\x` becomes `//c/x`. Rules are gitignore-style patterns, so the
/// glob characters a folder name may hold (`*`, `?`, `[`, `]`) are escaped to match themselves.
fn rule_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let bytes = text.as_bytes();
    let posix = if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        format!("/{}{}", (bytes[0] as char).to_ascii_lowercase(), &text[2..])
    } else {
        text
    };
    let mut rule = String::from("/");
    for character in posix.trim_end_matches('/').chars() {
        if matches!(character, '*' | '?' | '[' | ']') {
            rule.push('\\');
        }
        rule.push(character);
    }
    rule
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const SCRATCH: &str = "/data/run/scratch";
    const SCRATCH_RULE: &str = "Edit(//data/run/scratch/**)";
    /// Every turn's deny rules: the policy's reads, and edits of the repository and the turn
    /// context folder.
    const DENY: [&str; 6] = [
        "Read(//home/a/.ssh)",
        "Read(//home/a/.ssh/**)",
        "Edit(//repo/**)",
        "Write(//repo/**)",
        "Edit(//data/c/claude-turn/context/**)",
        "Write(//data/c/claude-turn/context/**)",
    ];

    fn policy() -> ContainmentPolicy {
        ContainmentPolicy {
            denied_reads: vec![PathBuf::from("/home/a/.ssh")],
        }
    }

    /// The argv of `grant` with web access `web`, with the repository `/repo`, the turn context folder
    /// `/data/c/claude-turn/context`, scratch [`SCRATCH`] and `new_specification`.
    fn argv_full(grant: Grant<'_>, new_specification: Option<&Path>, web: bool) -> Vec<String> {
        let policy = policy();
        let session = Session::New("s".into());
        Invocation {
            executable: Path::new("claude"),
            model: "m",
            effort: "low",
            session: &session,
            repository: Path::new("/repo"),
            context: Path::new("/data/c/claude-turn/context"),
            scratch: Path::new(SCRATCH),
            new_specification,
            project_directory: None,
            instructions: "i",
            policy: &policy,
            grant,
            web,
            permission_mode: PermissionMode::Default,
            mcp_servers: &[],
            parent_workspace: None,
        }
        .command()
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
    }

    fn argv(grant: Grant<'_>) -> Vec<String> {
        argv_full(grant, None, false)
    }

    fn argv_with(grant: Grant<'_>, new_specification: Option<&Path>) -> Vec<String> {
        argv_full(grant, new_specification, false)
    }

    fn argv_web(grant: Grant<'_>) -> Vec<String> {
        argv_full(grant, None, true)
    }

    fn after<'a>(argv: &'a [String], flag: &str) -> &'a str {
        let index = argv.iter().position(|argument| argument == flag).unwrap();
        &argv[index + 1]
    }

    fn added(argv: &[String]) -> Vec<&str> {
        argv.iter()
            .enumerate()
            .filter(|(_, a)| *a == "--add-dir")
            .map(|(index, _)| argv[index + 1].as_str())
            .collect()
    }

    fn settings(argv: &[String]) -> Value {
        serde_json::from_str(after(argv, "--settings")).unwrap()
    }

    /// SPEC-033 REQ-255, D18: a side chat's first context forks the parent's session with
    /// `--resume <parent> --fork-session --session-id <new>`; the launch arguments leave the
    /// whole session out, so a fork never matches a running process. A side chat's turn denies
    /// the parent's private workspace to the edit tools (REQ-255.6).
    #[test]
    fn side_chat_start_fork_argv_names_the_parent_and_denies_its_workspace() {
        let policy = policy();
        let scratch = Path::new(SCRATCH);
        let workspace = Path::new("/data/agent-workspaces/side/specification");
        let parent = Path::new("/data/agent-workspaces/parent");
        let invocation = |session: &Session, parent_workspace| {
            let invocation = Invocation {
                executable: Path::new("claude"),
                model: "m",
                effort: "low",
                session,
                repository: Path::new("/repo"),
                context: Path::new("/data/c/claude-turn/context"),
                scratch,
                new_specification: None,
                project_directory: None,
                instructions: "i",
                policy: &policy,
                grant: Grant::EditTools { workspace, scratch },
                web: false,
                permission_mode: PermissionMode::Default,
                mcp_servers: &[],
                parent_workspace,
            };
            let argv: Vec<String> = invocation
                .command()
                .get_args()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
            (argv, invocation.launch_arguments())
        };
        let fork = Session::Fork {
            parent: "parent-session".into(),
            new: "fork-session-id".into(),
        };
        assert_eq!(fork.id(), "fork-session-id");
        let (argv, launch) = invocation(&fork, Some(parent));
        let resume = argv.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(
            argv[resume..resume + 5],
            [
                "--resume",
                "parent-session",
                "--fork-session",
                "--session-id",
                "fork-session-id"
            ]
        );
        for left_out in [
            "--resume",
            "parent-session",
            "--fork-session",
            "--session-id",
            "fork-session-id",
        ] {
            assert!(!launch.iter().any(|a| a == left_out), "{left_out}");
        }
        let deny = settings(&argv)["permissions"]["deny"].clone();
        for rule in [
            "Edit(//data/agent-workspaces/parent/**)",
            "Write(//data/agent-workspaces/parent/**)",
        ] {
            assert!(deny.as_array().unwrap().contains(&json!(rule)), "{rule}");
        }
        // Without a parent the rules are an ordinary turn's.
        let (argv, _) = invocation(&Session::New("s".into()), None);
        assert_eq!(settings(&argv)["permissions"]["deny"], json!(DENY));
        assert_ne!(launch, invocation(&Session::New("s".into()), None).1);
    }

    #[test]
    fn deny_rules_use_the_absolute_rule_form_on_every_os() {
        assert_eq!(rule_path(Path::new("/Users/a/.ssh")), "//Users/a/.ssh");
        assert_eq!(rule_path(Path::new(r"C:\Users\a\.aws")), "//c/Users/a/.aws");
        assert_eq!(
            rule_path(Path::new(r"C:\Users\Bob [Work]\.ssh")),
            r"//c/Users/Bob \[Work\]/.ssh"
        );
        assert_eq!(rule_path(Path::new("/home/a*b?/x")), r"//home/a\*b\?/x");
        assert_eq!(
            read_rules(&policy()),
            ["Read(//home/a/.ssh)", "Read(//home/a/.ssh/**)"]
        );
    }

    /// SPEC-016 DD-08, SPEC-026 D1 and D3: the edit-tools grant adds Edit and Write, allowed
    /// without asking inside the workspace and scratch and denied for the repository and the turn
    /// context folder, and keeps `--restricted`; the
    /// repository and the turn context folder are added for reading only, scratch for writing; no output
    /// schema is passed. Without a workspace the edit tools may write scratch only.
    #[test]
    fn contract_2_argv_for_edit_tools() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let edit = argv(Grant::EditTools { workspace, scratch });
        assert_eq!(after(&edit, "--permission-mode"), "default");
        assert!(edit.iter().any(|a| a == "--restricted"));
        assert!(edit.iter().any(|a| a == "--strict-mcp-config"));
        assert_eq!(
            after(&edit, "--tools"),
            "Read,Grep,Glob,Edit,Write,AskUserQuestion"
        );
        assert_eq!(
            added(&edit),
            ["/repo", "/data/c/claude-turn/context", SCRATCH]
        );
        assert_eq!(
            settings(&edit),
            json!({"permissions": {
                "deny": DENY,
                "allow": ["Edit(//data/agent-workspaces/c/specification/**)", SCRATCH_RULE]}})
        );
        for forbidden in ["--bare", "--dangerously-skip-permissions", "--json-schema"] {
            assert!(!edit.iter().any(|a| a == forbidden), "{forbidden}");
        }

        let scratch_only = argv(Grant::ScratchOnly { scratch });
        assert_eq!(
            after(&scratch_only, "--tools"),
            "Read,Grep,Glob,Edit,Write,AskUserQuestion"
        );
        assert_eq!(
            settings(&scratch_only),
            json!({"permissions": {"deny": DENY,
                "allow": [SCRATCH_RULE]}})
        );
    }

    /// SPEC-026 D10: a running process keeps its launch arguments across turns; only the model
    /// and the session are left out of them, so another effort, grant, web switch or permission
    /// mode differs.
    #[test]
    fn launch_arguments_leave_out_only_the_model_and_the_session() {
        let policy = policy();
        let scratch = Path::new(SCRATCH);
        let arguments = |model: &str, session: &Session, web: bool, permission_mode| {
            Invocation {
                executable: Path::new("claude"),
                model,
                effort: "low",
                session,
                repository: Path::new("/repo"),
                context: Path::new("/data/c/claude-turn/context"),
                scratch,
                new_specification: None,
                project_directory: None,
                instructions: "i",
                policy: &policy,
                grant: Grant::ScratchOnly { scratch },
                web,
                permission_mode,
                mcp_servers: &[],
                parent_workspace: None,
            }
            .launch_arguments()
        };
        let new = Session::New("a".into());
        let resumed = Session::Resume("a".into());
        let launch = arguments("m", &new, false, PermissionMode::Default);
        assert_eq!(
            launch,
            arguments("other", &resumed, false, PermissionMode::Default)
        );
        assert_ne!(launch, arguments("m", &new, true, PermissionMode::Default));
        // Turning auto review on or off restarts the process with the other mode.
        assert_ne!(launch, arguments("m", &new, false, PermissionMode::Auto));
        for left_out in ["--model", "m", "--session-id", "--resume", "a"] {
            assert!(
                !launch.iter().any(|argument| argument == left_out),
                "{left_out}"
            );
        }
        assert!(launch.iter().any(|argument| argument == "--effort"));
    }

    /// SPEC-026 D2: a project discussion's `new-specification` folder is added besides the
    /// working directory and is the grant's writable folder.
    #[test]
    fn a_project_turn_adds_and_allows_the_new_specification_folder() {
        let folder = Path::new("/data/agent-workspaces/c/new-specification");
        let scratch = Path::new(SCRATCH);
        let readable = [Path::new("/repo"), Path::new("/data/c/claude-turn/context")];
        let grant = Grant::for_turn(Some(folder), scratch, false, readable);
        let project = argv_with(grant, Some(folder));
        assert_eq!(
            added(&project),
            [
                "/repo",
                "/data/c/claude-turn/context",
                SCRATCH,
                "/data/agent-workspaces/c/new-specification"
            ]
        );
        assert_eq!(
            settings(&project)["permissions"]["allow"],
            json!([
                "Edit(//data/agent-workspaces/c/new-specification/**)",
                SCRATCH_RULE
            ])
        );
    }

    /// SPEC-026 D5, D6 (probes 3, 4): every turn offers `AskUserQuestion` through
    /// `--permission-prompt-tool stdio` in the turn's mode; web access adds `WebSearch` and
    /// `WebFetch` to the tools with allow rules, and off leaves both out. The question tool gets
    /// no allow rule: the turn's hook admits it.
    #[test]
    fn every_turn_offers_the_question_tool_and_web_tools_follow_the_switch() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let on = argv_web(Grant::EditTools { workspace, scratch });
        assert_eq!(after(&on, "--permission-prompt-tool"), "stdio");
        assert_eq!(after(&on, "--permission-mode"), "default");
        assert_eq!(
            after(&on, "--tools"),
            "Read,Grep,Glob,Edit,Write,AskUserQuestion,WebSearch,WebFetch"
        );
        assert_eq!(
            settings(&on)["permissions"]["allow"],
            json!([
                "Edit(//data/agent-workspaces/c/specification/**)",
                SCRATCH_RULE,
                "WebSearch",
                "WebFetch"
            ])
        );
        let scratch_only = argv_web(Grant::ScratchOnly { scratch });
        assert_eq!(
            settings(&scratch_only)["permissions"]["allow"],
            json!([SCRATCH_RULE, "WebSearch", "WebFetch"])
        );
        let off = argv(Grant::EditTools { workspace, scratch });
        assert_eq!(after(&off, "--permission-prompt-tool"), "stdio");
        assert!(!after(&off, "--tools").contains("Web"));
        assert!(!after(&off, "--settings").contains("Web"));
        assert!(!after(&off, "--settings").contains(ASK_USER_QUESTION));
        // Discovery starts no turn and offers no question tool.
        let discovery: Vec<String> = discovery_command(Path::new("claude"))
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(after(&discovery, "--tools"), "Read,Grep,Glob");
        assert!(!discovery.iter().any(|a| a == "--permission-prompt-tool"));
    }

    /// SPEC-016 DD-08 as changed 2026-10-14: the commands grant keeps `--restricted` (Claude Code
    /// 2.1.296 keeps a command tool that `--tools` names) and adds Bash. Without a command
    /// sandbox (Windows) Bash is allowed outright and runs unconfined; with one (macOS) the
    /// sandbox is required, only sandboxed commands run, and the repository and turn context folder are
    /// denied for writes. A workspace inside the repository (a data directory inside it) cannot
    /// be confined that way, so it keeps the edit tools only.
    #[test]
    fn contract_2_argv_for_commands() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let unconfined = argv(Grant::Commands {
            workspace,
            scratch,
            sandbox: None,
        });
        assert!(unconfined.iter().any(|a| a == "--restricted"));
        assert_eq!(after(&unconfined, "--permission-mode"), "default");
        assert_eq!(
            after(&unconfined, "--tools"),
            "Read,Grep,Glob,Edit,Write,Bash,AskUserQuestion"
        );
        let settings_unconfined = settings(&unconfined);
        assert_eq!(
            settings_unconfined["permissions"]["allow"],
            json!([
                "Edit(//data/agent-workspaces/c/specification/**)",
                SCRATCH_RULE,
                "Bash"
            ])
        );
        assert!(settings_unconfined.get("sandbox").is_none());

        let sandboxed = settings(&argv(Grant::Commands {
            workspace,
            scratch,
            sandbox: Some(CommandSandbox::Seatbelt),
        }));
        assert_eq!(
            sandboxed["permissions"]["allow"],
            json!([
                "Edit(//data/agent-workspaces/c/specification/**)",
                SCRATCH_RULE
            ])
        );
        assert_eq!(
            sandboxed["sandbox"],
            json!({"enabled": true, "failIfUnavailable": true, "autoAllowBashIfSandboxed": true,
                "allowUnsandboxedCommands": false,
                "filesystem": {"denyWrite": ["/repo", "/data/c/claude-turn/context"]}})
        );
        let readable = [Path::new("/repo"), Path::new("/data/c/claude-turn/context")];
        let inside = Path::new("/repo/.build/data/agent-workspaces/c/specification");
        let seatbelt = Some(CommandSandbox::Seatbelt);
        assert_eq!(
            Grant::with_sandbox(Some(inside), scratch, true, seatbelt, readable),
            Grant::EditTools {
                workspace: inside,
                scratch
            }
        );
        assert_eq!(
            Grant::with_sandbox(Some(workspace), scratch, true, seatbelt, readable),
            Grant::Commands {
                workspace,
                scratch,
                sandbox: seatbelt
            }
        );
        // Unconfined commands confine nothing, so the workspace's place does not matter.
        assert_eq!(
            Grant::with_sandbox(Some(inside), scratch, true, None, readable),
            Grant::Commands {
                workspace: inside,
                scratch,
                sandbox: None
            }
        );

        assert_eq!(
            Grant::for_turn(Some(workspace), scratch, false, readable),
            Grant::EditTools { workspace, scratch }
        );
        assert_eq!(
            Grant::for_turn(Some(workspace), scratch, true, readable),
            Grant::Commands {
                workspace,
                scratch,
                sandbox: platform::command_sandbox()
            }
        );
        assert_eq!(
            Grant::for_turn(None, scratch, true, readable),
            Grant::ScratchOnly { scratch }
        );
    }

    /// Auto review chooses `auto` instead of `default` (ask and full access); discovery keeps
    /// `dontAsk`. With web access on, sandboxed commands (macOS) get every host through
    /// `WebFetch(domain:*)`; unconfined commands and web off add no such rule.
    #[test]
    fn auto_review_and_web_access_set_the_mode_and_the_sandbox_network() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let policy = policy();
        let session = Session::New("s".into());
        let invocation = |grant, web, permission_mode| Invocation {
            executable: Path::new("claude"),
            model: "m",
            effort: "low",
            session: &session,
            repository: Path::new("/repo"),
            context: Path::new("/data/c/claude-turn/context"),
            scratch,
            new_specification: None,
            project_directory: None,
            instructions: "i",
            policy: &policy,
            grant,
            web,
            permission_mode,
            mcp_servers: &[],
            parent_workspace: None,
        };
        let argv = |invocation: Invocation<'_>| -> Vec<String> {
            invocation
                .command()
                .get_args()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect()
        };
        use crate::agent::ApprovalMode;
        assert_eq!(
            PermissionMode::for_turn(ApprovalMode::AutoReview),
            PermissionMode::Auto
        );
        assert_eq!(
            PermissionMode::for_turn(ApprovalMode::Ask),
            PermissionMode::Default
        );
        assert_eq!(
            PermissionMode::for_turn(ApprovalMode::FullAccess),
            PermissionMode::FullAccess
        );
        let edit = Grant::EditTools { workspace, scratch };
        let auto = argv(invocation(edit, false, PermissionMode::Auto));
        assert_eq!(after(&auto, "--permission-mode"), "auto");
        assert_eq!(settings(&auto)["permissions"]["deny"], json!(DENY));
        // Full access starts in `default` mode with every file system root added for reading,
        // and the same deny rules.
        let added = |arguments: &[String]| -> Vec<String> {
            arguments
                .windows(2)
                .filter(|pair| pair[0] == "--add-dir")
                .map(|pair| pair[1].clone())
                .collect()
        };
        let ask = argv(invocation(edit, false, PermissionMode::Default));
        let full = argv(invocation(edit, false, PermissionMode::FullAccess));
        assert_eq!(after(&full, "--permission-mode"), "default");
        assert_eq!(
            settings(&full)["permissions"],
            settings(&ask)["permissions"]
        );
        let roots: Vec<String> = platform::filesystem_roots()
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        assert!(!roots.is_empty());
        assert_eq!(added(&full), [added(&ask), roots].concat());
        let discovery: Vec<String> = discovery_command(Path::new("claude"))
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(after(&discovery, "--permission-mode"), "dontAsk");

        let sandboxed = Grant::Commands {
            workspace,
            scratch,
            sandbox: Some(CommandSandbox::Seatbelt),
        };
        let allow = |grant, web| {
            settings(&argv(invocation(grant, web, PermissionMode::Default)))["permissions"]["allow"]
                .clone()
        };
        assert_eq!(
            allow(sandboxed, true),
            json!([
                "Edit(//data/agent-workspaces/c/specification/**)",
                SCRATCH_RULE,
                "WebSearch",
                "WebFetch",
                "WebFetch(domain:*)"
            ])
        );
        assert!(!allow(sandboxed, false).to_string().contains("domain"));
        let unconfined = Grant::Commands {
            workspace,
            scratch,
            sandbox: None,
        };
        assert!(!allow(unconfined, true).to_string().contains("domain"));
    }

    /// The repository and turn context deny rules would also deny a writable folder inside them,
    /// so such a turn is refused instead of running without them.
    #[test]
    fn a_writable_folder_inside_the_repository_is_refused() {
        let policy = policy();
        let session = Session::New("s".into());
        let invocation = |workspace: &'static str| {
            Invocation {
                executable: Path::new("claude"),
                model: "m",
                effort: "low",
                session: &session,
                repository: Path::new("/repo"),
                context: Path::new("/data/c/claude-turn/context"),
                scratch: Path::new(SCRATCH),
                new_specification: None,
                project_directory: None,
                instructions: "i",
                policy: &policy,
                grant: Grant::EditTools {
                    workspace: Path::new(workspace),
                    scratch: Path::new(SCRATCH),
                },
                web: false,
                permission_mode: PermissionMode::Default,
                mcp_servers: &[],
                parent_workspace: None,
            }
            .verify_protected()
        };
        invocation("/data/agent-workspaces/c/specification").unwrap();
        assert!(matches!(
            invocation("/repo/.build/data/agent-workspaces/c/specification"),
            Err(crate::WorkbenchError::Unavailable(message)) if message.contains("inside the repository")
        ));
    }

    fn extension_server() -> McpServer {
        McpServer {
            name: "peerspec-flow".into(),
            command: "/extensions/flow/event-demo".into(),
            args: vec![
                "mcp".into(),
                "--root".into(),
                "/data/agent-workspaces/c/specification".into(),
            ],
        }
    }

    /// The argv of an edit-tools turn with the extensions' `mcp_servers`.
    fn argv_with_servers(mcp_servers: &[McpServer]) -> Vec<String> {
        let policy = policy();
        let session = Session::New("s".into());
        Invocation {
            executable: Path::new("claude"),
            model: "m",
            effort: "low",
            session: &session,
            repository: Path::new("/repo"),
            context: Path::new("/data/c/claude-turn/context"),
            scratch: Path::new(SCRATCH),
            new_specification: None,
            project_directory: None,
            instructions: "i",
            policy: &policy,
            grant: Grant::EditTools {
                workspace: Path::new("/data/agent-workspaces/c/specification"),
                scratch: Path::new(SCRATCH),
            },
            web: false,
            permission_mode: PermissionMode::Default,
            mcp_servers,
            parent_workspace: None,
        }
        .command()
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
    }

    /// SPEC-031 no-extension invariant (Claude Code): without an extension that has agent tools
    /// the turn's command line is exactly contract 2's: `--strict-mcp-config` and no
    /// `--mcp-config`, and settings without an MCP rule.
    #[test]
    fn without_extension_tools_the_claude_code_command_is_unchanged() {
        assert_eq!(
            argv_with_servers(&[]),
            [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "default",
                "--restricted",
                "--strict-mcp-config",
                "--model",
                "m",
                "--effort",
                "low",
                "--tools",
                "Read,Grep,Glob,Edit,Write,AskUserQuestion",
                "--permission-prompt-tool",
                "stdio",
                "--add-dir",
                "/repo",
                "--add-dir",
                "/data/c/claude-turn/context",
                "--add-dir",
                SCRATCH,
                "--append-system-prompt",
                "i",
                "--settings",
                r#"{"permissions":{"allow":["Edit(//data/agent-workspaces/c/specification/**)","Edit(//data/run/scratch/**)"],"deny":["Read(//home/a/.ssh)","Read(//home/a/.ssh/**)","Edit(//repo/**)","Write(//repo/**)","Edit(//data/c/claude-turn/context/**)","Write(//data/c/claude-turn/context/**)"]}}"#,
                "--session-id",
                "s",
            ]
        );
    }

    /// SPEC-031 §5: an extension with agent tools adds `--mcp-config` with its stdio server
    /// beside `--strict-mcp-config` and allows the server's tools in the settings; the rest of
    /// the command line is unchanged, and the launch identity differs, so a running process
    /// restarts with the new tool set.
    #[test]
    fn extension_tools_add_their_mcp_config_and_allow_rule() {
        let servers = [extension_server()];
        let with = argv_with_servers(&servers);
        let without = argv_with_servers(&[]);
        let strict = with
            .iter()
            .position(|a| a == "--strict-mcp-config")
            .unwrap();
        assert_eq!(with[strict + 1], "--mcp-config");
        let config: Value = serde_json::from_str(&with[strict + 2]).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {"peerspec-flow": {"type": "stdio",
                "command": "/extensions/flow/event-demo",
                "args": ["mcp", "--root", "/data/agent-workspaces/c/specification"]}}})
        );
        assert_eq!(
            settings(&with)["permissions"]["allow"],
            json!([
                "Edit(//data/agent-workspaces/c/specification/**)",
                SCRATCH_RULE,
                "mcp__peerspec-flow__*"
            ])
        );
        assert_eq!(settings(&with)["permissions"]["deny"], json!(DENY));
        let mut rest = with.clone();
        rest.drain(strict + 1..strict + 3);
        let settings_at = rest.iter().position(|a| a == "--settings").unwrap() + 1;
        rest[settings_at] = without[settings_at].clone();
        assert_eq!(rest, without);
    }
    #[test]
    fn direct_project_grants_omit_the_enclosing_repository_and_keep_protected_paths() {
        let project = Path::new("/repo/apps/selected");
        let scratch = Path::new(SCRATCH);
        let policy = policy();
        let session = Session::New("project".into());
        let invocation = Invocation {
            executable: Path::new("claude"),
            model: "m",
            effort: "low",
            session: &session,
            repository: Path::new("/repo"),
            context: Path::new("/data/c/claude-turn/context"),
            scratch,
            new_specification: None,
            project_directory: Some(project),
            instructions: "project",
            policy: &policy,
            grant: Grant::with_sandbox(
                Some(project),
                scratch,
                true,
                Some(CommandSandbox::Seatbelt),
                [
                    Path::new("/data/c/claude-turn/context"),
                    Path::new("/data/c/claude-turn/context"),
                ],
            ),
            web: false,
            permission_mode: PermissionMode::Auto,
            mcp_servers: &[],
            parent_workspace: None,
        };
        invocation.verify_protected().unwrap();
        assert!(matches!(
            invocation.grant,
            Grant::Commands {
                sandbox: Some(_),
                ..
            }
        ));
        let args: Vec<_> = invocation
            .command()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(!args.windows(2).any(|pair| pair == ["--add-dir", "/repo"]));
        let settings = invocation.settings();
        let allow = settings["permissions"]["allow"].as_array().unwrap();
        assert!(allow.contains(&json!("Edit(//repo/apps/selected/**)")));
        assert!(!allow.contains(&json!("Edit(//repo/**)")));
        let deny = settings["permissions"]["deny"].as_array().unwrap();
        assert!(deny.contains(&json!("Edit(//data/c/claude-turn/context/**)")));
        assert!(deny.contains(&json!("Edit(//home/a/.ssh/**)")));
        assert!(!deny.contains(&json!("Edit(//repo/**)")));
        assert_eq!(
            settings["sandbox"]["filesystem"]["allowWrite"],
            json!([project, scratch])
        );
        assert_eq!(
            settings["sandbox"]["filesystem"]["denyWrite"],
            json!(["/data/c/claude-turn/context"])
        );
    }
}
