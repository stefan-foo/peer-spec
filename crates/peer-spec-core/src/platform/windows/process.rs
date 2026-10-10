//! Job objects behind [`ProcessTree`] and the application job, and exit status (design §5.5,
//! T1.17).
use crate::platform::{ApplicationContainment, ApplicationJobError};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CREATE_SUSPENDED, GetCurrentProcess, OpenThread,
    ResumeThread, THREAD_SUSPEND_RESUME,
};

/// A spawned child and every process it starts, contained in a Job object.
///
/// The child is created suspended, assigned to a new job with `KILL_ON_JOB_CLOSE` (breakaway is
/// not allowed), then resumed, so no descendant can start outside the job. [`Self::kill`]
/// terminates the whole job; dropping the tree closes the job handle, which also terminates
/// anything still running in it. Callers reap the direct child through [`Self::child_mut`].
pub(crate) struct ProcessTree {
    child: Child,
    job: OwnedHandle,
}

impl ProcessTree {
    /// Spawns `command` inside a new kill-on-close job, without a console window. Replaces any
    /// creation flags set earlier on `command`.
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        let job = kill_on_close_job(0)?;
        let mut child = command
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        // SAFETY: the job and the suspended child's process handle are both live.
        let assigned = unsafe {
            AssignProcessToJobObject(
                job.as_raw_handle() as HANDLE,
                child.as_raw_handle() as HANDLE,
            )
        } != 0;
        let started = if assigned {
            resume_main_thread(child.id())
        } else {
            Err(io::Error::last_os_error())
        };
        if let Err(error) = started {
            // The child never ran outside the job; kill and reap it before reporting.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self { child, job })
    }

    /// The direct child.
    pub(crate) fn child(&self) -> &Child {
        &self.child
    }

    /// The direct child, for taking pipes, waiting and reaping.
    pub(crate) fn child_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    /// The graceful step before [`Self::kill`]. A child started without a console from a GUI
    /// process cannot receive `CTRL_BREAK`, so the tree has no signal to send and this returns
    /// false. The graceful step on Windows is the owner's stdin EOF or protocol shutdown; an
    /// owner without one goes straight to [`Self::kill`] (design §5.5).
    pub(crate) fn request_exit(&self) -> bool {
        false
    }

    /// Terminates every process in the job. Does not reap the direct child.
    pub(crate) fn kill(&self) {
        // SAFETY: the job handle is owned by this tree and live; termination affects only the
        // processes this tree placed in it. A failure leaves the processes to KILL_ON_JOB_CLOSE.
        unsafe {
            TerminateJobObject(self.job.as_raw_handle() as HANDLE, 1);
        }
    }
}

/// The application job's handle, held from [`contain_application_processes`] until the process
/// ends. It is never closed while the process runs: this process is a member, so closing the last
/// handle of a kill-on-close job would end the application itself.
static APPLICATION_JOB: Mutex<Option<OwnedHandle>> = Mutex::new(None);

/// Places this process in a new kill-on-close job that allows breakaway, so every process it
/// starts afterwards belongs to the job from the moment it is created, including a child that
/// is still suspended inside `CreateProcessW` or before [`ProcessTree`] assigned it to its own
/// job. When this process ends in any way (a crash, `TerminateProcess`, `taskkill /F`), the
/// system closes the job handle and ends every process still in the job. A program that must
/// outlive the application is started through [`launch_outside_application_job`].
///
/// Nested jobs (Windows 8 and later) let this succeed when an enclosing job, such as a packaged
/// launcher's, already holds the process. A second call keeps the first job.
///
/// Errors: [`ApplicationJobError::Create`] or [`ApplicationJobError::Assign`]; this process is
/// then in no new job and runs on unchanged.
pub(crate) fn contain_application_processes() -> Result<ApplicationContainment, ApplicationJobError>
{
    let mut held = APPLICATION_JOB
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if held.is_none() {
        let job = kill_on_close_job(JOB_OBJECT_LIMIT_BREAKAWAY_OK)
            .map_err(ApplicationJobError::Create)?;
        // SAFETY: the job handle is live and owned here; the pseudo handle of the current
        // process needs no closing. On failure the process is not in the job, so dropping the
        // job below ends nothing.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle() as HANDLE, GetCurrentProcess()) }
            == 0
        {
            return Err(ApplicationJobError::Assign(io::Error::last_os_error()));
        }
        *held = Some(job);
    }
    Ok(ApplicationContainment::Contained)
}

/// Starts `command` outside the application job, without a console window, so the program
/// outlives the application. Replaces any creation flags set earlier on `command`. Spawning fails
/// with access denied when an enclosing job refuses breakaway. Used only for programs the person
/// asked to open; the core's own children stay in the job.
pub(crate) fn launch_outside_application_job(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW)
}

