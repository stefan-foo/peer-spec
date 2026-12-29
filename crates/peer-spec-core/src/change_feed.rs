//! Typed change notices published after commits, and the long-poll that delivers them
//! (design §3.4, ADR-001; REQ-050.4, SCN-163, SCN-204, SCN-246).
//!
//! The notice set is closed ([`ChangeKind`]); this is not a generic event bus. Interfaces use the
//! notices to decide what to re-read; the notices themselves carry identities and committed
//! versions only, never state.
//!
//! Publication: committing paths append a notice through `WriterSection::publish` after their
//! transaction committed and before the writer is released, so notice sequence follows commit
//! order and a notice's version is always committed (a refetch sees at least that version).
//! Notices are never published from inside an open transaction; a rolled-back transaction
//! therefore publishes nothing. Versioned kinds (conversation, run, steering, follow-ups, editing) are
//! published only when their version advanced past the last one published for the same record,
//! so a path that re-publishes without a new commit adds nothing. A version that cannot be read
//! after a commit is published as [`ChangeKind::Resync`] instead of being dropped. Notices that
//! are not tied to a commit (an operation that settled, a dispatcher whose pause write failed)
//! take only the feed lock.
//!
//! Subscription: every notice has a sequence number, increasing by one per notice. The feed keeps
//! the last [`SUBSCRIBER_QUEUE`] notices; a subscriber is the cursor it passes to
//! [`Workbench::wait_for_changes`] (the sequence of the last notice it handled), and its pending
//! notices are the part of that window after its cursor, so no subscriber has more than
//! [`SUBSCRIBER_QUEUE`] pending notices and subscribers cost the core no memory. A cursor that fell
//! out of the window (overflow) or that does not belong to this feed (newer than its latest
//! notice, for example after the workbench was reopened) receives exactly one
//! [`ChangeKind::Resync`] carrying the latest sequence; the interface re-reads its visible
//! snapshots and continues from that sequence.
//!
//! Waiting: [`Workbench::wait_for_changes`] returns available notices immediately; otherwise its
//! future registers its waker in the feed's waker list and completes when a notice is published
//! or its timeout passes, woken by the executor's timer thread. It occupies no lane worker and no
//! thread while it waits (REV-32). `Workbench::close` closes the feed: every pending wait is woken
//! and resolves with [`WorkbenchError::Closed`], and later waits fail at once, so a waiting
//! interface never keeps a closed workbench's storage in use.
//!
//! Lock order: writer, then catalog, then this feed's lock. The feed lock is held only to append
//! or copy notices and never while waiting; wakers are woken after it is released.
//!
//! [`ChangeKind::DiscussionGroupChanged`] is the one notice deduplicated by value: the feed
//! remembers the derived group and attention it last announced per discussion and publishes when a newly
//! derived value differs.
//!
//! Dependencies: execution (timer), the error type and the discussion attention value. Committing
//! modules depend on this one.
use crate::agent::ProviderKind;
use crate::conversations::{DiscussionAttention, DiscussionGroup};
use crate::execution::{Executor, Sleep, recover_lock};
use crate::{Workbench, WorkbenchError};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// Notices retained by the feed, which is also the most any subscriber can have pending before it
/// is told to resynchronize (REQ-050.9).
pub const SUBSCRIBER_QUEUE: usize = 1024;
/// The longest single wait [`Workbench::wait_for_changes`] accepts.
pub const LONGEST_WAIT: Duration = Duration::from_secs(600);
/// Records whose last published version is remembered for deduplication. Past this bound the
/// memory is cleared, which can only repeat a notice, never lose one.
const REMEMBERED_VERSIONS: usize = 4096;

/// One published change, numbered in publication order.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ChangeNotice {
    /// Increases by one per notice of this workbench, starting at 1.
    pub sequence: u64,
    pub kind: ChangeKind,
}

