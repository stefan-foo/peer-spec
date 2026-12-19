//! Host and guest over real `127.0.0.1` sockets with std threads: Secured and Open joins, known
//! people, refusals, the pending bound, invitations, the data listener's key gate, connection
//! groups, revocation, Stop sharing and deadlines against silent or slow peers.
use super::*;
use crate::collaboration::guest::{
    self, GuestConnection, JoinError, JoinRequest, JoinTarget, JoinTimings, JoinedSession,
};
use crate::collaboration::invitation::INVITATION_LIFETIME;
use crate::collaboration::lifecycle::CollaborationConnectionScope;
use crate::collaboration::pairing::NonceCommitment;
use crate::collaboration::protocol::frame::Frame;
use crate::collaboration::protocol::hello::{Hello, PROTOCOL_MINOR};
use crate::collaboration::protocol::presence::TYPING_LEASE;
use crate::collaboration::share::{PresenceActivity, PresenceTyping};
use crate::collaboration::test_fixture::{FakeAuthority, Installation};
use crate::collaboration::tls::HostKeyExpectation;
use crate::collaboration::trust::KnownHosts;
use std::io::{Read, Write};

/// Upper bound for anything the tests wait for; real waits are milliseconds.
const WAIT: Duration = Duration::from_secs(10);

fn new_uuid() -> WireUuid {
    WireUuid(uuid::Uuid::new_v4())
}

fn name(text: &str) -> DisplayName {
    DisplayName::new(text).unwrap()
}

struct Host {
    session: HostSession,
    pin: KeyPin,
    known_people: Arc<Mutex<KnownPeople>>,
    authority: Arc<FakeAuthority>,
    installation: Arc<Installation>,
}

fn start_host(
    identity: &DeviceIdentity,
    known_people: Arc<Mutex<KnownPeople>>,
    mode: JoinMode,
    timings: HostTimings,
) -> Host {
    let installation = Arc::new(Installation::new());
    let authority = Arc::new(FakeAuthority::new());
    let config = HostConfig {
        session: authority.session,
        epoch: authority.epoch,
        mode,
        host_name: name("Alice"),
        interfaces: vec![IpAddr::from([127, 0, 0, 1])],
        enrollment_port: 0,
        data_port: 0,
        timings,
    };
    let session = HostSession::start(
        &installation,
        identity,
        Arc::clone(&known_people),
        authority.clone(),
        config,
    )
    .unwrap();
    authority.set_notifier(session.commit_notifier());
    Host {
        session,
        pin: identity.pin(),
        known_people,
        authority,
        installation,
    }
}

fn host(mode: JoinMode) -> Host {
    host_with(mode, HostTimings::default())
}

fn host_with(mode: JoinMode, timings: HostTimings) -> Host {
    start_host(
        &DeviceIdentity::ephemeral(),
        Arc::new(Mutex::new(KnownPeople::new())),
        mode,
        timings,
    )
}

#[test]
fn disabling_the_host_stops_listeners_workers_admissions_and_old_groups() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Viewer);
    let address = host.session.enrollment_addresses()[0];
    assert_eq!(
        host.installation
            .set_collaboration_enabled(false)
            .unwrap()
            .phase,
        super::super::lifecycle::CollaborationPhase::Disabled
    );
    assert_eq!(host.session.open_connections(), 0);
    assert_eq!(
        host.session.membership(&guest.pin()),
        Err(MembershipRefusal::SessionEnded)
    );
    assert!(host.session.pending().is_empty());
    assert!(matches!(
        host.session.invite(wall_clock_ms()),
        Err(HostError::Ended)
    ));
    assert_closed(&mut joined.group.control, Duration::from_secs(1));
    assert!(TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err());
    host.installation.set_collaboration_enabled(true).unwrap();
    assert!(TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err());
    assert_eq!(
        host.session.membership(&guest.pin()),
        Err(MembershipRefusal::SessionEnded)
    );
}

#[test]
fn disabling_a_guest_cancels_pending_join_and_fences_connected_buffered_work() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let pending = guest.join("Bob", discovered(&host.session, None));
    wait_until(|| host.session.pending().first().cloned());
    guest.installation.set_collaboration_enabled(false).unwrap();
    assert!(pending.join().unwrap().0.is_err());
    wait_until(|| host.session.pending().is_empty().then_some(()));
    guest.installation.set_collaboration_enabled(true).unwrap();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Viewer);
    guest.installation.set_collaboration_enabled(false).unwrap();
    assert!(matches!(
        joined
            .group
            .control
            .receive(Instant::now() + Duration::from_secs(1)),
        Err(TransportError::Closed)
    ));
    guest.installation.set_collaboration_enabled(true).unwrap();
    assert!(matches!(
        joined
            .group
            .control
            .send(&Heartbeat {}, Instant::now() + Duration::from_secs(1)),
        Err(TransportError::Closed)
    ));
}

struct Guest {
    identity: Arc<DeviceIdentity>,
    known_hosts: Arc<Mutex<KnownHosts>>,
    installation: Arc<Installation>,
}

impl Guest {
    fn new() -> Self {
        Self {
            installation: Arc::new(Installation::new()),
            identity: Arc::new(DeviceIdentity::ephemeral()),
            known_hosts: Arc::new(Mutex::new(KnownHosts::new())),
        }
    }

    fn pin(&self) -> KeyPin {
        self.identity.pin()
    }

    /// Joins on a new thread; the result carries every comparison code the guest showed.
    fn join(&self, label: &str, target: JoinTarget) -> JoinHandle<JoinOutcome> {
        self.join_timed(label, target, JoinTimings::default())
    }

    /// Joins on a new thread with the guest's own `timings`.
    fn join_timed(
        &self,
        label: &str,
        target: JoinTarget,
        timings: JoinTimings,
    ) -> JoinHandle<JoinOutcome> {
        let installation = Arc::clone(&self.installation);
        let identity = Arc::clone(&self.identity);
        let known_hosts = Arc::clone(&self.known_hosts);
        let label = name(label);
        thread::spawn(move || {
            let mut codes = Vec::new();
            let result = guest::join(
                &installation,
                JoinRequest {
                    identity: &identity,
                    name: &label,
                    target: &target,
                    timings,
                },
                &known_hosts,
                &mut |code| codes.push(code),
                &AtomicBool::new(false),
            );
            (result, codes)
        })
    }

