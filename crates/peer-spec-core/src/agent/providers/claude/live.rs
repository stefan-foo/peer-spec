//! The long-lived Claude Code processes of agent contexts (SPEC-026 D10, REQ-152, probe 6).
//!
//! One process per agent context serves every turn of that context: a turn checks the process
//! out ([`ClaudeProcesses::checkout`]), writes its user message, reads until its `result` and
//! returns the process through its [`Lease`]. A turn that did not end on its `result` (a failure,
//! an unanswered interrupt) ends the process instead, so no later turn reads a stream in an
//! unknown state.
//!
//! The registry is owned by the workbench's [`CoreState`](crate::workbench_state::CoreState):
//!
//! - At most [`CAPACITY`] processes stay alive. When a returned process makes more, the least
//!   recently used idle ones stop. A process with a turn in progress is never stopped: if every
//!   live process is busy, a further context starts its own process anyway and the count drops
//!   back when the turns return (the simplest rule that never blocks or fails a turn).
//! - An idle process stops after [`IDLE_LIMIT`]. One reaper thread, started with the first
//!   returned process and joined by [`ClaudeProcesses::close`], ends idle and evicted processes,
//!   so no turn waits for another process's teardown.
//! - [`ClaudeProcesses::stop`] ends a context's process when the context is reset or closed; a
//!   busy one ends when its turn returns it.
//! - [`ClaudeProcesses::close`] (workbench close) ends every process within one teardown bound,
//!   in parallel.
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
use crate::agent::providers::process::ProviderProcess;
use crate::agent::providers::program_identity::{ProgramDigests, ProgramIdentity};
use crate::agent::{
    AgentConfiguration, capture::SessionPlace, continuity, extensions::McpServer,
    persistence::ProviderSettings, policy::ContainmentPolicy, stop::StopCheckpoint, unavailable,
};
use crate::execution::recover_lock;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long a process may stay idle before it stops.
pub(in crate::agent) const IDLE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How many processes stay alive at most while none of them is busy.
pub(in crate::agent) const CAPACITY: usize = 3;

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
    /// that the invocation keeps Peer Spec's protected paths.
    ///
    /// Errors: a protected path the invocation would expose, the program's identity.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        processes: &ClaudeProcesses,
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
            program: processes.program(executable)?,
            working_directory: place.working_directory().to_owned(),
            arguments: invocation.launch_arguments(),
        };
        Ok(Self {
            invocation,
            identity,
        })
    }
}

/// A started Claude Code process with what the turns that reuse it must know.
pub(in crate::agent) struct LiveProcess {
    pub process: ProviderProcess<Value>,
    pub launch: LaunchIdentity,
    /// The session the process runs; every turn's `system/init` must report it.
    pub session_id: String,
    /// The model the process runs, as Peer Spec passed it (`--model` or `set_model`).
    pub model: String,
    /// Whether Claude Code has not refused the question hook registered at start. The hook is
    /// registered once per process (probe 3), so a refusal holds for every later turn.
    pub hook_registered: bool,
}

impl LiveProcess {
    /// Whether the process can take another turn: it is running, and nothing arrived since its
    /// last `result` that belongs to a turn (output, a request, or the end of its stream).
    /// Lifecycle events and control responses arriving late (a `completed` or `cancelled` of an
    /// earlier message) belong to no turn and are dropped.
    fn usable(&mut self) -> bool {
        if !matches!(self.process.tree.child_mut().try_wait(), Ok(None)) {
            return false;
        }
        loop {
            match self.process.receiver.try_recv() {
                Ok(Ok(line)) => {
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
    }
}

/// One context's entry.
enum Slot {
    Idle {
        live: LiveProcess,
        since: Instant,
    },
    /// A turn holds the process (or is starting one); `retire` ends it when it is returned.
    Busy {
        retire: bool,
    },
}

struct Registry {
    slots: HashMap<String, Slot>,
    /// Evicted or expired processes the reaper ends.
    retired: Vec<LiveProcess>,
    closed: bool,
    idle_limit: Duration,
}

struct Shared {
    registry: Mutex<Registry>,
    changed: Condvar,
}

/// The registry of live Claude Code processes by agent context; see the module documentation.
pub(crate) struct ClaudeProcesses {
    shared: Arc<Shared>,
    reaper: Mutex<Option<JoinHandle<()>>>,
    digests: ProgramDigests,
}

impl Default for ClaudeProcesses {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                registry: Mutex::new(Registry {
                    slots: HashMap::new(),
                    retired: Vec::new(),
                    closed: false,
                    idle_limit: IDLE_LIMIT,
                }),
                changed: Condvar::new(),
            }),
            reaper: Mutex::new(None),
            digests: ProgramDigests::default(),
        }
    }
}

/// A turn's hold on its context's entry. Dropping it without [`Lease::keep`] ends the process
/// (on the turn's thread, like the end of a one-process turn) and frees the entry.
pub(in crate::agent) struct Lease<'a> {
    processes: &'a ClaudeProcesses,
    context_id: String,
    /// The process this turn uses, once there is one.
    pub live: Option<LiveProcess>,
    keep: bool,
}