/// What changed. Each versioned kind carries the committed version that a refetch returns at
/// least.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ChangeKind {
    /// Collaboration runtime phase changed, including a failed preference commit. Re-read it.
    /// The optional durable preference generation is context, not a deduplication version:
    /// several runtime phases can change without another preference commit.
    CollaborationChanged { generation: Option<u64> },
    /// A shared specification changed on this device: as host, its state, options, people with
    /// access, connections, pending requests or invite link; as guest, the replica's link, people,
    /// role or pending commands; on both, a newly counted commit distance of someone's code
    /// (re-read `Workbench::collaboration_context`). Presence alone never publishes it
    /// ([`Self::PresenceChanged`]). Not versioned and not tied to one commit; re-read
    /// `Workbench::share_status` or `Workbench::replica_status`.
    ShareChanged { specification_id: String },
    /// The presence of a shared specification changed (who is present, their open file and code
    /// context), as this device hosts or joined it: re-read `Workbench::presence_status`, which is
    /// served from memory. `version` is the hosted session's or the replica link's presence
    /// version, which that read returns at least; it starts again with a new session or link, so
    /// it orders presence of one session only. Not tied to a commit and never deduplicated.
    PresenceChanged {
        specification_id: String,
        version: u64,
    },
    /// Immutable creation evidence was published or its review decision changed.
    CreationProposalChanged {
        conversation_id: String,
        proposal_id: String,
    },
    /// The published catalog changed; `generation` is its publication generation.
    CatalogChanged { generation: u64 },
    /// The core changed or learned of a change to a document's saved bytes; `revision` is the
    /// content digest that `Workbench::document_revision` reports for them.
    DocumentChanged {
        specification_id: String,
        relative_path: String,
        revision: String,
    },
    /// A discussion's messages, resolution, title, read state or composer selection changed;
    /// `version` is its committed change version.
    ConversationChanged {
        conversation_id: String,
        version: u64,
    },
    /// Starting a specification discussion retired these unposted draft identities.
    DraftsReplaced { draft_ids: Vec<String> },
    /// An agent run's snapshot changed (including `Queued` and `Applying` statuses and previews);
    /// `version` is its committed snapshot version.
    RunChanged { run_id: String, version: u64 },
    /// A steering request of a run was admitted or changed status; `version` counts the run's
    /// committed steering changes.
    SteeringChanged { run_id: String, version: u64 },
    /// A discussion's follow-ups (messages waiting for its turn to end) were queued, edited,
    /// removed, held or delivered; `version` is the value `Workbench::list_follow_ups` reports.
    FollowUpsChanged {
        conversation_id: String,
        version: u64,
    },
    /// A specification's editing mode, options, queue, job state or pause reason changed;
    /// `revision` is the specification's `EditingActivity::revision`.
    EditingChanged {
        specification_id: String,
        revision: u64,
    },
    /// A long operation registered under an interface-chosen identifier settled.
    OperationSettled {
        operation_id: String,
        outcome: OperationOutcome,
    },
    /// A long operation registered under an interface-chosen identifier reported progress
    /// (fetch and branch switch; design §6, DR-18). Not tied to a commit and not versioned;
    /// samples are rate-limited by their producer, and a later notice supersedes an earlier one.
    OperationProgressed {
        operation_id: String,
        progress: OperationProgress,
    },
    /// A specification's recovery state changed: a source operation needs or finished recovery,
    /// or its editing queue could not record why it stopped. Re-read its recovery and activity.
    RecoveryChanged { specification_id: String },
    /// An application setting was saved (by this or another window of the person's interface):
    /// re-read the settings of `area`. Not versioned and not tied to a specification; every save
    /// publishes one, and an interface that made the save may ignore its own notice.
    SettingsChanged { area: SettingsArea },
    /// The exclusive group or attention of one or more discussions changed. Re-read the inbox,
    /// counts and the destination's discussion lists. The fields name the owner: a specification
    /// (with its project, none for a standalone specification) for specification and block
    /// discussions, or only the owning project for project discussions. Not versioned; published
    /// only when a derived value differs from the one last announced (or was not announced yet in
    /// this session).
    DiscussionGroupChanged {
        project_id: Option<String>,
        specification_id: Option<String>,
    },
    /// A provider's account limits changed: a refresh started or settled, a provider update or a
    /// limit event of a run was merged, or saved settings made them stale. Not versioned and not
    /// tied to a commit (the limits are held in memory); re-read `Workbench::provider_limits`.
    ProviderLimitsChanged { provider: ProviderKind },
    /// The latest provider setup changed: a discovery finished, or one provider's facts were read
    /// again (Check again, the sign-in refresh, sign-in or sign-out). Not versioned and not tied to
    /// a commit (the setup is held in memory); re-read `Workbench::latest_agent_setup`.
    AgentSetupChanged {},
    /// An agent asked to look at a design screen (SPEC-035 D7). Not versioned and not tied to a
    /// commit (the look is held in memory); the host renders the looks of
    /// `Workbench::pending_looks` and answers each with `Workbench::answer_look`.
    LookRequested { look_id: String },
    /// A main-window screenshot request appeared, changed phase, or ended; re-read pending app views.
    AppViewRequested { request_id: String },
    /// Notices were missed or cannot be described; re-read every visible snapshot.
    Resync,
}

