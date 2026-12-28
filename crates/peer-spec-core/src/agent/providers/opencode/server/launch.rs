//! The isolated launch of an OpenCode 2.x server (`opencode serve --stdio`), the 2.x counterpart
//! of the ACP launch (`super::super::invocation`). The CLI keeps its credentials and data
//! directory and the backend API-key environment; it gets an empty configuration directory, no
//! project configuration, no Claude Code skills, no plugins, MCP servers, formatters or language
//! servers, and one primary agent, `peer-spec`, and one subagent, whose tools always ask.
//!
//! OpenCode 2.x reads (`packages/cli/src/server-process.ts`, 2.1.4): `OPENCODE_PASSWORD` as the
//! server password (removed from its own environment in `--stdio` mode before any tool runs),
//! `OPENCODE_CONFIG_DIR` as the global configuration directory, `OPENCODE_CONFIG` and
//! `OPENCODE_CONFIG_CONTENT` as extra configuration, `OPENCODE_DISABLE_PROJECT_CONFIG` and
//! `OPENCODE_DISABLE_CLAUDE_CODE`. `--stdio` prints `{"url": ...}` once and exits when its stdin
//! closes, so the server never outlives the process tree that owns its stdin.
use crate::WorkbenchError;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// The primary agent the launch configuration defines; every session is created with it, so a
/// user's default agent cannot change permissions.
pub(super) const AGENT: &str = "peer-spec";

/// The only subagent a session may start. OpenCode's own subagents carry wider permissions, and a
/// child session takes its agent's rules, not its parent's, so this one has exactly the primary
/// agent's.
pub(super) const SUBAGENT: &str = "peer-spec-helper";

/// The Basic username of every OpenCode server (`packages/server/src/auth.ts`).
pub(super) const USERNAME: &str = "opencode";

/// The tools PeerSpec decides one request at a time; anything else is denied by `*`, including
/// OpenCode's own subagents and skill tool, todo lists and MCP tools. The question tool is
/// allowed: it only shows PeerSpec's question form. So is [`SUBAGENT`], whose every tool asks.
const ASKED: [&str; 8] = [
    "read",
    "glob",
    "grep",
    "edit",
    "shell",
    "external_directory",
    "webfetch",
    "websearch",
];

/// The ordered permission rules (the last matching rule wins): deny everything, then ask for
/// the tools PeerSpec decides, then allow questions and PeerSpec's own subagent. Sessions carry
/// the same rules, so neither a built-in agent default nor a saved project rule set in
/// configuration can loosen them.
pub(super) fn rules() -> Value {
    let mut rules = vec![json!({"action":"*","resource":"*","effect":"deny"})];
    rules.extend(
        ASKED
            .iter()
            .map(|action| json!({"action":action,"resource":"*","effect":"ask"})),
    );
    rules.push(json!({"action":"question","resource":"*","effect":"allow"}));
    rules.push(json!({"action":"subagent","resource":SUBAGENT,"effect":"allow"}));
    Value::Array(rules)
}

/// The configuration of every launch (OpenCode 2.x `Config.Info`).
fn configuration() -> Value {
    json!({"$schema":"https://opencode.ai/config.json", "update":"disable", "share":"disabled",
        "lsp":false, "formatter":false, "snapshots":false, "mcp":{}, "plugins":[], "skills":[],
        "instructions":[], "permissions":rules(), "default_agent":AGENT,
        "agents":{(AGENT):{"mode":"primary","description":"PeerSpec's controlled authoring session","permissions":rules()},
            (SUBAGENT):{"mode":"subagent","description":"Works on one self-contained part of the task and reports its result. Run it in the foreground: a background subagent is interrupted when your turn ends.","permissions":rules()}}})
}

/// The command that starts a server of `executable` with its configuration in `directory`
/// (created when missing) and `password` as its server password, and the environment changes
/// it makes, which a session's commands get too (`environment`).
pub(super) fn command(
    executable: &Path,
    directory: &Path,
    password: &str,
) -> Result<(Command, Vec<(String, String)>), WorkbenchError> {
    let config = directory.join("config");
    std::fs::create_dir_all(&config)?;
    let empty = directory.join("empty.json");
    std::fs::write(&empty, b"{}")?;
    let shared = vec![
        ("XDG_CONFIG_HOME".to_owned(), path_text(&config)),
        ("OPENCODE_CONFIG_DIR".to_owned(), path_text(&config)),
        ("OPENCODE_CONFIG".to_owned(), path_text(&empty)),
        (
            "OPENCODE_CONFIG_CONTENT".to_owned(),
            serde_json::to_string(&configuration())?,
        ),
        ("OPENCODE_DISABLE_PROJECT_CONFIG".to_owned(), "true".into()),
        ("OPENCODE_DISABLE_CLAUDE_CODE".to_owned(), "true".into()),
        ("OPENCODE_DISABLE_AUTOUPDATE".to_owned(), "true".into()),
    ];
    let mut command = Command::new(executable);
    command.args(["serve", "--stdio", "--hostname", "127.0.0.1", "--port", "0"]);
    for (name, value) in &shared {
        command.env(name, value);
    }
    command
        .env("OPENCODE_PASSWORD", password)
        .env_remove("OPENCODE_SERVER_PASSWORD")
        .env_remove("OPENCODE_SERVER_USERNAME")
        .env_remove("OPENCODE_SIMULATE");
    Ok((command, shared))
}