    /// Joins by discovery and has the host admit the request with `role`.
    fn admitted(&self, host: &HostSession, label: &str, role: MemberRole) -> JoinedSession {
        let joining = self.join(label, discovered(host, None));
        let request = wait_until(|| {
            host.pending()
                .into_iter()
                .find(|pending| pending.pin == self.pin())
        });
        host.admit(request.id, role).unwrap();
        joining.join().unwrap().0.unwrap()
    }
}

type JoinOutcome = (Result<JoinedSession, JoinError>, Vec<ComparisonCode>);

fn discovered(host: &HostSession, mode_hint: Option<JoinMode>) -> JoinTarget {
    JoinTarget::Discovered {
        session: host.session(),
        endpoints: host.enrollment_addresses().to_vec(),
        mode_hint,
    }
}

fn wait_until<T>(mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(value) = probe() {
            return value;
        }
        assert!(Instant::now() < deadline, "condition not reached");
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_event(host: &HostSession, wanted: impl Fn(&HostEvent) -> bool) -> HostEvent {
    let deadline = Instant::now() + WAIT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let event = host.wait_event(remaining).expect("event not reached");
        if wanted(&event) {
            return event;
        }
    }
}

/// Asserts that the host closes `connection` within `bound`.
fn assert_closed(connection: &mut GuestConnection, bound: Duration) {
    let deadline = Instant::now() + bound;
    loop {
        match connection.receive(deadline) {
            // An error frame may precede the close.
            Ok(_) => {}
            Err(TransportError::TimedOut) => panic!("the connection is still open"),
            Err(_) => return,
        }
    }
}

/// Asserts that the host closes a raw socket within `bound`.
fn assert_peer_closes(socket: &mut TcpStream, bound: Duration) {
    socket.set_read_timeout(Some(bound)).unwrap();
    let mut buffer = [0; 256];
    loop {
        match socket.read(&mut buffer) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) => {
                assert!(
                    !matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ),
                    "the socket is still open"
                );
                return;
            }
        }
    }
}

fn join_error(outcome: JoinHandle<JoinOutcome>) -> JoinError {
    outcome.join().unwrap().0.unwrap_err()
}

#[test]
fn a_secured_join_shows_equal_codes_and_opens_a_group_of_three() {
    let host = host(JoinMode::Secured);
    let guest = Guest::new();
    let invitation = host.session.invite(wall_clock_ms()).unwrap();
    let joining = guest.join("Bob", JoinTarget::Invitation(invitation));

    let request = wait_until(|| {
        host.session
            .pending()
            .into_iter()
            .find(|pending| pending.guest_code_shown)
    });
    assert_eq!(
        (
            request.label.as_str(),
            request.pin,
            request.arrival,
            request.needs_code
        ),
        ("Bob", guest.pin(), Arrival::Invitation, true)
    );
    // The guest shows its code, but the host app has not: Admit stays unavailable.
    assert_eq!(
        host.session.admit(request.id, MemberRole::Editor),
        Err(AdmitError::CodeNotShown)
    );
    let code = host.session.show_code(request.id).unwrap();
    let admission = host.session.admit(request.id, MemberRole::Editor).unwrap();

    let (joined, codes) = joining.join().unwrap();
    let joined = joined.unwrap();
    assert_eq!(codes, vec![code]);
    assert_eq!(joined.admission, admission);
    assert_eq!(joined.admission.role, MemberRole::Editor);
    assert_eq!(
        (joined.host, joined.host_name.as_deref()),
        (host.pin, Some("Alice"))
    );
    for connection in [
        &joined.group.control,
        &joined.group.objects,
        &joined.group.presence,
    ] {
        assert_eq!(connection.peer(), host.pin);
        assert_eq!(connection.negotiated().minor, PROTOCOL_MINOR);
    }
    let member = wait_until(|| {
        host.session
            .members()
            .into_iter()
            .find(|member| member.connected)
    });
    assert_eq!(
        (member.member, member.pin, member.role),
        (admission.member, guest.pin(), MemberRole::Editor)
    );
    wait_event(
        &host.session,
        |event| matches!(event, HostEvent::Admitted { member, .. } if *member == admission.member),
    );
    assert_eq!(
        host.session.membership(&guest.pin()).map(|m| m.role),
        Ok(MemberRole::Editor)
    );
    assert_eq!(
        host.known_people
            .lock()
            .unwrap()
            .get(&guest.pin())
            .map(|person| person.last_role),
        Some(MemberRole::Editor)
    );
    assert_eq!(
        guest
            .known_hosts
            .lock()
            .unwrap()
            .expectation(host.session.session(), None),
        Ok(HostKeyExpectation::Pinned(host.pin))
    );
}

#[test]
fn an_open_join_needs_only_admit_and_a_weaker_mode_is_refused() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    // The listing claimed Secured; the authoritative offer says Open.
    assert!(matches!(
        join_error(guest.join("Bob", discovered(&host.session, Some(JoinMode::Secured)))),
        JoinError::ModeDowngraded {
            expected: JoinMode::Secured,
            offered: JoinMode::Open
        }
    ));

    let joining = guest.join("Bob", discovered(&host.session, Some(JoinMode::Open)));
    let request = wait_until(|| host.session.pending().pop());
    assert_eq!(
        (request.arrival, request.needs_code),
        (Arrival::Discovery, false)
    );
    assert_eq!(host.session.show_code(request.id), Err(AdmitError::NoCode));
    host.session.admit(request.id, MemberRole::Viewer).unwrap();
    let (joined, codes) = joining.join().unwrap();
    assert_eq!(joined.unwrap().admission.role, MemberRole::Viewer);
    assert!(codes.is_empty());
}

