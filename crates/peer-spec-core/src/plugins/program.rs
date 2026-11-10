//! One-shot requests to the program of an active program extension (SPEC-031 design §2), used by
//! viewer requests ([`crate::Workbench::plugin_request`]) and validation (`super::validation`).
//!
//! The program runs as `<program> request` in a new empty folder `<data>/plugin-runs/<uuid>/`
//! (also its `TEMP`, `TMP` and `TMPDIR`), removed afterwards, with the environment cleared except
//! `PATH`, `SystemRoot` (Windows), `HOME`, `USERPROFILE` and `LANG`. It reads one JSON request on
//! stdin and answers one JSON object on stdout. Its stderr goes to the diagnostics log only.
//! Depends on `bounded_process` for the process, its limits and cancellation.
use super::{ActiveProgram, WorkFolder};
use crate::bounded_process::{self, Failure, Limits, Overflow};
use crate::{Cancellation, WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// The largest request written to the program, in bytes.
pub(crate) const REQUEST_LIMIT: usize = 8 * 1024 * 1024;
/// The largest answer read from the program, in bytes.
pub(super) const ANSWER_LIMIT: u64 = 8 * 1024 * 1024;
/// The most stderr kept for the log, in bytes.
const STDERR_LIMIT: u64 = 64 * 1024;
/// How long one request may take.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);
/// The folder of request run folders in the data directory.
const RUNS_FOLDER: &str = "plugin-runs";
/// The variables a program keeps from the app's environment; everything else is cleared.
pub(super) const KEPT_VARIABLES: [&str; 5] = ["PATH", "SystemRoot", "HOME", "USERPROFILE", "LANG"];

/// The document a request is about, sent as the request's `document`.
#[derive(Serialize)]
pub(crate) struct RequestDocument<'a> {
    /// The specification-relative path.
    pub path: &'a str,
    pub source: &'a str,
}

/// The JSON a program reads on stdin, borrowed from the caller's request.
#[derive(Serialize)]
struct Request<'a> {
    version: u8,
    method: &'a str,
    params: &'a Value,
    /// Present only for methods that are about a document.
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<&'a RequestDocument<'a>>,
}

/// What a program answered: its result, or the error it reported about the request. Both are
/// answers; a program that did not answer is a [`WorkbenchError::Unavailable`] instead.
#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    Result(Value),
    Error(String),
}

/// `{"result": …}` or `{"error": {"message": …}}`, and nothing else (an externally tagged enum
/// refuses a second member).
#[derive(Deserialize)]
enum RawAnswer {
    #[serde(rename = "result")]
    Result(Value),
    #[serde(rename = "error")]
    Error(RawError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawError {
    message: String,
}

/// Sends `method` with `params` (and `document`, when the method has one) to `program` and
/// returns its answer. `directory` is the data directory, which holds the run folder.
///
/// Errors: [`WorkbenchError::Unavailable`] `"<name> did not answer: …"` for a request over
/// [`REQUEST_LIMIT`], a program that cannot start, exits with another status than 0, writes
/// anything but one answer object, exceeds a limit or times out; the cancellation error when
/// `cancellation` fires; the I/O error of creating the run folder.
pub(crate) fn request(
    directory: &Path,
    program: &ActiveProgram,
    method: &str,
    params: &Value,
    document: Option<RequestDocument<'_>>,
    cancellation: &Cancellation,
) -> Result<Answer, WorkbenchError> {
    let did_not_answer = |detail: &str| {
        WorkbenchError::Unavailable(format!("{} did not answer: {detail}", program.name))
    };
    let request = serde_json::to_vec(&Request {
        version: 1,
        method,
        params,
        document: document.as_ref(),
    })?;
    if request.len() > REQUEST_LIMIT {
        return Err(did_not_answer(&format!(
            "the request is larger than {} MiB.",
            REQUEST_LIMIT / 1024 / 1024
        )));
    }
    let runs = directory.join(RUNS_FOLDER);
    std::fs::create_dir_all(&runs)?;
    let run = WorkFolder::create_at(runs.join(uuid::Uuid::new_v4().to_string()))?;
    let mut command = Command::new(&program.program);
    command.arg("request").current_dir(&run.path).env_clear();
    for name in KEPT_VARIABLES {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    for name in ["TEMP", "TMP", "TMPDIR"] {
        command.env(name, &run.path);
    }
    let limits = Limits {
        stdout: ANSWER_LIMIT,
        overflow: Overflow::Refuse,
        stderr: Some(STDERR_LIMIT),
        timeout: TIMEOUT,
    };
    let finished = match bounded_process::run(&mut command, Some(request), &limits, cancellation) {
        Ok(finished) => finished,
        Err(Failure::Fault(error)) => return Err(error),
        Err(failure) => return Err(did_not_answer(&describe(&failure))),
    };
    // `run` drops here after the program and its tree ended, which removes the folder.
    drop(run);
    if !finished.stderr.is_empty() {
        crate::diagnostics_log::warning(
            "plugins",
            format!(
                "{} ({method}) wrote to stderr: {}",
                program.id,
                String::from_utf8_lossy(&finished.stderr)
            ),
        );
    }
    if !finished.success {
        return Err(did_not_answer("it exited with an error."));
    }
    decode_answer(&finished.stdout)
        .map_err(|_| did_not_answer("its answer is not a result or error object."))
}

pub(super) fn decode_answer(bytes: &[u8]) -> Result<Answer, WorkbenchError> {
    match serde_json::from_slice::<RawAnswer>(bytes) {
        Ok(RawAnswer::Result(result)) => Ok(Answer::Result(result)),
        Ok(RawAnswer::Error(error)) => Ok(Answer::Error(error.message)),
        Err(_) => Err(WorkbenchError::Unavailable(
            "The extension answer is not a result or error object.".into(),
        )),
    }
}

/// The reason a run failed, for people.
fn describe(failure: &Failure) -> String {
    match failure {
        Failure::NotStarted(error) => format!("it could not be started ({error})."),
        Failure::PipeUnavailable => "its input or output is unavailable.".into(),
        Failure::TimedOut(timeout) => format!("no answer within {} seconds.", timeout.as_secs()),
        Failure::OutputOverLimit => format!(
            "its answer is larger than {} MiB.",
            ANSWER_LIMIT / 1024 / 1024
        ),
        Failure::OutputDidNotEnd => "its output did not end after it exited.".into(),
        Failure::RequestNotRead(error) => {
            format!("it exited without reading the request ({error}).")
        }
        Failure::Fault(error) => error.to_string(),
    }
}
