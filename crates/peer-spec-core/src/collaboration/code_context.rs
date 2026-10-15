//! Same agent context, visible code divergence (SPEC-009 revision 2026-10-10, D16).
//!
//! The specification files of a shared specification are identical by construction; the code its
//! agents read comes from each person's own checkout of the same repository. This module owns:
//! - the divergence rule ([`context_state`]): a person's code matches the host's when both HEAD
//!   commits are known and equal and the person has no uncommitted changes outside the
//!   specification roots; branch names are informational only;
//! - the status interfaces show ([`CodeContextStatus`], [`Workbench::collaboration_context`]),
//!   computed against the host's state for a host's share and a guest's replica alike;
//! - [`CommitFacts`]: how many commits each person's HEAD is ahead of and behind the host's, and
//!   whether this device's own repository (the host's project, or the guest's linked checkout)
//!   holds each HEAD and has it on a remote-tracking branch of the person's branch name, read by
//!   Git on the code watch's thread and from memory by interfaces;
//! - [`CodeWatch`]: the per-share and per-replica thread that refreshes a checkout's
//!   [`RepositoryState`] and this device's [`LocalCode`] off the execution lanes, at start, when
//!   woken and at least every [`REFRESH_INTERVAL`], each read bounded by Git's inspection time
//!   limit and cancelled on stop.
//!
//! Repository state is transient presence: it is never stored or logged.
//!
//! Dependency direction: uses `share` (the wire state), `repository` (Git inspection) and the
//! catalog; `hosting` and `replica` use it; nothing it uses depends on it.
use super::identity::KeyPin;
use super::local_code::{self, CheckoutMissing, LocalCode};
use super::share::RepositoryState;
use crate::execution::recover_lock;
use crate::repository::{
    CheckoutState, HeadPresence, checkout_state, commit_distance, head_presence,
};
use crate::{Cancellation, CatalogSnapshot, CoreState, Workbench, WorkbenchError};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Longest time between two reads of a live checkout's state.
pub(crate) const REFRESH_INTERVAL: Duration = Duration::from_secs(10);

/// Length of the short commit name interfaces show.
const SHORT_HEAD: usize = 7;

/// How one person's code compares with the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CodeContextState {
    /// Same HEAD commit as the host and no uncommitted changes outside the specification roots.
    Matches,
    /// A different HEAD commit than the host's.
    DifferentCommit,
    /// Uncommitted changes outside the specification roots.
    UncommittedCode,
    /// No checkout: a guest who has not linked one, or a specification outside Git.
    NoCodeContext,
    /// Not comparable: the host has no code context, or a HEAD is not known yet.
    Unknown,
}

/// One person's code context in a shared specification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PersonContext {
    /// The person's name; empty for this device's own person on a guest, who is "you". Display
    /// only: two people may share a name, so interfaces match a person by `pin`.
    pub person: String,
    /// The device key pin (lowercase hex) the host authenticated for this person: the identity
    /// interfaces match people on. `None` for this device's own person (matched by `is_self`)
    /// and for a member whose device is not recorded yet.
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub pin: Option<KeyPin>,
    pub is_self: bool,
    pub is_host: bool,
    /// The checked-out branch, for information; `None` when detached or without code context.
    pub branch: Option<String>,
    /// The first seven characters of the HEAD commit.
    pub head_short: Option<String>,
    /// The full HEAD commit (lowercase hex), for copying and for opening the person's code; rows
    /// show `head_short`.
    pub head: Option<String>,
    pub outside_spec_changes: bool,
    pub state: CodeContextState,
    /// How far this person's HEAD is from the host's, when both HEADs are known and differ and
    /// this device's repository could count it. `None` otherwise: for the host and anyone on the
    /// host's commit, an unknown HEAD, a commit this device's repository does not hold (the
    /// other side's commit is known only by its name), unrelated histories, a guest without a
    /// linked checkout, or before it was counted.
    pub distance: Option<CommitDistance>,
    /// Whether this device's repository holds the person's HEAD commit, so it can be checked
    /// out here without a fetch.
    pub commit: CommitAvailability,
    /// Whether the person's branch is on a remote with their HEAD, as of this device's last
    /// fetch.
    pub remote_branch: RemoteBranchState,
}

