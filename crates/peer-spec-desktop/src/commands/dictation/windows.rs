//! Windows PowerShell ships the desktop .NET Framework System.Speech assembly. Use the system
//! executable with a fixed script. The language travels as data through stdin, never as code.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use peer_spec_core::WorkbenchError;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

use super::{DISCARD, FINISH, cancelled};

const LIMIT: Duration = Duration::from_secs(60);
const FINALIZE: Duration = Duration::from_secs(6);
const MAX_BYTES: usize = 32768;

fn unavailable() -> WorkbenchError {
    WorkbenchError::Unavailable("Windows could not start local speech recognition. Check that a Windows speech language is installed.".into())
}

fn system_directory() -> Result<PathBuf, WorkbenchError> {
    let mut buffer = [0u16; 32768];
    // SAFETY: buffer is writable for exactly the UTF-16 code units passed to the OS.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(unavailable());
    }
    Ok(OsString::from_wide(&buffer[..length]).into())
}

/// Owns the system speech process until the check or recording finishes.
struct Recognizer(Child);

impl Drop for Recognizer {
    fn drop(&mut self) {
        // Covers cancellation, timeout, broken pipes and other early exits. The app's Windows
        // job also owns the child. Closing stdin ends capture if the app disappears.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(operation: &str, language: &str) -> Result<Recognizer, WorkbenchError> {
    let system = system_directory()?;
    let windows = system.parent().ok_or_else(unavailable)?;
    let directory = system.join(r"WindowsPowerShell\v1.0");
    let mut process = Recognizer(
        Command::new(directory.join("powershell.exe"))
            .current_dir(&directory)
            // SAPI expands %windir% for its registered engine. Resolve the OS folders from
            // GetSystemDirectoryW so the recognizer inherits no provider or profiler settings.
            .env_clear()
            .env("SystemRoot", windows)
            .env("WINDIR", windows)
            .env("PSModulePath", directory.join("Modules"))
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("recognize.ps1"),
            ])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| unavailable())?,
    );
    let input = process.0.stdin.as_mut().ok_or_else(unavailable)?;
    writeln!(input, "{operation}\n{language}").map_err(|_| unavailable())?;
    Ok(process)
}

/// Loads the matching desktop dictation grammar without selecting an audio input.
pub(super) fn available_language(language: &str) -> Result<Option<String>, WorkbenchError> {
    let mut process = start("check", language)?;
    drop(process.0.stdin.take());
    let started = Instant::now();
    loop {
        if let Some(status) = process.0.try_wait().map_err(|_| unavailable())? {
            match status.code() {
                Some(11) => return Ok(None),
                Some(0) => break,
                _ => return Err(unavailable()),
            }
        }
        if started.elapsed() >= Duration::from_secs(10) {
            return Err(WorkbenchError::Unavailable(
                "Checking Windows speech recognition timed out.".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut matched = String::new();
    process
        .0
        .stdout
        .take()
        .ok_or_else(unavailable)?
        .take(65)
        .read_to_string(&mut matched)
        .map_err(|_| unavailable())?;
    if !super::valid_language(&matched) {
        return Err(unavailable());
    }
    Ok(Some(matched))
}

pub(super) fn recognize(language: &str, control: &AtomicU8) -> Result<String, WorkbenchError> {
    match control.load(Ordering::Acquire) {
        DISCARD => return Err(cancelled()),
        FINISH => return Ok(String::new()),
        _ => {}
    }
    let mut process = start("record", language)?;
    let output = process.0.stdout.take().ok_or_else(unavailable)?;
    let reader = std::thread::Builder::new()
        .name("dictation-result".into())
        .spawn(move || {
            let mut text = Vec::new();
            output.take(MAX_BYTES as u64 + 1).read_to_end(&mut text)?;
            Ok::<_, std::io::Error>(text)
        })
        .map_err(|_| unavailable())?;
    let mut input = process.0.stdin.take();
    let started = Instant::now();
    let mut finalizing = None;
    let status = loop {
        let signal = control.load(Ordering::Acquire);
        if signal == DISCARD {
            return Err(cancelled());
        }
        if let Some(status) = process.0.try_wait().map_err(|_| unavailable())? {
            break status;
        }
        if finalizing.is_none() && (signal == FINISH || started.elapsed() >= LIMIT) {
            drop(input.take()); // EOF ends recording and asks the engine for the final words.
            finalizing = Some(Instant::now());
        }
        if finalizing.is_some_and(|stopped| stopped.elapsed() >= FINALIZE) {
            return Err(WorkbenchError::Unavailable(
                "Windows speech recognition did not finish. Try dictation again.".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    match status.code() {
        Some(0) => {},
        Some(11) => return Err(WorkbenchError::Unavailable(format!("Windows has no compatible speech recognition language for {language}. In Windows Settings > Time & language > Language & region, open Language options for a supported regional language and install Speech recognition."))),
        Some(12) => return Err(WorkbenchError::Unavailable("Choose a working microphone and allow microphone access for desktop apps in Windows Settings > Privacy & security > Microphone.".into())),
        _ => return Err(unavailable()),
    }
    let bytes = reader
        .join()
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    if bytes.len() > MAX_BYTES {
        return Err(WorkbenchError::Limit(
            "The dictated text is too long. Dictate a shorter passage.".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| unavailable())
}
