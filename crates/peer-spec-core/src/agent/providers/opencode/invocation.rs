//! OpenCode launch isolation. The CLI retains its credential data directory and backend API-key
//! environment, but gets an empty configuration directory, no project configuration, no external
//! plugins, skills, MCP servers, formatters or language servers.
use crate::WorkbenchError;
use crate::agent::extensions::McpServer;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// The primary agent the launch configuration defines; each turn selects it as the session mode
/// so a user's default agent cannot change permissions.
pub(super) const AGENT: &str = "peer-spec";

/// Starts only the verified ACP contract, with an explicit primary agent whose tools always ask.
/// A refused permission (the person's Deny, or a request PeerSpec refuses itself) lets the agent
/// continue without it (`continue_loop_on_deny`): OpenCode otherwise ends the turn with no answer.
/// The extensions' `mcp_servers`, which the turn's session gets (`session/new`, `session/load`),
/// have their read-only tools allowed (`<server>_*`, OpenCode's MCP tool names; SPEC-031 §5);
/// without any the permissions are the same as before extensions existed.
pub(super) fn command(
    executable: &Path,
    scratch: &Path,
    mcp_servers: &[McpServer],
) -> Result<Command, WorkbenchError> {
    isolated(executable, "acp", scratch, mcp_servers)
}

/// Starts the program's own HTTP server with the same isolation, behind `password`
/// ([`super::server::session_fork`]). It gets no prompt, so no tool ever runs in it.
pub(super) fn serve_command(
    executable: &Path,
    scratch: &Path,
    password: &str,
) -> Result<Command, WorkbenchError> {
    let mut command = isolated(executable, "serve", scratch, &[])?;
    command.env("OPENCODE_SERVER_PASSWORD", password);
    Ok(command)
}

fn isolated(
    executable: &Path,
    subcommand: &str,
    scratch: &Path,
    mcp_servers: &[McpServer],
) -> Result<Command, WorkbenchError> {
    let config = scratch.join("opencode-config");
    std::fs::create_dir_all(&config)?;
    let mut permissions = json!({"*":"deny", "read":"ask", "glob":"ask", "grep":"ask", "edit":"ask",
        "bash":"ask", "external_directory":"ask", "webfetch":"ask", "websearch":"ask", "codesearch":"ask"});
    if let Value::Object(rules) = &mut permissions {
        for server in mcp_servers {
            rules.insert(format!("{}_*", server.name), json!("allow"));
        }
    }
    let content = json!({"$schema":"https://opencode.ai/config.json", "autoupdate":false, "share":"disabled",
        "lsp":false,"formatter":false,"permission":permissions,"experimental":{"continue_loop_on_deny":true},
        "default_agent":AGENT, "agent":{(AGENT):{"mode":"primary","description":"PeerSpec's controlled authoring session","permission":permissions}}});
    let empty = config.join("empty.json");
    std::fs::write(&empty, b"{}")?;
    let mut command = Command::new(executable);
    command
        .args([
            subcommand,
            "--pure",
            "--hostname",
            "127.0.0.1",
            "--port",
            "0",
        ])
        .env("XDG_CONFIG_HOME", &config)
        .env("OPENCODE_CONFIG_DIR", &config)
        .env("OPENCODE_CONFIG", &empty)
        .env("OPENCODE_CONFIG_CONTENT", serde_json::to_string(&content)?)
        .env("OPENCODE_PERMISSION", serde_json::to_string(&permissions)?)
        .env("OPENCODE_DISABLE_PROJECT_CONFIG", "true")
        .env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "true")
        .env("OPENCODE_DISABLE_CLAUDE_CODE", "true")
        .env("OPENCODE_DISABLE_DEFAULT_PLUGINS", "true")
        .env("OPENCODE_DISABLE_LSP_DOWNLOAD", "true")
        .env("OPENCODE_DISABLE_AUTOUPDATE", "true")
        .env("OPENCODE_DISABLE_AUTO_SHARE", "true")
        .env("OPENCODE_PURE", "true")
        .env_remove("OPENCODE_SERVER_PASSWORD")
        .env_remove("OPENCODE_SERVER_USERNAME");
    Ok(command)
}