/// The process environment for a session's shell commands. The server uses its isolated
/// XDG config directory, but commands keep the user's config lookup (including Git helpers).
/// The server password stays out and the temporary folders point at `scratch`.
pub(super) fn session_environment(
    launch: &[(String, String)],
    scratch: &Path,
) -> serde_json::Map<String, Value> {
    let mut variables: serde_json::Map<String, Value> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| {
            !matches!(
                name.to_ascii_uppercase().as_str(),
                "OPENCODE_PASSWORD" | "OPENCODE_SERVER_PASSWORD" | "OPENCODE_SERVER_USERNAME"
            )
        })
        .map(|(name, value)| (name, Value::String(value)))
        .collect();
    for (name, value) in launch {
        if name != "XDG_CONFIG_HOME" {
            variables.insert(name.clone(), Value::String(value.clone()));
        }
    }
    for name in ["TMPDIR", "TEMP", "TMP"] {
        variables.insert(name.into(), Value::String(path_text(scratch)));
    }
    variables
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_deny_by_default_and_end_with_the_decided_tools() {
        let rules = rules();
        let rules = rules.as_array().unwrap();
        assert_eq!(
            rules[0],
            json!({"action":"*","resource":"*","effect":"deny"})
        );
        // The last matching rule wins: nothing after the deny-all allows a decided tool.
        for action in ASKED {
            let last = rules
                .iter()
                .rfind(|rule| rule["action"] == action || rule["action"] == "*")
                .unwrap();
            assert_eq!(last["effect"], "ask", "{action}");
        }
        let subagents: Vec<_> = rules
            .iter()
            .filter(|rule| rule["action"] == "subagent")
            .collect();
        assert_eq!(
            subagents,
            [&json!({"action":"subagent","resource":SUBAGENT,"effect":"allow"})]
        );
        for denied in ["skill", "todowrite", "opencode_read_mcp_resource"] {
            let last = rules
                .iter()
                .rfind(|rule| rule["action"] == denied || rule["action"] == "*")
                .unwrap();
            assert_eq!(last["effect"], "deny", "{denied}");
        }
    }

    #[test]
    fn the_launch_isolates_configuration_and_keeps_the_password_out_of_commands() {
        let directory =
            std::env::temp_dir().join(format!("peer-oc-launch-{}", uuid::Uuid::new_v4()));
        let (command, shared) = command(Path::new("opencode"), &directory, "secret").unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            ["serve", "--stdio", "--hostname", "127.0.0.1", "--port", "0"]
        );
        let env: std::collections::HashMap<_, _> = command
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        assert_eq!(env["OPENCODE_PASSWORD"].as_deref(), Some("secret"));
        assert_eq!(env["OPENCODE_SERVER_PASSWORD"], None);
        assert_eq!(
            env["OPENCODE_DISABLE_PROJECT_CONFIG"].as_deref(),
            Some("true")
        );
        let content: Value =
            serde_json::from_str(env["OPENCODE_CONFIG_CONTENT"].as_deref().unwrap()).unwrap();
        assert_eq!(content["default_agent"], AGENT);
        assert_eq!(content["agents"][AGENT]["permissions"], rules());
        assert_eq!(content["agents"][SUBAGENT]["permissions"], rules());
        assert_eq!(content["agents"][SUBAGENT]["mode"], "subagent");
        assert!(shared.iter().all(|(name, _)| !name.contains("PASSWORD")));
        let scratch = directory.join("scratch");
        let environment = session_environment(&shared, &scratch);
        assert_eq!(environment["TEMP"], json!(scratch.to_string_lossy()));
        let inherited_config_home = std::env::var("XDG_CONFIG_HOME").ok().map(Value::String);
        assert!(
            environment.get("XDG_CONFIG_HOME") == inherited_config_home.as_ref(),
            "session commands must keep the inherited config directory"
        );
        assert!(
            environment
                .keys()
                .all(|name| !name.to_ascii_uppercase().contains("OPENCODE_PASSWORD"))
        );
        std::fs::remove_dir_all(directory).unwrap();
    }
}
