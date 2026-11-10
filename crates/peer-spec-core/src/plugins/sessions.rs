//! Opt-in extension request sessions. The core owns their contained process trees until an
//! extension is disabled/replaced or the workbench closes. Each correlated request keeps the
//! one-shot byte and time limits. Caller cancellation drains its correlated reply; a broken
//! stream retires the session. Stopping the extension cancels the independent session lifetime.
//! No extension process receives permission to escape the host's containment.
use super::{ActiveProgram, WorkFolder, program};
use crate::execution::recover_lock;
use crate::json_process::JsonProcess;
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

/// Workbench-owned sessions, keyed by extension identity. Registry locks never cover I/O.
#[derive(Default)]
pub(crate) struct Sessions {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    closed: bool,
    paused: HashMap<String, usize>,
    sessions: HashMap<String, Arc<Session>>,
}

/// One package's serialized request stream and independently cancellable lifetime.
struct Session {
    program: ActiveProgram,
    stopped: Cancellation,
    running: Mutex<Option<Running>>,
}

/// The process drops before its scratch folder, so no child uses a removed working directory.
struct Running {
    process: JsonProcess<Reply>,
    _folder: WorkFolder,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: String,
    answer: Value,
}

/// Prevents relaunch while a registry operation replaces or removes package files.
pub(crate) struct Paused<'a> {
    owner: &'a Sessions,
    id: String,
}

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        let mut state = recover_lock(&self.owner.state);
        if let Some(count) = state.paused.get_mut(&self.id) {
            *count -= 1;
            if *count == 0 {
                state.paused.remove(&self.id);
            }
        }
    }
}

impl Sessions {
    /// Blocks new calls and reaps the old package outside the writer/registry locks.
    pub(crate) fn pause(&self, id: &str) -> Paused<'_> {
        let old = {
            let mut state = recover_lock(&self.state);
            *state.paused.entry(id.to_owned()).or_default() += 1;
            state.sessions.remove(id)
        };
        if let Some(old) = old {
            old.stop();
        }
        Paused {
            owner: self,
            id: id.to_owned(),
        }
    }

    /// Refuses new sessions and ends every owned process before the workbench closes.
    pub(crate) fn close(&self) {
        let sessions = {
            let mut state = recover_lock(&self.state);
            state.closed = true;
            std::mem::take(&mut state.sessions)
        };
        for session in sessions.into_values() {
            session.stop();
        }
    }

    /// Sends one viewer request to an opt-in session. A dead/poisoned session is replaced on
    /// the next explicit call, never by an automatic retry of a potentially mutating request.
    pub(crate) fn request(
        &self,
        core: &crate::CoreState,
        program: &ActiveProgram,
        request: Value,
        cancellation: &Cancellation,
    ) -> Result<program::Answer, WorkbenchError> {
        // Session processes require reliable descendant containment. A POSIX child can create its own
        // process group; support there requires an explicit descendant ownership protocol.
        if !cfg!(windows) {
            return Err(unavailable(
                "Extension request sessions currently require Windows process containment.",
            ));
        }
        let (session, retired) = {
            let mut state = recover_lock(&self.state);
            if state.closed || state.paused.contains_key(&program.id) {
                return Err(unavailable("The extension is stopping or being replaced."));
            }
            let retired = if state
                .sessions
                .get(&program.id)
                .is_some_and(|old| old.program != *program || old.stopped.is_cancelled())
            {
                state.sessions.remove(&program.id)
            } else {
                None
            };
            let session =
                Arc::clone(state.sessions.entry(program.id.clone()).or_insert_with(|| {
                    Arc::new(Session {
                        program: program.clone(),
                        stopped: Cancellation::new(),
                        running: Mutex::new(None),
                    })
                }));
            (session, retired)
        };
        if let Some(retired) = retired {
            retired.stop();
        }
        session.request(core, request, cancellation)
    }
}

impl Session {
    fn stop(&self) {
        self.stopped.cancel();
        let running = recover_lock(&self.running).take();
        drop(running);
    }

