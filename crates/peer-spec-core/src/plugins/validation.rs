//! The validator gate of review (SPEC-031 design §4): a proposed file whose name ends with a
//! suffix an active extension validates is checked by that extension's program (method
//! `validate`) before the proposal can be accepted, by a person or automatically.
//!
//! Deny by default: an error the program reports, an error answer, and a program that does not
//! answer all refuse. Answers are kept for the app session by (extension id, package checksum,
//! path, digest of the proposed text, digest of the base) in [`ValidationCache`]; a program that
//! did not answer is asked again next time. Only a refusal for errors the program reported
//! carries [`Findings`], which automatic fixes send back to the agent (§4a). A report may also
//! list the invariants and rules the proposed text adds, changes or removes compared with the
//! base ([`ModelChange`], §4b), kept with the verdict whether it accepts or refuses. A report
//! whose `changes` are malformed is malformed as a whole: refused and not kept, like a report
//! without a problems list. Depends on `program` for the request and on the claims for the
//! active validators. Called from `review::preview`.
use super::ActiveProgram;
use super::program::{self, Answer, RequestDocument};
use crate::{Cancellation, CoreState, WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;

/// The most answers kept; the cache starts over when it is full.
const CACHE_LIMIT: usize = 512;

/// The most changes a report may list; a report with more is malformed (§4b).
const CHANGE_LIMIT: usize = 200;

/// The most characters kept of a change's sentence; longer text is cut (§4b).
const CHANGE_TEXT_LIMIT: usize = 500;

/// What a validator says about one proposed file, with the model changes it reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Validation {
    pub verdict: Verdict,
    /// The invariants and rules the proposed text adds, changes or removes, in the order the
    /// program reported them; empty when it reported none or could not check the file.
    pub changes: Vec<ModelChange>,
}

impl Validation {
    /// A refusal without findings or changes: the validator could not check the file.
    pub(crate) fn unchecked(message: String) -> Self {
        Self {
            verdict: Verdict::Refused(Refusal::unchecked(message)),
            changes: Vec::new(),
        }
    }
}

/// One invariant or rule a proposal adds, changes or removes in one file, as its validator
/// reported it (SPEC-031 §4b). Shown in review; it never decides whether a proposal can be
/// accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[cfg_attr(test, derive(Deserialize))]
pub struct ModelChange {
    /// The specification-relative path of the file.
    pub path: String,
    /// A plain label the program chose, such as "Invariants" or "Rules".
    pub group: String,
    pub change: ModelChangeKind,
    /// The id of the element that owns the invariant or rule.
    pub element: String,
    pub id: String,
    /// The new sentence, or the removed one; cut to 500 characters.
    pub text: String,
    /// The old sentence, present exactly for [`ModelChangeKind::Changed`]; cut to 500 characters.
    pub before: Option<String>,
}

/// How a proposal changes one invariant or rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[cfg_attr(test, derive(Deserialize))]
pub enum ModelChangeKind {
    Added,
    Changed,
    Removed,
}

/// [`ModelChangeKind`] as programs write it: `added`, `changed` or `removed`.
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ReportedKind {
    Added,
    Changed,
    Removed,
}

impl From<ReportedKind> for ModelChangeKind {
    fn from(kind: ReportedKind) -> Self {
        match kind {
            ReportedKind::Added => Self::Added,
            ReportedKind::Changed => Self::Changed,
            ReportedKind::Removed => Self::Removed,
        }
    }
}

/// What the validators say about one proposed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// No active extension validates the file, or its validator found no error.
    Accepted,
    /// The proposal cannot be accepted.
    Refused(Refusal),
}

/// Why a validator refused a proposed file (SPEC-031 §4a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// Why, for people: the extension, the error count and the first error, or what failed.
    pub message: String,
    /// The errors the program reported. `None` when it reported none it could stand behind: it
    /// did not answer, answered with an error or a malformed report, or the text is not UTF-8.
    /// Only findings go back to the agent (D44).
    pub findings: Option<Findings>,
}

impl Refusal {
    /// A refusal without findings: the validator could not check the file.
    pub(crate) fn unchecked(message: String) -> Self {
        Self {
            message,
            findings: None,
        }
    }
}

/// The errors one extension found in one proposed file, in the order it reported them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Findings {
    /// The extension's name.
    pub extension: String,
    /// The specification-relative path of the file.
    pub path: String,
    /// Every problem of severity error; never empty.
    pub errors: Vec<Finding>,
}

impl Findings {
    /// How many errors, for a message: "1 problem" or "N problems".
    pub(crate) fn count_text(&self) -> String {
        match self.errors.len() {
            1 => "1 problem".to_owned(),
            count => format!("{count} problems"),
        }
    }
}

/// One error a validator reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub message: String,
    pub line: Option<u64>,
    pub column: Option<u64>,
}

/// Validators' answers kept for the app session (see the module documentation).
///
/// The lock is a leaf, never held while a program runs.
#[derive(Default)]
pub(crate) struct ValidationCache {
    answers: Mutex<HashMap<CacheKey, Validation>>,
}

/// (extension id, package checksum, specification-relative path, digest of the proposed text,
/// digest of the base text or `None` for a new file).
type CacheKey = (String, String, String, String, Option<String>);

impl ValidationCache {
    fn get(&self, key: &CacheKey) -> Option<Validation> {
        self.lock().get(key).cloned()
    }