/// Whether this device's repository holds a person's HEAD commit, as the code watch last
/// checked with Git.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CommitAvailability {
    Present,
    Missing,
    /// No HEAD, no repository on this device (a guest without a linked checkout, a
    /// specification outside Git), or not checked yet.
    Unknown,
}

/// Whether a person's branch is on a remote, as of this device's last fetch: no network is
/// used to tell, so a push after that fetch shows only after the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RemoteBranchState {
    /// A remote-tracking branch with the person's branch name contains their HEAD.
    Pushed,
    /// No remote-tracking branch with that name contains it, or this repository lacks the
    /// commit.
    NotPushed,
    /// This device's repository has no remote.
    NoRemote,
    /// Not known: a detached HEAD, a branch name that cannot name a local branch, no repository
    /// on this device, or not checked yet.
    Unknown,
}

/// What this device's repository knows about one HEAD, as last checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeadFacts {
    pub commit: CommitAvailability,
    pub remote_branch: RemoteBranchState,
}

impl HeadFacts {
    const UNKNOWN: Self = Self {
        commit: CommitAvailability::Unknown,
        remote_branch: RemoteBranchState::Unknown,
    };
}

impl From<HeadPresence> for HeadFacts {
    fn from(presence: HeadPresence) -> Self {
        Self {
            commit: if presence.present {
                CommitAvailability::Present
            } else {
                CommitAvailability::Missing
            },
            remote_branch: match (presence.has_remote, presence.on_remote) {
                (false, _) => RemoteBranchState::NoRemote,
                (true, None) => RemoteBranchState::Unknown,
                (true, Some(true)) => RemoteBranchState::Pushed,
                (true, Some(false)) => RemoteBranchState::NotPushed,
            },
        }
    }
}

/// How far one person's HEAD commit is from the host's, as Git counted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitDistance {
    /// Commits of the person's HEAD that the host's HEAD does not contain.
    pub ahead: u32,
    /// Commits of the host's HEAD that the person's HEAD does not contain.
    pub behind: u32,
}

/// Everyone's code context in a shared specification, compared with the host's.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CodeContextStatus {
    pub you: PersonContext,
    /// Everyone present, host first, this device's person included.
    pub people: Vec<PersonContext>,
    /// False when someone present has a different commit or uncommitted code changes; always
    /// true while only one person is present. Interfaces warn, never block, when false.
    pub aligned: bool,
    /// This device's checkouts of the repository, from which another person's version is
    /// matched ([`LocalCode`]).
    pub local: LocalCode,
}

/// A present person's code context as the host's share or the guest's replica collected it.
#[derive(Clone, Debug)]
pub(crate) struct PresentPerson {
    pub label: String,
    /// The person's device key pin; `None` for this device's own person or an unrecorded member.
    pub pin: Option<KeyPin>,
    pub is_self: bool,
    pub is_host: bool,
    pub repository: Option<RepositoryState>,
    /// The person's distance from the host as last counted ([`CommitFacts::attach`]).
    pub distance: Option<CommitDistance>,
    /// What this device's repository knows about the person's HEAD, as last checked; `None`
    /// before it was ([`CommitFacts::attach`]).
    pub head_facts: Option<HeadFacts>,
}

/// The divergence rule (D16): how `person`'s code compares with the host's `host` state. Spec
/// folder edits never count (they are excluded from `outside_spec_changes`), and branch names
/// never matter: a new branch made from `dev` with no commits of its own matches `dev`.
pub(crate) fn context_state(
    host: Option<&RepositoryState>,
    person: Option<&RepositoryState>,
) -> CodeContextState {
    let Some(person) = person else {
        return CodeContextState::NoCodeContext;
    };
    if person.outside_spec_changes {
        return CodeContextState::UncommittedCode;
    }
    match (host.and_then(|host| host.head.as_ref()), &person.head) {
        (Some(host), Some(head)) if host == head => CodeContextState::Matches,
        (Some(_), Some(_)) => CodeContextState::DifferentCommit,
        _ => CodeContextState::Unknown,
    }
}

/// The two HEADs to count between: the host's and the person's, when both are known and differ.
fn compared_heads<'a>(
    host: Option<&'a RepositoryState>,
    person: Option<&'a RepositoryState>,
) -> Option<(&'a str, &'a str)> {
    match (host?.head.as_deref(), person?.head.as_deref()) {
        (Some(host), Some(head)) if host != head => Some((host, head)),
        _ => None,
    }
}

