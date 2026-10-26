//! The replica link against a real host over `127.0.0.1` with std threads, a fake session
//! authority and fake replica sinks: commands and receipts, catch-up then live delivery,
//! resume without duplicates, history mismatch, object transfer, presence, five people with a
//! stalled guest, and removed access.
use super::*;
use crate::collaboration::attachment_notes::{
    AttachmentNote, AttachmentNotes, MAX_ATTACHMENT_NOTES, WireAttachment,
};
use crate::collaboration::host::{HostConfig, HostSession, HostTimings};
use crate::collaboration::protocol::ControlMessage;
use crate::collaboration::protocol::command::{CommandEnvelope, CommandKind, ReceiptState};
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::scalar::Sequence;
use crate::collaboration::share::{
    ActivityRecord, AgentNote, AgentOutcome, MAX_AGENT_NOTES, PresenceEntry, WireAddressed,
    WireAgentAction, WireOutcome,
};
use crate::collaboration::test_fixture::{FakeAuthority, FakeSink, Installation, record_digest};
use crate::collaboration::trust::{KnownPeople, MemberRole};
use std::net::IpAddr;

/// Upper bound for anything the tests wait for; real waits are milliseconds.
const WAIT: Duration = Duration::from_secs(10);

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

struct Host {
    session: HostSession,
    authority: Arc<FakeAuthority>,
    _installation: Installation,
}

fn host() -> Host {
    let installation = Installation::new();
    let authority = Arc::new(FakeAuthority::new());
    let session = HostSession::start(
        &installation,
        &DeviceIdentity::ephemeral(),
        Arc::new(Mutex::new(KnownPeople::new())),
        authority.clone(),
        HostConfig {
            session: authority.session,
            epoch: authority.epoch,
            mode: JoinMode::Open,
            host_name: DisplayName::new("Alice").unwrap(),
            interfaces: vec![IpAddr::from([127, 0, 0, 1])],
            enrollment_port: 0,
            data_port: 0,
            timings: HostTimings::default(),
        },
    )
    .unwrap();
    authority.set_notifier(session.commit_notifier());
    Host {
        session,
        authority,
        _installation: installation,
    }
}

/// A guest device with its own installation.
struct Guest {
    installation: Installation,
    identity: DeviceIdentity,
    known_hosts: Mutex<KnownHosts>,
}

impl Guest {
    fn new() -> Self {
        Self {
            installation: Installation::new(),
            identity: DeviceIdentity::ephemeral(),
            known_hosts: Mutex::new(KnownHosts::new()),
        }
    }

    /// Joins by discovery and has the host admit the request with `role`.
    fn admitted(&self, host: &Host, label: &str, role: MemberRole) -> JoinedSession {
        let name = DisplayName::new(label).unwrap();
        let target = JoinTarget::Discovered {
            session: host.session.session(),
            endpoints: host.session.enrollment_addresses().to_vec(),
            mode_hint: None,
        };
        let pin = self.identity.pin();
        thread::scope(|scope| {
            let joining = scope.spawn(|| {
                join(
                    &self.installation,
                    JoinRequest {
                        identity: &self.identity,
                        name: &name,
                        target: &target,
                        timings: JoinTimings::default(),
                    },
                    &self.known_hosts,
                    &mut |_| {},
                    &AtomicBool::new(false),
                )
            });
            let request = wait_until(|| {
                host.session
                    .pending()
                    .into_iter()
                    .find(|pending| pending.pin == pin)
            });
            host.session.admit(request.id, role).unwrap();
            joining.join().unwrap().unwrap()
        })
    }

    /// Joins, closes the join's own group and returns the stored target.
    fn target(&self, host: &Host, label: &str, role: MemberRole) -> LinkTarget {
        let joined = self.admitted(host, label, role);
        let target = joined.link_target();
        drop(joined);
        wait_until(|| {
            host.session
                .members()
                .iter()
                .all(|member| !member.connected || member.member != target.member)
                .then_some(())
        });
        target
    }

    fn link(&self, target: &LinkTarget, sink: &Arc<FakeSink>) -> ReplicaLink {
        ReplicaLink::start(
            &self.installation,
            &self.identity,
            target.clone(),
            &self.known_hosts,
            sink.clone(),
        )
        .unwrap()
    }
}

