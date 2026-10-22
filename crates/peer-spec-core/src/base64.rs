//! Base64 encoding (RFC 4648) with the alphabet and padding as parameters: the standard padded form
//! for image blocks that carry their bytes inline (Claude Code's stream-json user message, ACP
//! prompt blocks) and the unpadded URL-safe form of invitations. Encoding only; the workspace has
//! no encoder and adding a dependency needs approval. Decoding stays with its one user
//! (`collaboration::invitation`), whose strictness it owns.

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
