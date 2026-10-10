//! In-memory replica state of one workbench: live links with their outbox followers, joins in
//! progress and the nearby browser.
//!
//! Lock rule: a map lock is held only to insert, remove or read entries, never while a link or
//! follower stops (both join threads that may themselves take a map lock to wake a link).
use super::join::JoinSlot;
use super::outbox::Follower;
use crate::collaboration::discovery::Browser;
use crate::collaboration::guest::ReplicaLink;
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::{LinkState, PresenceEntry};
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
}

impl Live {
    /// Stops the follower, then the link; unanswered commands stay in the outbox.
    pub(super) fn stop(self) {
        self.follower.stop();
        self.link.stop();
    }
}

/// What the link last reported: written by the sink on the link's threads, read by status.
pub(crate) struct LiveStatus {
    link: Mutex<LinkState>,
    presence: Mutex<Vec<PresenceEntry>>,
}

impl LiveStatus {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(LinkState::Connecting),
            presence: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn set_link(&self, state: LinkState) {
        *recover_lock(&self.link) = state;
    }

    pub(super) fn link(&self) -> LinkState {
        recover_lock(&self.link).clone()
    }

    pub(super) fn set_presence(&self, entries: Vec<PresenceEntry>) {
        *recover_lock(&self.presence) = entries;
    }

    pub(super) fn presence(&self) -> Vec<PresenceEntry> {
        recover_lock(&self.presence).clone()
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

    pub(super) fn status(&self, session: WireUuid) -> Option<Arc<LiveStatus>> {
        recover_lock(&self.live)
            .get(&session)
            .map(|live| Arc::clone(&live.status))
    }
}
