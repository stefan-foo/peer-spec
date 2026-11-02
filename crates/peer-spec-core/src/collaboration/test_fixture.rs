use super::attachment_notes::AttachmentNote;
use super::design_notes::DesignNote;
use super::host::CommitNotifier;
use super::identity::KeyPin;
use super::protocol::command::{CommandEnvelope, Receipt, ReceiptState};
use super::protocol::control::ErrorCategory;
use super::protocol::events::{Actor, EventKind, EventRecord, KnownEventKind};
use super::protocol::hello::ProtocolVersion;
use super::protocol::replication::UploadOutcome;
use super::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use super::share::{
    AgentNote, LinkState, MemberIdentity, PresenceEntry, ReplicaFailure, ReplicaSink,
    SessionAuthority,
};
use super::trust::MemberRole;
use crate::Workbench;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// An enabled, provider-free installation kept alive for a real collaboration test.
pub(super) struct Installation {
    workbench: Workbench,
    path: PathBuf,
}

impl Installation {
    pub(super) fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("peer-lan-installation-{}", uuid::Uuid::new_v4()));
        let workbench = Workbench::open(Some(path.to_str().unwrap()), "LAN test").unwrap();
        workbench.set_collaboration_enabled(true).unwrap();
        Self { workbench, path }
    }
}