/// The host's code context among the present `people`.
fn host_repository(people: &[PresentPerson]) -> Option<RepositoryState> {
    people
        .iter()
        .find(|person| person.is_host)
        .and_then(|person| person.repository.clone())
}

/// The status of the present `people` with this device's `local` checkouts, or `None` when this
/// device's person is not among them.
pub(crate) fn status(people: Vec<PresentPerson>, local: LocalCode) -> Option<CodeContextStatus> {
    let host = host_repository(&people);
    let people: Vec<PersonContext> = people
        .into_iter()
        .map(|person| PersonContext {
            state: context_state(host.as_ref(), person.repository.as_ref()),
            branch: person
                .repository
                .as_ref()
                .and_then(|repository| repository.branch.clone()),
            head_short: person
                .repository
                .as_ref()
                .and_then(|repository| repository.head.as_ref())
                .map(|head| head.chars().take(SHORT_HEAD).collect()),
            head: person
                .repository
                .as_ref()
                .and_then(|repository| repository.head.clone()),
            outside_spec_changes: person
                .repository
                .as_ref()
                .is_some_and(|repository| repository.outside_spec_changes),
            person: person.label,
            pin: person.pin,
            is_self: person.is_self,
            is_host: person.is_host,
            distance: person.distance,
            commit: person
                .head_facts
                .map_or(CommitAvailability::Unknown, |facts| facts.commit),
            remote_branch: person
                .head_facts
                .map_or(RemoteBranchState::Unknown, |facts| facts.remote_branch),
        })
        .collect();
    let you = people.iter().find(|person| person.is_self)?.clone();
    let aligned = people.len() < 2
        || !people.iter().any(|person| {
            matches!(
                person.state,
                CodeContextState::DifferentCommit | CodeContextState::UncommittedCode
            )
        });
    Some(CodeContextStatus {
        you,
        people,
        aligned,
        local,
    })
}

/// A HEAD and the branch it was checked out on, the key of [`HeadFacts`].
type HeadKey = (String, Option<String>);

/// The key of a code context with a HEAD.
fn head_key(repository: &RepositoryState) -> Option<HeadKey> {
    Some((repository.head.clone()?, repository.branch.clone()))
}

/// The commit facts of a share or replica (D16), as this device's repository found them: each
/// person's distance from the host, by host HEAD and person HEAD, and what the repository knows
/// about each HEAD ([`HeadFacts`], by HEAD and branch). The owner's code watch reads Git on its
/// own thread ([`Self::count`]); status reads only memory ([`Self::attach`]). A counted distance
/// between two commits never changes, so it is kept while both HEADs are present; a pair Git
/// could not count is counted again on each refresh, because a fetch may bring the missing
/// commit. HEAD facts are checked again on each refresh, because a fetch changes them.
#[derive(Default)]
pub(crate) struct CommitFacts {
    /// `None` for a pair Git could not count.
    counted: Mutex<HashMap<(String, String), Option<CommitDistance>>>,
    checked: Mutex<HashMap<HeadKey, HeadFacts>>,
}

impl CommitFacts {
    /// Gives each of `people` their distance from the host as last counted and the facts about
    /// their HEAD as last checked. Returns true when a pair of different HEADs was not counted,
    /// or a HEAD not checked, yet, so the owner should wake its code watch.
    pub(crate) fn attach(&self, people: &mut [PresentPerson]) -> bool {
        let host = host_repository(people);
        let counted = recover_lock(&self.counted);
        let checked = recover_lock(&self.checked);
        let mut uncounted = false;
        for person in people.iter_mut() {
            person.distance = None;
            person.head_facts = None;
            if let Some(key) = person.repository.as_ref().and_then(head_key) {
                person.head_facts = checked.get(&key).copied();
                uncounted |= person.head_facts.is_none();
            }
            let Some((host, head)) = compared_heads(host.as_ref(), person.repository.as_ref())
            else {
                continue;
            };
            match counted.get(&(host.to_owned(), head.to_owned())) {
                Some(distance) => person.distance = *distance,
                None => uncounted = true,
            }
        }
        uncounted
    }

