//! Base64 encoding and strict decoding (RFC 4648): the standard padded form
//! for image blocks that carry their bytes inline (Claude Code's stream-json user message, ACP
//! prompt blocks and returned render images) and the unpadded URL-safe form of invitations.

/// The standard alphabet (RFC 4648 §4).
pub(crate) const STANDARD: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// The URL and file-name safe alphabet (RFC 4648 §5).
pub(crate) const URL_SAFE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The base64 text of `bytes` in `alphabet`, padded with `=` to a multiple of four characters
/// when `padded`.
pub(crate) fn encode(bytes: &[u8], alphabet: &[u8; 64], padded: bool) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (index, byte)| {
            group | (u32::from(*byte) << (16 - 8 * index))
        });
        // A chunk of n bytes fills n + 1 characters; the rest is padding.
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(
                    alphabet[((group >> (18 - 6 * index)) & 0x3f) as usize],
                ));
            } else if padded {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes the canonical form for the given alphabet and padding. Refuses unused bits and
/// non-alphabet bytes, including whitespace.
pub(crate) fn decode(text: &str, alphabet: &[u8; 64], padded: bool) -> Option<Vec<u8>> {
    let unpadded = if padded {
        let unpadded = text.trim_end_matches('=');
        if !text.len().is_multiple_of(4) || text.len() - unpadded.len() > 2 {
            return None;
        }
        unpadded
    } else {
        text
    };
    let bytes = unpadded.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut values = [64; 256];
    for (value, character) in alphabet.iter().enumerate() {
        values[usize::from(*character)] = value as u32;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
    for chunk in bytes.chunks(4) {
        let mut group = 0;
        for (index, character) in chunk.iter().enumerate() {
            let value = values[usize::from(*character)];
            if value == 64 {
                return None;
            }
            group |= value << (18 - 6 * index);
        }
        let produced = chunk.len() - 1;
        if group & ((1 << (24 - 8 * produced)) - 1) != 0 {
            return None;
        }
        out.extend((0..produced).map(|index| (group >> (16 - 8 * index)) as u8));
    }
    Some(out)
}
