//! In-memory replica state of one workbench: live links with their outbox followers, joins in
//! progress and the nearby browser.
//!
//! Lock rule: a map lock is held only to insert, remove or read entries, never while a link or
//! follower stops (both join threads that may themselves take a map lock to wake a link).
//!
//! Presence (SPEC-018 ADR-001) lives here only: a [`LiveStatus`] keeps the host's last presence
//! state, this person's own open file and code context, and the key pins its entries name, with
//! a presence version that moves whenever [`LiveStatus::presence_status`] would change. Nothing
//! on the presence path reads the store. Others' agent activity is kept with the time its state
//! arrived, so its age is counted on this device (REQ-117.5); this person's own activity and
//! typing are the local state the link sends.
use super::fetch::AttachmentWants;
use super::join::JoinSlot;
use super::outbox::Follower;
use crate::collaboration::activity::{Known, RunActivities, Turn};
use crate::collaboration::code_context::{CodeWatch, CommitFacts};
use crate::collaboration::discovery::Browser;
use crate::collaboration::guest::ReplicaLink;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::local_code::LocalCodeCell;
use crate::collaboration::presence::{PresencePerson, PresenceStatus};
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::{
    ActivityRecord, LinkState, PresenceActivity, PresenceEntry, RepositoryState, TypingLease,
};
use crate::execution::recover_lock;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Owned by `CoreState`; every entry is also a registered collaboration component, so disabling
/// Collaboration or closing the workbench stops it even when its entry is still here.
#[derive(Default)]
pub(crate) struct ReplicaRuntime {
    live: Mutex<HashMap<WireUuid, Live>>,
    pub(super) joins: Mutex<HashMap<String, Arc<JoinSlot>>>,
    pub(super) nearby: Mutex<Option<Browser>>,
}

/// One connected (or reconnecting) replica.
pub(super) struct Live {
    pub link: ReplicaLink,
    pub follower: Follower,
    pub status: Arc<LiveStatus>,
    /// Refreshes this person's code context from the linked checkout (D16).
    pub code: CodeWatch,
}

impl Live {
    /// Stops the code context, the follower, then the link; unanswered commands stay in the
    /// outbox.
    pub(super) fn stop(mut self) {
        self.code.stop();
        self.follower.stop();
        self.link.stop();
    }
}

/// What the link last reported: written by the sink on the link's threads, read by status.
pub(crate) struct LiveStatus {
    link: Mutex<LinkState>,
    /// The link ended and its binding records the end: the entry is released
    /// ([`ReplicaRuntime::remove_ended`]) and the replica stays readable from its binding.
    end_recorded: AtomicBool,
    /// The host's last presence state and when it arrived.
    presence: Mutex<(Vec<PresenceEntry>, Instant)>,
    /// This person's own agent turn in a shared discussion, as last set.
    activity: Mutex<Option<ActivityRecord>>,
    /// This person's agent turns by run; [`Self::activity`] is the latest started.
    activities: RunActivities,
    /// The discussions shared in this session ([`super::shared_discussions`]): only these name
    /// this person's agent activity and typing.
    shared_discussions: Mutex<HashSet<WireUuid>>,
    /// The shared discussion this person types in and the end of its lease.
    typing: Mutex<Option<TypingLease>>,
    /// This person's own code context as last read (D16).
    repository: Mutex<Option<RepositoryState>>,
    /// How far each present person's HEAD is from the host's, and what the linked checkout's
    /// repository knows about each HEAD.
    pub(super) commits: CommitFacts,
    /// This person's checkouts of the host's repository, as the code watch last read them.
    pub(super) local: LocalCodeCell,
    /// This person's own open file as last set.
    file: Mutex<Option<String>>,
    /// The attachment objects callers wait for; the sink lists them among its missing objects.
    pub(super) attachments: AttachmentWants,
    /// The replica's specification once known: from the binding when the link started, or
    /// from Genesis. A session's binding never changes its specification.
    pub(super) specification: OnceLock<String>,
    /// Who the presence entries are.
    identities: PresenceIdentities,
    /// Increases whenever [`Self::presence_status`] changes.
    presence_version: AtomicU64,
}