    fn request(
        &self,
        core: &crate::CoreState,
        request: Value,
        cancellation: &Cancellation,
    ) -> Result<program::Answer, WorkbenchError> {
        let deadline = Instant::now() + program::TIMEOUT;
        let mut running = loop {
            cancellation.check()?;
            self.stopped.check()?;
            match self.running.try_lock() {
                Ok(guard) => break guard,
                Err(TryLockError::Poisoned(error)) => break error.into_inner(),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(unavailable("The extension is busy with another request."));
                }
            }
        };
        self.stopped.check()?;
        // Waiting for another request does not consume startup or execution time.
        let deadline = Instant::now() + program::TIMEOUT;
        if core.plugin_claims()?.program(&self.program.id) != Some(&self.program) {
            return Err(unavailable(
                "The extension package changed before its request started.",
            ));
        }
        if running.is_none() {
            let parent = core.directory().join("plugin-sessions");
            std::fs::create_dir_all(&parent)?;
            let folder = WorkFolder::create(&parent, "session")?;
            let mut command = Command::new(&self.program.program);
            command
                .arg("serve")
                .env_clear()
                .env("PEER_SPEC_HOST_SESSION", "1")
                .env(
                    "PEER_SPEC_RENDER_OWNER",
                    crate::files::digest(core.directory().as_os_str().as_encoded_bytes()),
                );
            for name in program::KEPT_VARIABLES {
                if let Some(value) = std::env::var_os(name) {
                    command.env(name, value);
                }
            }
            let process = JsonProcess::spawn(command, &folder.path, &folder.path, "Extension")?;
            *running = Some(Running {
                process,
                _folder: folder,
            });
            let ready = (|| {
                let Some(active) = running.as_ref() else {
                    return Err(unavailable("The extension session did not start."));
                };
                loop {
                    cancellation.check()?;
                    self.stopped.check()?;
                    if Instant::now() >= deadline {
                        return Err(unavailable(&format!(
                            "The extension session did not become ready within {} seconds.",
                            program::TIMEOUT.as_secs()
                        )));
                    }
                    match active
                        .process
                        .receiver
                        .recv_timeout(Duration::from_millis(10))
                    {
                        Ok(Ok(reply))
                            if reply.id == "ready"
                                && reply.answer == json!({"result":{"ready":1}}) =>
                        {
                            return Ok(());
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        _ => {
                            return Err(unavailable(
                                "The extension session did not send its ready handshake.",
                            ));
                        }
                    }
                }
            })();
            if let Err(error) = ready {
                self.stopped.cancel();
                drop(running.take());
                return Err(error);
            }
        }
        cancellation.check()?;
        let deadline = Instant::now() + program::TIMEOUT;
        let result = (|| {
            let Some(active) = running.as_mut() else {
                return Err(unavailable("The extension session is not running."));
            };
            let process = &mut active.process;
            let id = uuid::Uuid::new_v4().to_string();
            // Once sent, drain this reply even if its caller cancels. Reusing an undrained
            // stream or stopping unrelated background renders would violate their ownership.
            process.send(&json!({ "id": id, "request": request }), &self.stopped)?;
            loop {
                self.stopped.check()?;
                if Instant::now() >= deadline {
                    return Err(unavailable(&format!(
                        "The extension did not answer within {} seconds; its background work was stopped.",
                        program::TIMEOUT.as_secs()
                    )));
                }
                match process.receiver.recv_timeout(Duration::from_millis(10)) {
                    Ok(Ok(reply)) if reply.id == id => {
                        if serde_json::to_vec(&reply.answer)?.len() as u64 > program::ANSWER_LIMIT {
                            return Err(unavailable("The extension answer is larger than 8 MiB."));
                        }
                        return program::decode_answer(&serde_json::to_vec(&reply.answer)?);
                    }
                    Ok(Ok(_)) => {
                        return Err(unavailable("The extension answered a different request."));
                    }
                    Ok(Err(_)) => {
                        return Err(unavailable("The extension sent an invalid session answer."));
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(unavailable(
                            "The extension session ended; its background work was interrupted.",
                        ));
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        })();
        if result.is_err() {
            self.stopped.cancel();
            drop(running.take());
        }
        cancellation.check()?;
        result
    }
}

fn unavailable(message: &str) -> WorkbenchError {
    WorkbenchError::Unavailable(message.to_owned())
}

impl Drop for Sessions {
    fn drop(&mut self) {
        self.close();
    }
}