/// The saved settings a [`ChangeKind::SettingsChanged`] notice names, one per file of the
/// person's settings (the data directory's personal settings files) or the app-level table that
/// holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SettingsArea {
    /// Appearance, orders, discussion tab layout and the other presentation preferences.
    Presentation,
    /// The provider selection: executable, default model and the switches (`settings.toml`).
    Agent,
    /// The default model of new discussions.
    InlineChatDefaults,
    /// The model of diagram repair.
    DiagramRepairDefaults,
    /// Auto-approval of agent changes and the app-level editing options.
    AgentEdits,
    /// The instructions sent ahead of every message to the agent (`prompts.json`, SPEC-035 D11).
    Instructions,
    /// The prompt refiner's model.
    PromptRefinement,
    /// The person's name shown to the people they share with (`collaboration-profile.json`).
    Collaboration,
    /// "Let others talk to my agent" and its per-person overrides (SPEC-018 REQ-115.4).
    AgentTalk,
    /// Whether discussions may have a second agent.
    SecondAgent,
    /// The installed extensions and whether each is on (`plugins.json`, SPEC-022).
    Plugins,
    /// Whether the desktop app checks for updates by itself (`update-checks.json`, SPEC-013).
    UpdateChecks,
}

/// How a registered operation settled.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum OperationOutcome {
    Succeeded,
    /// Stopped at a cancellation checkpoint; nothing further was committed.
    Cancelled,
    /// Failed with the stable error `code` of `WorkbenchError::code`.
    Failed {
        code: String,
    },
}

/// One progress sample of a running operation, as Git reported it on stderr.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OperationProgress {
    /// The phase as Git names it, for example `Receiving objects`. Git runs with `LC_ALL=C`, so
    /// the name is English; interfaces may show it or map known names.
    pub phase: String,
    /// Units done in this phase.
    pub completed: u64,
    /// Units in this phase, absent while Git is still counting.
    pub total: Option<u64>,
}

/// The sequence counter, retained window, deduplication versions and waker list of one workbench.
///
/// Ownership: part of the workbench's shared core state; appended to by writer sections (after
/// commit) and by operation settlement, read by any number of waiting futures.
pub(crate) struct ChangeFeed {
    state: Mutex<FeedState>,
}

