//! The long-lived Claude Code processes of agent contexts (SPEC-026 D10, REQ-152, probe 6).
//!
//! One process per agent context serves every turn of that context: a turn checks the process
//! out ([`ClaudeProcesses::checkout`]), writes its user message, reads until its `result` and
//! returns the process through its [`Lease`]. A turn that did not end on its `result` (a failure,
//! an unanswered interrupt) ends the process instead, so no later turn reads a stream in an
//! unknown state.
//!
//! A context's turns and Compact now use the same process owner: [`SessionLaunch`]
//! builds the invocation and the launch identity a reused process must match, and
//! [`Lease::reuse`] and [`Lease::start`] keep or replace the process, start it and switch its
//! model.
//!
//! Dependency direction: used by the Claude Code turn, Compact now and the workbench lifecycle;
//! depends on the shared process owner, the program identity and the invocation.
use super::invocation::{Grant, Invocation, PermissionMode, Session};
use super::turn_folder::TurnFolder;
use crate::WorkbenchError;
use crate::agent::providers::context_process::{ContextProcess, ContextProcesses, Lease};
use crate::agent::providers::program_identity::ProgramIdentity;
use crate::agent::{
    AgentConfiguration, capture::SessionPlace, continuity, extensions::McpServer,
    persistence::ProviderSettings, policy::ContainmentPolicy, stop::StopCheckpoint,
};
use crate::json_process::JsonProcess;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// Each Claude context retains its own verified stream between turns.
pub(crate) type ClaudeProcesses = ContextProcesses<LiveProcess>;

/// What a process was started with, apart from the session and the model (which a running
/// process changes with `set_model`). A turn whose identity differs restarts the process with
/// `--resume`: another grant, deny rules, added folders, web access, effort, instructions, the
/// extensions' MCP servers, working directory or Claude Code program (its path, size, time and
/// contents, so an update counts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct LaunchIdentity {
    pub program: ProgramIdentity,
    pub working_directory: PathBuf,
    pub arguments: Vec<OsString>,
    /// The process was started with the hook that keeps the main agent's automatic turns reading
    /// only, which a discussion with a second agent needs. Every turn of such a discussion is
    /// started with it, so they share one process and the session's cached beginning.
    pub keeps_automatic_turns_reading: bool,
}

/// What a context's Claude Code session at a [`SessionPlace`] is started with: the invocation
/// (the grant of the place's writable folder, the Settings' web access and the turn's mode) and the
/// identity a reused process must match. Built the same for a turn and for Compact now.
pub(in crate::agent) struct SessionLaunch<'a> {
    pub invocation: Invocation<'a>,
    pub identity: LaunchIdentity,
}

/// Whether a process runs a discussion turn or a context-maintenance command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionPurpose {
    Turn,
    Compact,
}

impl<'a> SessionLaunch<'a> {
    /// Builds the launch of `session` with `configuration` at `place`, in the context's `folder`,
    /// under `policy`, with the place's `mcp_servers` ([`SessionPlace::mcp_servers`]), and verifies
    /// that the invocation keeps PeerSpec's protected paths.
    ///
    /// Errors: a protected path the invocation would expose, the program's identity.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        models: &super::model_cache::ClaudeModelCache,
        executable: &'a Path,
        configuration: &'a AgentConfiguration,
        session: &'a Session,
        place: &SessionPlace<'a>,
        folder: &'a TurnFolder,
        policy: &'a ContainmentPolicy,
        settings: &ProviderSettings,
        mcp_servers: &'a [McpServer],
        purpose: SessionPurpose,
    ) -> Result<Self, WorkbenchError> {
        // A compaction command is not permission to run unrestricted tools, even in a session
        // that normally runs under native bypass.
        let read_only_compaction = purpose == SessionPurpose::Compact && place.access.is_full();
        let invocation = Invocation {
            executable,
            model: &configuration.model.model_id,
            effort: &configuration.reasoning_effort,
            session,
            repository: &place.repository.root,
            context: &folder.context,
            scratch: &folder.scratch,
            new_specification: place.new_specification,
            project_directory: place.project_directory,
            instructions: continuity::DEVELOPER_INSTRUCTIONS,
            policy,
            grant: if read_only_compaction {
                Grant::ReadOnly
            } else {
                Grant::for_turn(
                    place.writable_directory(),
                    &folder.scratch,
                    [
                        place
                            .project_directory
                            .map_or(place.repository.root.as_path(), |_| {
                                folder.context.as_path()
                            }),
                        &folder.context,
                    ],
                    place.access,
                )
            },
            web: settings.claude_web && !read_only_compaction,
            permission_mode: if read_only_compaction {
                PermissionMode::DontAsk
            } else {
                PermissionMode::for_turn(place.access)
            },
            mcp_servers: if read_only_compaction {
                &[]
            } else {
                mcp_servers
            },
            parent_workspace: place.parent_workspace,
        };
        invocation.verify_protected()?;
        let identity = LaunchIdentity {
            program: models.program(executable)?,
            working_directory: place.working_directory().to_owned(),
            arguments: invocation.launch_arguments(),
            keeps_automatic_turns_reading: false,
        };
        Ok(Self {
            invocation,
            identity,
        })
    }
}

