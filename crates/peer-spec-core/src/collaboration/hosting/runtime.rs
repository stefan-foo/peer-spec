//! The per-share runtime thread: a registered collaboration component (never an execution lane)
//! that drains the hosted session's notices and follows the core change feed.
//!
//! Each tick (at most [`TICK`]) it records members who joined, declines requests that arrived
//! without an invitation while only people with access may join, discloses the host's own
//! discussion and file changes when the feed reports one (a discussion change, a document,
//! catalog or recovery change of the specification, or a Resync), asks for a fresh read of the
//! host's code context on such a change, and publishes `ShareChanged` when the session's people
//! or requests changed. Presence is not its concern: the session announces it through
//! [`crate::collaboration::share::SessionAuthority::presence_changed`]. An idle tick reads
//! nothing from SQLite: decisions on peers' agent edits are looked up only after the review
//! decision path signalled one ([`super::Shares::proposal_decided`]).
//! After a discussion change it also starts the host's agent for the requests of people who may
//! talk to it without asking (SPEC-018 REQ-115.3).
//! Disabling collaboration or Stop sharing stops the component, which joins the thread.
use super::{ActiveShare, GeneralAccess};
use crate::collaboration::host::{Arrival, HostError, HostEvent};
use crate::collaboration::lifecycle::{
    CollaborationComponent, CollaborationFailure, CollaborationRegistration,
};
use crate::{ChangeKind, CoreState, Workbench};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Longest wait of one tick, and so the latency of noticing a change or a stop.
const TICK: Duration = Duration::from_millis(100);

/// Ownership of one share's runtime thread.
struct ShareRuntime {
    stopping: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl CollaborationComponent for ShareRuntime {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        self.stopping.store(true, Ordering::SeqCst);
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match thread.map(JoinHandle::join) {
            Some(Err(_)) => Err(CollaborationFailure::ComponentShutdown),
            _ => Ok(()),
        }
    }
}

/// Registers the runtime component and starts its thread for `share`.
pub(super) fn start(
    workbench: &Workbench,
    share: &Arc<ActiveShare>,
) -> Result<Arc<CollaborationRegistration>, HostError> {
    let stopping = Arc::new(AtomicBool::new(false));
    let runtime = Arc::new(ShareRuntime {
        stopping: Arc::clone(&stopping),
        thread: Mutex::new(None),
    });
    let core = Arc::downgrade(&workbench.core);
    let weak_share = Arc::downgrade(share);
    let handle = workbench.thread_handle();
    workbench.start_collaboration_component(runtime.clone(), move |registration| {
        let cursor = workbench.core.changes().latest_sequence();
        let thread = thread::Builder::new()
            .name("peerspec-lan-share".into())
            .spawn(move || run(&handle, core, weak_share, stopping, cursor))
            .map_err(HostError::Thread)?;
        *runtime
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(thread);
        Ok(registration)
    })
}

fn run(
    workbench: &Workbench,
    core: Weak<CoreState>,
    share: Weak<ActiveShare>,
    stopping: Arc<AtomicBool>,
    mut cursor: u64,
) {
    while !stopping.load(Ordering::SeqCst) {
        let (Some(core), Some(share)) = (core.upgrade(), share.upgrade()) else {
            return;
        };
        let started = Instant::now();
        // The host enforces every typing lease (REQ-119.3).
        share.host.expire_typing();
        let mut changed = false;
        let mut next = share.host.wait_event(TICK);
        while let Some(event) = next {
            changed = true;
            handle(&core, &share, event);
            next = share.host.wait_event(Duration::ZERO);
        }
        let notices = core.changes().notices_after(cursor);
        if let Some(last) = notices.last() {
            cursor = last.sequence;
        }
        let specification_id = &share.authority.scope.specification_id;
        let mut discussions = false;
        let mut files = false;
        for notice in &notices {
            match &notice.kind {
                ChangeKind::ConversationChanged { .. } => discussions = true,
                ChangeKind::DocumentChanged {
                    specification_id: changed,
                    ..
                }
                | ChangeKind::RecoveryChanged {
                    specification_id: changed,
                } if changed == specification_id => files = true,
                ChangeKind::CatalogChanged { .. } => files = true,
                ChangeKind::Resync => {
                    discussions = true;
                    files = true;
                }
                _ => {}
            }
        }
        // A file or catalog change may change the host's code context too (D16).
        if files {
            share.refresh_code();
        }
        // A decision on an Editor's agent edit is announced even when no notice named it (a
        // rejection changes no file); an unreadable store is retried like a failed disclosure.
        let decided = share.take_decided();
        if !files && decided && share.awaits_decision(&core).unwrap_or(true) {
            files = true;
        }
        // A failed disclosure is retried with the next change, and one that may carry a decision
        // with the next tick; the session keeps its view.
        if (discussions || files) && share.disclose(&core, files).is_err() {
            changed = true;
            if decided {
                share.proposal_decided();
            }
        }
        if discussions {
            workbench.answer_agent_requests_without_asking(specification_id);
        }
        if changed {
            core.changes().publish(ChangeKind::ShareChanged {
                specification_id: specification_id.clone(),
            });
        }
        drop((core, share));
        // An ended session answers at once; keep the tick's pace.
        if let Some(rest) = TICK.checked_sub(started.elapsed()) {
            thread::sleep(rest);
        }
    }
}

fn handle(core: &CoreState, share: &ActiveShare, event: HostEvent) {
    match event {
        HostEvent::Joined {
            member,
            label,
            pin,
            role,
        }
        | HostEvent::Admitted {
            member,
            label,
            pin,
            role,
        } => {
            // Recorded again with the member's first command if this fails.
            let _recorded = share.record_member(core, member, &pin, &label, role);
        }
        // Only people with access or an invitation may ask to join.
        HostEvent::RequestPending { request }
            if share.general_access() == GeneralAccess::PeopleWithAccess
                && share.host.pending().iter().any(|pending| {
                    pending.id == request && pending.arrival == Arrival::Discovery
                }) =>
        {
            let _declined = share.host.decline(request);
        }
        _ => {}
    }
}