    /// Counts the distance of each of `people`'s HEADs from the `host`'s, and checks every HEAD
    /// (the host's too), in the repository enclosing `folder` (`None`: this device has no
    /// checkout, so nothing can be counted and every HEAD is unknown), and forgets HEADs no
    /// longer present. Runs Git without network: call it off the execution lanes. Returns true
    /// when a distance was newly counted or a HEAD's facts changed, which interfaces should read
    /// again. A failed or cancelled count changes nothing.
    pub(crate) fn count<'a>(
        &self,
        data_directory: &Path,
        folder: Option<&Path>,
        host: Option<&'a RepositoryState>,
        people: impl IntoIterator<Item = Option<&'a RepositoryState>>,
        cancellation: &Cancellation,
    ) -> Result<bool, WorkbenchError> {
        let people: Vec<Option<&RepositoryState>> = people.into_iter().collect();
        let checked = self.check(data_directory, folder, host, &people, cancellation)?;
        let pairs: HashSet<(&str, &str)> = people
            .into_iter()
            .filter_map(|person| compared_heads(host, person))
            .collect();
        let previous = recover_lock(&self.counted).clone();
        let mut next = HashMap::with_capacity(pairs.len());
        let mut found = false;
        for (host, head) in pairs {
            let key = (host.to_owned(), head.to_owned());
            let distance = match (previous.get(&key), folder) {
                (Some(Some(distance)), _) => Some(*distance),
                (_, None) => None,
                (_, Some(folder)) => {
                    let distance =
                        commit_distance(data_directory, folder, head, host, cancellation)?
                            .map(|(ahead, behind)| CommitDistance { ahead, behind });
                    found |= distance.is_some();
                    distance
                }
            };
            next.insert(key, distance);
        }
        *recover_lock(&self.counted) = next;
        let changed = {
            let mut current = recover_lock(&self.checked);
            let changed = *current != checked;
            *current = checked;
            changed
        };
        Ok(found || changed)
    }

    /// The facts about the HEAD of `host` and of each of `people`, read in the repository
    /// enclosing `folder`; every HEAD is unknown without a folder or outside Git.
    fn check(
        &self,
        data_directory: &Path,
        folder: Option<&Path>,
        host: Option<&RepositoryState>,
        people: &[Option<&RepositoryState>],
        cancellation: &Cancellation,
    ) -> Result<HashMap<HeadKey, HeadFacts>, WorkbenchError> {
        let keys: Vec<HeadKey> = host
            .into_iter()
            .chain(people.iter().copied().flatten())
            .filter_map(head_key)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let heads: Vec<(&str, Option<&str>)> = keys
            .iter()
            .map(|(head, branch)| (head.as_str(), branch.as_deref()))
            .collect();
        let presence = match folder {
            Some(folder) if !heads.is_empty() => {
                head_presence(data_directory, folder, &heads, cancellation)?
            }
            _ => None,
        };
        Ok(match presence {
            Some(presence) => keys
                .into_iter()
                .zip(presence.into_iter().map(HeadFacts::from))
                .collect(),
            None => keys
                .into_iter()
                .map(|key| (key, HeadFacts::UNKNOWN))
                .collect(),
        })
    }
}

impl From<&CheckoutState> for RepositoryState {
    fn from(state: &CheckoutState) -> Self {
        Self {
            branch: state.branch.clone(),
            head: state.head.clone(),
            outside_spec_changes: state.outside_spec_changes,
        }
    }
}

/// The folder whose repository holds a local specification's code and the specification roots
/// of its project: the project folder and its configured roots, or for an independent folder the
/// folder itself as both.
pub(crate) fn specification_code_folder(
    catalog: &CatalogSnapshot,
    specification_id: &str,
) -> Result<(PathBuf, Vec<PathBuf>), WorkbenchError> {
    let specification = crate::specification(catalog, specification_id)?;
    Ok(match &specification.project_id {
        Some(project_id) => {
            let project = crate::project(catalog, project_id)?;
            let folder = PathBuf::from(&project.path);
            let roots = project.roots.iter().map(|root| folder.join(root)).collect();
            (folder, roots)
        }
        None => {
            let folder = PathBuf::from(&specification.path);
            (folder.clone(), vec![folder])
        }
    })
}

/// The checkout of the local specification `specification_id` (the host's own): `None` outside
/// a Git repository.
pub(crate) fn local_checkout_state(
    core: &CoreState,
    specification_id: &str,
    cancellation: &Cancellation,
) -> Result<Option<CheckoutState>, WorkbenchError> {
    let (folder, roots) = specification_code_folder(&core.catalog(), specification_id)?;
    checkout_state(core.directory(), &folder, &roots, cancellation)
}

