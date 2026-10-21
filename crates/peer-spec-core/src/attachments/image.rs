//! Recognises the image types providers read (PNG, JPEG, GIF, WebP) by their magic bytes and
//! reads their pixel size from the header. Small, bounded parsers over the bytes in memory; no
//! pixel data is decoded.

/// The type and pixel size of a recognised image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ImageHeader {
    pub(super) media_type: &'static str,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// `None` when the bytes are not one of the image types; `Some(Err(()))` when they start like one
/// but its header is truncated, damaged or names a zero size.
pub(super) fn recognise(bytes: &[u8]) -> Option<Result<ImageHeader, ()>> {
    let (media_type, size) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", png(bytes))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("image/gif", gif(bytes))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        ("image/jpeg", jpeg(bytes))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ("image/webp", webp(bytes))
    } else {
        return None;
    };
    Some(match size {
        Some((width, height)) if width > 0 && height > 0 => Ok(ImageHeader {
            media_type,
            width,
            height,
        }),
        _ => Err(()),
    })
}

fn u16_be(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}

fn u24_le(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 3)?;
    Some(u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16)
}

/// The first chunk is `IHDR`: width and height as big-endian 32-bit values.
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((width, height))
}

/// The logical screen size, which every frame lies within.
fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    Some((u16_le(bytes, 6)?, u16_le(bytes, 8)?))
}

/// Walks the marker segments up to the first start-of-frame and reads its size.
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        // Fill bytes before a marker.
        while *bytes.get(at)? == 0xff {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            // Markers without a segment.
            0x01 | 0xd0..=0xd8 => continue,
            // End of image or start of scan before any frame header.
            0xd9 | 0xda => return None,
            _ => {}
        }
        let length = u16_be(bytes, at)? as usize;
        if length < 2 {
            return None;
        }
        // Start of frame, except DHT (C4), JPG (C8) and DAC (CC), which share the range.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((u16_be(bytes, at + 5)?, u16_be(bytes, at + 3)?));
        }
        at += length;
    }
}

/// The first chunk is the lossy (`VP8 `), lossless (`VP8L`) or extended (`VP8X`) header.
fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " => {
            if bytes.get(23..26)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            Some((u16_le(bytes, 26)? & 0x3fff, u16_le(bytes, 28)? & 0x3fff))
        }
        b"VP8L" => {
            if *bytes.get(20)? != 0x2f {
                return None;
            }
            let b = bytes.get(21..25)?;
            let (b0, b1, b2, b3) = (
                u32::from(b[0]),
                u32::from(b[1]),
                u32::from(b[2]),
                u32::from(b[3]),
            );
            let width = 1 + (((b1 & 0x3f) << 8) | b0);
            let height = 1 + (((b3 & 0x0f) << 10) | (b2 << 2) | ((b1 & 0xc0) >> 6));
            Some((width, height))
        }
        b"VP8X" => Some((1 + u24_le(bytes, 24)?, 1 + u24_le(bytes, 27)?)),
        _ => None,
    }
}
