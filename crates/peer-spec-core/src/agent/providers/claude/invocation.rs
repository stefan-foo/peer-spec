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
//!   --include-partial-messages --permission-mode dontAsk --restricted --strict-mcp-config
//!   --model <id> --effort <level> --tools <the turn's tools>
//!   --permission-prompt-tool stdio
//!   --add-dir <repository root> --add-dir <turn context folder> --add-dir <scratch>
//!   [--add-dir <new-specification>]
//!   --append-system-prompt <instructions> --settings <the turn's settings>
//!   (--session-id <new uuid> | --resume <session id>)
//! ```
//!
//! with `DISABLE_TELEMETRY=1` and `DISABLE_ERROR_REPORTING=1` added to the user's environment.
//! The final answer is the `result` line's plain Markdown `result` text; no output schema is
//! passed (SPEC-026 D1). The [`Grant`] decides the tools and the settings; every turn also names
//! `AskUserQuestion`, and `WebSearch` and `WebFetch` with allow rules while web access is on
//! ([`turn_tools`], SPEC-026 D5, D6). `--permission-prompt-tool stdio` offers `AskUserQuestion`
//! under `dontAsk`; the turn admits it through a PreToolUse hook it registers on stdin (`turn`),
//! and `dontAsk` still refuses every other call no rule allows, without asking (probe 3). Every
//! grant denies the policy's credential locations with `Read` rules (Claude Code applies them to
//! its search tools too). Under `dontAsk` a tool call that no rule allows is refused, never asked,
//! so one `Edit` allow rule per writable folder (the workspace or `new-specification`, and scratch
//! in every grant, SPEC-026 D3, probe 5) confines Edit and Write to them; a junction inside the
//! workspace, another case, an 8.3 short name or another separator spelling of a path outside it
//! is refused (proven).
//! `--restricted` stays in every grant: it removes the command-running tools that `--tools` does
//! not name, ignores user, project and local settings files (their hooks, MCP servers and `env`
//! blocks), confines the file tools to the working directories and refuses bypass permissions;
//! `--strict-mcp-config` with no `--mcp-config` starts no MCP server. Managed settings still apply;
//! what they add shows in `system/init` and refuses the turn (`stream::verify_init`).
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
use crate::agent::policy::ContainmentPolicy;
use crate::agent::providers::EditingMeans;
use crate::platform::{self, CommandSandbox};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// The version of this contract, recorded in each context's boundary.
pub(in crate::agent) const CONTRACT_VERSION: u32 = 2;
/// The permission mode every turn passes explicitly: anything not allowed is denied, never asked.
pub(in crate::agent) const PERMISSION_MODE: &str = "dontAsk";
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
}

impl Session {
    /// The session identity `system/init` must report.
    pub(in crate::agent) fn id(&self) -> &str {
        match self {
            Self::New(id) | Self::Resume(id) => id,
        }
    }
}

/// The tools of a model discovery, which changes nothing.
const READ_TOOLS: &[&str] = &["Read", "Grep", "Glob"];

/// What a Claude Code turn may change (SPEC-016 DD-08, SPEC-026 D2, D3). Chosen per turn from the
/// run's writable folder (its workspace, or a project discussion's `new-specification` folder)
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
    fn writable(self) -> Vec<&'a Path> {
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
    pub instructions: &'a str,
    pub policy: &'a ContainmentPolicy,
    pub grant: Grant<'a>,
    /// Whether the turn gets the web tools (SPEC-026 D6).
    pub web: bool,
}