#[test]
fn a_known_person_joins_directly_only_with_access_and_with_its_current_role() {
    let identity = DeviceIdentity::ephemeral();
    let known_people = Arc::new(Mutex::new(KnownPeople::new()));
    let guest = Guest::new();
    let first = start_host(
        &identity,
        Arc::clone(&known_people),
        JoinMode::Open,
        HostTimings::default(),
    );
    guest.admitted(&first.session, "Bob", MemberRole::Editor);
    first.session.stop().unwrap();

    // A later session of the same host without access for Bob: the first-time route.
    let without_access = start_host(
        &identity,
        Arc::clone(&known_people),
        JoinMode::Open,
        HostTimings::default(),
    );
    without_access.authority.set_role(guest.pin(), None);
    let waiting = guest.join("Bob", discovered(&without_access.session, None));
    let request = wait_until(|| without_access.session.pending().pop());
    assert_eq!(request.pin, guest.pin());
    without_access.session.decline(request.id).unwrap();
    assert!(matches!(join_error(waiting), JoinError::Declined));
    without_access.session.stop().unwrap();

    // A later Secured session with access: no code, no Admit, the specification's role.
    let second = start_host(
        &identity,
        known_people,
        JoinMode::Secured,
        HostTimings::default(),
    );
    second
        .authority
        .set_role(guest.pin(), Some(MemberRole::Commenter));
    let (joined, codes) = guest
        .join(
            "Bobby",
            discovered(&second.session, Some(JoinMode::Secured)),
        )
        .join()
        .unwrap();
    let joined = joined.unwrap();
    assert!(codes.is_empty());
    assert_eq!(joined.admission.role, MemberRole::Commenter);
    let joined_event = wait_event(&second.session, |event| {
        matches!(event, HostEvent::Joined { .. })
    });
    assert_eq!(
        joined_event,
        HostEvent::Joined {
            member: joined.admission.member,
            label: "Bob".into(),
            pin: guest.pin(),
            role: MemberRole::Commenter,
        }
    );
    assert!(second.session.pending().is_empty());
}

/// The host removes a known person's access after the request read it but before the reveal: the
/// reveal reads the access again and declines, so the person never becomes a member.
#[test]
fn a_known_person_whose_access_ends_before_the_reveal_is_declined() {
    let host = host(JoinMode::Secured);
    let guest = Guest::new();
    host.known_people
        .lock()
        .unwrap()
        .remember(guest.pin(), "Bob", MemberRole::Editor, 1)
        .unwrap();
    let deadline = Instant::now() + WAIT;
    let socket = TcpStream::connect(host.session.enrollment_addresses()[0]).unwrap();
    let config = tls::guest_config(&guest.identity, HostKeyExpectation::FirstSeen).unwrap();
    let secure = transport::connect(socket, config, deadline).unwrap();
    let mut connection =
        FramedConnection::open(secure, &Hello::local(), FrameLimits::enrollment(), deadline)
            .unwrap();
    let nonce = Nonce::random().unwrap();
    connection
        .send(
            &PairRequest {
                op: new_uuid(),
                session: host.session.session(),
                name: name("Bob"),
                invitation: None,
                commitment: NonceCommitment::of(&nonce),
            },
            deadline,
        )
        .unwrap();
    let offer: PairOffer = connection.receive(deadline).unwrap().decode().unwrap();
    assert!(offer.known);

    host.authority.set_role(guest.pin(), None);
    connection.send(&PairReveal { nonce }, deadline).unwrap();
    let answer: AdmissionResult = connection.receive(deadline).unwrap().decode().unwrap();
    assert_eq!(answer.state, AdmissionState::Declined);
    assert!(host.session.members().is_empty());
    assert_eq!(
        host.session.membership(&guest.pin()),
        Err(MembershipRefusal::NotAdmitted)
    );
}

#[test]
fn a_known_name_on_another_key_is_refused_with_a_warning() {
    let host = host(JoinMode::Open);
    let known_pin = KeyPin::from([9; 32]);
    host.known_people
        .lock()
        .unwrap()
        .remember(known_pin, "Bob", MemberRole::Viewer, 1)
        .unwrap();
    let guest = Guest::new();
    assert!(matches!(
        join_error(guest.join("BOB", discovered(&host.session, None))),
        JoinError::Denied(DenyReason::NameConflict)
    ));
    assert_eq!(
        wait_event(&host.session, |event| matches!(
            event,
            HostEvent::NameConflictRefused { .. }
        )),
        HostEvent::NameConflictRefused {
            presented_label: "BOB".into(),
            presented_pin: guest.pin(),
            known_label: "Bob".into(),
            known_pin,
        }
    );
    assert!(host.session.pending().is_empty());
    assert!(host.session.members().is_empty());
}

#[test]
fn a_sixth_pending_request_is_refused() {
    let host = host(JoinMode::Open);
    let guests: Vec<_> = (0..MAX_PENDING_REQUESTS).map(|_| Guest::new()).collect();
    let joins: Vec<_> = guests
        .iter()
        .enumerate()
        .map(|(index, guest)| {
            guest.join(&format!("Guest {index}"), discovered(&host.session, None))
        })
        .collect();
    let pending = wait_until(|| {
        let pending = host.session.pending();
        (pending.len() == MAX_PENDING_REQUESTS).then_some(pending)
    });

    assert!(matches!(
        join_error(Guest::new().join("Sixth", discovered(&host.session, None))),
        JoinError::Denied(DenyReason::PendingLimit)
    ));
    for request in pending {
        host.session.decline(request.id).unwrap();
    }
    for joining in joins {
        assert!(matches!(join_error(joining), JoinError::Declined));
    }
    assert!(host.session.members().is_empty());
}

#[test]
fn expired_and_consumed_invitations_are_refused() {
    let host = host(JoinMode::Open);
    let issued_long_ago = wall_clock_ms() - INVITATION_LIFETIME.as_millis() as u64 - 1000;
    let expired = host.session.invite(issued_long_ago).unwrap();
    assert!(matches!(
        join_error(Guest::new().join("Bob", JoinTarget::Invitation(expired))),
        JoinError::Denied(DenyReason::InvitationExpired)
    ));

    let invitation = host.session.invite(wall_clock_ms()).unwrap();
    let first = Guest::new();
    let joining = first.join("Bob", JoinTarget::Invitation(invitation.clone()));
    let request = wait_until(|| host.session.pending().pop());
    assert_eq!(request.arrival, Arrival::Invitation);
    host.session.admit(request.id, MemberRole::Viewer).unwrap();
    joining.join().unwrap().0.unwrap();

    assert!(matches!(
        join_error(Guest::new().join("Carol", JoinTarget::Invitation(invitation))),
        JoinError::Denied(DenyReason::InvitationConsumed)
    ));
}

