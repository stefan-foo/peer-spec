//! What explicitly selected extensions give agent sessions: their agent notes, as
//! one digest-gated turn context entry (`capture`), the instructions of the commands the current
//! human message invokes, as an entry of that turn only, and their agent tools, as MCP servers
//! each provider adds to its session.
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
    /// Programs whose background requests use the host-owned session.
    sessions: Vec<String>,
    /// Current command instructions, never replayed as a fresh request on later turns.
    commands: Vec<(String, String)>,
    /// Explicitly selected workflows need their declared tools, including on follow-up turns.
    command_tools: bool,
}

/// One MCP server a provider session gets: an extension's program over stdio, or Peer Spec's own
/// tools over streamable HTTP on the loopback interface (`agent::tools`, SPEC-035 D7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct McpServer {
    /// `peerspec-<extension id>` for an extension, `peerspec` for Peer Spec's own tools;
    /// providers prefix the server's tools with it.
    pub name: String,
    pub transport: McpTransport,
}

/// How a provider reaches an [`McpServer`]. `Debug` prints the bearer token as `<redacted>`, so a
/// logged or asserted server never discloses it.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::agent) enum McpTransport {
    /// The provider starts `command` with `args` and bridge settings for a hosted session.
    Stdio {
        /// The absolute path of the extension's installed program.
        command: String,
        /// `["mcp", "--root", <the session's working directory>]`.
        args: Vec<String>,
        host_url: Option<String>,
    },
    /// The provider posts JSON-RPC to `url` with `Authorization: Bearer <token>`.
    Http { url: String, token: String },
}

impl std::fmt::Debug for McpTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stdio {
                command,
                args,
                host_url,
            } => formatter
                .debug_struct("Stdio")
                .field("command", command)
                .field("args", args)
                .field("host_url", host_url)
                .finish(),
            Self::Http { url, .. } => formatter
                .debug_struct("Http")
                .field("url", url)
                .field("token", &"<redacted>")
                .finish(),
        }
    }
}

/// The environment variable a provider process started with an [`McpTransport::Http`] server
/// (Peer Spec's own tools, the only such server) reads the server's bearer token from, so the
/// token never appears on the provider's command line, where other local users could list it.
pub(in crate::agent) const TOOLS_TOKEN_VARIABLE: &str = "PEER_SPEC_TOOLS_TOKEN";

impl McpServer {
    /// The environment of a provider process started with `servers`: the token of its `Http`
    /// server as [`TOOLS_TOKEN_VARIABLE`]; empty without one.
    pub(in crate::agent) fn token_environment(
        servers: &[McpServer],
    ) -> Vec<(&'static str, String)> {
        servers
            .iter()
            .find_map(|server| match &server.transport {
                McpTransport::Http { token, .. } => Some((TOOLS_TOKEN_VARIABLE, token.clone())),
                McpTransport::Stdio { .. } => None,
            })
            .into_iter()
            .collect()
    }

    /// An extension's stdio server.
    pub(in crate::agent) fn stdio(name: String, command: String, args: Vec<String>) -> Self {
        Self {
            name,
            transport: McpTransport::Stdio {
                command,
                args,
                host_url: None,
            },
        }
    }
}

impl AgentExtensions {
    /// Resolves human invocations and specifically associated documents against one claims snapshot.
    /// Installed programs alone never contribute notes or tools. Missing required commands refuse
    /// the turn before any provider starts; implicit documents activate only their current owner.
    pub(in crate::agent) fn read(
        state: &CoreState,
        human_bodies: &[&str],
        current_body: Option<&str>,
        document_paths: &[String],
    ) -> Result<Self, WorkbenchError> {
        let claims = state.plugin_claims()?;
        let mut ids = std::collections::BTreeSet::new();
        let mut command_tools = false;
        for body in human_bodies {
            // An earlier message's damaged selection selects nothing, as a disabled one does: it
            // was posted without validation and must not refuse every later turn.
            let Ok(invocations) = crate::extension_commands::decode(body) else {
                continue;
            };
            for invocation in invocations {
                // Historical invocation retains availability only while its contribution remains enabled.
                let Ok(claim) = crate::extension_commands::resolve(&claims, &invocation) else {
                    continue;
                };
                ids.insert(claim.plugin_id.clone());
                command_tools |= claims
                    .program(&claim.plugin_id)
                    .is_some_and(|program| program.agent_tools);
            }
        }
        let mut commands = Vec::new();
        if let Some(body) = current_body {
            for invocation in crate::extension_commands::decode(body)? {
                let claim = crate::extension_commands::resolve(&claims, &invocation)?;
                ids.insert(claim.plugin_id.clone());
                command_tools |= claims
                    .program(&claim.plugin_id)
                    .is_some_and(|program| program.agent_tools);
                let label = format!("/{}:{}", invocation.plugin_id, invocation.name);
                if !commands.iter().any(|(known, _)| known == &label) {
                    commands.push((label, claim.command.instructions.clone()));
                }
            }
        }
        for path in document_paths {
            if let Some(viewer) = claims.viewer(path) {
                ids.insert(viewer.plugin_id.clone());
            }
        }
        let selected = claims
            .programs()
            .iter()
            .filter(|program| ids.contains(&program.id))
            .cloned()
            .collect::<Vec<_>>();
        let mut result = Self::from_programs(&selected);
        result.commands = commands;
        result.command_tools = command_tools;
        Ok(result)
    }

