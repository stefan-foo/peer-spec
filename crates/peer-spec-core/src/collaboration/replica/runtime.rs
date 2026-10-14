//! In-memory replica state of one workbench: live links with their outbox followers, joins in
//! progress and the nearby browser.
//!
//! Lock rule: a map lock is held only to insert, remove or read entries, never while a link or
//! follower stops (both join threads that may themselves take a map lock to wake a link).
use super::join::JoinSlot;
use super::outbox::Follower;
use crate::collaboration::code_context::CodeWatch;
use crate::collaboration::discovery::Browser;
use crate::collaboration::guest::ReplicaLink;
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::{LinkState, PresenceEntry, RepositoryState};
use crate::execution::recover_lock;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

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
    presence: Mutex<Vec<PresenceEntry>>,
    /// This person's own code context as last read (D16).
    repository: Mutex<Option<RepositoryState>>,
}

impl LiveStatus {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(LinkState::Connecting),
            presence: Mutex::new(Vec::new()),
            repository: Mutex::new(None),
        })
    }

    pub(super) fn set_link(&self, state: LinkState) {
        *recover_lock(&self.link) = state;
    }

    pub(super) fn link(&self) -> LinkState {
        recover_lock(&self.link).clone()
    }

    /// Records the host's presence state; whether it differs from the previous one in an entry
    /// other than `own` (this person's own, which the host echoes back).
    pub(super) fn set_presence(&self, entries: Vec<PresenceEntry>, own: WireUuid) -> bool {
        let mut current = recover_lock(&self.presence);
        let others = |list: &[PresenceEntry]| {
            list.iter()
                .filter(|entry| entry.member != Some(own))
                .cloned()
                .collect::<Vec<_>>()
        };
        let changed = others(&current) != others(&entries);
        *current = entries;
        changed
    }

    pub(super) fn presence(&self) -> Vec<PresenceEntry> {
        recover_lock(&self.presence).clone()
    }

    /// Records this person's code context; whether it changed.
    pub(super) fn set_repository(&self, repository: Option<RepositoryState>) -> bool {
        let mut current = recover_lock(&self.repository);
        let changed = *current != repository;
        *current = repository;
        changed
    }

    pub(super) fn repository(&self) -> Option<RepositoryState> {
        recover_lock(&self.repository).clone()
    }
}

impl ReplicaRuntime {
    /// Adds a live replica and returns the one it replaces, which the caller stops.
    pub(super) fn insert(&self, session: WireUuid, live: Live) -> Option<Live> {
        recover_lock(&self.live).insert(session, live)
    }

    pub(super) fn remove(&self, session: WireUuid) -> Option<Live> {
        recover_lock(&self.live).remove(&session)
    }

    /// Tells the link of `session` that its outbox grew.
    pub(crate) fn wake(&self, session: WireUuid) {
        if let Some(live) = recover_lock(&self.live).get(&session) {
            live.link.wake();
        }
    }

    /// Sets the open file of a live replica; a replica that is not live sends nothing.
    pub(super) fn set_presence(&self, session: WireUuid, file: Option<String>) {
        if let Some(live) = recover_lock(&self.live).get(&session) {
            live.link.set_presence(file);
        }
    }

    /// Sends this person's code context on the link of a live replica and records it; whether
    /// it changed. A replica that is not live sends nothing.
    pub(super) fn set_presence_repository(
        &self,
        session: WireUuid,
        repository: Option<RepositoryState>,
    ) -> bool {
        match recover_lock(&self.live).get(&session) {
            Some(live) => {
                live.link.set_presence_repository(repository.clone());
                live.status.set_repository(repository)
            }
            None => false,
        }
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