struct FeedState {
    /// Sequence of the newest notice; 0 before the first one.
    latest: u64,
    /// The newest notices in sequence order, at most [`SUBSCRIBER_QUEUE`].
    retained: VecDeque<ChangeNotice>,
    /// The last published version per versioned record.
    published: HashMap<VersionKey, u64>,
    /// The derived attention and group last announced per discussion, for
    /// [`ChangeKind::DiscussionGroupChanged`]. Bounded like `published`.
    attention: HashMap<String, GroupObservation>,
    waiters: Vec<(u64, Waker)>,
    next_waiter: u64,
    /// Set once by [`ChangeFeed::close`]; every wait then fails with [`WorkbenchError::Closed`].
    closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum VersionKey {
    Conversation(String),
    Run(String),
    Steering(String),
    FollowUps(String),
    Editing(String),
}

/// The last announced owner and derived groups of a discussion. An owner move changes both
/// lists even when a resolved discussion has no attention or group.
#[derive(PartialEq, Eq)]
struct GroupObservation {
    project_id: Option<String>,
    specification_id: Option<String>,
    attention: Option<DiscussionAttention>,
    group: Option<DiscussionGroup>,
}

impl ChangeKind {
    /// The notice for a version just read from committed rows: `notice(version)`, or
    /// [`ChangeKind::Resync`] when the version could not be read, so that a committed change is
    /// never left unannounced.
    pub(crate) fn committed(
        version: rusqlite::Result<i64>,
        notice: impl FnOnce(u64) -> ChangeKind,
    ) -> ChangeKind {
        match version.ok().and_then(|version| u64::try_from(version).ok()) {
            Some(version) => notice(version),
            None => ChangeKind::Resync,
        }
    }