/// The key pins presence entries name: the host, this person and the recorded members.
pub(super) struct PresenceIdentities {
    pub host_pin: KeyPin,
    pub own_member: WireUuid,
    pub own_pin: KeyPin,
    /// Other members by session member ID, as their admission recorded them; grows with
    /// admissions applied while the link runs.
    pub members: Mutex<HashMap<WireUuid, KeyPin>>,
}

impl LiveStatus {
    pub(super) fn new(identities: PresenceIdentities, specification: Option<String>) -> Arc<Self> {
        let known = OnceLock::new();
        if let Some(specification) = specification {
            let _set = known.set(specification);
        }
        Arc::new(Self {
            link: Mutex::new(LinkState::Connecting),
            end_recorded: AtomicBool::new(false),
            presence: Mutex::new((Vec::new(), Instant::now())),
            activity: Mutex::new(None),
            activities: RunActivities::default(),
            shared_discussions: Mutex::new(HashSet::new()),
            typing: Mutex::new(None),
            repository: Mutex::new(None),
            commits: CommitFacts::default(),
            local: LocalCodeCell::default(),
            file: Mutex::new(None),
            attachments: AttachmentWants::default(),
            specification: known,
            identities,
            presence_version: AtomicU64::new(0),
        })
    }

    /// This device's key pin in the session.
    pub(super) fn own_pin(&self) -> KeyPin {
        self.identities.own_pin
    }

