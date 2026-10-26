//! What the active program extensions give agent sessions (SPEC-031 §5): their agent notes, as
//! one digest-gated turn context entry (`capture`), and their agent tools, as MCP servers each
//! provider adds to its session.
//!
//! A turn reads the extensions once, when its capture is built (`prepare_run`); Compact now reads
//! them for the context it compacts. Providers receive the servers as [`McpServer`] values through
//! the session's place (`capture::SessionPlace`) and never read the extension registry. With no
//! active extension that has agent tools there is no server, and every provider starts exactly as
//! it did before extensions existed (the no-extension invariant).
//!
//! Dependency direction: reads `plugins` claims; used by `capture` and the providers.
use crate::plugins::ActiveProgram;
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The prefix of every extension's MCP server name: `peerspec-<extension id>`.
const SERVER_PREFIX: &str = "peerspec-";

/// The agent notes and agent tools of the active program extensions at one moment, sorted by
/// extension id. Empty when no active extension contributes either.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::agent) struct AgentExtensions {
    /// `(name, note)` of each extension with an agent note.
    notes: Vec<(String, String)>,
    /// `(id, program)` of each extension whose program serves agent tools.
    tools: Vec<(String, PathBuf)>,
}

/// One extension's MCP server as a provider starts it over stdio: `command` with `args`, no extra
/// environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct McpServer {
    /// `peerspec-<extension id>`; providers prefix its tools with it.
    pub name: String,
    /// The absolute path of the extension's installed program.
    pub command: String,
    /// `["mcp", "--root", <the session's working directory>]`.
    pub args: Vec<String>,
}

impl AgentExtensions {
    /// The extensions active in `state`'s data directory now.
    ///
    /// Errors: the extension registry cannot be read.
    pub(in crate::agent) fn read(state: &CoreState) -> Result<Self, WorkbenchError> {
        Ok(Self::from_programs(state.plugin_claims()?.programs()))
    }

    /// The notes and tools of `programs`, which are sorted by id.
    pub(in crate::agent) fn from_programs(programs: &[ActiveProgram]) -> Self {
        Self {
            notes: programs
                .iter()
                .filter_map(|program| Some((program.name.clone(), program.agent_note.clone()?)))
                .collect(),
            tools: programs
                .iter()
                .filter(|program| program.agent_tools)
                .map(|program| (program.id.clone(), program.program.clone()))
                .collect(),
        }
    }

    /// The text of the `peerspec_extensions` entry: "Installed extensions:" then one
    /// `<name>: <note>` line per extension. `None` when no extension has a note.
    pub(in crate::agent) fn note(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let mut text = String::from("Installed extensions:");
        for (name, note) in &self.notes {
            text.push_str(&format!("\n{name}: {note}"));
        }
        Some(text)
    }

    /// The MCP servers of a session whose working directory is `root`: one per extension with
    /// agent tools, its program started as `<program> mcp --root <root>`. Empty without such an
    /// extension.
    ///
    /// Errors: a program or `root` path that is not valid Unicode (providers take the servers as
    /// JSON or TOML text).
    pub(in crate::agent) fn servers(&self, root: &Path) -> Result<Vec<McpServer>, WorkbenchError> {
        self.tools
            .iter()
            .map(|(id, program)| {
                Ok(McpServer {
                    name: format!("{SERVER_PREFIX}{id}"),
                    command: unicode(program)?,
                    args: vec!["mcp".into(), "--root".into(), unicode(root)?],
                })
            })
            .collect()
    }
}

/// Adds the names of `servers` to a continuity `boundary` object as `mcp_servers`, so a changed
/// set of extension servers is refused as a new context (SPEC-031 §5). With no servers the
/// boundary stays exactly as it was before extensions existed (the no-extension invariant).
pub(in crate::agent) fn add_to_boundary(boundary: &mut Value, servers: &[McpServer]) {
    if !servers.is_empty() {
        boundary["mcp_servers"] = json!(
            servers
                .iter()
                .map(|server| server.name.as_str())
                .collect::<Vec<_>>()
        );
    }
}

fn unicode(path: &Path) -> Result<String, WorkbenchError> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        WorkbenchError::Unavailable(
            "An extension's agent tools need a program and working directory whose paths are valid Unicode. No agent turn was started.".into(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(id: &str, agent_tools: bool, agent_note: Option<&str>) -> ActiveProgram {
        ActiveProgram {
            id: id.into(),
            name: format!("{id} name"),
            checksum: "sha256:0".into(),
            program: PathBuf::from(format!("/extensions/{id}/bin/{id}")),
            agent_tools,
            agent_note: agent_note.map(str::to_owned),
        }
    }

    /// Extensions without agent tools or notes give a session nothing; the others give one
    /// server each, rooted in the session's working directory, and one note line each, in id
    /// order.
    #[test]
    fn notes_and_servers_follow_the_contributions_in_id_order() {
        assert_eq!(
            AgentExtensions::from_programs(&[]),
            AgentExtensions::default()
        );
        let none = AgentExtensions::from_programs(&[program("viewer", false, None)]);
        assert_eq!(none.note(), None);
        assert!(none.servers(Path::new("/copy")).unwrap().is_empty());
        let both = AgentExtensions::from_programs(&[
            program("a-flow", true, Some("Use the flow tools.")),
            program("b-notes", false, Some("Notes only.")),
            program("c-tools", true, None),
        ]);
        assert_eq!(
            both.note().as_deref(),
            Some(
                "Installed extensions:\na-flow name: Use the flow tools.\nb-notes name: Notes only."
            )
        );
        let program_path = |id: &str| {
            PathBuf::from(format!("/extensions/{id}/bin/{id}"))
                .to_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            both.servers(Path::new("/copy")).unwrap(),
            vec![
                McpServer {
                    name: "peerspec-a-flow".into(),
                    command: program_path("a-flow"),
                    args: vec!["mcp".into(), "--root".into(), "/copy".into()],
                },
                McpServer {
                    name: "peerspec-c-tools".into(),
                    command: program_path("c-tools"),
                    args: vec!["mcp".into(), "--root".into(), "/copy".into()],
                },
            ]
        );
    }
}