#[test]
fn an_unknown_device_cannot_reach_the_data_listener() {
    let host = host(JoinMode::Open);
    let stranger = DeviceIdentity::ephemeral();
    let admission = Admission {
        member: new_uuid(),
        role: MemberRole::Editor,
        session: host.session.session(),
        epoch: host.session.epoch(),
        membership_version: Sequence(1),
        data_port: host.session.data_addresses()[0].port(),
    };
    let refused = guest::attach(
        &CollaborationConnectionScope::new(&host.installation).unwrap(),
        &stranger,
        host.pin,
        host.session.data_addresses()[0],
        &admission,
        GroupPath::Control,
        None,
        JoinTimings::default(),
    )
    .unwrap_err();
    assert!(matches!(refused, JoinError::Transport(_)), "{refused:?}");
    wait_until(|| (host.session.open_connections() == 0).then_some(()));
}

#[test]
fn group_tokens_expire_bind_to_the_key_and_a_new_group_fences_the_old() {
    let window = Duration::from_millis(1500);
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            attach_window: window,
            ..HostTimings::default()
        },
    );
    let alice = Guest::new();
    let bob = Guest::new();
    let mut first = alice.admitted(&host.session, "Alice", MemberRole::Viewer);
    let bob_joined = bob.admitted(&host.session, "Bob", MemberRole::Viewer);
    let timings = JoinTimings::default();

    // A new control attach makes a new group and closes the old group's sockets.
    let issued = Instant::now();
    let (_control, token) = guest::attach(
        &CollaborationConnectionScope::new(&alice.installation).unwrap(),
        &alice.identity,
        host.pin,
        first.data_address,
        &first.admission,
        GroupPath::Control,
        None,
        timings,
    )
    .unwrap();
    for connection in [
        &mut first.group.control,
        &mut first.group.objects,
        &mut first.group.presence,
    ] {
        assert_closed(connection, Duration::from_secs(2));
    }

    // Bob, a member with his own key, cannot use Alice's token.
    let foreign = guest::attach(
        &CollaborationConnectionScope::new(&bob.installation).unwrap(),
        &bob.identity,
        host.pin,
        bob_joined.data_address,
        &bob_joined.admission,
        GroupPath::Objects,
        token.clone(),
        timings,
    )
    .unwrap_err();
    assert!(
        matches!(foreign, JoinError::Refused(ErrorCategory::NotAdmitted)),
        "{foreign:?}"
    );
    assert!(issued.elapsed() < window, "the test machine is too slow");

    // After the attach window the token admits nothing.
    thread::sleep(window.saturating_sub(issued.elapsed()) + Duration::from_millis(100));
    let late = guest::attach(
        &CollaborationConnectionScope::new(&alice.installation).unwrap(),
        &alice.identity,
        host.pin,
        first.data_address,
        &first.admission,
        GroupPath::Objects,
        token,
        timings,
    )
    .unwrap_err();
    assert!(
        matches!(late, JoinError::Refused(ErrorCategory::NotAdmitted)),
        "{late:?}"
    );
}

#[test]
fn revocation_closes_every_path_promptly_and_rejoining_needs_admit() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Editor);
    let member = joined.admission.member;
    wait_until(|| {
        host.session
            .members()
            .into_iter()
            .find(|summary| summary.connected)
    });

    let revoked_at = Instant::now();
    assert!(host.session.revoke(member, false));
    for connection in [
        &mut joined.group.control,
        &mut joined.group.objects,
        &mut joined.group.presence,
    ] {
        assert_closed(connection, Duration::from_secs(1));
    }
    assert!(revoked_at.elapsed() < Duration::from_secs(1));
    assert_eq!(
        host.session.membership(&guest.pin()),
        Err(MembershipRefusal::Revoked)
    );
    assert!(matches!(
        guest::attach(
            &CollaborationConnectionScope::new(&guest.installation).unwrap(),
            &guest.identity,
            host.pin,
            joined.data_address,
            &joined.admission,
            GroupPath::Control,
            None,
            JoinTimings::default(),
        ),
        Err(JoinError::Transport(_))
    ));

    // Still a known person, but revoked in this session: a fresh Admit is required.
    assert!(
        host.known_people
            .lock()
            .unwrap()
            .get(&guest.pin())
            .is_some()
    );
    let rejoining = guest.join("Bob", discovered(&host.session, None));
    let request = wait_until(|| host.session.pending().pop());
    let readmitted = host.session.admit(request.id, MemberRole::Viewer).unwrap();
    rejoining.join().unwrap().0.unwrap();

    assert!(host.session.revoke(readmitted.member, true));
    assert!(
        host.known_people
            .lock()
            .unwrap()
            .get(&guest.pin())
            .is_none()
    );
}

#[test]
fn a_departing_member_receives_no_records_or_notes_after_its_delivery_cutoff() {
    use crate::collaboration::attachment_notes::{AttachmentNote, WireAttachment};

    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Viewer);
    let member = joined.admission.member;
    let first = host.authority.commit(0);
    let terminal = host.authority.commit(0);
    drop(
        host.session
            .fence_delivery(&guest.pin(), first.seq)
            .unwrap(),
    );
    assert_eq!(
        host.session.shared.delivery_limit(member),
        DeliveryLimit::Unlimited
    );
    let fence = host
        .session
        .fence_delivery(&guest.pin(), terminal.seq)
        .unwrap();
    assert_eq!(fence.member(), member);
    fence.commit();
    let after = host.authority.commit(0);
    let digest = host.authority.add_attachment_object(vec![7; 3]);
    host.authority.set_attachment_notes(vec![AttachmentNote {
        message: new_uuid(),
        attachments: vec![WireAttachment {
            id: new_uuid(),
            name: "later.txt".into(),
            media_type: "text/plain".into(),
            bytes: 3,
            width: None,
            height: None,
            digest,
        }],
    }]);

    joined
        .group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut delivered = Vec::new();
    while let Ok(frame) = joined.group.control.receive(deadline) {
        match frame.kind {
            FrameKind::EventBatch => {
                let batch = EventBatch::decode(
                    Frame {
                        kind: frame.kind,
                        payload: &frame.payload,
                    },
                    &joined.group.control.negotiated().limits,
                )
                .unwrap();
                delivered.extend(
                    batch
                        .records()
                        .map(|bytes| EventRecord::decode(bytes).unwrap().seq),
                );
            }
            FrameKind::AgentNotes | FrameKind::AttachmentNotes | FrameKind::DesignNotes => {
                panic!("resync notes crossed the delivery cutoff")
            }
            _ => {}
        }
    }
    assert_eq!(delivered, vec![first.seq, terminal.seq]);
    assert!(!delivered.contains(&after.seq));

    assert!(host.session.revoke(member, false));
    assert_eq!(
        host.session.shared.delivery_limit(member),
        DeliveryLimit::Removed
    );
    assert_closed(&mut joined.group.control, Duration::from_secs(1));
}