    /// Moves the presence version; returns the new one.
    fn presence_changed(&self) -> u64 {
        self.presence_version.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// The link left the runtime, so nobody is present for this device any more; returns the
    /// presence version to announce.
    pub(super) fn presence_ended(&self) -> u64 {
        self.presence_changed()
    }

    /// Records the link's state; the new presence version when the link became or stopped being
    /// connected, which shows or hides everyone's presence.
    pub(super) fn set_link(&self, state: LinkState) -> Option<u64> {
        let mut link = recover_lock(&self.link);
        let was_connected = *link == LinkState::Connected;
        let connected = state == LinkState::Connected;
        *link = state;
        (was_connected != connected).then(|| self.presence_changed())
    }

    pub(super) fn link(&self) -> LinkState {
        recover_lock(&self.link).clone()
    }

    /// The binding recorded the link's end; the entry may be released.
    pub(super) fn record_end(&self) {
        self.end_recorded.store(true, Ordering::SeqCst);
    }

    /// Records the host's presence state; the new presence version when it differs from the
    /// previous one in an entry other than this person's own, which the host echoes back and
    /// which this device already knows.
    /// An agent turn whose start moved by less than a second (the age in each state is
    /// rounded and delayed) is the same turn.
    pub(super) fn set_presence(&self, entries: Vec<PresenceEntry>) -> Option<u64> {
        let own = self.identities.own_member;
        let now = Instant::now();
        let mut current = recover_lock(&self.presence);
        let other = |entry: &&PresenceEntry| entry.member != Some(own);
        let previous: Vec<&PresenceEntry> = current.0.iter().filter(other).collect();
        let next: Vec<&PresenceEntry> = entries.iter().filter(other).collect();
        let changed = previous.len() != next.len()
            || previous
                .iter()
                .zip(&next)
                .any(|(left, right)| !same_entry((left, current.1), (right, now)));
        *current = (entries, now);
        changed.then(|| self.presence_changed())
    }

    pub(super) fn presence(&self) -> Vec<PresenceEntry> {
        recover_lock(&self.presence).0.clone()
    }

    /// Replaces the discussions shared in this session, as the store has them now.
    pub(super) fn set_shared_discussions(&self, discussions: HashSet<WireUuid>) {
        *recover_lock(&self.shared_discussions) = discussions;
    }

    /// Whether `discussion` is shared in this session, from memory.
    pub(super) fn shares_discussion(&self, discussion: WireUuid) -> bool {
        recover_lock(&self.shared_discussions).contains(&discussion)
    }

    /// Records this person's agent turn; the new presence version when it changed.
    pub(super) fn set_activity(&self, activity: Option<ActivityRecord>) -> Option<u64> {
        let mut current = recover_lock(&self.activity);
        if ActivityRecord::same_turn(current.as_ref(), activity.as_ref()) {
            return None;
        }
        *current = activity;
        Some(self.presence_changed())
    }

    /// Records the discussion this person types in with a fresh lease; the new presence version
    /// when the discussion changed.
    pub(super) fn set_typing(&self, discussion: Option<WireUuid>) -> Option<u64> {
        let mut current = recover_lock(&self.typing);
        let changed = current.map(|typing| typing.discussion) != discussion;
        let now = Instant::now();
        *current = discussion.map(|discussion| TypingLease::renew(discussion, now));
        changed.then(|| self.presence_changed())
    }

    /// Records this person's code context; the new presence version when it changed.
    pub(super) fn set_repository(&self, repository: Option<RepositoryState>) -> Option<u64> {
        let mut current = recover_lock(&self.repository);
        let changed = *current != repository;
        *current = repository;
        changed.then(|| self.presence_changed())
    }

    pub(super) fn repository(&self) -> Option<RepositoryState> {
        recover_lock(&self.repository).clone()
    }

    /// The code contexts the commit distances compare: the host's, and every present person's
    /// with this person's own as last read (not the host's echo of it).
    pub(super) fn compared_repositories(
        &self,
    ) -> (Option<RepositoryState>, Vec<Option<RepositoryState>>) {
        let own = self.identities.own_member;
        let presence = self.presence();
        let host = presence
            .iter()
            .find(|entry| entry.member.is_none())
            .and_then(|entry| entry.repository.clone());
        let mut people: Vec<Option<RepositoryState>> = presence
            .into_iter()
            .filter(|entry| entry.member.is_some() && entry.member != Some(own))
            .map(|entry| entry.repository)
            .collect();
        people.push(self.repository());
        (host, people)
    }

    /// Records this person's open file; the new presence version when it changed.
    pub(super) fn set_file(&self, file: Option<String>) -> Option<u64> {
        let mut current = recover_lock(&self.file);
        let changed = *current != file;
        *current = file;
        changed.then(|| self.presence_changed())
    }

    /// Records the key pins of members whose admission was applied; the new presence version
    /// when one of them is present already (its entry could not be named before).
    pub(super) fn remember_members(&self, admitted: Vec<(WireUuid, KeyPin)>) -> Option<u64> {
        if admitted.is_empty() {
            return None;
        }
        let presence = recover_lock(&self.presence);
        let mut members = recover_lock(&self.identities.members);
        let mut named = false;
        for (member, pin) in admitted {
            if member == self.identities.own_member {
                continue;
            }
            let present = presence.0.iter().any(|entry| entry.member == Some(member));
            named |= members.insert(member, pin) != Some(pin) && present;
        }
        named.then(|| self.presence_changed())
    }

    /// Everyone present while the link is connected, host first in the host's order; this
    /// person's entry carries their own open file and code context, not the host's echo, and is
    /// listed even before the host echoed it. A member whose admission has not been applied yet
    /// cannot be named and is left out until it is ([`Self::remember_members`]).
    pub(super) fn presence_status(&self) -> Option<PresenceStatus> {
        if *recover_lock(&self.link) != LinkState::Connected {
            return None;
        }
        let guard = recover_lock(&self.presence);
        let (presence, received) = (&guard.0, guard.1);
        let version = self.presence_version.load(Ordering::SeqCst);
        let members = recover_lock(&self.identities.members);
        let now = Instant::now();
        // A received age counts on from the state's arrival.
        let activity = |entry: &PresenceEntry| {
            entry
                .activity
                .as_ref()
                .map(|activity| ActivityRecord::received(activity, received).at(now).into())
        };
        let typing = |entry: &PresenceEntry| entry.typing.clone().map(Into::into);
        let own = || PresencePerson {
            pin: self.identities.own_pin,
            is_self: true,
            is_host: false,
            open_file: recover_lock(&self.file).clone(),
            repository: recover_lock(&self.repository).clone().map(Into::into),
            activity: recover_lock(&self.activity).map(|activity| activity.at(now).into()),
            typing: recover_lock(&self.typing)
                .and_then(|typing| typing.active(now))
                .map(Into::into),
        };
        let mut people = Vec::with_capacity(presence.len() + 1);
        let mut listed_own = false;
        for entry in presence.iter() {
            match entry.member {
                None => people.push(PresencePerson {
                    pin: self.identities.host_pin,
                    is_self: false,
                    is_host: true,
                    open_file: entry.file.clone(),
                    repository: entry.repository.clone().map(Into::into),
                    activity: activity(entry),
                    typing: typing(entry),
                }),
                Some(member) if member == self.identities.own_member => {
                    listed_own = true;
                    people.push(own());
                }
                Some(member) => {
                    if let Some(pin) = members.get(&member) {
                        people.push(PresencePerson {
                            pin: *pin,
                            is_self: false,
                            is_host: false,
                            open_file: entry.file.clone(),
                            repository: entry.repository.clone().map(Into::into),
                            activity: activity(entry),
                            typing: typing(entry),
                        });
                    }
                }
            }
        }
        if !listed_own {
            people.push(own());
        }
        Some(PresenceStatus { version, people })
    }
}

/// Whether two received entries, each with the time its state arrived, show the same presence.
fn same_entry(
    (left, left_at): (&PresenceEntry, Instant),
    (right, right_at): (&PresenceEntry, Instant),
) -> bool {
    let record = |activity: Option<&PresenceActivity>, at| {
        activity.map(|activity| ActivityRecord::received(activity, at))
    };
    let same_activity = ActivityRecord::same_turn(
        record(left.activity.as_ref(), left_at).as_ref(),
        record(right.activity.as_ref(), right_at).as_ref(),
    );
    left.member == right.member
        && left.file == right.file
        && left.repository == right.repository
        && left.typing == right.typing
        && same_activity
}

impl ReplicaRuntime {
    /// Adds a live replica and returns the one it replaces, which the caller stops.
    pub(super) fn insert(&self, session: WireUuid, live: Live) -> Option<Live> {
        recover_lock(&self.live).insert(session, live)
    }