    fn version_key(&self) -> Option<(VersionKey, u64)> {
        match self {
            Self::ConversationChanged {
                conversation_id,
                version,
            } => Some((VersionKey::Conversation(conversation_id.clone()), *version)),
            Self::RunChanged { run_id, version } => {
                Some((VersionKey::Run(run_id.clone()), *version))
            }
            Self::SteeringChanged { run_id, version } => {
                Some((VersionKey::Steering(run_id.clone()), *version))
            }
            Self::FollowUpsChanged {
                conversation_id,
                version,
            } => Some((VersionKey::FollowUps(conversation_id.clone()), *version)),
            Self::EditingChanged {
                specification_id,
                revision,
            } => Some((VersionKey::Editing(specification_id.clone()), *revision)),
            _ => None,
        }
    }
}

impl ChangeFeed {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(FeedState {
                latest: 0,
                retained: VecDeque::with_capacity(SUBSCRIBER_QUEUE),
                published: HashMap::new(),
                attention: HashMap::new(),
                waiters: Vec::new(),
                next_waiter: 0,
                closed: false,
            }),
        }
    }

    /// Appends `kind` and wakes every waiting subscriber. A versioned kind whose version is not
    /// newer than the last one published for its record is skipped. Returns whether a notice was
    /// appended.
    ///
    /// Callers publishing a committed change go through `WriterSection::publish`, which refuses
    /// an open transaction.
    pub(crate) fn publish(&self, kind: ChangeKind) -> bool {
        // A panic cannot leave the feed half-updated in a way later calls cannot handle: the
        // window, counter and waiter list are each updated by single operations.
        let state = recover_lock(&self.state);
        self.append(state, kind)
    }

    /// Records the group and attention just derived from committed rows for discussions of one
    /// owner (`specification_id`, or a project discussion's `project_id` alone) and appends one [`ChangeKind::DiscussionGroupChanged`] when any of
    /// its owner or derived value differs from what was last announced, or was never announced.
    /// Returns the discussions whose "needs you" state ([`DiscussionGroup::NeedsInput`]) differs
    /// from the last announcement, or that were never announced.
    pub(crate) fn publish_groups(
        &self,
        project_id: Option<String>,
        specification_id: Option<&str>,
        observed: Vec<(String, Option<DiscussionAttention>, Option<DiscussionGroup>)>,
    ) -> Vec<String> {
        let mut state = recover_lock(&self.state);
        let mut changed = false;
        let mut needs_you_changed = Vec::new();
        for (conversation_id, attention, group) in observed {
            let derived = GroupObservation {
                project_id: project_id.clone(),
                specification_id: specification_id.map(str::to_owned),
                attention,
                group,
            };
            let previous = state.attention.get(&conversation_id);
            if previous != Some(&derived) {
                let needs_you =
                    |group: Option<DiscussionGroup>| group == Some(DiscussionGroup::NeedsInput);
                if previous.is_none_or(|previous| needs_you(previous.group) != needs_you(group)) {
                    needs_you_changed.push(conversation_id.clone());
                }
                if state.attention.len() >= REMEMBERED_VERSIONS {
                    state.attention.clear();
                }
                state.attention.insert(conversation_id, derived);
                changed = true;
            }
        }
        if changed {
            self.append(
                state,
                ChangeKind::DiscussionGroupChanged {
                    project_id,
                    specification_id: specification_id.map(str::to_owned),
                },
            );
        }
        needs_you_changed
    }

    /// Appends `kind` under the held feed lock and wakes every waiting subscriber, skipping a
    /// versioned kind whose version was already published.
    fn append(&self, mut state: std::sync::MutexGuard<'_, FeedState>, kind: ChangeKind) -> bool {
        if let Some((key, version)) = kind.version_key() {
            if state
                .published
                .get(&key)
                .is_some_and(|published| *published >= version)
            {
                return false;
            }
            if state.published.len() >= REMEMBERED_VERSIONS {
                state.published.clear();
            }
            state.published.insert(key, version);
        }
        state.latest += 1;
        let sequence = state.latest;
        if state.retained.len() == SUBSCRIBER_QUEUE {
            state.retained.pop_front();
        }
        state.retained.push_back(ChangeNotice { sequence, kind });
        let waiters = std::mem::take(&mut state.waiters);
        drop(state);
        for (_, waker) in waiters {
            waker.wake();
        }
        true
    }

    /// Closes the feed for `Workbench::close`: every pending wait is woken and resolves with
    /// [`WorkbenchError::Closed`], and later waits fail at once. Idempotent.
    pub(crate) fn close(&self) {
        let mut state = recover_lock(&self.state);
        state.closed = true;
        let waiters = std::mem::take(&mut state.waiters);
        drop(state);
        for (_, waker) in waiters {
            waker.wake();
        }
    }

    /// The sequence of the newest notice; 0 before the first one.
    pub(crate) fn latest_sequence(&self) -> u64 {
        recover_lock(&self.state).latest
    }

    /// The notices after `after` without waiting: those available, or one [`ChangeKind::Resync`]
    /// when `after` is outside the retained window (as [`Workbench::wait_for_changes`] reports).
    /// For core threads that follow the feed by polling; a closed feed reports nothing.
    pub(crate) fn notices_after(&self, after: u64) -> Vec<ChangeNotice> {
        let state = recover_lock(&self.state);
        if state.closed {
            return Vec::new();
        }
        Self::available(&state, after)
    }

    /// The notices after `after` in `state`, or one Resync outside the retained window.
    fn available(state: &FeedState, after: u64) -> Vec<ChangeNotice> {
        let outside_window = after > state.latest
            || state
                .retained
                .front()
                .is_some_and(|oldest| after.saturating_add(1) < oldest.sequence);
        if outside_window {
            vec![ChangeNotice {
                sequence: state.latest,
                kind: ChangeKind::Resync,
            }]
        } else {
            state
                .retained
                .iter()
                .filter(|notice| notice.sequence > after)
                .cloned()
                .collect()
        }
    }

    /// Returns the notices after `after`, or one [`ChangeKind::Resync`] when `after` is outside
    /// the retained window. When none are available, registers (or refreshes) `waker` under
    /// `waiter` and returns `None`; checking and registering happen under one lock, so a notice
    /// published in between always wakes the caller.
    fn collect(
        &self,
        after: u64,
        waiter: &mut Option<u64>,
        waker: &Waker,
    ) -> Option<Result<Vec<ChangeNotice>, WorkbenchError>> {
        let mut state = recover_lock(&self.state);
        if state.closed {
            if let Some(id) = waiter.take() {
                state.waiters.retain(|(waiting, _)| *waiting != id);
            }
            return Some(Err(closed()));
        }
        let notices = Self::available(&state, after);
        if !notices.is_empty() {
            if let Some(id) = waiter.take() {
                state.waiters.retain(|(waiting, _)| *waiting != id);
            }
            return Some(Ok(notices));
        }
        let id = *waiter.get_or_insert_with(|| {
            let id = state.next_waiter;
            state.next_waiter += 1;
            id
        });
        match state.waiters.iter_mut().find(|(waiting, _)| *waiting == id) {
            Some((_, registered)) if registered.will_wake(waker) => {}
            Some((_, registered)) => *registered = waker.clone(),
            None => state.waiters.push((id, waker.clone())),
        }
        None
    }

    fn forget(&self, waiter: u64) {
        recover_lock(&self.state)
            .waiters
            .retain(|(waiting, _)| *waiting != waiter);
    }
}