/// A new job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and the `additional` limit flags.
fn kill_on_close_job(additional: JOB_OBJECT_LIMIT) -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed job with default security; a non-null result is a fresh handle.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is fresh and owned only here.
    let job = unsafe { OwnedHandle::from_raw_handle(handle as _) };
    // SAFETY: JOBOBJECT_EXTENDED_LIMIT_INFORMATION is plain data; zero means no limits.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | additional;
    // SAFETY: `limits` is the exact structure for the extended-limit class and outlives the call.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle() as HANDLE,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

/// Resumes the only thread of a process created suspended. The process ID cannot be reused
/// meanwhile because the caller's `Child` holds the process handle.
fn resume_main_thread(process_id: u32) -> io::Result<()> {
    // SAFETY: a thread snapshot of the whole system; the handle is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the snapshot handle is fresh and owned only here.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot as _) };
    // SAFETY: THREADENTRY32 is plain data; dwSize is set before the first call as required.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    // SAFETY: the snapshot is live and `entry` is a correctly sized, writable entry.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle() as HANDLE, &mut entry) } != 0;
    let mut resumed = 0;
    while more {
        if entry.th32OwnerProcessID == process_id {
            // SAFETY: opens a thread of our own suspended child by the ID the snapshot reported.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the thread handle is fresh and owned only here.
            let thread = unsafe { OwnedHandle::from_raw_handle(thread as _) };
            // SAFETY: the handle has THREAD_SUSPEND_RESUME access.
            if unsafe { ResumeThread(thread.as_raw_handle() as HANDLE) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed += 1;
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot.as_raw_handle() as HANDLE, &mut entry) } != 0;
    }
    if resumed == 0 {
        return Err(io::Error::other(
            "The started process has no thread to resume.",
        ));
    }
    Ok(())
}

/// Where Git for Windows installs `git.exe`, searched after `PATH` (design §6): the machine-wide
/// install under each program-files folder, then the per-user install. Only absolute locations
/// are returned; callers check that the file exists.
pub(crate) fn git_install_locations() -> Vec<PathBuf> {
    ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|folder| PathBuf::from(folder).join(r"Git\cmd\git.exe"))
        .chain(
            std::env::var_os("LOCALAPPDATA")
                .map(|folder| PathBuf::from(folder).join(r"Programs\Git\cmd\git.exe")),
        )
        .filter(|path| path.is_absolute())
        .collect()
}

/// Unblocks child-exit signals in the started process. Windows has no signals; unchanged.
pub(crate) fn unblock_child_exit_signal(command: &mut Command) -> &mut Command {
    command
}

/// The signal that terminated the process. Windows has no signals, so always `None`; a
/// terminated job reports exit code 1.
pub(crate) fn exit_signal(_status: &ExitStatus) -> Option<i32> {
    None
}

