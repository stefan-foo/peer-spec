//! Job objects behind [`ProcessTree`], and exit status (design §5.5, T1.17).
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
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
        let job = kill_on_close_job()?;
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

fn kill_on_close_job() -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed job with default security; a non-null result is a fresh handle.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is fresh and owned only here.
    let job = unsafe { OwnedHandle::from_raw_handle(handle as _) };
    // SAFETY: JOBOBJECT_EXTENDED_LIMIT_INFORMATION is plain data; zero means no limits.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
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
