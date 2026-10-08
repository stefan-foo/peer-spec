//! Preface and framing: golden bytes, fragmentation and coalescing, bounds checked before
//! buffering, and every malformed stream class of protocol §8.
use super::*;
use crate::collaboration::protocol::hello::{Hello, negotiate};

fn control_limits() -> FrameLimits {
    let negotiated = negotiate(&Hello::local(), &Hello::local()).unwrap();
    FrameLimits::negotiated(ConnectionPath::Control, &negotiated)
}

fn objects_limits() -> FrameLimits {
    let negotiated = negotiate(&Hello::local(), &Hello::local()).unwrap();
    FrameLimits::negotiated(ConnectionPath::Objects, &negotiated)
}

/// Decodes `stream` offered in pieces of the given sizes (cycled), returning owned frames.
fn decode_in_pieces(
    stream: &[u8],
    limits: FrameLimits,
    pieces: &[usize],
) -> Result<Vec<(FrameKind, Vec<u8>)>, FrameError> {
    let mut decoder = FrameDecoder::new(limits);
    let mut frames = Vec::new();
    let mut offset = 0;
    for size in pieces.iter().cycle() {
        if offset == stream.len() {
            break;
        }
        let mut piece = &stream[offset..(offset + size).min(stream.len())];
        offset += piece.len();
        while !piece.is_empty() {
            let taken = decoder.fill(piece);
            piece = &piece[taken..];
            while let Some(frame) = decoder.next_frame()? {
                frames.push((frame.kind, frame.payload.to_vec()));
            }
            assert!(taken > 0 || piece.is_empty(), "decoder stalled");
        }
    }
    decoder.finish()?;
    Ok(frames)
}

/// Golden stream: preface, a Heartbeat `{}` and an empty-object Checkpoint-kind payload.
const GOLDEN_STREAM: &[u8] = b"PSP1\x00\x00\x00\x03\x07{}\x00\x00\x00\x03\x06{}";

#[test]
fn golden_stream_encodes_and_decodes_identically() {
    let limits = control_limits();
    let mut out = Vec::new();
    encode_preface(&mut out);
    encode_frame(&mut out, FrameKind::Heartbeat, b"{}", &limits).unwrap();
    encode_frame(&mut out, FrameKind::Checkpoint, b"{}", &limits).unwrap();
    assert_eq!(out, GOLDEN_STREAM);
    let expected = vec![
        (FrameKind::Heartbeat, b"{}".to_vec()),
        (FrameKind::Checkpoint, b"{}".to_vec()),
    ];
    assert_eq!(
        decode_in_pieces(GOLDEN_STREAM, limits, &[GOLDEN_STREAM.len()]).unwrap(),
        expected
    );
}

#[test]
fn results_do_not_depend_on_read_boundaries() {
    let limits = control_limits();
    let mut stream = Vec::new();
    encode_preface(&mut stream);
    let payloads: Vec<Vec<u8>> = (0..40u8)
        .map(|index| vec![b'a' + index % 26; usize::from(index) * 97])
        .collect();
    for payload in &payloads {
        encode_frame(&mut stream, FrameKind::Command, payload, &limits).unwrap();
    }
    let whole = decode_in_pieces(&stream, limits, &[stream.len()]).unwrap();
    assert_eq!(whole.len(), payloads.len());
    assert!(
        whole
            .iter()
            .zip(&payloads)
            .all(|((kind, payload), expected)| *kind == FrameKind::Command && payload == expected)
    );
    assert_eq!(decode_in_pieces(&stream, limits, &[1]).unwrap(), whole);
    // Deterministic pseudo-random split sizes (a fixed linear congruential sequence).
    let mut state = 0x2545_f491_u32;
    let sizes: Vec<usize> = (0..257)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 20) as usize % 700 + 1
        })
        .collect();
    assert_eq!(decode_in_pieces(&stream, limits, &sizes).unwrap(), whole);
}

#[test]
fn refuses_a_wrong_preface_as_soon_as_a_byte_differs() {
    let mut decoder = FrameDecoder::new(FrameLimits::handshake());
    decoder.fill(b"PS");
    assert_eq!(decoder.next_frame(), Ok(None));
    decoder.fill(b"Q");
    assert_eq!(decoder.next_frame(), Err(FrameError::BadPreface));
    // Sticky: later bytes are not taken and the error repeats.
    assert_eq!(decoder.fill(b"1"), 0);
    assert_eq!(decoder.next_frame(), Err(FrameError::BadPreface));
    assert_eq!(decoder.finish(), Err(FrameError::BadPreface));
    assert_eq!(
        decode_in_pieces(b"PSP2\x00\x00\x00\x01\x01", FrameLimits::handshake(), &[9]),
        Err(FrameError::BadPreface)
    );
}