/// The running Windows release as `windows <major>.<minor>.<build>`, from `RtlGetVersion`, which
/// (unlike `GetVersionEx`) does not depend on the application manifest. A changed build can
/// change what the provider's sandbox enforces (SPEC-008 T1.24, DR-07).
pub(crate) fn operating_system_release() -> io::Result<String> {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    // SAFETY: zero is a valid bit pattern for this plain C structure.
    let mut version: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
    version.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
    // SAFETY: `version` is a live, writable structure whose size field is set as required.
    let status = unsafe { RtlGetVersion(&mut version) };
    if status != 0 {
        return Err(io::Error::other(format!(
            "RtlGetVersion failed with status {status:#x}"
        )));
    }
    Ok(format!(
        "windows {}.{}.{}",
        version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
    };

    /// The role this test binary plays when the test below starts it again.
    const ROLE: &str = "PEER_SPEC_APPLICATION_JOB_ROLE";
    /// Where a stand-in application writes the PID of the child it started.
    const CHILD_PID_FILE: &str = "PEER_SPEC_APPLICATION_JOB_CHILD_PID";
    const TEST_NAME: &str = "platform::windows::process::tests::the_application_job_ends_children_of_an_application_ended_abruptly";
    /// How long a role process lives at most; the test ends it far sooner.
    const ROLE_LIFETIME: Duration = Duration::from_secs(60);
    const WAIT: Duration = Duration::from_secs(20);

    /// What a stand-in application does before it is ended with `TerminateProcess`.
    #[derive(Clone, Copy)]
    enum Application {
        /// Contains itself, then starts a child.
        Contained,
        /// Contains itself, then starts a child outside the job.
        ContainedLaunchingOutside,
        /// Starts a child without containing itself: the control that shows a child does
        /// outlive its application without the job.
        Uncontained,
    }

    impl Application {
        fn role(self) -> &'static str {
            match self {
                Self::Contained => "contained",
                Self::ContainedLaunchingOutside => "contained-outside",
                Self::Uncontained => "uncontained",
            }
        }
    }

    fn role_command(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", TEST_NAME, "--nocapture", "--test-threads=1"])
            .env(ROLE, role)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command
    }

    /// Runs the stand-in application's role in a child test process and returns true there.
    fn play_role() -> bool {
        let Some(role) = std::env::var_os(ROLE) else {
            return false;
        };
        let mut child = role_command("child");
        match role.to_str().unwrap() {
            "child" => {}
            "contained" => {
                contain_application_processes().unwrap();
            }
            "contained-outside" => {
                contain_application_processes().unwrap();
                launch_outside_application_job(&mut child);
            }
            "uncontained" => {}
            other => panic!("unknown role {other}"),
        }
        let started = (role != "child").then(|| {
            let started = child.spawn().unwrap();
            let file = PathBuf::from(std::env::var_os(CHILD_PID_FILE).unwrap());
            let partial = file.with_extension("partial");
            std::fs::write(&partial, started.id().to_string()).unwrap();
            std::fs::rename(&partial, &file).unwrap();
            started
        });
        // The test ends a stand-in application long before this; a forgotten one ends its child.
        std::thread::sleep(ROLE_LIFETIME);
        if let Some(mut started) = started {
            started.kill().unwrap();
            started.wait().unwrap();
        }
        true
    }

    /// Starts a stand-in application, waits for its child, ends the application abruptly and
    /// returns a handle to the child that can wait for and terminate it.
    fn child_after_abrupt_end(application: Application) -> OwnedHandle {
        let file = std::env::temp_dir().join(format!(
            "peer-spec-application-job-{}.pid",
            uuid::Uuid::new_v4()
        ));
        let mut stand_in = role_command(application.role())
            .env(CHILD_PID_FILE, &file)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + WAIT;
        let pid: u32 = loop {
            if let Ok(text) = std::fs::read_to_string(&file) {
                break text.parse().unwrap();
            }
            assert!(
                stand_in.try_wait().unwrap().is_none(),
                "the stand-in application exited before starting its child"
            );
            assert!(Instant::now() < deadline, "the stand-in started no child");
            std::thread::sleep(Duration::from_millis(20));
        };
        // SAFETY: opens by a PID the still-running stand-in reported for its live child, so the
        // PID cannot have been reused yet; the handle is owned below.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid) };
        assert!(!handle.is_null(), "{}", io::Error::last_os_error());
        // SAFETY: the handle is fresh and owned only here.
        let child = unsafe { OwnedHandle::from_raw_handle(handle as _) };
        stand_in.kill().unwrap();
        stand_in.wait().unwrap();
        std::fs::remove_file(&file).unwrap();
        child
    }

    fn exits_within(child: &OwnedHandle, timeout: Duration) -> bool {
        // SAFETY: the handle is live with synchronize access.
        match unsafe {
            WaitForSingleObject(child.as_raw_handle() as HANDLE, timeout.as_millis() as u32)
        } {
            WAIT_OBJECT_0 => true,
            WAIT_TIMEOUT => false,
            other => panic!(
                "waiting for the child failed ({other:#x}): {}",
                io::Error::last_os_error()
            ),
        }
    }

    fn terminate(child: &OwnedHandle) {
        // SAFETY: the handle is live with terminate access and names only the test's own child.
        unsafe { TerminateProcess(child.as_raw_handle() as HANDLE, 1) };
        assert!(exits_within(child, WAIT));
    }

    /// The orphaned, suspended Git processes seen after `taskkill /F` of the application: a
    /// process the application starts belongs to the application job from its creation, so
    /// ending the application abruptly ends it too; a program launched outside the job, like one
    /// started without the job at all, outlives the application.
    #[test]
    fn the_application_job_ends_children_of_an_application_ended_abruptly() {
        if play_role() {
            return;
        }
        let contained = child_after_abrupt_end(Application::Contained);
        assert!(
            exits_within(&contained, WAIT),
            "a child of a contained application outlived it"
        );

        let outside = child_after_abrupt_end(Application::ContainedLaunchingOutside);
        let outlived = !exits_within(&outside, Duration::from_secs(2));
        terminate(&outside);
        assert!(
            outlived,
            "a program launched outside the job ended with the application"
        );

        let uncontained = child_after_abrupt_end(Application::Uncontained);
        let outlived = !exits_within(&uncontained, Duration::from_secs(2));
        terminate(&uncontained);
        assert!(
            outlived,
            "the control child ended without the application job"
        );
    }
}