    pub(super) fn remove(&self, session: WireUuid) -> Option<Live> {
        recover_lock(&self.live).remove(&session)
    }

    /// Removes the live replica of `session` once the binding recorded its link's end
    /// ([`LiveStatus::record_end`]), for the caller to stop; `None` while it is not ended.
    pub(super) fn remove_ended(&self, session: WireUuid) -> Option<Live> {
        let mut live = recover_lock(&self.live);
        if !live
            .get(&session)?
            .status
            .end_recorded
            .load(Ordering::SeqCst)
        {
            return None;
        }
        live.remove(&session)
    }

    /// Tells the link of `session` that its outbox grew.
    pub(crate) fn wake(&self, session: WireUuid) {
        if let Some(live) = recover_lock(&self.live).get(&session) {
            live.link.wake();
        }
    }

    /// Sets the open file of a live replica and records it; the new presence version when it
    /// changed. A replica that is not live sends nothing.
    pub(super) fn set_presence(&self, session: WireUuid, file: Option<String>) -> Option<u64> {
        let live = recover_lock(&self.live);
        let live = live.get(&session)?;
        live.link.set_presence(file.clone());
        live.status.set_file(file)
    }

    /// Sends this person's code context on the link of a live replica and records it; the new
    /// presence version when it changed. A replica that is not live sends nothing.
    pub(super) fn set_presence_repository(
        &self,
        session: WireUuid,
        repository: Option<RepositoryState>,
    ) -> Option<u64> {
        let live = recover_lock(&self.live);
        let live = live.get(&session)?;
        live.link.set_presence_repository(repository.clone());
        live.status.set_repository(repository)
    }