/// One long-poll: completes with the notices after a cursor, or with none at its timeout.
///
/// While pending it holds only its waker in the feed's list and an alarm in the executor's timer;
/// dropping it removes both.
struct WaitForChanges<'a> {
    feed: &'a ChangeFeed,
    after: u64,
    timeout: Sleep<'a>,
    waiter: Option<u64>,
}

impl Future for WaitForChanges<'_> {
    type Output = Result<Vec<ChangeNotice>, WorkbenchError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Some(notices) = this
            .feed
            .collect(this.after, &mut this.waiter, context.waker())
        {
            return Poll::Ready(notices);
        }
        if Pin::new(&mut this.timeout).poll(context).is_ready() {
            if let Some(id) = this.waiter.take() {
                this.feed.forget(id);
            }
            return Poll::Ready(Ok(Vec::new()));
        }
        Poll::Pending
    }
}

impl Drop for WaitForChanges<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.waiter.take() {
            self.feed.forget(id);
        }
    }
}

impl Workbench {
    /// Waits for the change notices published after `after_sequence` (the sequence of the last
    /// notice the caller handled; 0 or [`Self::latest_change_sequence`] to start).
    ///
    /// Returns the available notices at once, in sequence order, or exactly one
    /// [`ChangeKind::Resync`] when the caller missed notices or its cursor belongs to another
    /// feed. Otherwise completes when a notice is published, or with an empty list after
    /// `timeout`. The wait occupies no lane worker and no thread. Refuses a timeout longer than
    /// [`LONGEST_WAIT`] with [`WorkbenchError::InvalidInput`].
    pub async fn wait_for_changes(
        &self,
        after_sequence: u64,
        timeout: Duration,
    ) -> Result<Vec<ChangeNotice>, WorkbenchError> {
        self.wait_for_changes_on(Executor::shared()?, after_sequence, timeout)
            .await
    }

    /// [`Self::wait_for_changes`] with the timeout woken by `executor`'s timer.
    pub(crate) async fn wait_for_changes_on(
        &self,
        executor: &Executor,
        after_sequence: u64,
        timeout: Duration,
    ) -> Result<Vec<ChangeNotice>, WorkbenchError> {
        if timeout > LONGEST_WAIT {
            return Err(WorkbenchError::InvalidInput(format!(
                "A change wait can last at most {} seconds.",
                LONGEST_WAIT.as_secs()
            )));
        }
        WaitForChanges {
            feed: self.core.changes(),
            after: after_sequence,
            timeout: executor.sleep(timeout),
            waiter: None,
        }
        .await
    }

    /// The sequence of the newest change notice (0 before the first). Read it before loading
    /// snapshots and pass it to [`Self::wait_for_changes`] to observe every later change.
    pub fn latest_change_sequence(&self) -> u64 {
        self.core.changes().latest_sequence()
    }
}

/// The error of a wait on a closed workbench.
fn closed() -> WorkbenchError {
    WorkbenchError::Closed("The workbench was closed; no further changes are reported.".into())
}

#[cfg(test)]
mod tests;
