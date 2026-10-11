//! Event record golden bytes and chained digests (computed independently from the documented
//! encoding with Python's hashlib), chain verification, unknown-kind pauses and batch layout.
use super::*;
use crate::collaboration::protocol::frame::ConnectionPath;
use crate::collaboration::protocol::hello::{Hello, negotiate};

const SESSION: &str = "00000000-0000-4000-8000-000000000001";
const EPOCH: &str = "00000000-0000-4000-8000-000000000002";

const GENESIS: &str = concat!(
    r#"{"v":1,"session":"00000000-0000-4000-8000-000000000001","#,
    r#""epoch":"00000000-0000-4000-8000-000000000002","seq":"0","#,
    r#""event_id":"00000000-0000-4000-8000-000000000005","#,
    r#""prev_hash":"0000000000000000000000000000000000000000000000000000000000000000","#,
    r#""kind":"Genesis","actor":"Host","recorded_at_ms":"1791374400000","#,
    r#""body":{"baseline":"r1"}}"#
);
const GENESIS_DIGEST: &str = "6ff87ee4043d3617224c6b67af3540c71867f5b3538309a04efa7378f2f1d997";

const POSTED: &str = concat!(
    r#"{"v":1,"session":"00000000-0000-4000-8000-000000000001","#,
    r#""epoch":"00000000-0000-4000-8000-000000000002","seq":"1","#,
    r#""event_id":"00000000-0000-4000-8000-000000000007","#,
    r#""prev_hash":"6ff87ee4043d3617224c6b67af3540c71867f5b3538309a04efa7378f2f1d997","#,
    r#""kind":"MessagePosted","actor":{"Member":"00000000-0000-4000-8000-000000000006"},"#,
    r#""recorded_at_ms":"1791374401000","#,
    r#""body":{"discussion":"00000000-0000-4000-8000-000000000004","#,
    r#""message":"00000000-0000-4000-8000-000000000003"}}"#
);
const POSTED_DIGEST: &str = "98947c6ec75a8b892504b32c378cb2fcc8b22fde420c5733d4cf8ac975e366eb";

fn uuid(text: &str) -> WireUuid {
    WireUuid::parse(text).unwrap()
}

fn verify(position: &ChainPosition, record: &str) -> Result<EventStep, ChainError> {
    verify_next(position, &uuid(SESSION), &uuid(EPOCH), record.as_bytes())
}

fn applied(step: EventStep) -> (EventRecord, Sha256Digest, ChainPosition) {
    match step {
        EventStep::Apply { record, hash, next } => (*record, hash, next),
        EventStep::Pause { .. } => panic!("expected Apply"),
    }
}

fn limits() -> ReceiveLimits {
    ReceiveLimits::PROTOCOL
}

fn control_limits() -> FrameLimits {
    let negotiated = negotiate(&Hello::local(), &Hello::local()).unwrap();
    FrameLimits::negotiated(ConnectionPath::Control, &negotiated)
}

fn decode_batch<'a>(
    payload: &'a [u8],
    limits: &ReceiveLimits,
) -> Result<EventBatch<'a>, DecodeError> {
    EventBatch::decode(
        Frame {
            kind: FrameKind::EventBatch,
            payload,
        },
        limits,
    )
}

#[test]
fn golden_records_encode_identically_and_chain() {
    let (genesis, genesis_hash, after_genesis) =
        applied(verify(&ChainPosition::GENESIS, GENESIS).unwrap());
    assert_eq!(genesis.kind, EventKind::Known(KnownEventKind::Genesis));
    assert_eq!(genesis.actor, Actor::Host);
    assert_eq!(genesis_hash.to_string(), GENESIS_DIGEST);
    assert_eq!(genesis.encode().unwrap(), GENESIS.as_bytes());
    assert_eq!(
        after_genesis,
        ChainPosition {
            next_seq: 1,
            prev_hash: genesis_hash,
        }
    );

    let (posted, posted_hash, after_posted) = applied(verify(&after_genesis, POSTED).unwrap());
    assert_eq!(
        posted.actor,
        Actor::Member(uuid("00000000-0000-4000-8000-000000000006"))
    );
    assert_eq!(posted_hash.to_string(), POSTED_DIGEST);
    assert_eq!(posted.encode().unwrap(), POSTED.as_bytes());
    assert_eq!(after_posted.next_seq, 2);
    assert_eq!(event_record_digest(&posted.prev_hash, POSTED), posted_hash);
}

