//! OpenCode 2.x, driven over the HTTP server and event stream of `opencode serve` (the `@opencode/cli`
//! package). Used when the installed OpenCode reports version 2; 1.x keeps the ACP path
//! (`super::acp`).
//!
//! The server is shared: one process per OpenCode program serves discovery and every turn, each
//! turn in its own OpenCode session. The registry ([`OpenCodeServers`]) is owned by the
//! workbench's [`CoreState`](crate::workbench_state::CoreState):
//!
//! - A server starts on first use ([`OpenCodeServers::checkout`]): `opencode serve --stdio` on
//!   127.0.0.1 with a random port and a random password that only this process holds (in memory,
//!   never logged or written). It must report its address on stdout and then version 2 on
//!   `/api/info` within [`START_LIMIT`].
//! - A checkout reuses the running server while its program is unchanged (path, size, time and
//!   contents) and its process runs; a server that exited (a crash) or whose program changed is
//!   replaced, and a replaced server ends when its last lease is dropped.
//! - An unused server stops after [`IDLE_LIMIT`]; one reaper thread, started with the first
//!   server and joined by [`OpenCodeServers::close`], stops it.
//! - [`OpenCodeServers::close`] (workbench close) ends the server. Closing its stdin ends
//!   `--stdio` mode; the shared process owner then kills its tree within its teardown bound, so no
//!   server outlives the app.
//!
//! Dependency direction: `providers::opencode` → this module ([`launch`], [`http`], [`catalog`],
//! [`turn`]) → the shared process owner, the ACP file authority and the neutral `agent` modules.
pub(super) mod catalog;
pub(super) mod compaction;
mod http;
mod launch;
mod permissions;
pub(super) mod turn;

use crate::agent::providers::program_identity::{ProgramDigests, ProgramIdentity};
use crate::agent::unavailable;
use crate::execution::recover_lock;
use crate::json_process::JsonProcess;
use crate::{Cancellation, WorkbenchError};
use http::Http;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long an unused server keeps running.
const IDLE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Longest wait for a started server's address and its `/api/info`.
const START_LIMIT: Duration = Duration::from_secs(30);

/// One running OpenCode server. Its process ends when the last holder drops it.
pub(in crate::agent) struct Server {
    process: Mutex<JsonProcess<Value>>,
    http: Http,
    program: ProgramIdentity,
    /// The first catalog read starts plugin activation for this server's metadata location.
    catalog_started: OnceLock<Instant>,
    /// The environment changes the launch made; a session's commands get them too.
    launch_environment: Vec<(String, String)>,
}