impl Invocation<'_> {
    /// The command of the module documentation; the caller's process owner adds the working
    /// directory, the temporary-file variables and stdio.
    pub(in crate::agent) fn command(&self) -> Command {
        let tools = turn_tools(self.grant, self.web).join(",");
        let mut command = headless(self.executable);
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
        for directory in [self.repository, self.context, self.scratch]
            .into_iter()
            .chain(self.new_specification)
        {
            command.arg("--add-dir").arg(directory);
        }
        command
            .arg("--append-system-prompt")
            .arg(self.instructions)
            .arg("--settings")
            .arg(self.settings().to_string());
        match self.session {
            Session::New(id) => command.arg("--session-id").arg(id),
            Session::Resume(id) => command.arg("--resume").arg(id),
        };
        opt_out(&mut command);
        command
    }

    /// The arguments of [`Self::command`] without `--model` and the session, which a running
    /// process keeps across turns (`live::LaunchIdentity`): the model changes with `set_model`,
    /// and a process runs one session.
    pub(in crate::agent) fn launch_arguments(&self) -> Vec<std::ffi::OsString> {
        let command = self.command();
        let mut arguments = Vec::new();
        let mut skip = false;
        for argument in command.get_args() {
            if std::mem::take(&mut skip) {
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

    /// The inline `--settings` of the turn: [`Self::grant_settings`], with `WebSearch` and
    /// `WebFetch` allowed while web access is on (`dontAsk` refuses them otherwise, probe 4).
    fn settings(&self) -> Value {
        let mut settings = self.grant_settings();
        if self.web {
            let allow = settings["permissions"]
                .as_object_mut()
                .expect("the grant's settings hold permissions")
                .entry("allow")
                .or_insert_with(|| json!([]));
            if let Value::Array(rules) = allow {
                rules.extend(WEB_TOOLS.map(Value::from));
            }
        }
        settings
    }

    /// The grant's part of the turn's settings: the policy's `Read` deny rules; one `Edit` allow
    /// rule per writable folder (the workspace, if any, and scratch), which confines Edit and
    /// Write to them (an `Edit` rule covers Write, proven); without a command sandbox, `Bash`
    /// allowed outright; with one, Claude Code's sandbox, required, allowing sandboxed commands
    /// only, with the repository and the turn context folder (added only for reading) denied for writes;
    /// [`Grant::for_turn`] never gives commands to a workspace inside them.
    fn grant_settings(&self) -> Value {
        let mut permissions = json!({"deny": read_rules(self.policy)});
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
            settings["sandbox"] = json!({
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": true,
                "allowUnsandboxedCommands": false,
                "filesystem": {"denyWrite": [self.repository, self.context]},
            });
        }
        settings
    }
}

/// The command of a model discovery: see the module documentation. The caller's process owner adds
/// the working directory, the temporary-file variables and stdio.
pub(in crate::agent) fn discovery_command(executable: &Path) -> Command {
    let mut command = headless(executable);
    command.arg("--tools").arg(READ_TOOLS.join(","));
    opt_out(&mut command);
    command
}

/// `executable` with the leading arguments every Claude Code process Peer Spec starts shares:
/// headless stream-json on stdio, the explicit permission mode, `--restricted` and no MCP server.
fn headless(executable: &Path) -> Command {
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
        PERMISSION_MODE,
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
            instructions: "i",
            policy: &policy,
            grant,
            web,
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

    /// SPEC-016 DD-08, SPEC-026 D1 and D3: the edit-tools grant adds Edit and Write, allowed only
    /// inside the workspace and scratch under `dontAsk`, and keeps `--restricted`; the
    /// repository and the turn context folder are added for reading only, scratch for writing; no output
    /// schema is passed. Without a workspace the edit tools may write scratch only.
    #[test]
    fn contract_2_argv_for_edit_tools() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let edit = argv(Grant::EditTools { workspace, scratch });
        assert_eq!(after(&edit, "--permission-mode"), "dontAsk");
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
                "deny": ["Read(//home/a/.ssh)", "Read(//home/a/.ssh/**)"],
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
            json!({"permissions": {"deny": ["Read(//home/a/.ssh)", "Read(//home/a/.ssh/**)"],
                "allow": [SCRATCH_RULE]}})
        );
    }

    /// SPEC-026 D10: a running process keeps its launch arguments across turns; only the model
    /// and the session are left out of them, so another effort, grant or web switch differs.
    #[test]
    fn launch_arguments_leave_out_only_the_model_and_the_session() {
        let policy = policy();
        let scratch = Path::new(SCRATCH);
        let arguments = |model: &str, session: &Session, web: bool| {
            Invocation {
                executable: Path::new("claude"),
                model,
                effort: "low",
                session,
                repository: Path::new("/repo"),
                context: Path::new("/data/c/claude-turn/context"),
                scratch,
                new_specification: None,
                instructions: "i",
                policy: &policy,
                grant: Grant::ScratchOnly { scratch },
                web,
            }
            .launch_arguments()
        };
        let new = Session::New("a".into());
        let resumed = Session::Resume("a".into());
        let launch = arguments("m", &new, false);
        assert_eq!(launch, arguments("other", &resumed, false));
        assert_ne!(launch, arguments("m", &new, true));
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
    /// `--permission-prompt-tool stdio` and keeps `dontAsk`; web access adds `WebSearch` and
    /// `WebFetch` to the tools with allow rules, and off leaves both out. The question tool gets
    /// no allow rule: the turn's hook admits it.
    #[test]
    fn every_turn_offers_the_question_tool_and_web_tools_follow_the_switch() {
        let workspace = Path::new("/data/agent-workspaces/c/specification");
        let scratch = Path::new(SCRATCH);
        let on = argv_web(Grant::EditTools { workspace, scratch });
        assert_eq!(after(&on, "--permission-prompt-tool"), "stdio");
        assert_eq!(after(&on, "--permission-mode"), "dontAsk");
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
        assert_eq!(after(&unconfined, "--permission-mode"), "dontAsk");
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
}