#[test]
fn hashes_the_exact_received_bytes() {
    // The same record with other whitespace decodes equally but is a different record.
    let spaced = GENESIS.replace(r#""seq":"0","#, r#""seq": "0","#);
    let (record, hash, _) = applied(verify(&ChainPosition::GENESIS, &spaced).unwrap());
    assert_eq!(record, EventRecord::decode(GENESIS.as_bytes()).unwrap());
    assert_ne!(hash.to_string(), GENESIS_DIGEST);
}

#[test]
fn accepts_only_the_next_contiguous_record_of_this_session() {
    let (_, _, after_genesis) = applied(verify(&ChainPosition::GENESIS, GENESIS).unwrap());
    assert_eq!(
        verify(&after_genesis, GENESIS),
        Err(ChainError::AlreadyApplied { seq: 0 })
    );
    assert_eq!(
        verify(&ChainPosition::GENESIS, POSTED),
        Err(ChainError::Gap {
            expected: 0,
            received: 1,
        })
    );
    let forked = ChainPosition {
        next_seq: 1,
        prev_hash: Sha256Digest::ZERO,
    };
    assert_eq!(
        verify(&forked, POSTED),
        Err(ChainError::PreviousHashMismatch { seq: 1 })
    );
    assert_eq!(
        verify_next(
            &ChainPosition::GENESIS,
            &uuid(SESSION),
            &uuid("00000000-0000-4000-8000-000000000009"),
            GENESIS.as_bytes()
        ),
        Err(ChainError::ForeignSession)
    );
    let last = ChainPosition {
        next_seq: u64::MAX,
        prev_hash: Sha256Digest::ZERO,
    };
    assert_eq!(
        verify(
            &last,
            &GENESIS.replace(r#""seq":"0""#, r#""seq":"18446744073709551615""#)
        ),
        Err(ChainError::SequenceExhausted)
    );
}

#[test]
fn pauses_on_an_unknown_event_kind_without_advancing() {
    let (_, _, after_genesis) = applied(verify(&ChainPosition::GENESIS, GENESIS).unwrap());
    let future = POSTED.replace("MessagePosted", "PollOpened");
    assert_eq!(
        verify(&after_genesis, &future),
        Ok(EventStep::Pause {
            seq: 1,
            kind: Text::new("PollOpened").unwrap(),
        })
    );
    // A pause is reported only once the record chains; a gap stays a gap.
    assert!(matches!(
        verify(&ChainPosition::GENESIS, &future),
        Err(ChainError::Gap { .. })
    ));
    // Unknown fields in a durable record are refused, not paused.
    assert_eq!(
        verify(
            &after_genesis,
            &POSTED.replacen(r#""v":1,"#, r#""v":1,"extra":1,"#, 1)
        ),
        Err(ChainError::Malformed(DecodeError::Schema))
    );
    assert_eq!(
        verify(
            &after_genesis,
            &POSTED.replace("MessagePosted", &"K".repeat(EVENT_KIND_MAX_BYTES + 1))
        ),
        Err(ChainError::Malformed(DecodeError::Schema))
    );
}

#[test]
fn refuses_non_canonical_actors() {
    let (_, _, after_genesis) = applied(verify(&ChainPosition::GENESIS, GENESIS).unwrap());
    for actor in [
        r#"{"Host":null}"#,
        r#""Member""#,
        r#"{"Member":"00000000-0000-4000-8000-000000000006","Host":null}"#,
        r#""Guest""#,
    ] {
        let record = POSTED.replace(
            r#"{"Member":"00000000-0000-4000-8000-000000000006"}"#,
            actor,
        );
        assert_eq!(
            verify(&after_genesis, &record),
            Err(ChainError::Malformed(DecodeError::Schema)),
            "{actor}"
        );
    }
}

#[test]
fn batches_carry_exact_record_bytes() {
    let mut out = Vec::new();
    EventBatch::encode(
        &[GENESIS.as_bytes(), POSTED.as_bytes()],
        &limits(),
        &control_limits(),
        &mut out,
    )
    .unwrap();
    let mut golden = ((2 + 4 + GENESIS.len() + 4 + POSTED.len() + 1) as u32)
        .to_be_bytes()
        .to_vec();
    golden.extend_from_slice(&[0x05, 0x00, 0x02]);
    golden.extend_from_slice(&(GENESIS.len() as u32).to_be_bytes());
    golden.extend_from_slice(GENESIS.as_bytes());
    golden.extend_from_slice(&(POSTED.len() as u32).to_be_bytes());
    golden.extend_from_slice(POSTED.as_bytes());
    assert_eq!(out, golden);

    let batch = EventBatch::decode(
        Frame {
            kind: FrameKind::EventBatch,
            payload: &out[5..],
        },
        &limits(),
    )
    .unwrap();
    assert_eq!(batch.len(), 2);
    let records: Vec<&[u8]> = batch.records().collect();
    assert_eq!(records, [GENESIS.as_bytes(), POSTED.as_bytes()]);
}

#[test]
fn bounds_batches_at_the_negotiated_event_count() {
    let tight = ReceiveLimits {
        event_batch_events: 3,
        ..ReceiveLimits::PROTOCOL
    };
    let record: &[u8] = b"{}";
    let encode = |count: usize| {
        let mut out = Vec::new();
        EventBatch::encode(&vec![record; count], &tight, &control_limits(), &mut out).map(|()| out)
    };
    let at_limit = encode(3).unwrap();
    let decode = |payload: &[u8]| decode_batch(payload, &tight).map(|batch| batch.len());
    assert_eq!(decode(&at_limit[5..]), Ok(3));
    assert_eq!(
        encode(4),
        Err(EncodeError::Invalid(DecodeError::BatchTooManyEvents {
            count: 4,
            limit: 3,
        }))
    );
    assert_eq!(
        encode(0),
        Err(EncodeError::Invalid(DecodeError::BatchEmpty))
    );

    // A peer claiming four events is refused from the count alone.
    let mut four = at_limit[5..].to_vec();
    four[1] = 4;
    assert_eq!(
        decode(&four),
        Err(DecodeError::BatchTooManyEvents { count: 4, limit: 3 })
    );
    let mut empty = at_limit[5..].to_vec();
    empty.truncate(2);
    empty[1] = 0;
    assert_eq!(decode(&empty), Err(DecodeError::BatchEmpty));
}

#[test]
fn refuses_malformed_batch_layouts() {
    let decode = |payload: &[u8]| decode_batch(payload, &limits()).map(|batch| batch.len());
    for payload in [
        &b""[..],
        b"\x00",
        // Count 1, record truncated inside its length or its bytes.
        b"\x00\x01\x00\x00",
        b"\x00\x01\x00\x00\x00\x03{}",
        // Count 1 with trailing bytes after the record.
        b"\x00\x01\x00\x00\x00\x02{}x",
        // An empty record.
        b"\x00\x01\x00\x00\x00\x00",
        // A record length beyond the payload, as a huge peer-declared size.
        b"\x00\x01\xff\xff\xff\xff{}",
    ] {
        assert_eq!(
            decode(payload),
            Err(DecodeError::BatchMalformed),
            "{payload:?}"
        );
    }
    assert_eq!(decode(b"\x00\x01\x00\x00\x00\x02{}"), Ok(1));
}

#[test]
fn checkpoints_round_trip() {
    let json = concat!(
        r#"{"session":"00000000-0000-4000-8000-000000000001","#,
        r#""epoch":"00000000-0000-4000-8000-000000000002","seq":"1","#,
        r#""hash":"98947c6ec75a8b892504b32c378cb2fcc8b22fde420c5733d4cf8ac975e366eb"}"#
    );
    let checkpoint = Checkpoint::decode_payload(json.as_bytes()).unwrap();
    assert_eq!(checkpoint.hash.to_string(), POSTED_DIGEST);
    let mut out = Vec::new();
    checkpoint.encode(&control_limits(), &mut out).unwrap();
    assert_eq!(&out[5..], json.as_bytes());
    assert_eq!(
        Checkpoint::decode_payload(json.replace("98947c", "98947C").as_bytes()),
        Err(DecodeError::Schema)
    );
}