#[test]
fn checks_declared_length_before_buffering_the_payload() {
    let mut decoder = FrameDecoder::new(FrameLimits::handshake());
    decoder.fill(b"PSP1\xff\xff\xff\xff");
    assert_eq!(
        decoder.next_frame(),
        Err(FrameError::TooLarge {
            kind: None,
            payload: u32::MAX - 1,
            limit: HELLO_MAX_PAYLOAD,
        })
    );
    assert!(decoder.buffer.capacity() < 64);
}

#[test]
fn bounds_each_kind_at_the_exact_limit() {
    let hello_at = |payload: u32| {
        let mut stream = b"PSP1".to_vec();
        stream.extend_from_slice(&(payload + 1).to_be_bytes());
        stream.push(FrameKind::Hello.byte());
        stream.resize(stream.len() + payload as usize, b' ');
        decode_in_pieces(&stream, FrameLimits::handshake(), &[4096])
    };
    assert_eq!(hello_at(HELLO_MAX_PAYLOAD).unwrap().len(), 1);
    // One byte over is refused from the length alone, before the kind byte is consulted.
    assert_eq!(
        hello_at(HELLO_MAX_PAYLOAD + 1),
        Err(FrameError::TooLarge {
            kind: None,
            payload: HELLO_MAX_PAYLOAD + 1,
            limit: HELLO_MAX_PAYLOAD,
        })
    );
    // On the object path a chunk over its own (smaller) bound is refused with the kind named.
    let limits = objects_limits();
    let chunk = limits.max_payload(FrameKind::ObjectChunk).unwrap();
    assert_eq!(chunk as usize, CHUNK_HEADER_BYTES + CHUNK_SIZE);
    let mut stream = b"PSP1".to_vec();
    stream.extend_from_slice(&(chunk + 2).to_be_bytes());
    stream.push(FrameKind::ObjectChunk.byte());
    assert_eq!(
        decode_in_pieces(&stream, limits, &[stream.len()]),
        Err(FrameError::TooLarge {
            kind: Some(FrameKind::ObjectChunk),
            payload: chunk + 1,
            limit: chunk,
        })
    );
}

#[test]
fn refuses_empty_unknown_and_disallowed_kinds() {
    let handshake = FrameLimits::handshake();
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00\x00\x00", handshake, &[8]),
        Err(FrameError::Empty)
    );
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00\x00\x01\x7f", handshake, &[9]),
        Err(FrameError::UnknownKind(0x7f))
    );
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00\x00\x03\x02{}", handshake, &[11]),
        Err(FrameError::KindNotAllowed(FrameKind::Command))
    );
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00\x00\x03\x01{}", control_limits(), &[11]),
        Err(FrameError::KindNotAllowed(FrameKind::Hello))
    );
}

#[test]
fn reports_streams_that_end_inside_the_preface_or_a_frame() {
    let handshake = FrameLimits::handshake();
    assert_eq!(decode_in_pieces(b"", handshake, &[1]), Ok(Vec::new()));
    assert_eq!(
        decode_in_pieces(b"PSP", handshake, &[1]),
        Err(FrameError::Truncated { buffered: 3 })
    );
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00", handshake, &[2]),
        Err(FrameError::Truncated { buffered: 2 })
    );
    assert_eq!(
        decode_in_pieces(b"PSP1\x00\x00\x00\x03\x01{", handshake, &[3]),
        Err(FrameError::Truncated { buffered: 6 })
    );
}

#[test]
fn takes_at_most_one_maximal_frame_until_frames_are_drained() {
    let mut decoder = FrameDecoder::new(FrameLimits::handshake());
    let flood = vec![0u8; 1 << 20];
    let taken = decoder.fill(&flood);
    assert_eq!(
        taken,
        PREFACE.len() + HEADER_BYTES + HELLO_MAX_PAYLOAD as usize
    );
    assert_eq!(decoder.fill(&flood), 0);
}