#[test]
fn stop_closes_every_connection_and_joins_every_thread_promptly() {
    let host = host(JoinMode::Secured);
    let member = Guest::new();
    let invitation = host.session.invite(wall_clock_ms()).unwrap();
    let joining = member.join("Bob", JoinTarget::Invitation(invitation.clone()));
    let request = wait_until(|| {
        host.session
            .pending()
            .into_iter()
            .find(|pending| pending.guest_code_shown)
    });
    host.session.show_code(request.id).unwrap();
    host.session.admit(request.id, MemberRole::Viewer).unwrap();
    let mut joined = joining.join().unwrap().0.unwrap();
    let waiting = Guest::new().join("Carol", discovered(&host.session, None));
    wait_until(|| host.session.pending().pop());
    let enrollment = host.session.enrollment_addresses()[0];
    let mut silent = TcpStream::connect(enrollment).unwrap();
    wait_until(|| (host.session.open_connections() == 5).then_some(()));

    let stopping = Instant::now();
    host.session.stop().unwrap();
    assert!(stopping.elapsed() < Duration::from_secs(2));

    for connection in [
        &mut joined.group.control,
        &mut joined.group.objects,
        &mut joined.group.presence,
    ] {
        assert_closed(connection, Duration::from_secs(1));
    }
    let refused = join_error(waiting);
    assert!(matches!(refused, JoinError::Transport(_)), "{refused:?}");
    assert_peer_closes(&mut silent, Duration::from_secs(1));
    assert!(TcpStream::connect_timeout(&enrollment, Duration::from_millis(500)).is_err());
    // The invitation's listener is gone with the session.
    assert!(matches!(
        join_error(Guest::new().join("Dave", JoinTarget::Invitation(invitation))),
        JoinError::Unreachable(_)
    ));
}

#[test]
fn a_silent_or_slow_peer_releases_its_slot_at_the_deadline() {
    let preface = Duration::from_millis(400);
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            preface,
            ..HostTimings::default()
        },
    );
    let enrollment = host.session.enrollment_addresses()[0];
    let opened = Instant::now();
    let mut silent = TcpStream::connect(enrollment).unwrap();
    let mut slow = TcpStream::connect(enrollment).unwrap();
    let trickle = thread::spawn(move || {
        // A TLS record header, then one byte every 50 ms: never a complete ClientHello.
        let mut bytes = vec![0x16, 0x03, 0x01, 0x02, 0x00];
        bytes.extend(std::iter::repeat_n(0, 40));
        for byte in bytes {
            if slow.write_all(&[byte]).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    wait_until(|| (host.session.open_connections() == 2).then_some(()));
    wait_until(|| (host.session.open_connections() == 0).then_some(()));
    let released = opened.elapsed();
    assert!(released >= preface && released < preface + Duration::from_secs(2));
    assert_peer_closes(&mut silent, Duration::from_secs(1));
    trickle.join().unwrap();
}

#[test]
fn enrollment_connections_beyond_the_bound_are_closed_at_once() {
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            preface: Duration::from_secs(3),
            ..HostTimings::default()
        },
    );
    let enrollment = host.session.enrollment_addresses()[0];
    let held: Vec<_> = (0..MAX_ENROLLMENT_CONNECTIONS)
        .map(|_| TcpStream::connect(enrollment).unwrap())
        .collect();
    wait_until(|| (host.session.open_connections() == MAX_ENROLLMENT_CONNECTIONS).then_some(()));
    let mut extra = TcpStream::connect(enrollment).unwrap();
    assert_peer_closes(&mut extra, Duration::from_secs(1));
    assert_eq!(host.session.open_connections(), MAX_ENROLLMENT_CONNECTIONS);
    drop(held);
}

#[test]
fn a_member_joining_again_keeps_its_membership_and_gets_a_new_group() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut first = guest.admitted(&host.session, "Bob", MemberRole::Editor);
    let (again, codes) = guest
        .join("Bob", discovered(&host.session, None))
        .join()
        .unwrap();
    let again = again.unwrap();
    assert!(codes.is_empty());
    assert_eq!(again.admission.member, first.admission.member);
    assert_eq!(again.admission.role, MemberRole::Editor);
    assert_eq!(again.host_name, None);
    assert_eq!(host.session.members().len(), 1);
    assert_closed(&mut first.group.control, Duration::from_secs(2));
}

/// SCN-354: an update that follows the accepted one within the presence interval is kept as the
/// member's pending latest update and accepted when the interval allows.
#[test]
fn a_presence_update_within_the_interval_is_kept_and_the_latest_wins() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Viewer);
    let member = joined.admission.member;
    let entry = |file: &str| PresenceEntry {
        member: Some(member),
        file: Some(file.into()),
        repository: None,
        activity: None,
        typing: None,
    };
    wait_until(|| {
        host.session
            .presence()
            .iter()
            .any(|entry| entry.member == Some(member))
            .then_some(())
    });
    for file in ["a.md", "b.md"] {
        joined
            .group
            .presence
            .send(
                &PresenceUpdate {
                    file: Some(file.into()),
                    repository: None,
                    activity: None,
                    typing: None,
                },
                Instant::now() + WAIT,
            )
            .unwrap();
    }
    wait_until(|| {
        host.session
            .presence()
            .contains(&entry("b.md"))
            .then_some(())
    });
    thread::sleep(PRESENCE_INTERVAL * 2);
    assert!(host.session.presence().contains(&entry("b.md")));
}