impl Server {
    /// Starts `executable` with its configuration under `directory` and waits until it serves.
    fn start(
        executable: &Path,
        program: ProgramIdentity,
        directory: &Path,
        cancellation: &Cancellation,
    ) -> Result<Self, WorkbenchError> {
        let scratch = directory.join("tmp");
        std::fs::create_dir_all(&scratch)?;
        let password = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let (command, launch_environment) = launch::command(executable, directory, &password)?;
        let mut process = JsonProcess::<Value>::spawn(command, directory, &scratch, "OpenCode")?;
        let deadline = Instant::now() + START_LIMIT;
        let origin = loop {
            cancellation.check()?;
            if Instant::now() >= deadline {
                return Err(unavailable(
                    "OpenCode's server did not start within 30 seconds.",
                ));
            }
            match process.receiver.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(line)) => match line["url"].as_str() {
                    Some(url) => break url.to_owned(),
                    None => {
                        return Err(unavailable("OpenCode's server did not report its address."));
                    }
                },
                Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(unavailable(
                        "OpenCode's server ended before it reported its address.",
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        // Nothing reads the server's later output, which must not fill its pipe.
        process.discard_output();
        let http = Http::new(&origin, launch::USERNAME, &password)?;
        let info = loop {
            cancellation.check()?;
            let reply = http.request(http::Method::Get, "/api/info", &[], None)?;
            if reply.succeeded() {
                break reply.body;
            }
            // 503 while the service boots, with retry-after 1.
            if reply.status != 503 || Instant::now() >= deadline {
                reply.into_success("its status read")?;
                return Err(unavailable("OpenCode's server did not become ready."));
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let version = info["version"]
            .as_str()
            .filter(|version| version.len() <= 64)
            .ok_or_else(|| unavailable("OpenCode's server did not report its version."))?;
        if super::check::version_parts(version).is_none_or(|parts| parts[0] != 2) {
            return Err(unavailable(
                "OpenCode's server reported a version this driver does not support.",
            ));
        }
        Ok(Self {
            process: Mutex::new(process),
            http,
            program,
            catalog_started: OnceLock::new(),
            launch_environment,
        })
    }

    fn http(&self) -> &Http {
        &self.http
    }

    fn launch_environment(&self) -> &[(String, String)] {
        &self.launch_environment
    }

    /// Ends the server process now (closes its stdin, then kills its tree within the teardown
    /// bound), whoever still holds the server; later requests to it fail. Idempotent.
    fn end(&self) {
        recover_lock(&self.process).terminate();
    }

    /// Whether the server process is still running.
    fn running(&self) -> bool {
        matches!(
            recover_lock(&self.process).tree.child_mut().try_wait(),
            Ok(None)
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end();
    }
}

struct Registry {
    live: Option<Arc<Server>>,
    /// When the last lease of the live server ended (or when it started); meaningful only while
    /// a server is live and unleased.
    idle_since: Instant,
    leases: usize,
    closed: bool,
    idle_limit: Duration,
}

struct Shared {
    registry: Mutex<Registry>,
    changed: Condvar,
}

/// The shared OpenCode 2.x server and its lifecycle; see the module documentation.
pub(crate) struct OpenCodeServers {
    shared: Arc<Shared>,
    reaper: Mutex<Option<JoinHandle<()>>>,
    digests: ProgramDigests,
    /// Serializes starts, so concurrent first uses start one server.
    starting: Mutex<()>,
    /// The version each program reported, by its identity, so a turn does not start the program
    /// again to ask ([`Self::version`]); a replaced program is asked again.
    versions: Mutex<std::collections::HashMap<ProgramIdentity, String>>,
}

impl Default for OpenCodeServers {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                registry: Mutex::new(Registry {
                    live: None,
                    idle_since: Instant::now(),
                    leases: 0,
                    closed: false,
                    idle_limit: IDLE_LIMIT,
                }),
                changed: Condvar::new(),
            }),
            reaper: Mutex::new(None),
            digests: ProgramDigests::default(),
            starting: Mutex::new(()),
            versions: Mutex::default(),
        }
    }
}

/// A turn's or a discovery's use of the server. Dropping it marks the server idle when no other
/// lease holds it; the server keeps running for later uses.
pub(in crate::agent) struct Lease {
    pub server: Arc<Server>,
    shared: Arc<Shared>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut registry = recover_lock(&self.shared.registry);
        registry.leases = registry.leases.saturating_sub(1);
        if registry.leases == 0 {
            registry.idle_since = Instant::now();
            drop(registry);
            // The reaper counts the idle limit from now.
            self.shared.changed.notify_all();
        }
    }
}

impl OpenCodeServers {
    /// The running server of `executable`, started with its configuration under `directory` when
    /// none runs, its process ended or its program changed.
    ///
    /// Errors: the workbench is closing; the program cannot be read; the server did not start,
    /// did not report version 2 or the start was cancelled.
    pub(in crate::agent) fn checkout(
        &self,
        executable: &Path,
        directory: &Path,
        cancellation: &Cancellation,
    ) -> Result<Lease, WorkbenchError> {
        let program = self.digests.identity(executable, "OpenCode")?;
        let _start = recover_lock(&self.starting);
        let retired = {
            let mut registry = recover_lock(&self.shared.registry);
            if registry.closed {
                return Err(closing());
            }
            let current = registry.live.clone();
            match current {
                Some(server) if server.program == program && server.running() => {
                    return Ok(self.lease(&mut registry, server));
                }
                _ => registry.live.take(),
            }
        };
        // A replaced server ends here unless a turn still holds it.
        drop(retired);
        let server = Arc::new(Server::start(executable, program, directory, cancellation)?);
        let mut registry = recover_lock(&self.shared.registry);
        if registry.closed {
            return Err(closing());
        }
        registry.live = Some(server.clone());
        registry.idle_since = Instant::now();
        let lease = self.lease(&mut registry, server);
        drop(registry);
        self.start_reaper()?;
        Ok(lease)
    }