impl Lease<'_> {
    /// Returns the process to the registry when the lease ends: the turn ended on its `result`.
    pub(in crate::agent) fn keep(&mut self) {
        self.keep = true;
    }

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
                let mut process = ProviderProcess::<Value>::spawn(
                    invocation.command(),
                    &identity.working_directory,
                    invocation.scratch,
                    "Claude Code",
                )?;
                process.send(
                    &super::turn::hook_registration(invocation.uses_project_write_hook()),
                    stop.cancellation(),
                )?;
                self.live.insert(LiveProcess {
                    process,
                    launch: identity,
                    session_id: invocation.session.id().to_owned(),
                    model: model.to_owned(),
                    hook_registered: true,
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

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let live = self.live.take();
        let live = match (live, self.keep) {
            (Some(live), true) => Some(live),
            (Some(mut live), false) => {
                live.process.terminate();
                None
            }
            (None, _) => None,
        };
        self.processes.check_in(&self.context_id, live);
    }
}

/// A registry dropped without [`ClaudeProcesses::close`] (a state that was never closed) still
/// stops its reaper and ends its idle processes.
impl Drop for ClaudeProcesses {
    fn drop(&mut self) {
        self.close();
    }
}

impl ClaudeProcesses {
    /// The identity of the Claude Code program at `path` (memoized by file identity).
    pub(in crate::agent) fn program(&self, path: &Path) -> Result<ProgramIdentity, WorkbenchError> {
        self.digests.identity(path, "Claude Code")
    }

    /// Takes the context's entry for one turn, with its idle process when it has a usable one.
    /// A process that is no longer usable is ended here.
    ///
    /// Errors: the workbench is closing, or another turn of the context holds the entry.
    pub(in crate::agent) fn checkout(&self, context_id: &str) -> Result<Lease<'_>, WorkbenchError> {
        let live = {
            let mut registry = recover_lock(&self.shared.registry);
            if registry.closed {
                return Err(unavailable(
                    "Peer Spec is closing. No agent turn was started.",
                ));
            }
            match registry
                .slots
                .insert(context_id.to_owned(), Slot::Busy { retire: false })
            {
                Some(Slot::Idle { live, .. }) => Some(live),
                None => None,
                Some(busy @ Slot::Busy { .. }) => {
                    registry.slots.insert(context_id.to_owned(), busy);
                    return Err(unavailable(
                        "Another Claude Code turn of this discussion is still running.",
                    ));
                }
            }
        };
        let live = live.and_then(|mut live| {
            if live.usable() {
                Some(live)
            } else {
                live.process.terminate();
                None
            }
        });
        Ok(Lease {
            processes: self,
            context_id: context_id.to_owned(),
            live,
            keep: false,
        })
    }

    /// Frees the context's entry, keeping `live` idle unless the entry was retired or the
    /// registry closed, then stops the least recently used idle processes above [`CAPACITY`].
    fn check_in(&self, context_id: &str, live: Option<LiveProcess>) {
        let mut ended = Vec::new();
        {
            let mut registry = recover_lock(&self.shared.registry);
            let retire = match registry.slots.remove(context_id) {
                Some(Slot::Busy { retire }) => retire,
                // The entry is always Busy while a lease exists.
                Some(Slot::Idle { live, .. }) => {
                    ended.push(live);
                    true
                }
                None => true,
            };
            if let Some(live) = live {
                if retire || registry.closed {
                    ended.push(live);
                } else {
                    registry.slots.insert(
                        context_id.to_owned(),
                        Slot::Idle {
                            live,
                            since: Instant::now(),
                        },
                    );
                }
            }
            while registry.slots.len() > CAPACITY {
                let oldest = registry
                    .slots
                    .iter()
                    .filter_map(|(id, slot)| match slot {
                        Slot::Idle { since, .. } => Some((id.clone(), *since)),
                        Slot::Busy { .. } => None,
                    })
                    .min_by_key(|(_, since)| *since);
                let Some((id, _)) = oldest else { break };
                if let Some(Slot::Idle { live, .. }) = registry.slots.remove(&id) {
                    registry.retired.push(live);
                }
            }
            if !registry.closed {
                registry.retired.append(&mut ended);
                self.start_reaper();
                self.shared.changed.notify_all();
            }
        }
        // Closed: no reaper runs any more, so this thread ends what it returned.
        for mut live in ended {
            live.process.terminate();
        }
    }

    /// Ends the context's process (its context is reset or closed): an idle one now, waiting for
    /// the teardown so the context's folders can be removed afterwards; a busy one when its turn
    /// returns it, without waiting.
    pub(crate) fn stop(&self, context_id: &str) {
        let live = {
            let mut registry = recover_lock(&self.shared.registry);
            match registry.slots.get_mut(context_id) {
                Some(Slot::Busy { retire }) => {
                    *retire = true;
                    None
                }
                Some(Slot::Idle { .. }) => match registry.slots.remove(context_id) {
                    Some(Slot::Idle { live, .. }) => Some(live),
                    _ => None,
                },
                None => None,
            }
        };
        if let Some(mut live) = live {
            live.process.terminate();
        }
    }

    /// Ends every process (workbench close): refuses later turns, ends the idle and retired
    /// processes in parallel while the reaper finishes what it is ending, then joins it, so the
    /// whole close takes one teardown bound. A process still busy ends when its turn returns it.
    /// Idempotent.
    pub(crate) fn close(&self) {
        let ending: Vec<LiveProcess> = {
            let mut registry = recover_lock(&self.shared.registry);
            registry.closed = true;
            self.shared.changed.notify_all();
            let ids: Vec<String> = registry
                .slots
                .iter()
                .filter(|(_, slot)| matches!(slot, Slot::Idle { .. }))
                .map(|(id, _)| id.clone())
                .collect();
            let mut ending: Vec<LiveProcess> = ids
                .into_iter()
                .filter_map(|id| match registry.slots.remove(&id) {
                    Some(Slot::Idle { live, .. }) => Some(live),
                    _ => None,
                })
                .collect();
            // Closed under this lock, so the reaper takes nothing more.
            ending.append(&mut registry.retired);
            ending
        };
        end_all(ending);
        if let Some(reaper) = recover_lock(&self.reaper).take()
            && reaper.join().is_err()
        {
            crate::diagnostics_log::warning(
                "agent.provider",
                "the Claude Code process reaper stopped unexpectedly.",
            );
        }
    }

    /// Starts the reaper thread unless it runs. Called with the registry locked, so it starts at
    /// most once and never after close.
    fn start_reaper(&self) {
        let mut reaper = recover_lock(&self.reaper);
        if reaper.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        match std::thread::Builder::new()
            .name("peer-claude-reaper".into())
            .spawn(move || reap(&shared))
        {
            Ok(handle) => *reaper = Some(handle),
            // Without a reaper idle processes stay until the cap, a reset or close ends them.
            Err(error) => crate::diagnostics_log::warning(
                "agent.provider",
                format_args!("the Claude Code process reaper did not start: {error}"),
            ),
        }
    }

    /// Changes the idle limit (tests of the idle stop).
    #[cfg(test)]
    pub(in crate::agent) fn set_idle_limit(&self, limit: Duration) {
        recover_lock(&self.shared.registry).idle_limit = limit;
        self.shared.changed.notify_all();
    }

    /// How many contexts hold a live or starting process.
    #[cfg(test)]
    pub(in crate::agent) fn live_count(&self) -> usize {
        recover_lock(&self.shared.registry).slots.len()
    }
}