    /// Whether an explicitly selected workflow requires tools unsupported by a provider.
    pub(in crate::agent) fn requires_command_tools(&self) -> bool {
        self.command_tools
    }

    /// The notes and tools of `programs`, which are sorted by id.
    pub(in crate::agent) fn from_programs(programs: &[ActiveProgram]) -> Self {
        Self {
            commands: Vec::new(),
            command_tools: false,
            sessions: programs
                .iter()
                .filter(|p| p.agent_tools && p.request_session)
                .map(|p| p.id.clone())
                .collect(),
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

    /// The active extensions' notes, for the digest-gated `peerspec_extensions` entry. No text
    /// without a note.
    pub(in crate::agent) fn note(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let mut text = String::from("Extensions active for this work:");
        for (name, note) in &self.notes {
            text.push_str(&format!("\n{name}: {note}"));
        }
        Some(text)
    }

    /// The instructions of the commands the current human message invokes, for the
    /// `peerspec_extension_commands` entry of that turn. Never digest-gated: each invocation
    /// states them, and a turn that invokes none has no text.
    pub(in crate::agent) fn command_instructions(&self) -> Option<String> {
        if self.commands.is_empty() {
            return None;
        }
        let mut text = String::from("Commands invoked in the current human message:");
        for (label, instructions) in &self.commands {
            text.push_str(&format!("\n{label}: {instructions}"));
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
                Ok(McpServer::stdio(
                    format!("{SERVER_PREFIX}{id}"),
                    unicode(program)?,
                    vec!["mcp".into(), "--root".into(), unicode(root)?],
                ))
            })
            .collect()
    }

    pub(in crate::agent) fn session_ids(&self) -> &[String] {
        &self.sessions
    }
}

/// Adds the names of `servers` to a continuity `boundary` object as `mcp_servers`, so providers
/// can restart with replay when only the extension tools change. With no servers the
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
            request_session: false,
            agent_note: agent_note.map(str::to_owned),
        }
    }

    #[test]
    fn debug_output_of_a_tools_server_redacts_its_bearer_token() {
        let server = McpServer {
            name: "peerspec".into(),
            transport: McpTransport::Http {
                url: "http://127.0.0.1:1/mcp".into(),
                token: "secret-token".into(),
            },
        };
        let printed = format!("{server:?}");
        assert!(!printed.contains("secret-token"), "{printed}");
        assert!(printed.contains("<redacted>"), "{printed}");
        assert!(printed.contains("http://127.0.0.1:1/mcp"), "{printed}");
    }

    #[test]
    fn activation_requires_human_selection_or_associated_document_and_retains_only_availability() {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "other",
            "Other",
            ".other.yaml",
        );
        let inactive = AgentExtensions::read(&app.core, &[], None, &[]).unwrap();
        assert!(inactive.note().is_none());
        assert!(inactive.command_instructions().is_none());
        assert!(inactive.servers(Path::new("/copy")).unwrap().is_empty());
        let body = "[/flow:design](peer-command:flow/design)";
        let active = AgentExtensions::read(&app.core, &[body], Some(body), &[]).unwrap();
        assert_eq!(
            active.note().as_deref(),
            Some("Extensions active for this work:\nFlow: Flow note.")
        );
        assert_eq!(
            active.command_instructions().as_deref(),
            Some(
                "Commands invoked in the current human message:\n/flow:design: Use the flow tools to design the model."
            )
        );
        assert!(active.requires_command_tools());
        assert_eq!(active.servers(Path::new("/copy")).unwrap().len(), 1);
        let follow_up =
            AgentExtensions::read(&app.core, &[body, "Continue"], Some("Continue"), &[]).unwrap();
        assert!(follow_up.requires_command_tools());
        assert_eq!(follow_up.note(), active.note());
        assert!(follow_up.command_instructions().is_none());
        let document =
            AgentExtensions::read(&app.core, &[], None, &["models/orders.demo.yaml".into()])
                .unwrap();
        assert_eq!(document.servers(Path::new("/copy")).unwrap().len(), 1);
        assert!(!document.requires_command_tools());
        let inert =
            AgentExtensions::read(&app.core, &["> /flow:design\n\n`/flow:design`"], None, &[])
                .unwrap();
        assert!(inert.note().is_none());
        // An earlier message's damaged selection selects nothing instead of refusing the turn.
        let damaged = "[/flow:design](peer-command:flow)";
        let after_damage =
            AgentExtensions::read(&app.core, &[damaged, "Continue"], Some("Continue"), &[])
                .unwrap();
        assert!(after_damage.note().is_none());
        app.set_plugin_enabled("flow", false).unwrap();
        let disabled_history =
            AgentExtensions::read(&app.core, &[body], Some("Continue"), &[]).unwrap();
        assert!(disabled_history.note().is_none());
        assert!(
            disabled_history
                .servers(Path::new("/copy"))
                .unwrap()
                .is_empty()
        );
        assert!(
            AgentExtensions::read(&app.core, &[body], Some(body), &[])
                .unwrap_err()
                .to_string()
                .contains("unavailable")
        );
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
                "Extensions active for this work:\na-flow name: Use the flow tools.\nb-notes name: Notes only."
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
                McpServer::stdio(
                    "peerspec-a-flow".into(),
                    program_path("a-flow"),
                    vec!["mcp".into(), "--root".into(), "/copy".into()],
                ),
                McpServer::stdio(
                    "peerspec-c-tools".into(),
                    program_path("c-tools"),
                    vec!["mcp".into(), "--root".into(), "/copy".into()],
                ),
            ]
        );
    }
}