    fn keep(&self, key: CacheKey, validation: Validation) {
        let mut answers = self.lock();
        if answers.len() >= CACHE_LIMIT {
            answers.clear();
        }
        answers.insert(key, validation);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, Validation>> {
        // A kept answer is complete; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.answers)
    }
}

/// The `validate` result: `{"problems": [...], "changes"?: [...]}`.
#[derive(Deserialize)]
struct Report {
    problems: Vec<Problem>,
    /// Absent for a program that reports no changes (§4b).
    #[serde(default)]
    changes: Vec<ReportedChange>,
}

/// One change a validator reports, without the path the host adds.
#[derive(Deserialize)]
struct ReportedChange {
    group: String,
    change: ReportedKind,
    element: String,
    id: String,
    text: String,
    before: Option<String>,
}

impl Report {
    /// The reported changes in `relative`, or why they are malformed: more than
    /// [`CHANGE_LIMIT`], or a `before` that is not present exactly for a changed sentence.
    fn changes(self, relative: &str) -> Result<Vec<ModelChange>, String> {
        if self.changes.len() > CHANGE_LIMIT {
            return Err(format!(
                "it lists {} model changes; at most {CHANGE_LIMIT} are allowed",
                self.changes.len()
            ));
        }
        self.changes
            .into_iter()
            .map(|change| {
                if change.before.is_some() != (change.change == ReportedKind::Changed) {
                    return Err(format!(
                        "the model change {} of {} must have `before` exactly when it is changed",
                        change.id, change.element
                    ));
                }
                Ok(ModelChange {
                    path: relative.to_owned(),
                    group: change.group,
                    change: change.change.into(),
                    element: change.element,
                    id: change.id,
                    text: cut(change.text),
                    before: change.before.map(cut),
                })
            })
            .collect()
    }
}

/// `text` cut to [`CHANGE_TEXT_LIMIT`] characters, ending with "…" when cut.
fn cut(text: String) -> String {
    match text.char_indices().nth(CHANGE_TEXT_LIMIT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// One problem a validator reports.
#[derive(Deserialize)]
struct Problem {
    severity: Severity,
    message: String,
    line: Option<u64>,
    column: Option<u64>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Error,
    Warning,
}

impl CoreState {
    /// Checks `proposed`, the text a proposal would write to the specification-relative path
    /// `relative`, whose current text is `base` (`None` for a new file), with `validator`, the
    /// active extension that validates its name ([`super::Claims::validator`]).
    /// `proposed_digest` is the digest of `proposed`'s bytes, which the caller has already
    /// computed; it keys the kept answer.
    ///
    /// Runs the extension's program unless its answer for the same proposed text is kept. Every
    /// failure is a refusal naming it (deny by default), without changes; nothing is returned as
    /// an error.
    pub(crate) fn validate_proposed(
        &self,
        validator: &ActiveProgram,
        relative: &str,
        base: Option<&str>,
        proposed: &str,
        proposed_digest: &str,
    ) -> Validation {
        let key = (
            validator.id.clone(),
            validator.checksum.clone(),
            relative.to_owned(),
            proposed_digest.to_owned(),
            // The changes (and a validator's view of the proposal) depend on the base too.
            base.map(|base| crate::files::digest(base.as_bytes())),
        );
        if let Some(validation) = self.plugin_validations().get(&key) {
            return validation;
        }
        let answer = program::request(
            self.directory(),
            validator,
            "validate",
            &json!({"base": base}),
            Some(RequestDocument {
                path: relative,
                source: proposed,
            }),
            // Bounded by the program's own time limit.
            &Cancellation::new(),
        );
        let validation = match answer {
            Ok(Answer::Result(result)) => {
                // A malformed report is not kept: a fixed program answers again.
                let report = match serde_json::from_value::<Report>(result) {
                    Ok(report) => report,
                    Err(error) => {
                        return Validation::unchecked(format!(
                            "{} did not answer: its validation result is not a problems list ({error}).",
                            validator.name
                        ));
                    }
                };
                let verdict = verdict_of(&validator.name, relative, &report.problems);
                match report.changes(relative) {
                    Ok(changes) => Validation { verdict, changes },
                    Err(error) => {
                        return Validation::unchecked(format!(
                            "{} did not answer: its validation result is malformed: {error}.",
                            validator.name
                        ));
                    }
                }
            }
            Ok(Answer::Error(message)) => Validation::unchecked(format!(
                "{} could not check {relative}: {message}",
                validator.name
            )),
            // Not kept: a program that did not answer is asked again. Its message names it.
            Err(WorkbenchError::Unavailable(message)) => {
                return Validation::unchecked(message);
            }
            Err(error) => {
                return Validation::unchecked(format!(
                    "{} could not check {relative}: {error}",
                    validator.name
                ));
            }
        };
        self.plugin_validations().keep(key, validation.clone());
        validation
    }
}

/// The verdict of `problems` found by extension `name` in `relative`: refused when any is an
/// error, naming how many errors there are and the first one, with every error as findings.
fn verdict_of(name: &str, relative: &str, problems: &[Problem]) -> Verdict {
    let errors: Vec<Finding> = problems
        .iter()
        .filter(|problem| problem.severity == Severity::Error)
        .map(|problem| Finding {
            message: problem.message.clone(),
            line: problem.line,
            column: problem.column,
        })
        .collect();
    let Some(first) = errors.first() else {
        return Verdict::Accepted;
    };
    let line = first
        .line
        .map(|line| format!("Line {line}: "))
        .unwrap_or_default();
    let first = first.message.clone();
    let findings = Findings {
        extension: name.to_owned(),
        path: relative.to_owned(),
        errors,
    };
    let message = format!(
        "{name} found {} in {relative}. {line}{first}",
        findings.count_text()
    );
    Verdict::Refused(Refusal {
        message,
        findings: Some(findings),
    })
}