/// The host's own [`LocalCode`] for the specification `specification_id` whose checkout is
/// `state` (`None`: outside Git): the specification's project, which must be trusted.
pub(crate) fn host_local_code(
    core: &CoreState,
    specification_id: &str,
    state: Option<&CheckoutState>,
    cancellation: &Cancellation,
) -> Result<LocalCode, WorkbenchError> {
    let catalog = core.catalog();
    let Some(project_id) = crate::specification(&catalog, specification_id)?.project_id else {
        return Ok(LocalCode::missing(
            CheckoutMissing::NotInProject,
            Vec::new(),
        ));
    };
    let project = crate::project(&catalog, &project_id)?;
    if project.trust != crate::ProjectTrust::Trusted {
        return Ok(LocalCode::missing(
            CheckoutMissing::Untrusted {
                project_id: project.id,
                project_label: project.label,
            },
            Vec::new(),
        ));
    }
    match state {
        Some(state) if state.head.is_some() => {
            local_code::read_checkout(core, &project, state, Vec::new(), cancellation)
        }
        _ => Ok(LocalCode::missing(CheckoutMissing::NotGit, Vec::new())),
    }
}

/// Refreshes one checkout's state on its own thread: once at start, then whenever woken and at
/// least every [`REFRESH_INTERVAL`]. `refresh` reads and publishes the state; it must be bounded
/// and honour the cancellation, which [`Self::stop`] (and dropping the watch) triggers before
/// joining the thread.
pub(crate) struct CodeWatch {
    shared: Arc<WatchShared>,
    thread: Option<JoinHandle<()>>,
}

struct WatchShared {
    signal: Mutex<Signal>,
    wakeup: Condvar,
    cancellation: Cancellation,
}

#[derive(Default)]
struct Signal {
    stopping: bool,
    woken: bool,
}

impl CodeWatch {
    pub(crate) fn start(
        mut refresh: impl FnMut(&Cancellation) + Send + 'static,
    ) -> Result<Self, WorkbenchError> {
        let shared = Arc::new(WatchShared {
            signal: Mutex::new(Signal::default()),
            wakeup: Condvar::new(),
            cancellation: Cancellation::new(),
        });
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("peerspec-lan-code".into())
            .spawn(move || {
                loop {
                    refresh(&worker.cancellation);
                    let signal = worker.signal.lock().unwrap_or_else(PoisonError::into_inner);
                    let (mut signal, _) = worker
                        .wakeup
                        .wait_timeout_while(signal, REFRESH_INTERVAL, |signal| {
                            !signal.stopping && !signal.woken
                        })
                        .unwrap_or_else(PoisonError::into_inner);
                    if signal.stopping {
                        return;
                    }
                    signal.woken = false;
                }
            })
            .map_err(|error| {
                WorkbenchError::Unavailable(format!("The code context could not start: {error}"))
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Asks for a refresh now (a change notice, a linked or unlinked checkout).
    pub(crate) fn wake(&self) {
        self.shared
            .signal
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .woken = true;
        self.shared.wakeup.notify_all();
    }

    /// Cancels a running read and joins the thread. Idempotent.
    pub(crate) fn stop(&mut self) {
        self.shared
            .signal
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stopping = true;
        self.shared.cancellation.cancel();
        self.shared.wakeup.notify_all();
        if let Some(thread) = self.thread.take()
            // The last owner may be released by the refresh itself; never join from inside.
            && thread.thread().id() != thread::current().id()
        {
            // A panicked refresh only ends the watch; its owner keeps working without code
            // context.
            let _joined = thread.join();
        }
    }
}

impl Drop for CodeWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Workbench {
    /// Everyone's code context in a shared specification, compared with the host's (D16): for
    /// a specification this device shares while the share is active, or a joined specification
    /// while it is connected. `None` otherwise, and then interfaces show nothing.
    pub fn collaboration_context(
        &self,
        specification_id: &str,
    ) -> Result<Option<CodeContextStatus>, WorkbenchError> {
        let found = match self.host_code_context(specification_id)? {
            Some(found) => Some(found),
            None => self.replica_code_context(specification_id)?,
        };
        let Some((people, local)) = found else {
            return Ok(None);
        };
        Ok(status(people, self.with_agent_state(local)?))
    }
}

#[cfg(test)]
#[path = "code_context_tests.rs"]
mod tests;