    /// Records `run_id`'s turn in every live replica (`None`: ended), shown only where its
    /// discussion is shared; sends the person's resulting agent activity on each link. Returns
    /// the specification and new presence version of each replica whose presence changed.
    pub(crate) fn run_activity(&self, run_id: &str, turn: Option<Turn>) -> Vec<(String, u64)> {
        recover_lock(&self.live)
            .values()
            .filter_map(|live| {
                let changed = Self::live_run_activity(live, run_id, turn)?;
                Some((live.status.specification.get()?.clone(), changed))
            })
            .collect()
    }

    /// Records `run_id`'s turn in the live replica of `session` ([`Self::run_activity`]).
    pub(super) fn session_run_activity(
        &self,
        session: WireUuid,
        run_id: &str,
        turn: Option<Turn>,
    ) -> Option<u64> {
        Self::live_run_activity(recover_lock(&self.live).get(&session)?, run_id, turn)
    }

    fn live_run_activity(live: &Live, run_id: &str, turn: Option<Turn>) -> Option<u64> {
        let shown = turn.filter(|turn| live.status.shares_discussion(turn.discussion));
        let activity = live.status.activities.update(run_id, shown);
        live.link.set_presence_activity(activity);
        live.status.set_activity(activity)
    }

    /// What the live replicas know of `run_id`'s turn in `discussion` ([`Known`]).
    pub(crate) fn known(&self, run_id: &str, discussion: WireUuid) -> Known {
        recover_lock(&self.live)
            .values()
            .map(|live| {
                if !live.status.shares_discussion(discussion) {
                    Known::Hidden
                } else if live.status.activities.records(run_id, discussion) {
                    Known::Recorded
                } else {
                    Known::Shown
                }
            })
            .max()
            .unwrap_or(Known::Hidden)
    }

    /// Sends a typing report on the link of the live replica of `specification_id` and records
    /// it, from memory: a discussion that is not shared there reports none. The new presence
    /// version when the discussion changed; a specification without a live replica sends nothing.
    pub(crate) fn set_presence_typing(
        &self,
        specification_id: &str,
        discussion: Option<WireUuid>,
    ) -> Option<u64> {
        let live = recover_lock(&self.live);
        let live = live.values().find(|live| {
            live.status.specification.get().map(String::as_str) == Some(specification_id)
        })?;
        let discussion = discussion.filter(|discussion| live.status.shares_discussion(*discussion));
        live.link.set_presence_typing(discussion);
        live.status.set_typing(discussion)
    }

    /// Whether any replica is live, so callers can skip work that only replicas need.
    pub(crate) fn any_live(&self) -> bool {
        !recover_lock(&self.live).is_empty()
    }

    /// The presence of the replica of `specification_id` while its link runs and is connected,
    /// from memory ([`crate::Workbench::presence_status`]).
    pub(crate) fn presence_status(&self, specification_id: &str) -> Option<PresenceStatus> {
        let status = recover_lock(&self.live)
            .values()
            .find(|live| {
                live.link.is_active()
                    && live.status.specification.get().map(String::as_str) == Some(specification_id)
            })
            .map(|live| Arc::clone(&live.status))?;
        status.presence_status()
    }

    /// Whether `session` has a live link that still runs.
    pub(super) fn is_running(&self, session: WireUuid) -> bool {
        recover_lock(&self.live)
            .get(&session)
            .is_some_and(|live| live.link.is_active())
    }

    /// Asks the replica's code context for a fresh read (a linked or unlinked checkout).
    pub(super) fn refresh_code(&self, session: WireUuid) {
        if let Some(live) = recover_lock(&self.live).get(&session) {
            live.code.wake();
        }
    }

    pub(super) fn status(&self, session: WireUuid) -> Option<Arc<LiveStatus>> {
        recover_lock(&self.live)
            .get(&session)
            .map(|live| Arc::clone(&live.status))
    }
}