/// Protocol §6: a member whose presence path stays silent for the presence expiry (6 s by
/// default; shortened here) leaves the presence, and its next frame brings it back.
#[test]
fn a_silent_presence_path_expires_and_its_next_frame_restores_the_entry() {
    assert_eq!(
        HostTimings::default().presence_expiry,
        Duration::from_secs(6)
    );
    let expiry = Duration::from_millis(600);
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            presence_expiry: expiry,
            ..HostTimings::default()
        },
    );
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Viewer);
    let member = joined.admission.member;
    let bob = PresenceEntry {
        member: Some(member),
        file: Some("design.md".into()),
        repository: None,
        activity: None,
        typing: None,
    };
    joined
        .group
        .presence
        .send(
            &PresenceUpdate {
                file: bob.file.clone(),
                repository: None,
                activity: None,
                typing: None,
            },
            Instant::now() + WAIT,
        )
        .unwrap();
    let sent = Instant::now();
    wait_until(|| host.session.presence().contains(&bob).then_some(()));
    let version = host.session.presence_version();
    wait_until(|| {
        (!host
            .session
            .presence()
            .iter()
            .any(|entry| entry.member == Some(member)))
        .then_some(())
    });
    assert!(sent.elapsed() >= expiry, "{:?}", sent.elapsed());
    assert!(host.session.presence_version() > version);

    joined
        .group
        .presence
        .send(&Heartbeat {}, Instant::now() + WAIT)
        .unwrap();
    wait_until(|| host.session.presence().contains(&bob).then_some(()));
}

/// SPEC-018 REQ-111.7, SCN-337: a request whose pairing lifetime passes is told so, then stays
/// listed as expired with its arrival time, refusing Admit and Decline, before it leaves.
#[test]
fn an_expired_request_is_listed_as_expired_before_it_leaves() {
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            pairing_lifetime: Duration::from_millis(1500),
            expired_shown: Duration::from_millis(1000),
            ..HostTimings::default()
        },
    );
    let guest = Guest::new();
    let before = wall_clock_ms();
    let joining = guest.join("Bob", discovered(&host.session, None));
    let request = wait_until(|| host.session.pending().pop());
    assert!(!request.expired);
    assert!((before..=wall_clock_ms()).contains(&request.arrived_at_ms));

    assert!(matches!(join_error(joining), JoinError::Expired));
    let expired = wait_until(|| {
        host.session
            .listed()
            .pop()
            .filter(|pending| pending.expired)
    });
    assert_eq!(
        (expired.id, expired.arrived_at_ms),
        (request.id, request.arrived_at_ms)
    );
    assert!(matches!(
        host.session.admit(request.id, MemberRole::Viewer),
        Err(AdmitError::NotPending)
    ));
    assert_eq!(
        host.session.decline(request.id),
        Err(AdmitError::NotPending)
    );
    assert!(host.session.pending().is_empty());
    wait_until(|| host.session.listed().is_empty().then_some(()));
}

/// REQ-111.7 with the protocol's equal lifetimes on both sides: the guest's lifetime starts a
/// moment before the host's, yet the guest waits for the host's verdict instead of closing first,
/// so the host lists the request as expired rather than withdrawn.
#[test]
fn a_request_expires_on_the_host_when_both_sides_have_the_same_lifetime() {
    let lifetime = Duration::from_millis(1500);
    let host = host_with(
        JoinMode::Open,
        HostTimings {
            pairing_lifetime: lifetime,
            expired_shown: Duration::from_millis(1000),
            ..HostTimings::default()
        },
    );
    let guest = Guest::new();
    let joining = guest.join_timed(
        "Bob",
        discovered(&host.session, None),
        JoinTimings {
            pairing_lifetime: lifetime,
            ..JoinTimings::default()
        },
    );
    let request = wait_until(|| host.session.pending().pop());

    let expired = wait_until(|| {
        host.session
            .listed()
            .pop()
            .filter(|pending| pending.expired)
    });
    assert_eq!(expired.id, request.id);
    assert!(matches!(join_error(joining), JoinError::Expired));
}

/// Reads presence states on `connection` until one satisfies `wanted`.
fn presence_state_where(
    connection: &mut GuestConnection,
    wanted: impl Fn(&PresenceState) -> bool,
) -> PresenceState {
    let deadline = Instant::now() + WAIT;
    loop {
        let frame = connection.receive(deadline).unwrap();
        if frame.kind == FrameKind::PresenceState {
            let state: PresenceState = frame.decode().unwrap();
            if wanted(&state) {
                return state;
            }
        }
    }
}

fn turn_in(discussion: WireUuid, elapsed: Duration) -> ActivityRecord {
    ActivityRecord {
        discussion,
        started_at: Instant::now() - elapsed,
        waiting_for_owner: false,
    }
}

/// SCN-352/353 on the wire: the host's agent turn and typing reach a capable member with the
/// turn's age, the member's turn reaches the host, and the member's entry with its turn leaves
/// at once when it disconnects.
#[test]
fn agent_activity_travels_both_ways_and_leaves_with_the_member() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Commenter);
    let member = joined.admission.member;
    let discussion = new_uuid();
    host.session
        .set_presence_activity(Some(turn_in(discussion, Duration::from_secs(12))));
    host.session.set_presence_typing(Some(discussion));
    let state = presence_state_where(&mut joined.group.presence, |state| {
        state.entries[0].activity.is_some() && state.entries[0].typing.is_some()
    });
    let activity = state.entries[0].activity.clone().unwrap();
    assert_eq!(activity.discussion, discussion);
    assert!(
        (12_000..20_000).contains(&activity.elapsed_ms),
        "{activity:?}"
    );
    assert!(!activity.waiting_for_owner);

    joined
        .group
        .presence
        .send(
            &PresenceUpdate {
                file: None,
                repository: None,
                activity: Some(PresenceActivity {
                    discussion,
                    elapsed_ms: 3_000,
                    waiting_for_owner: true,
                }),
                typing: None,
            },
            Instant::now() + WAIT,
        )
        .unwrap();
    let relayed = wait_until(|| {
        host.session
            .presence()
            .into_iter()
            .find(|entry| entry.member == Some(member))
            .and_then(|entry| entry.activity)
    });
    assert_eq!(relayed.discussion, discussion);
    assert!(relayed.waiting_for_owner);
    assert!(relayed.elapsed_ms >= 3_000);

    drop(joined);
    wait_until(|| {
        (!host
            .session
            .presence()
            .iter()
            .any(|entry| entry.member == Some(member)))
        .then_some(())
    });
}