fn command(target: &LinkTarget) -> CommandEnvelope {
    CommandEnvelope {
        v: ProtocolVersion,
        session: target.session,
        epoch: target.epoch,
        op: WireUuid(uuid::Uuid::new_v4()),
        kind: CommandKind::PostMessage,
        membership_version: Sequence(1),
        expected_version: None,
        expected_digest: None,
        input: serde_json::Map::new(),
    }
}

fn applied_count(sink: &FakeSink, count: usize) -> Option<()> {
    (sink.applied().len() == count).then_some(())
}

#[test]
fn a_command_returns_its_receipt_after_its_record() {
    let host = host();
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    assert_eq!(target.role, "commenter");
    assert_eq!(target.host_name, "Alice");
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    wait_until(|| sink.states().contains(&LinkState::Connected).then_some(()));

    let submitted = command(&target);
    sink.submit(submitted.clone());
    link.wake();
    let receipt = wait_until(|| sink.receipts().pop());
    assert_eq!(
        (receipt.op, receipt.state, receipt.through_seq),
        (submitted.op, ReceiptState::Committed, Some(Sequence(0)))
    );
    // The record the command produced arrived before its receipt.
    let applied = sink.applied();
    assert_eq!(applied.len(), 1);
    assert_eq!(
        applied[0].actor,
        crate::collaboration::protocol::events::Actor::Member(target.member)
    );
    assert_eq!(
        host.authority
            .executed
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    link.stop();
}

#[test]
fn catch_up_from_genesis_continues_live_and_resumes_without_duplicates() {
    let host = host();
    for _ in 0..300 {
        host.authority.commit(64);
    }
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    wait_until(|| applied_count(&sink, 300));

    // Live delivery after a commit notification.
    host.authority.commit(0);
    wait_until(|| applied_count(&sink, 301));

    // Another control attach with the guest's key replaces the link's group: the link
    // reconnects by itself and resumes after its last record.
    let scope = CollaborationConnectionScope::new(&guest.installation).unwrap();
    let admission = Admission {
        member: target.member,
        role: MemberRole::Viewer,
        session: target.session,
        epoch: target.epoch,
        membership_version: Sequence(0),
        data_port: target.data_address.port(),
    };
    let host_pin = KeyPin::parse(&target.host_pin).unwrap();
    let intruding = attach(
        &scope,
        &guest.identity,
        host_pin,
        target.data_address,
        &admission,
        GroupPath::Control,
        None,
        JoinTimings::default(),
    )
    .unwrap();
    wait_until(|| {
        sink.states()
            .iter()
            .any(|state| matches!(state, LinkState::Reconnecting { .. }))
            .then_some(())
    });
    drop(intruding);
    host.authority.commit(0);
    host.authority.commit(0);
    wait_until(|| applied_count(&sink, 303));
    assert!(
        sink.applied()
            .iter()
            .enumerate()
            .all(|(index, record)| record.seq == Sequence(index as u64))
    );
    link.stop();

    // A new link (as after an app restart) from the stored target alone.
    host.authority.commit(0);
    let restarted = guest.link(&target, &sink);
    wait_until(|| applied_count(&sink, 304));
    restarted.stop();
}

#[test]
fn a_current_checkpoint_is_confirmed_without_any_new_events() {
    let host = host();
    host.authority.commit(0);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let checkpoint = host.authority.records()[0].clone();
    let sink = Arc::new(FakeSink::at(checkpoint.seq, record_digest(&checkpoint)));

    let link = guest.link(&target, &sink);

    wait_until(|| (sink.checkpoint_replays.load(Ordering::SeqCst) > 0).then_some(()));
    assert!(
        sink.applied().is_empty(),
        "confirmation does not publish another event"
    );
    assert_eq!(
        sink.last_applied(),
        Some((checkpoint.seq, record_digest(&checkpoint)))
    );
    link.stop();
}

#[test]
fn a_forked_history_ends_the_link_with_history_mismatch() {
    let host = host();
    host.authority.commit(0);
    host.authority.commit(0);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let genuine = record_digest(&host.authority.records()[1]);
    let forked = Sha256Digest([7; 32]);
    assert_ne!(genuine, forked);
    let sink = Arc::new(FakeSink::at(Sequence(1), forked));
    let link = guest.link(&target, &sink);
    wait_until(|| {
        sink.states()
            .contains(&LinkState::Ended {
                reason: ErrorCategory::HistoryMismatch,
            })
            .then_some(())
    });
    assert!(sink.applied().is_empty());
    assert_eq!(sink.checkpoint_replays.load(Ordering::SeqCst), 0);
    link.stop();

    // The genuine position resumes normally.
    let resumed = Arc::new(FakeSink::at(Sequence(1), genuine));
    let link = guest.link(&target, &resumed);
    host.authority.commit(0);
    wait_until(|| applied_count(&resumed, 1));
    assert_eq!(resumed.applied()[0].seq, Sequence(2));
    link.stop();
}

#[test]
fn a_multi_chunk_object_is_fetched_and_an_unknown_one_is_unavailable() {
    let host = host();
    let bytes: Vec<u8> = (0..(2 * CHUNK_SIZE + 1234))
        .map(|i| (i % 251) as u8)
        .collect();
    let digest = host.authority.add_object(bytes.clone());
    let unknown = Sha256Digest([3; 32]);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let sink = Arc::new(FakeSink::default());
    sink.want(unknown);
    sink.want(digest);
    let link = guest.link(&target, &sink);
    let fetched = wait_until(|| sink.object(&digest));
    assert_eq!(fetched, bytes);
    assert_eq!(sink.object(&unknown), None);
    assert!(
        !sink
            .states()
            .iter()
            .any(|state| matches!(state, LinkState::Reconnecting { .. }))
    );
    link.stop();
}

#[test]
fn presence_is_relayed_both_ways_and_ends_with_the_connection() {
    let host = host();
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    let bob_code = RepositoryState {
        branch: Some("feature/x".into()),
        head: Some("a".repeat(40)),
        outside_spec_changes: true,
    };
    link.set_presence(Some("design.md".into()));
    link.set_presence_repository(Some(bob_code.clone()));
    let bob = PresenceEntry {
        member: Some(target.member),
        file: Some("design.md".into()),
        repository: Some(bob_code),
        activity: None,
        typing: None,
    };
    wait_until(|| host.session.presence().contains(&bob).then_some(()));

    let host_code = RepositoryState {
        branch: None,
        head: Some("b".repeat(40)),
        outside_spec_changes: false,
    };
    host.session.set_presence(Some("tasks.md".into()));
    host.session
        .set_presence_repository(Some(host_code.clone()));
    let host_entry = PresenceEntry {
        member: None,
        file: Some("tasks.md".into()),
        repository: Some(host_code),
        activity: None,
        typing: None,
    };
    wait_until(|| (sink.last_presence() == vec![host_entry.clone(), bob.clone()]).then_some(()));

    link.stop();
    wait_until(|| (host.session.presence() == vec![host_entry.clone()]).then_some(()));
}

#[test]
fn five_people_receive_the_same_records_and_a_stalled_guest_delays_only_itself() {
    const RECORDS: usize = 400;
    let host = host();
    let guests: Vec<Guest> = (0..4).map(|_| Guest::new()).collect();
    let mut links = Vec::new();
    let mut sinks = Vec::new();
    for (index, guest) in guests.iter().take(3).enumerate() {
        let target = guest.target(&host, &format!("Guest {index}"), MemberRole::Viewer);
        let sink = Arc::new(FakeSink::default());
        links.push(guest.link(&target, &sink));
        sinks.push(sink);
    }
    // The fourth guest resumes but never reads its control connection.
    let mut stalled = guests[3].admitted(&host, "Stalled", MemberRole::Viewer);
    stalled
        .group
        .control
        .send(&Resume::from_applied(None), Instant::now() + WAIT)
        .unwrap();
    wait_until(|| {
        (host
            .session
            .members()
            .iter()
            .filter(|m| m.connected)
            .count()
            == 4)
            .then_some(())
    });

    let started = Instant::now();
    for _ in 0..RECORDS {
        host.authority.commit(16 * 1024);
    }
    for sink in &sinks {
        wait_until(|| applied_count(sink, RECORDS));
    }
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    let expected = host.authority.records();
    for sink in &sinks {
        assert_eq!(sink.applied(), expected);
    }
    drop(stalled);
    for link in links {
        link.stop();
    }
}

#[test]
fn removed_access_refuses_the_command_and_ends_the_link() {
    let host = host();
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    wait_until(|| sink.states().contains(&LinkState::Connected).then_some(()));

    host.authority.set_role(guest.identity.pin(), None);
    sink.submit(command(&target));
    link.wake();
    wait_until(|| {
        sink.states()
            .contains(&LinkState::Ended {
                reason: ErrorCategory::RoleDenied,
            })
            .then_some(())
    });
    assert_eq!(
        host.authority
            .executed
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert!(sink.receipts().is_empty());
    assert!(host.session.members().is_empty());
    link.stop();
}

#[test]
fn a_transient_answer_is_sent_again_after_a_growing_delay_until_it_leaves_the_outbox() {
    let op = WireUuid(uuid::Uuid::new_v4());
    let start = Instant::now();
    let mut resends = TransientResends::default();
    resends.failed(op, start);
    assert!(resends.take_due(start).is_empty());
    assert_eq!(resends.take_due(start + Duration::from_secs(1)), vec![op]);
    // Returned once per answer.
    assert!(resends.take_due(start + Duration::from_secs(60)).is_empty());

    let second = start + Duration::from_secs(1);
    resends.failed(op, second);
    assert!(resends.take_due(second + Duration::from_secs(1)).is_empty());
    assert_eq!(resends.take_due(second + Duration::from_secs(2)), vec![op]);

    // Commands that left the outbox are forgotten.
    resends.failed(op, second);
    resends.retain_queued(&[]);
    assert!(
        resends
            .take_due(second + Duration::from_secs(60))
            .is_empty()
    );
}

#[test]
fn a_command_answered_transiently_too_often_is_no_longer_sent_again() {
    let op = WireUuid(uuid::Uuid::new_v4());
    let mut now = Instant::now();
    let mut resends = TransientResends::default();
    for _ in 1..MAX_TRANSIENT_ANSWERS {
        assert_eq!(resends.failed(op, now), TransientAnswer::Resend);
        now += Duration::from_secs(15);
        assert_eq!(resends.take_due(now), vec![op]);
    }
    // The last answer settles the command; it is never due again.
    assert_eq!(resends.failed(op, now), TransientAnswer::Exhausted);
    assert!(resends.take_due(now + Duration::from_secs(60)).is_empty());

    // Retry queues the message under a new operation, which gets its own resends.
    let retried = WireUuid(uuid::Uuid::new_v4());
    assert_eq!(resends.failed(retried, now), TransientAnswer::Resend);
    assert_eq!(
        resends.take_due(now + Duration::from_secs(1)),
        vec![retried]
    );
}

/// SCN-353 over the replica link (SPEC-018 T8): the guest's agent turn and typing reach the host,
/// the host's turn reaches the guest's sink, and the guest's entry with its turn leaves when the
/// link stops.
#[test]
fn agent_activity_is_relayed_both_ways_and_ends_with_the_connection() {
    let host = host();
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    let discussion = WireUuid(uuid::Uuid::new_v4());
    link.set_presence_activity(Some(ActivityRecord {
        discussion,
        started_at: Instant::now() - Duration::from_secs(4),
        waiting_for_owner: false,
    }));
    link.set_presence_typing(Some(discussion));
    let bob = wait_until(|| {
        host.session
            .presence()
            .into_iter()
            .find(|entry| entry.member == Some(target.member))
            .filter(|entry| entry.activity.is_some() && entry.typing.is_some())
    });
    let activity = bob.activity.unwrap();
    assert_eq!(activity.discussion, discussion);
    assert!(activity.elapsed_ms >= 4_000, "{activity:?}");

    host.session.set_presence_activity(Some(ActivityRecord {
        discussion,
        started_at: Instant::now(),
        waiting_for_owner: true,
    }));
    let received = wait_until(|| {
        sink.last_presence()
            .first()
            .and_then(|entry| entry.activity.clone())
    });
    assert!(received.waiting_for_owner);

    link.stop();
    wait_until(|| {
        (!host
            .session
            .presence()
            .iter()
            .any(|entry| entry.member == Some(target.member)))
        .then_some(())
    });
}

fn note(message: WireUuid, outcome: Option<AgentOutcome>) -> AgentNote {
    AgentNote {
        message,
        addressed: Some(WireAddressed {
            action: WireAgentAction::Ask,
            agent_owner: "ab".repeat(32),
        }),
        outcome: outcome.map(|outcome| WireOutcome {
            outcome,
            agent_owner: "ab".repeat(32),
        }),
    }
}

/// SPEC-018 T9: a capable member gets the host's agent notes after the batch that holds their
/// messages and when an outcome changes; a message's `addressed` reaches a capable host as sent.
#[test]
fn agent_notes_follow_their_batch_and_reach_members_when_an_outcome_changes() {
    let host = host();
    let message = WireUuid(uuid::Uuid::new_v4());
    host.authority.set_notes(vec![note(message, None)]);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    wait_until(|| sink.states().contains(&LinkState::Connected).then_some(()));
    host.authority.commit(0);
    wait_until(|| applied_count(&sink, 1));
    wait_until(|| sink.notes().contains(&note(message, None)).then_some(()));

    let decided = note(message, Some(AgentOutcome::Declined));
    host.session
        .commit_notifier()
        .queue_agent_notes(&AgentNotes {
            notes: vec![decided.clone()],
        });
    wait_until(|| sink.notes().contains(&decided).then_some(()));

    let mut posted = command(&target);
    posted.input.insert(
        "addressed".into(),
        serde_json::json!({"action": "Ask", "agent_owner": "ab".repeat(32)}),
    );
    sink.submit(posted.clone());
    link.wake();
    wait_until(|| sink.receipts().pop());
    assert!(
        host.authority
            .commands()
            .iter()
            .any(|command| command.op == posted.op && command.input.contains_key("addressed"))
    );
    link.stop();
}

/// Without `agent-requests` a host never sees the new field or command; notes are bounded and
/// name owners by canonical pin.
#[test]
fn a_host_without_agent_requests_gets_no_addressed_field_and_no_outcome_report() {
    let target = LinkTarget {
        session: WireUuid(uuid::Uuid::new_v4()),
        epoch: WireUuid(uuid::Uuid::new_v4()),
        member: WireUuid(uuid::Uuid::new_v4()),
        host_pin: "ab".repeat(32),
        host_name: "Alice".into(),
        data_address: "127.0.0.1:1".parse().unwrap(),
        role: "commenter".into(),
    };
    let mut posted = command(&target);
    posted
        .input
        .insert("addressed".into(), serde_json::json!({}));
    let without = HostCapabilities {
        agent_requests: false,
        design: true,
    };
    let with = HostCapabilities {
        agent_requests: true,
        design: true,
    };
    assert!(
        !for_host(&posted, without)
            .unwrap()
            .input
            .contains_key("addressed")
    );
    assert_eq!(for_host(&posted, with).unwrap(), posted);
    let mut report = command(&target);
    report.kind = CommandKind::ReportAgentOutcome;
    assert_eq!(for_host(&report, without), None);

    let negotiated =
        crate::collaboration::protocol::hello::negotiate(&Hello::local(), &Hello::local()).unwrap();
    let limits = FrameLimits::negotiated(ConnectionPath::Control, &negotiated);
    let message = WireUuid(uuid::Uuid::new_v4());
    let notes = AgentNotes {
        notes: vec![note(message, Some(AgentOutcome::Steered))],
    };
    let mut out = Vec::new();
    notes.encode(&limits, &mut out).unwrap();
    assert_eq!(AgentNotes::decode_payload(&out[5..]), Ok(notes));
    let upper = AgentNotes {
        notes: vec![AgentNote {
            message,
            addressed: None,
            outcome: Some(WireOutcome {
                outcome: AgentOutcome::Approved,
                agent_owner: "AB".repeat(32),
            }),
        }],
    };
    let empty = AgentNotes {
        notes: vec![AgentNote {
            message,
            addressed: None,
            outcome: None,
        }],
    };
    let too_many = AgentNotes {
        notes: vec![note(message, None); MAX_AGENT_NOTES + 1],
    };
    for invalid in [upper, empty, too_many] {
        let payload = serde_json::to_vec(&invalid).unwrap();
        assert!(AgentNotes::decode_payload(&payload).is_err());
    }
}

fn wire_attachment(bytes: &[u8]) -> WireAttachment {
    WireAttachment {
        id: WireUuid(uuid::Uuid::new_v4()),
        name: "diagram.png".into(),
        media_type: "image/png".into(),
        bytes: bytes.len() as u64,
        width: Some(2),
        height: Some(2),
        digest: crate::collaboration::test_fixture::sha256(bytes),
    }
}

/// A capable member gets the attachments of the host's messages after the batch that holds
/// them, and a fresh link gets every note again on resume.
#[test]
fn attachment_notes_follow_their_batch_and_come_again_on_resume() {
    let host = host();
    let note = AttachmentNote {
        message: WireUuid(uuid::Uuid::new_v4()),
        attachments: vec![wire_attachment(b"first"), wire_attachment(b"second")],
    };
    host.authority.set_attachment_notes(vec![note.clone()]);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    let sink = Arc::new(FakeSink::default());
    let link = guest.link(&target, &sink);
    wait_until(|| sink.states().contains(&LinkState::Connected).then_some(()));
    // The resume of a fresh link already brings the note; the batch brings it again.
    wait_until(|| (!sink.attachment_notes().is_empty()).then_some(()));
    let before = sink.attachment_notes().len();
    host.authority.commit(0);
    wait_until(|| (sink.attachment_notes().len() > before).then_some(()));
    assert!(
        sink.attachment_notes()
            .iter()
            .all(|received| *received == note)
    );
    link.stop();
}

/// The wire form is strict and bounded: a note is never empty or oversized, names arrive
/// sanitized, an image has both sides or none.
#[test]
fn attachment_notes_are_bounded_and_strict() {
    let negotiated =
        crate::collaboration::protocol::hello::negotiate(&Hello::local(), &Hello::local()).unwrap();
    let limits = FrameLimits::negotiated(ConnectionPath::Control, &negotiated);
    let message = WireUuid(uuid::Uuid::new_v4());
    let valid = AttachmentNotes {
        notes: vec![AttachmentNote {
            message,
            attachments: vec![wire_attachment(b"image bytes")],
        }],
    };
    let mut out = Vec::new();
    valid.encode(&limits, &mut out).unwrap();
    assert_eq!(AttachmentNotes::decode_payload(&out[5..]), Ok(valid));

    // The largest note of the largest message fits the minimum control bound.
    let largest = AttachmentNotes {
        notes: vec![
            AttachmentNote {
                message,
                attachments: (0..10)
                    .map(|index| WireAttachment {
                        name: format!("{}{index}", "n".repeat(250)),
                        bytes: 3 * 1024 * 1024,
                        ..wire_attachment(b"x")
                    })
                    .collect(),
            };
            MAX_ATTACHMENT_NOTES
        ],
    };
    let mut full = Vec::new();
    largest
        .encode(
            &FrameLimits::negotiated(
                ConnectionPath::Control,
                &crate::collaboration::protocol::hello::Negotiated {
                    minor: 0,
                    capabilities: Vec::new(),
                    limits: crate::collaboration::protocol::hello::ReceiveLimits::MINIMUM,
                },
            ),
            &mut full,
        )
        .unwrap();

    let note = |attachments: Vec<WireAttachment>| AttachmentNotes {
        notes: vec![AttachmentNote {
            message,
            attachments,
        }],
    };
    let invalid = [
        note(Vec::new()),
        note(vec![wire_attachment(b"x"); 11]),
        note(vec![WireAttachment {
            name: "../escape.png".into(),
            ..wire_attachment(b"x")
        }]),
        note(vec![WireAttachment {
            height: None,
            ..wire_attachment(b"x")
        }]),
        note(vec![WireAttachment {
            bytes: 21 * 1024 * 1024,
            ..wire_attachment(b"x")
        }]),
        note(vec![WireAttachment {
            bytes: 0,
            ..wire_attachment(b"x")
        }]),
        AttachmentNotes {
            notes: vec![
                AttachmentNote {
                    message,
                    attachments: vec![wire_attachment(b"x")],
                };
                MAX_ATTACHMENT_NOTES + 1
            ],
        },
    ];
    for invalid in invalid {
        let payload = serde_json::to_vec(&invalid).unwrap();
        assert!(
            AttachmentNotes::decode_payload(&payload).is_err(),
            "{invalid:?}"
        );
    }
}

/// An attachment object above the source object bound travels the object path to a capable
/// guest; an object the authority does not serve as an attachment is reported unavailable.
#[test]
fn an_attachment_above_the_source_object_bound_is_fetched_and_a_refused_one_is_reported() {
    let host = host();
    let bytes: Vec<u8> = (0..18 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let digest = host.authority.add_attachment_object(bytes.clone());
    // A source object of the same size stays refused: it is above MAX_OBJECT_BYTES.
    let source = host.authority.add_object(vec![9; 17 * 1024 * 1024]);
    let unknown = Sha256Digest([3; 32]);
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Viewer);
    let sink = Arc::new(FakeSink::default());
    sink.want(unknown);
    sink.want(source);
    sink.want(digest);
    let link = guest.link(&target, &sink);
    assert_eq!(wait_until(|| sink.object(&digest)), bytes);
    wait_until(|| (sink.unavailable().len() >= 2).then_some(()));
    assert!(sink.unavailable().contains(&unknown));
    assert!(sink.unavailable().contains(&source));
    assert_eq!(sink.object(&source), None);
    link.stop();
}

/// The `design` field of a command whose one picture is the object `digest` of `bytes`.
fn design_post(digest: Sha256Digest, bytes: &[u8]) -> serde_json::Value {
    use crate::collaboration::design_notes::DesignPost;
    use crate::collaboration::test_fixture::design_note;
    let id = WireUuid(uuid::Uuid::new_v4());
    serde_json::to_value(DesignPost {
        request: design_note(WireUuid(uuid::Uuid::new_v4()), id).request,
        attachments: vec![WireAttachment {
            id,
            name: "screen-1.png".into(),
            media_type: "image/png".into(),
            bytes: bytes.len() as u64,
            width: Some(2),
            height: Some(2),
            digest,
        }],
    })
    .unwrap()
}

/// A command with a design request reaches the host only after the host kept its picture; a
/// picture the host refuses settles the command as refused without sending it; the host's design
/// notes follow their batch. A host without `design` is never sent such a command.
#[test]
fn a_design_request_is_sent_after_the_host_kept_its_pictures() {
    use crate::collaboration::test_fixture::{design_note, tiny_png};
    let host = host();
    let guest = Guest::new();
    let target = guest.target(&host, "Bob", MemberRole::Commenter);
    let sink = Arc::new(FakeSink::default());
    let picture = tiny_png(1);
    let digest = sink.add_picture(picture.clone());
    let mut posted = command(&target);
    posted
        .input
        .insert("design".into(), design_post(digest, &picture));
    sink.submit(posted.clone());
    let link = guest.link(&target, &sink);
    let receipt = wait_until(|| {
        sink.receipts()
            .into_iter()
            .find(|receipt| receipt.op == posted.op)
    });
    assert_eq!(receipt.state, ReceiptState::Committed);
    let uploads = host.authority.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!((uploads[0].1, &uploads[0].2), (digest, &picture));
    assert!(
        host.authority
            .commands()
            .iter()
            .any(|command| command.op == posted.op && command.input.contains_key("design"))
    );

    // The guest forgets a picture once its command is sent: a later command that references the
    // same picture uploads it again, as the host used the first upload up.
    let mut again = command(&target);
    again
        .input
        .insert("design".into(), design_post(digest, &picture));
    sink.submit(again.clone());
    link.wake();
    let receipt = wait_until(|| {
        sink.receipts()
            .into_iter()
            .find(|receipt| receipt.op == again.op)
    });
    assert_eq!(receipt.state, ReceiptState::Committed);
    assert_eq!(host.authority.uploads().len(), 2);

    host.authority.refuse_uploads();
    let other = tiny_png(2);
    let other_digest = sink.add_picture(other.clone());
    let mut refused = command(&target);
    refused
        .input
        .insert("design".into(), design_post(other_digest, &other));
    sink.submit(refused.clone());
    link.wake();
    let receipt = wait_until(|| {
        sink.receipts()
            .into_iter()
            .find(|receipt| receipt.op == refused.op)
    });
    assert_eq!(receipt.failure, Some(ErrorCategory::IntegrityFailed));
    assert!(
        !host
            .authority
            .commands()
            .iter()
            .any(|command| command.op == refused.op)
    );

    let note = design_note(
        WireUuid(uuid::Uuid::new_v4()),
        WireUuid(uuid::Uuid::new_v4()),
    );
    host.authority.set_design_notes(vec![note.clone()]);
    host.authority.commit(0);
    wait_until(|| sink.design_notes().contains(&note).then_some(()));
    link.stop();

    let without = HostCapabilities {
        agent_requests: true,
        design: false,
    };
    assert_eq!(for_host(&posted, without), None);
    let mut plain = command(&target);
    plain
        .input
        .insert("body".into(), serde_json::json!("Hello"));
    assert_eq!(for_host(&plain, without), Some(plain.clone()));
}