/// A started Claude Code process with what the turns that reuse it must know.
pub(crate) struct LiveProcess {
    pub(super) process: JsonProcess<Value>,
    pub(super) launch: LaunchIdentity,
    /// The session the process runs; every turn's `system/init` must report it.
    pub(super) session_id: String,
    /// The model the process runs, as PeerSpec passed it (`--model` or `set_model`).
    pub(super) model: String,
    /// Whether Claude Code has not refused the question hook registered at start. The hook is
    /// registered once per process (probe 3), so a refusal holds for every later turn.
    pub(super) hook_registered: bool,
    /// Whether a tool call is refused when the hook of
    /// [`LaunchIdentity::keeps_automatic_turns_reading`] fails; `None` until Claude Code answered
    /// the registration.
    pub(super) reading_enforced: Option<bool>,
    /// What its turns showed about the models' reasoning; a turn can open with a progress update.
    pub(super) hidden_reasoning: super::stream::HiddenReasoning,
}

impl ContextProcess for LiveProcess {
    const PROVIDER: &'static str = "Claude Code";
    /// Whether the process can take another turn: it is running, and nothing arrived since its
    /// last `result` that belongs to a turn (output, a request, or the end of its stream).
    /// Lifecycle events and control responses arriving late (a `completed` or `cancelled` of an
    /// earlier message) belong to no turn and are dropped.
    fn usable(&mut self) -> bool {
        if !matches!(self.process.tree.child_mut().try_wait(), Ok(None)) {
            return false;
        }
        // A provider streaming status indefinitely must not hold up a follow-up.
        for _ in 0..1024 {
            match self.process.receiver.try_recv() {
                Ok(Ok(line)) => {
                    self.note_hooks(&line);
                    if !matches!(
                        line["type"].as_str(),
                        Some("command_lifecycle" | "control_response" | "rate_limit_event")
                    ) {
                        return false;
                    }
                }
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            }
        }
        false
    }
}

impl Lease<'_, LiveProcess> {
    /// Keeps the idle process only when it was started as `identity` and runs `session`; one
    /// started with anything else, or running another session, ends, so [`Self::start`] starts
    /// it again (with `--resume` for the context's session, or with a new one).
    pub(in crate::agent) fn reuse(&mut self, identity: &LaunchIdentity, session: &Session) {
        if let Some(mut live) = self.live.take() {
            if live.launch == *identity && *session == Session::Resume(live.session_id.clone()) {
                self.live = Some(live);
            } else {
                live.process.terminate();
            }
        }
    }

    /// Starts the process of `launch` when the lease holds none, registering the question hook
    /// once per process (probe 3), and switches a running process to the launch's model in
    /// place (`set_model`, probe 6). Returns the `set_model` request to watch, when one was sent.
    ///
    /// Errors: the process cannot start or take a request, a stop.
    pub(in crate::agent) fn start(
        &mut self,
        launch: SessionLaunch<'_>,
        stop: &StopCheckpoint,
    ) -> Result<Option<String>, WorkbenchError> {
        let SessionLaunch {
            invocation,
            identity,
        } = launch;
        let model = invocation.model;
        let live = match &mut self.live {
            Some(live) => live,
            None => {
                let mut process = JsonProcess::<Value>::spawn(
                    invocation.command(),
                    &identity.working_directory,
                    invocation.scratch,
                    "Claude Code",
                )?;
                let mut hooks =
                    super::turn::hook_registration(invocation.uses_project_write_hook());
                if identity.keeps_automatic_turns_reading {
                    super::turn::add_reading_hook(&mut hooks);
                }
                process.send(&hooks, stop.cancellation())?;
                self.live.insert(LiveProcess {
                    process,
                    launch: identity,
                    session_id: invocation.session.id().to_owned(),
                    model: model.to_owned(),
                    hook_registered: true,
                    reading_enforced: None,
                    hidden_reasoning: Default::default(),
                })
            }
        };
        if live.model == model {
            return Ok(None);
        }
        let request_id = format!("peer-spec-model-{}", uuid::Uuid::new_v4());
        live.process.send(
            &json!({"type": "control_request", "request_id": request_id,
                "request": {"subtype": "set_model", "model": model}}),
            stop.cancellation(),
        )?;
        live.model = model.to_owned();
        Ok(Some(request_id))
    }
}

impl LiveProcess {
    /// Notes in `line` the answer to the hook registration, which may arrive at any time.
    pub(super) fn note_hooks(&mut self, line: &Value) {
        let response = &line["response"];
        if line["type"] == "control_response"
            && response["request_id"] == super::turn::HOOK_REQUEST_ID
        {
            // Without a second agent, only the turn itself takes note of a refusal.
            if self.launch.keeps_automatic_turns_reading && response["subtype"] == "error" {
                self.hook_registered = false;
            }
            self.reading_enforced = Some(
                response["subtype"] == "success"
                    && response["response"]["hook_on_failure_supported"] == true,
            );
        }
    }

