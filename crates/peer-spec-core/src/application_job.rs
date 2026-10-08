//! The application's own process containment, for the interface host to set up once at startup.
//!
//! On Windows a child process exists, suspended, before its creator can place it in any job, so
//! an application ended abruptly (a crash, `taskkill /F`) during that moment left a suspended
//! `git.exe` behind that nothing would ever end. Containing the application itself in a
//! kill-on-close job closes that gap for every process it starts: each one is in the job from
//! its creation, and the job ends them all when the application ends. `ProcessTree` keeps each
//! Git and provider process in its own nested job as before.
//!
//! Dependency direction: called by the interface host; uses the platform module only.
use std::process::Command;

use crate::platform;
pub use crate::platform::{ApplicationContainment, ApplicationJobError};

/// Places this process and every process it starts from now on in the application job. Call once,
/// at startup of the application process, before any child is started; a second call keeps the
/// first job. Helper processes that are not the application (a web engine's renderers, for
/// example) must not call it.
///
/// Errors: [`ApplicationJobError`] when the job cannot be created or joined. The application then
/// runs as before this containment existed; callers report the error and continue.
pub fn contain_application_processes() -> Result<ApplicationContainment, ApplicationJobError> {
    platform::contain_application_processes()
}

/// Prepares `command` to start outside the application job, without a console window, so the
/// program it starts outlives the application. Replaces creation flags set earlier on `command`.
/// Only for programs the person asked to open; the core's own children stay in the job.
pub fn launch_outside_application_job(command: &mut Command) -> &mut Command {
    platform::launch_outside_application_job(command)
}