/// The reaper: ends retired processes and idle ones past the limit, until close.
fn reap(shared: &Shared) {
    let mut registry = recover_lock(&shared.registry);
    loop {
        if registry.closed {
            return;
        }
        let now = Instant::now();
        let limit = registry.idle_limit;
        let expired: Vec<String> = registry
            .slots
            .iter()
            .filter(|(_, slot)| matches!(slot, Slot::Idle { since, .. } if now.duration_since(*since) >= limit))
            .map(|(id, _)| id.clone())
            .collect();
        let mut ending = std::mem::take(&mut registry.retired);
        for id in expired {
            if let Some(Slot::Idle { live, .. }) = registry.slots.remove(&id) {
                ending.push(live);
            }
        }
        if !ending.is_empty() {
            drop(registry);
            end_all(ending);
            registry = recover_lock(&shared.registry);
            continue;
        }
        let next = registry
            .slots
            .values()
            .filter_map(|slot| match slot {
                Slot::Idle { since, .. } => Some((*since + limit).saturating_duration_since(now)),
                Slot::Busy { .. } => None,
            })
            .min()
            .unwrap_or(limit);
        registry = shared
            .changed
            .wait_timeout(registry, next.max(Duration::from_millis(10)))
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
}

/// Ends `processes` in parallel, so ending several takes one teardown bound.
fn end_all(processes: Vec<LiveProcess>) {
    std::thread::scope(|scope| {
        for mut live in processes {
            scope.spawn(move || live.process.terminate());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_provider;

    /// A live `fake-claude` turn process for `context`, which exits when its stdin closes.
    fn started(processes: &ClaudeProcesses, folder: &Path) -> LiveProcess {
        let program = fake_provider::built_program("fake-claude");
        let mut command = std::process::Command::new(&program);
        command.args(["--session-id", "session"]);
        LiveProcess {
            process: ProviderProcess::spawn(command, folder, folder, "Claude Code").unwrap(),
            launch: LaunchIdentity {
                program: processes.program(&program).unwrap(),
                working_directory: folder.to_owned(),
                arguments: Vec::new(),
            },
            session_id: "session".into(),
            model: "m".into(),
            hook_registered: true,
        }
    }

    /// Runs one turn of `context`: checks it out, starts a process when it has none, and returns
    /// it; the process's id.
    fn turn(processes: &ClaudeProcesses, folder: &Path, context: &str) -> u32 {
        let mut lease = processes.checkout(context).unwrap();
        if lease.live.is_none() {
            lease.live = Some(started(processes, folder));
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
        let busy: Vec<Lease<'_>> = ["a", "c", "d"]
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
        lease.live = Some(started(&processes, &folder));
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