/// SCN-358: a member whose build lacks `presence-activity` still gets presence, without activity
/// or typing, and nothing fails.
#[test]
fn a_member_without_the_capability_gets_presence_without_activity() {
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let joined = guest.admitted(&host.session, "Bob", MemberRole::Commenter);
    let older = Hello {
        optional: vec![
            crate::collaboration::protocol::hello::Capability::new(
                crate::collaboration::protocol::hello::PRESENCE,
            )
            .unwrap(),
        ],
        ..Hello::local()
    };
    let mut group = guest::open_group_with_hello(
        &CollaborationConnectionScope::new(&guest.installation).unwrap(),
        &joined,
        &guest.identity,
        &older,
    )
    .unwrap();
    assert!(!group.presence.negotiated().has(PRESENCE_ACTIVITY));
    let discussion = new_uuid();
    host.session
        .set_presence_activity(Some(turn_in(discussion, Duration::ZERO)));
    host.session.set_presence_typing(Some(discussion));
    host.session.set_presence(Some("design.md".into()));
    let state = presence_state_where(&mut group.presence, |state| {
        state.entries[0].file.as_deref() == Some("design.md")
    });
    assert_eq!(state.entries[0].activity, None);
    assert_eq!(state.entries[0].typing, None);
    // The host still shows its own activity locally.
    assert!(host.session.presence()[0].activity.is_some());
}

/// SCN-357: refreshes inside the lease change nothing; the host clears typing 5 s after the last
/// refresh.
#[test]
fn the_host_clears_a_typing_lease_five_seconds_after_the_last_refresh() {
    assert_eq!(TYPING_LEASE, Duration::from_secs(5));
    let host = host(JoinMode::Open);
    let guest = Guest::new();
    let mut joined = guest.admitted(&host.session, "Bob", MemberRole::Commenter);
    let member = joined.admission.member;
    let discussion = new_uuid();
    let typing = |connection: &mut GuestConnection| {
        connection
            .send(
                &PresenceUpdate {
                    file: None,
                    repository: None,
                    activity: None,
                    typing: Some(PresenceTyping { discussion }),
                },
                Instant::now() + WAIT,
            )
            .unwrap();
    };
    let typing_entry = || {
        host.session
            .presence()
            .into_iter()
            .find(|entry| entry.member == Some(member))
            .and_then(|entry| entry.typing)
    };
    typing(&mut joined.group.presence);
    wait_until(typing_entry);
    let version = host.session.presence_version();
    thread::sleep(Duration::from_secs(3));
    typing(&mut joined.group.presence);
    let refreshed = Instant::now();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(host.session.presence_version(), version);
    wait_until(|| {
        host.session.expire_typing();
        typing_entry().is_none().then_some(())
    });
    // Before the 6 s presence expiry would remove the whole entry.
    let after = refreshed.elapsed();
    assert!(
        (Duration::from_millis(4_700)..Duration::from_millis(5_800)).contains(&after),
        "{after:?}"
    );
    assert!(host.session.presence_version() > version);
}

/// What `group` receives on its control path for `window`, as frame kinds.
fn control_kinds(group: &mut guest::ConnectionGroup, window: Duration) -> Vec<FrameKind> {
    let end = Instant::now() + window;
    let mut kinds = Vec::new();
    while let Ok(frame) = group.control.receive(end) {
        kinds.push(frame.kind);
    }
    kinds
}

/// The host's answer to a request for `digest` on the object path: its size, or `None` when it
/// reported the object unavailable.
fn object_size(group: &mut guest::ConnectionGroup, digest: Sha256Digest) -> Option<u64> {
    group
        .objects
        .send(
            &ObjectRequest {
                digests: vec![digest],
            },
            Instant::now() + WAIT,
        )
        .unwrap();
    let frame = group.objects.receive(Instant::now() + WAIT).unwrap();
    let reply: ObjectReply = frame.decode().unwrap();
    assert_eq!(reply.object, digest);
    if let Some(size) = reply.size {
        // Drain the chunks so the connection stays usable.
        let mut received = 0;
        while received < size {
            let chunk = group.objects.receive(Instant::now() + WAIT).unwrap();
            received += ObjectChunk::decode(Frame {
                kind: chunk.kind,
                payload: &chunk.payload,
            })
            .unwrap()
            .data
            .len() as u64;
        }
    }
    reply.size
}

/// A member whose build lacks `attachments` gets message text only: no attachment notes and no
/// attachment object, while a current member gets both (the large one up to its own bound).
#[test]
fn attachments_reach_only_members_that_negotiated_them() {
    use crate::collaboration::protocol::hello::Capability;
    use crate::collaboration::protocol::replication::MAX_ATTACHMENT_OBJECT_BYTES;
    let host = host(JoinMode::Open);
    let large = host
        .authority
        .add_attachment_object(vec![7; 17 * 1024 * 1024]);
    let small = host.authority.add_attachment_object(vec![8; 1000]);
    host.authority.set_attachment_notes(vec![
        crate::collaboration::attachment_notes::AttachmentNote {
            message: new_uuid(),
            attachments: vec![crate::collaboration::attachment_notes::WireAttachment {
                id: new_uuid(),
                name: "notes.txt".into(),
                media_type: "text/plain".into(),
                bytes: 1000,
                width: None,
                height: None,
                digest: small,
            }],
        },
    ]);
    let older_guest = Guest::new();
    let older_joined = older_guest.admitted(&host.session, "Old", MemberRole::Commenter);
    let older = Hello {
        optional: ["presence", "presence-activity", "agent-requests"]
            .map(|name| Capability::new(name).unwrap())
            .to_vec(),
        ..Hello::local()
    };
    let mut old_group = guest::open_group_with_hello(
        &CollaborationConnectionScope::new(&older_guest.installation).unwrap(),
        &older_joined,
        &older_guest.identity,
        &older,
    )
    .unwrap();
    assert!(!old_group.control.negotiated().has(ATTACHMENTS));
    old_group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    host.authority.commit(0);
    let kinds = control_kinds(&mut old_group, Duration::from_millis(700));
    assert!(kinds.contains(&FrameKind::EventBatch));
    assert!(!kinds.contains(&FrameKind::AttachmentNotes), "{kinds:?}");
    assert_eq!(object_size(&mut old_group, small), None);
    assert_eq!(object_size(&mut old_group, large), None);

    let guest = Guest::new();
    let joined = guest.admitted(&host.session, "New", MemberRole::Commenter);
    let mut group = guest::open_group_with_hello(
        &CollaborationConnectionScope::new(&guest.installation).unwrap(),
        &joined,
        &guest.identity,
        &Hello::local(),
    )
    .unwrap();
    assert!(group.control.negotiated().has(ATTACHMENTS));
    group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    let kinds = control_kinds(&mut group, Duration::from_millis(700));
    assert!(kinds.contains(&FrameKind::AttachmentNotes), "{kinds:?}");
    assert_eq!(object_size(&mut group, small), Some(1000));
    let size = object_size(&mut group, large).unwrap();
    assert!(size > MAX_OBJECT_BYTES && size <= MAX_ATTACHMENT_OBJECT_BYTES);
}