impl Deref for Installation {
    type Target = Workbench;
    fn deref(&self) -> &Workbench {
        &self.workbench
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        self.workbench.close().unwrap();
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The chained digest of a record over its exact encoded bytes.
pub(super) fn record_digest(record: &EventRecord) -> Sha256Digest {
    record.chain_digest().unwrap()
}

/// An in-memory session authority: a hash-chained log, roles by key, objects by digest. Every
/// command appends one record and commits a receipt; a retry returns the stored receipt.
pub(super) struct FakeAuthority {
    pub(super) session: WireUuid,
    pub(super) epoch: WireUuid,
    /// Explicit roles; keys not listed have [`Self::DEFAULT_ROLE`].
    roles: Mutex<HashMap<KeyPin, Option<MemberRole>>>,
    log: Mutex<Vec<EventRecord>>,
    receipts: Mutex<HashMap<WireUuid, Receipt>>,
    objects: Mutex<HashMap<Sha256Digest, Vec<u8>>>,
    notifier: Mutex<Option<CommitNotifier>>,
    /// Commands executed (not retries).
    pub(super) executed: AtomicUsize,
    /// The notes sent after every delivered batch and on resume (`agent-requests`).
    notes: Mutex<Vec<AgentNote>>,
    /// The attachment notes sent after every delivered batch and on resume (`attachments`).
    attachment_notes: Mutex<Vec<AttachmentNote>>,
    /// Attachment objects by digest, served to members that negotiated `attachments` only.
    attachment_objects: Mutex<HashMap<Sha256Digest, Vec<u8>>>,
    /// The commands received, as decoded (to check what a guest sent).
    commands: Mutex<Vec<CommandEnvelope>>,
    /// The design notes sent after every delivered batch and on resume (`design`).
    design_notes: Mutex<Vec<DesignNote>>,
    /// The uploads received, by member, and whether each is kept.
    uploads: Mutex<Vec<(WireUuid, Sha256Digest, Vec<u8>)>>,
    /// Uploads refused regardless of their bytes.
    refuse_uploads: std::sync::atomic::AtomicBool,
}

impl FakeAuthority {
    pub(super) const DEFAULT_ROLE: MemberRole = MemberRole::Editor;

    pub(super) fn new() -> Self {
        Self {
            session: WireUuid(uuid::Uuid::new_v4()),
            epoch: WireUuid(uuid::Uuid::new_v4()),
            roles: Mutex::new(HashMap::new()),
            log: Mutex::new(Vec::new()),
            receipts: Mutex::new(HashMap::new()),
            objects: Mutex::new(HashMap::new()),
            notifier: Mutex::new(None),
            executed: AtomicUsize::new(0),
            notes: Mutex::new(Vec::new()),
            attachment_notes: Mutex::new(Vec::new()),
            attachment_objects: Mutex::new(HashMap::new()),
            commands: Mutex::new(Vec::new()),
            design_notes: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
            refuse_uploads: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub(super) fn set_design_notes(&self, notes: Vec<DesignNote>) {
        *self.design_notes.lock().unwrap() = notes;
    }

    /// The uploads kept so far, in arrival order.
    pub(super) fn uploads(&self) -> Vec<(WireUuid, Sha256Digest, Vec<u8>)> {
        self.uploads.lock().unwrap().clone()
    }

    pub(super) fn refuse_uploads(&self) {
        self.refuse_uploads.store(true, Ordering::SeqCst);
    }

    pub(super) fn set_notes(&self, notes: Vec<AgentNote>) {
        *self.notes.lock().unwrap() = notes;
    }

    pub(super) fn set_attachment_notes(&self, notes: Vec<AttachmentNote>) {
        *self.attachment_notes.lock().unwrap() = notes;
    }

    pub(super) fn add_attachment_object(&self, bytes: Vec<u8>) -> Sha256Digest {
        let digest = sha256(&bytes);
        self.attachment_objects
            .lock()
            .unwrap()
            .insert(digest, bytes);
        digest
    }

    pub(super) fn commands(&self) -> Vec<CommandEnvelope> {
        self.commands.lock().unwrap().clone()
    }

    pub(super) fn set_notifier(&self, notifier: CommitNotifier) {
        *self.notifier.lock().unwrap() = Some(notifier);
    }

    pub(super) fn set_role(&self, pin: KeyPin, role: Option<MemberRole>) {
        self.roles.lock().unwrap().insert(pin, role);
    }

    pub(super) fn add_object(&self, bytes: Vec<u8>) -> Sha256Digest {
        let digest = sha256(&bytes);
        self.objects.lock().unwrap().insert(digest, bytes);
        digest
    }

    /// Commits a host record with `padding` filler bytes in its body and wakes delivery.
    pub(super) fn commit(&self, padding: usize) -> EventRecord {
        let record = self.append(Actor::Host, padding);
        self.notify();
        record
    }

    pub(super) fn records(&self) -> Vec<EventRecord> {
        self.log.lock().unwrap().clone()
    }

    fn notify(&self) {
        if let Some(notifier) = self.notifier.lock().unwrap().as_ref() {
            notifier.notify_committed();
        }
    }

    fn append(&self, actor: Actor, padding: usize) -> EventRecord {
        let mut log = self.log.lock().unwrap();
        let (seq, prev_hash) = match log.last() {
            Some(last) => (last.seq.0 + 1, record_digest(last)),
            None => (0, Sha256Digest::ZERO),
        };
        let mut body = Map::new();
        body.insert("n".into(), Value::from(seq));
        body.insert("padding".into(), Value::from("p".repeat(padding)));
        let record = EventRecord {
            v: ProtocolVersion,
            session: self.session,
            epoch: self.epoch,
            seq: Sequence(seq),
            event_id: WireUuid(uuid::Uuid::new_v4()),
            prev_hash,
            kind: EventKind::Known(KnownEventKind::MessagePosted),
            actor,
            recorded_at_ms: Sequence(1),
            body,
        };
        log.push(record.clone());
        record
    }
}

impl SessionAuthority for FakeAuthority {
    fn role(&self, pin: &KeyPin) -> Option<MemberRole> {
        self.roles
            .lock()
            .unwrap()
            .get(pin)
            .copied()
            .unwrap_or(Some(Self::DEFAULT_ROLE))
    }

    fn command(&self, member: &MemberIdentity, command: &CommandEnvelope) -> Receipt {
        self.commands.lock().unwrap().push(command.clone());
        if let Some(receipt) = self.receipts.lock().unwrap().get(&command.op) {
            return receipt.clone();
        }
        self.executed.fetch_add(1, Ordering::SeqCst);
        let record = self.append(Actor::Member(member.member), 0);
        let receipt = Receipt {
            op: command.op,
            state: ReceiptState::Committed,
            through_seq: Some(record.seq),
            result: None,
            failure: None,
        };
        self.receipts
            .lock()
            .unwrap()
            .insert(command.op, receipt.clone());
        self.notify();
        receipt
    }

    fn events_after(
        &self,
        after: Option<Sequence>,
        limit: usize,
    ) -> Result<Vec<EventRecord>, ErrorCategory> {
        Ok(self
            .log
            .lock()
            .unwrap()
            .iter()
            .filter(|record| after.is_none_or(|after| record.seq > after))
            .take(limit)
            .cloned()
            .collect())
    }

    fn object(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        self.objects.lock().unwrap().get(digest).cloned()
    }

    /// Transport tests read presence from the session itself; nothing listens here.
    fn presence_changed(&self, _version: u64) {}

    fn agent_notes(&self, _records: &[EventRecord]) -> Vec<AgentNote> {
        self.notes.lock().unwrap().clone()
    }

    fn agent_outcomes(&self) -> Vec<AgentNote> {
        self.notes.lock().unwrap().clone()
    }

    fn attachment_notes(&self, _records: &[EventRecord]) -> Vec<AttachmentNote> {
        self.attachment_notes.lock().unwrap().clone()
    }

    fn all_attachment_notes(&self) -> Vec<AttachmentNote> {
        self.attachment_notes.lock().unwrap().clone()
    }

    fn attachment_object(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        self.attachment_objects.lock().unwrap().get(digest).cloned()
    }

    fn design_notes(&self, _records: &[EventRecord]) -> Vec<DesignNote> {
        self.design_notes.lock().unwrap().clone()
    }

    fn all_design_notes(&self) -> Vec<DesignNote> {
        self.design_notes.lock().unwrap().clone()
    }

    /// Keeps bytes that match their digest, unless told to refuse every upload.
    fn upload(&self, member: WireUuid, digest: &Sha256Digest, bytes: &[u8]) -> UploadOutcome {
        if self.refuse_uploads.load(Ordering::SeqCst) || sha256(bytes) != *digest {
            return UploadOutcome::Refused;
        }
        self.uploads
            .lock()
            .unwrap()
            .push((member, *digest, bytes.to_vec()));
        UploadOutcome::Kept
    }

    /// Keeps every upload received, so tests see each one the guest sent.
    fn group_started(&self, _member: WireUuid) {}
}

/// A design note that the design rules accept: one element place on the button of a small
/// design, with its real anchor evidence and details, and one picture held by `attachment`.
pub(super) fn design_note(message: WireUuid, attachment: WireUuid) -> DesignNote {
    use crate::anchors::{ElementPlace, SourceAnchor, SourceSnapshot, revision_digest};
    use crate::collaboration::design_notes::{
        WireDesignAction, WireDesignPicture, WireDesignPlace, WireDesignRequest, WirePictureRole,
        WirePlaceKind,
    };
    let source = "<!doctype html><main><button>Pay now</button></main>";
    let revision = revision_digest(source.as_bytes());
    let snapshot = SourceSnapshot::verified(
        "designs/checkout.html",
        &revision,
        source.as_bytes(),
        "7:11".into(),
    )
    .unwrap();
    let anchor = SourceAnchor::capture_element(
        &snapshot,
        ElementPlace::Element {
            offset: source.find("<button").unwrap() as u64,
            stand_in: None,
            point: None,
        },
    )
    .unwrap();
    // In the canonical form a host sends: the details as `DesignPlaceDetails` serializes them.
    let details = crate::design::requests::DesignPlaceDetails {
        bounds: Some(crate::design::requests::DesignPlaceBox {
            x: -2.5,
            y: 410.25,
            width: 108.0,
            height: 64.0,
        }),
        viewport: crate::design::requests::DesignViewport {
            width: 393,
            height: 852,
            name: None,
        },
        styles: std::collections::BTreeMap::from([(
            "color".to_owned(),
            "rgb(17, 24, 39)".to_owned(),
        )]),
        role: "button".into(),
        name: "Pay now".into(),
    };
    DesignNote {
        message,
        request: WireDesignRequest {
            relative_path: "designs/checkout.html".into(),
            canvas_path: None,
            action: WireDesignAction::Describe,
            action_detail: None,
            viewport_width: 393,
            viewport_height: 852,
            size_name: None,
            look_again: true,
            blocked: Vec::new(),
            places: vec![WireDesignPlace {
                number: 1,
                kind: WirePlaceKind::Element,
                screen_path: "designs/checkout.html".into(),
                screen_node: None,
                source_revision: revision,
                evidence: anchor.encode().unwrap(),
                words: "Bigger".into(),
                details: serde_json::to_string(&details).unwrap(),
            }],
            pictures: vec![WireDesignPicture {
                ordinal: 1,
                role: WirePictureRole::Request,
                screen_path: "designs/checkout.html".into(),
                variant: None,
                place: None,
                attachment: Some(attachment),
                no_picture_reason: None,
            }],
        },
    }
}

/// A minimal PNG header the core accepts as a 2 × 2 image.
pub(super) fn tiny_png(seed: u8) -> Vec<u8> {
    let mut bytes = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d,
    ];
    bytes.extend(b"IHDR");
    bytes.extend(2u32.to_be_bytes());
    bytes.extend(2u32.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, seed, 0x34, 0x56, 0x78]);
    bytes
}

pub(super) fn sha256(bytes: &[u8]) -> Sha256Digest {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut out = [0; 32];
    out.copy_from_slice(digest.as_ref());
    Sha256Digest(out)
}

/// An in-memory replica: applies the next record of its chain, accepts an exact checkpoint
/// replay, stores verified objects and keeps an outbox. A changed replay is `Diverged`.
#[derive(Default)]
pub(super) struct FakeSink {
    applied: Mutex<Vec<EventRecord>>,
    last: Mutex<Option<(Sequence, Sha256Digest)>>,
    missing: Mutex<Vec<Sha256Digest>>,
    objects: Mutex<HashMap<Sha256Digest, Vec<u8>>>,
    outbox: Mutex<Vec<CommandEnvelope>>,
    receipts: Mutex<Vec<Receipt>>,
    states: Mutex<Vec<LinkState>>,
    presence: Mutex<Vec<PresenceEntry>>,
    notes: Mutex<Vec<AgentNote>>,
    attachment_notes: Mutex<Vec<AttachmentNote>>,
    design_notes: Mutex<Vec<DesignNote>>,
    unavailable: Mutex<Vec<Sha256Digest>>,
    /// Pictures an outgoing command may reference, by digest.
    pictures: Mutex<HashMap<Sha256Digest, Vec<u8>>>,
    pub(super) checkpoint_replays: AtomicUsize,
}

impl FakeSink {
    /// A replica that claims to have applied `seq` with `hash`.
    pub(super) fn at(seq: Sequence, hash: Sha256Digest) -> Self {
        let sink = Self::default();
        *sink.last.lock().unwrap() = Some((seq, hash));
        sink
    }

    pub(super) fn applied(&self) -> Vec<EventRecord> {
        self.applied.lock().unwrap().clone()
    }

    pub(super) fn submit(&self, command: CommandEnvelope) {
        self.outbox.lock().unwrap().push(command);
    }

    pub(super) fn want(&self, digest: Sha256Digest) {
        self.missing.lock().unwrap().push(digest);
    }

    pub(super) fn object(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        self.objects.lock().unwrap().get(digest).cloned()
    }

    pub(super) fn receipts(&self) -> Vec<Receipt> {
        self.receipts.lock().unwrap().clone()
    }

    pub(super) fn states(&self) -> Vec<LinkState> {
        self.states.lock().unwrap().clone()
    }

    pub(super) fn last_presence(&self) -> Vec<PresenceEntry> {
        self.presence.lock().unwrap().clone()
    }

    pub(super) fn notes(&self) -> Vec<AgentNote> {
        self.notes.lock().unwrap().clone()
    }

    pub(super) fn attachment_notes(&self) -> Vec<AttachmentNote> {
        self.attachment_notes.lock().unwrap().clone()
    }

    /// The digests the host answered as unavailable.
    pub(super) fn unavailable(&self) -> Vec<Sha256Digest> {
        self.unavailable.lock().unwrap().clone()
    }

    pub(super) fn design_notes(&self) -> Vec<DesignNote> {
        self.design_notes.lock().unwrap().clone()
    }

    /// Holds `bytes` for an upload; returns their digest.
    pub(super) fn add_picture(&self, bytes: Vec<u8>) -> Sha256Digest {
        let digest = sha256(&bytes);
        self.pictures.lock().unwrap().insert(digest, bytes);
        digest
    }
}

impl ReplicaSink for FakeSink {
    fn last_applied(&self) -> Option<(Sequence, Sha256Digest)> {
        *self.last.lock().unwrap()
    }

    fn apply(&self, records: &[EventRecord]) -> Result<(), ReplicaFailure> {
        let mut last = self.last.lock().unwrap();
        let mut position = *last;
        let mut applied = Vec::new();
        for record in records {
            if let Some((seq, hash)) = position
                && record.seq == seq
            {
                if record_digest(record) != hash {
                    return Err(ReplicaFailure::Diverged);
                }
                self.checkpoint_replays.fetch_add(1, Ordering::SeqCst);
                continue;
            }
            let (next, prev) = match position {
                Some((seq, hash)) => (seq.0 + 1, hash),
                None => (0, Sha256Digest::ZERO),
            };
            if record.seq.0 != next || record.prev_hash != prev {
                return Err(ReplicaFailure::Diverged);
            }
            position = Some((record.seq, record_digest(record)));
            applied.push(record.clone());
        }
        *last = position;
        self.applied.lock().unwrap().extend(applied);
        Ok(())
    }

    fn missing_objects(&self) -> Vec<Sha256Digest> {
        self.missing.lock().unwrap().clone()
    }

    fn store_object(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> Result<(), ReplicaFailure> {
        if sha256(&bytes) != *digest {
            return Err(ReplicaFailure::Invalid);
        }
        self.missing
            .lock()
            .unwrap()
            .retain(|wanted| wanted != digest);
        self.objects.lock().unwrap().insert(*digest, bytes);
        Ok(())
    }

    fn outgoing(&self) -> Vec<CommandEnvelope> {
        self.outbox.lock().unwrap().clone()
    }

    fn receipt(&self, receipt: &Receipt) {
        self.outbox
            .lock()
            .unwrap()
            .retain(|command| command.op != receipt.op);
        self.receipts.lock().unwrap().push(receipt.clone());
    }

    fn resends_exhausted(&self, receipt: &Receipt) {
        self.receipt(receipt);
    }

    fn link_state(&self, state: LinkState) {
        self.states.lock().unwrap().push(state);
    }

    fn presence(&self, entries: Vec<PresenceEntry>) {
        *self.presence.lock().unwrap() = entries;
    }

    fn agent_notes(&self, notes: &[AgentNote]) {
        self.notes.lock().unwrap().extend_from_slice(notes);
    }

    fn attachment_notes(&self, notes: &[AttachmentNote]) {
        self.attachment_notes
            .lock()
            .unwrap()
            .extend_from_slice(notes);
    }

    fn object_unavailable(&self, digest: &Sha256Digest) {
        self.unavailable.lock().unwrap().push(*digest);
    }

    fn design_notes(&self, notes: &[DesignNote]) {
        self.design_notes.lock().unwrap().extend_from_slice(notes);
    }

    fn upload_bytes(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        self.pictures.lock().unwrap().get(digest).cloned()
    }
}