    /// Whether Claude Code confirmed that a turn sent now can be kept reading only, waiting for its
    /// answer to the hook registration if need be. Only an automatic turn needs it.
    ///
    /// Errors: a stop.
    pub(super) fn keeps_reading(&mut self, stop: &StopCheckpoint) -> Result<bool, WorkbenchError> {
        let deadline = Instant::now() + super::turn::INIT_TIMEOUT;
        while self.launch.keeps_automatic_turns_reading
            && self.reading_enforced.is_none()
            && Instant::now() < deadline
        {
            stop.check()?;
            match self
                .process
                .receiver
                .recv_timeout(Duration::from_millis(100))
            {
                Ok(Ok(line)) => self.note_hooks(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(self.reading_enforced == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::providers::context_process::CAPACITY;
    use crate::test_support::fake_provider;

    /// A live `fake-claude` turn process for `context`, which exits when its stdin closes.
    fn started(folder: &Path) -> LiveProcess {
        use crate::agent::providers::program_identity::ProgramDigests;
        let program = fake_provider::built_program("fake-claude");
        let mut command = std::process::Command::new(&program);
        command.args(["--session-id", "session"]);
        LiveProcess {
            process: JsonProcess::spawn(command, folder, folder, "Claude Code").unwrap(),
            launch: LaunchIdentity {
                program: ProgramDigests::default()
                    .identity(&program, "Claude Code")
                    .unwrap(),
                working_directory: folder.to_owned(),
                arguments: Vec::new(),
                keeps_automatic_turns_reading: false,
            },
            session_id: "session".into(),
            model: "m".into(),
            hook_registered: true,
            reading_enforced: None,
            hidden_reasoning: Default::default(),
        }
    }

    /// Runs one turn of `context`: checks it out, starts a process when it has none, and returns
    /// it; the process's id.
    fn turn(processes: &ClaudeProcesses, folder: &Path, context: &str) -> u32 {
        let mut lease = processes.checkout(context).unwrap();
        if lease.live.is_none() {
            lease.live = Some(started(folder));
        }
        let id = lease.live.as_ref().unwrap().process.tree.child().id();
        lease.keep();
        id
    }

    fn eventually(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// D10: at most three processes stay; returning a fourth stops the least recently used idle
    /// one, a busy process is never stopped (a fourth runs while three are busy), a reused
    /// process keeps its identity, and close ends every process.
    #[test]
    fn the_least_recently_used_idle_process_stops_above_the_cap_and_close_ends_all() {
        let folder = std::env::temp_dir().join(format!("peer-live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let processes = ClaudeProcesses::default();
        let a = turn(&processes, &folder, "a");
        let b = turn(&processes, &folder, "b");
        let c = turn(&processes, &folder, "c");
        assert_eq!(turn(&processes, &folder, "a"), a, "a reused its process");
        let d = turn(&processes, &folder, "d");
        assert_eq!(processes.live_count(), CAPACITY);
        assert!(eventually(|| crate::platform::fixtures::process_is_gone(b)));
        for running in [a, c, d] {
            assert!(!crate::platform::fixtures::process_is_gone(running));
        }

        // Three busy turns and a fourth context: it starts its own process, and stops when it
        // is returned while the others are still busy.
        let busy: Vec<Lease<'_, LiveProcess>> = ["a", "c", "d"]
            .iter()
            .map(|context| processes.checkout(context).unwrap())
            .collect();
        let e = turn(&processes, &folder, "e");
        assert!(eventually(|| crate::platform::fixtures::process_is_gone(e)));
        for running in [a, c, d] {
            assert!(!crate::platform::fixtures::process_is_gone(running));
        }
        let mut busy = busy;
        for lease in &mut busy {
            lease.keep();
        }
        drop(busy);
        assert_eq!(processes.live_count(), CAPACITY);

        // A context reset ends its idle process at once.
        processes.stop("a");
        assert!(crate::platform::fixtures::process_is_gone(a));

        let started = Instant::now();
        processes.close();
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
        for gone in [c, d] {
            assert!(crate::platform::fixtures::process_is_gone(gone));
        }
        assert!(
            processes.checkout("a").is_err(),
            "a closed registry starts nothing"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// D10: an idle process stops after the idle limit; a busy one never does.
    #[test]
    fn an_idle_process_stops_after_the_limit() {
        let folder = std::env::temp_dir().join(format!("peer-live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let processes = ClaudeProcesses::default();
        processes.set_idle_limit(Duration::from_millis(200));
        let idle = turn(&processes, &folder, "idle");
        let mut lease = processes.checkout("busy").unwrap();
        lease.live = Some(started(&folder));
        let busy = lease.live.as_ref().unwrap().process.tree.child().id();
        assert!(eventually(|| crate::platform::fixtures::process_is_gone(
            idle
        )));
        assert!(!crate::platform::fixtures::process_is_gone(busy));
        assert_eq!(processes.live_count(), 1);
        drop(lease);
        assert!(
            crate::platform::fixtures::process_is_gone(busy),
            "not kept: ended"
        );
        processes.close();
        let _ = std::fs::remove_dir_all(&folder);
    }
}