#[test]
fn applies_new_limits_to_frames_already_buffered() {
    let mut stream = b"PSP1\x00\x00\x00\x03\x01{}".to_vec();
    stream.extend_from_slice(b"\x00\x00\x00\x03\x07{}");
    let mut decoder = FrameDecoder::new(FrameLimits::handshake());
    assert_eq!(decoder.fill(&stream), stream.len());
    assert_eq!(
        decoder.next_frame().unwrap().unwrap().kind,
        FrameKind::Hello
    );
    decoder.set_limits(control_limits());
    assert_eq!(
        decoder.next_frame().unwrap().unwrap().kind,
        FrameKind::Heartbeat
    );
    assert_eq!(decoder.next_frame(), Ok(None));
    assert_eq!(decoder.finish(), Ok(()));
}

#[test]
fn encoding_refuses_oversize_and_disallowed_frames_without_changing_output() {
    let limits = control_limits();
    let limit = limits.max_payload(FrameKind::Command).unwrap();
    let mut out = b"kept".to_vec();
    let at_limit = vec![b'x'; limit as usize];
    encode_frame(&mut out, FrameKind::Command, &at_limit, &limits).unwrap();
    assert_eq!(out.len(), 4 + 5 + limit as usize);
    out.truncate(4);
    let over = vec![b'x'; limit as usize + 1];
    assert_eq!(
        encode_frame(&mut out, FrameKind::Command, &over, &limits),
        Err(EncodeError::TooLarge {
            kind: FrameKind::Command,
            payload: limit as usize + 1,
            limit,
        })
    );
    assert_eq!(
        encode_frame(&mut out, FrameKind::ObjectChunk, b"x", &limits),
        Err(EncodeError::KindNotAllowed(FrameKind::ObjectChunk))
    );
    assert_eq!(out, b"kept");
}

#[test]
fn object_chunks_have_a_fixed_binary_header_and_raw_bytes() {
    let limits = objects_limits();
    let chunk = ObjectChunk {
        object: Sha256Digest([0xab; 32]),
        index: 0x0102_0304,
        data: b"\x00raw\xff",
    };
    let mut out = Vec::new();
    chunk.encode(&limits, &mut out).unwrap();
    let mut golden = vec![0x00, 0x00, 0x00, 0x2a, 0x10];
    golden.extend_from_slice(&[0xab; 32]);
    golden.extend_from_slice(&[0x01, 0x02, 0x03, 0x04]);
    golden.extend_from_slice(b"\x00raw\xff");
    assert_eq!(out, golden);
    let frame = Frame {
        kind: FrameKind::ObjectChunk,
        payload: &out[5..],
    };
    assert_eq!(ObjectChunk::decode(frame), Ok(chunk));

    let full = vec![7u8; CHUNK_SIZE];
    let mut stream = b"PSP1".to_vec();
    ObjectChunk {
        data: &full,
        ..chunk
    }
    .encode(&limits, &mut stream)
    .unwrap();
    let decoded = decode_in_pieces(&stream, limits, &[1500]).unwrap();
    assert_eq!(decoded[0].1.len(), CHUNK_HEADER_BYTES + CHUNK_SIZE);

    let over = vec![7u8; CHUNK_SIZE + 1];
    assert_eq!(
        ObjectChunk {
            data: &over,
            ..chunk
        }
        .encode(&limits, &mut Vec::new()),
        Err(EncodeError::Invalid(DecodeError::ChunkSize {
            length: CHUNK_SIZE + 1
        }))
    );
    fn decode(payload: &[u8]) -> Result<ObjectChunk<'_>, DecodeError> {
        ObjectChunk::decode(Frame {
            kind: FrameKind::ObjectChunk,
            payload,
        })
    }
    assert_eq!(decode(&[0; 35]), Err(DecodeError::ChunkTruncated));
    assert_eq!(decode(&[0; 36]), Err(DecodeError::ChunkSize { length: 0 }));
    let mut oversize = vec![0; CHUNK_HEADER_BYTES];
    oversize.extend_from_slice(&over);
    assert_eq!(
        decode(&oversize),
        Err(DecodeError::ChunkSize {
            length: CHUNK_SIZE + 1
        })
    );
    assert_eq!(
        ObjectChunk::decode(Frame {
            kind: FrameKind::Heartbeat,
            payload: &out[5..],
        }),
        Err(DecodeError::WrongKind {
            expected: FrameKind::ObjectChunk,
            actual: FrameKind::Heartbeat,
        })
    );
}

#[test]
fn kind_bytes_round_trip() {
    for byte in 0..=u8::MAX {
        if let Some(kind) = FrameKind::from_byte(byte) {
            assert_eq!(kind.byte(), byte);
        }
    }
}