/// Uploads `bytes` as `digest` on `group`'s object path and returns the host's answer.
fn upload(group: &mut guest::ConnectionGroup, digest: Sha256Digest, bytes: &[u8]) -> UploadOutcome {
    let limits = FrameLimits::negotiated(ConnectionPath::Objects, group.objects.negotiated());
    group
        .objects
        .send(
            &ObjectUpload {
                object: digest,
                size: bytes.len() as u64,
            },
            Instant::now() + WAIT,
        )
        .unwrap();
    for (index, data) in bytes.chunks(CHUNK_SIZE).enumerate() {
        let mut out = Vec::new();
        ObjectChunk {
            object: digest,
            index: index as u32,
            data,
        }
        .encode(&limits, &mut out)
        .unwrap();
        group
            .objects
            .send_encoded(&out, Instant::now() + WAIT)
            .unwrap();
    }
    let frame = group.objects.receive(Instant::now() + WAIT).unwrap();
    let reply: UploadReply = frame.decode().unwrap();
    assert_eq!(reply.object, digest);
    reply.outcome
}

/// A member whose build lacks `design` gets no design notes (it sees the plain message with its
/// attachments) and cannot upload; a current member gets the notes after the attachment notes
/// and uploads a picture over several chunks, which the authority keeps, while bytes that do not
/// match their digest and a Viewer's upload are refused.
#[test]
fn design_reaches_only_members_that_negotiated_it() {
    use crate::collaboration::protocol::hello::Capability;
    use crate::collaboration::test_fixture::{design_note, sha256};
    let host = host(JoinMode::Open);
    host.authority
        .set_design_notes(vec![design_note(new_uuid(), new_uuid())]);
    host.authority.set_attachment_notes(vec![AttachmentNote {
        message: new_uuid(),
        attachments: vec![crate::collaboration::attachment_notes::WireAttachment {
            id: new_uuid(),
            name: "screen-1.png".into(),
            media_type: "image/png".into(),
            bytes: 10,
            width: Some(2),
            height: Some(2),
            digest: Sha256Digest([4; 32]),
        }],
    }]);
    let older_guest = Guest::new();
    let older_joined = older_guest.admitted(&host.session, "Old", MemberRole::Commenter);
    let older = Hello {
        optional: [
            "presence",
            "presence-activity",
            "agent-requests",
            "attachments",
        ]
        .map(|name| Capability::new(name).unwrap())
        .to_vec(),
        ..Hello::local()
    };
    let mut old_group = guest::open_group_with_hello(
        &CollaborationConnectionScope::new(&older_guest.installation).unwrap(),
        &older_joined,
        &older_guest.identity,
        &older,
    )
    .unwrap();
    assert!(!old_group.control.negotiated().has(DESIGN));
    old_group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    host.authority.commit(0);
    let kinds = control_kinds(&mut old_group, Duration::from_millis(700));
    assert!(kinds.contains(&FrameKind::AttachmentNotes), "{kinds:?}");
    assert!(!kinds.contains(&FrameKind::DesignNotes), "{kinds:?}");
    // An upload is not part of its object path: the host ends that path.
    old_group
        .objects
        .send(
            &ObjectUpload {
                object: Sha256Digest([1; 32]),
                size: 1,
            },
            Instant::now() + WAIT,
        )
        .unwrap();
    assert!(
        old_group
            .objects
            .receive(Instant::now() + WAIT)
            .is_ok_and(|frame| frame.kind == FrameKind::Error)
    );
    assert!(host.authority.uploads().is_empty());

    let guest = Guest::new();
    let joined = guest.admitted(&host.session, "New", MemberRole::Commenter);
    let mut group = guest::open_group_with_hello(
        &CollaborationConnectionScope::new(&guest.installation).unwrap(),
        &joined,
        &guest.identity,
        &Hello::local(),
    )
    .unwrap();
    assert!(group.control.negotiated().has(DESIGN));
    group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    let kinds = control_kinds(&mut group, Duration::from_millis(700));
    let attachments = kinds
        .iter()
        .position(|kind| *kind == FrameKind::AttachmentNotes)
        .expect("attachment notes on resume");
    let designs = kinds
        .iter()
        .position(|kind| *kind == FrameKind::DesignNotes)
        .expect("design notes on resume");
    assert!(attachments < designs, "{kinds:?}");
    let picture: Vec<u8> = (0..CHUNK_SIZE * 2 + 10).map(|index| index as u8).collect();
    let digest = sha256(&picture);
    assert_eq!(upload(&mut group, digest, &picture), UploadOutcome::Kept);
    let member = host.authority.uploads()[0].0;
    assert_eq!(
        host.authority.uploads(),
        vec![(member, digest, picture.clone())]
    );
    assert_eq!(
        upload(&mut group, Sha256Digest([9; 32]), &picture),
        UploadOutcome::Refused
    );

    host.authority
        .set_role(guest.pin(), Some(MemberRole::Viewer));
    let other: Vec<u8> = vec![3; 100];
    assert_eq!(
        upload(&mut group, sha256(&other), &other),
        UploadOutcome::Refused
    );
    assert_eq!(host.authority.uploads().len(), 1);
}