    /// The version the program at `executable` reports, from `read` once per program identity.
    /// A failed read is not kept.
    pub(in crate::agent) fn version(
        &self,
        executable: &Path,
        read: impl FnOnce() -> Result<String, WorkbenchError>,
    ) -> Result<String, WorkbenchError> {
        let program = self.digests.identity(executable, "OpenCode")?;
        if let Some(version) = recover_lock(&self.versions).get(&program) {
            return Ok(version.clone());
        }
        let version = read()?;
        let mut versions = recover_lock(&self.versions);
        if versions.len() >= 16 {
            versions.clear();
        }
        versions.insert(program, version.clone());
        Ok(version)
    }

    fn lease(&self, registry: &mut Registry, server: Arc<Server>) -> Lease {
        registry.leases += 1;
        Lease {
            server,
            shared: self.shared.clone(),
        }
    }

    fn start_reaper(&self) -> Result<(), WorkbenchError> {
        let mut reaper = recover_lock(&self.reaper);
        if reaper.is_some() {
            return Ok(());
        }
        let shared = self.shared.clone();
        *reaper = Some(
            std::thread::Builder::new()
                .name("peer-opencode-reaper".into())
                .spawn(move || reap(&shared))?,
        );
        Ok(())
    }

    /// Ends the server and the reaper. Turns have ended before the workbench closes; the server
    /// ends here even while a lease still holds it (a cancelled discovery that has not returned
    /// yet), so no server outlives the close and the application's exit never waits for one.
    pub(crate) fn close(&self) {
        let server = {
            let mut registry = recover_lock(&self.shared.registry);
            registry.closed = true;
            registry.live.take()
        };
        self.shared.changed.notify_all();
        if let Some(server) = server {
            server.end();
        }
        if let Some(reaper) = recover_lock(&self.reaper).take() {
            let _ = reaper.join();
        }
    }

    /// Sets how long an unused server keeps running.
    #[cfg(test)]
    pub(in crate::agent) fn set_idle_limit(&self, limit: Duration) {
        recover_lock(&self.shared.registry).idle_limit = limit;
        self.shared.changed.notify_all();
    }

    /// Whether a server is running now.
    #[cfg(test)]
    pub(in crate::agent) fn is_running(&self) -> bool {
        recover_lock(&self.shared.registry)
            .live
            .as_ref()
            .is_some_and(|server| server.running())
    }
}

impl Drop for OpenCodeServers {
    fn drop(&mut self) {
        self.close();
    }
}

/// Stops the live server once it has been unused for the idle limit; returns at close.
fn reap(shared: &Shared) {
    let mut registry = recover_lock(&shared.registry);
    loop {
        if registry.closed {
            return;
        }
        let expired = registry.live.is_some()
            && registry.leases == 0
            && registry.idle_since.elapsed() >= registry.idle_limit;
        if expired {
            let server = registry.live.take();
            drop(registry);
            drop(server);
            registry = recover_lock(&shared.registry);
            continue;
        }
        // Without a live, unleased server there is nothing to count down: wait for a change (the
        // last lease's end, a new limit, the close) or the whole limit.
        let wait = if registry.live.is_none() || registry.leases > 0 {
            registry.idle_limit
        } else {
            registry
                .idle_limit
                .saturating_sub(registry.idle_since.elapsed())
                .clamp(Duration::from_millis(50), Duration::from_secs(30))
        };
        registry = shared
            .changed
            .wait_timeout(registry, wait)
            .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
    }
}

fn closing() -> WorkbenchError {
    unavailable("Peer Spec is closing. No agent turn was started.")
}

/// The folder a server keeps its configuration and temporary files in, under the data directory.
pub(super) fn directory(data: &Path) -> Result<PathBuf, WorkbenchError> {
    let directory = data.join("opencode-server");
    std::fs::create_dir_all(&directory)?;
    Ok(crate::platform::canonicalize(&directory)?)
}

#[cfg(test)]
mod tests;
