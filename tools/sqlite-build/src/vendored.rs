//! Verification of the vendored amalgamation in `vendor/sqlite` against the reviewed
//! `SOURCE-MANIFEST.txt`. Nothing is compiled unless every check here passes.
//!
//! Checks: SHA-256 of `sqlite3.c`, `sqlite3.h` and `sqlite3ext.h`; SHA3-256 of `sqlite3.c` (the
//! macOS script's check); the version number in `sqlite3.h`; the source ID in `sqlite3.c` and
//! `sqlite3.h`.

use crate::digest::{sha3_256_hex, sha256_hex};
use crate::failure::Failure;
use crate::manifest::Manifest;
use std::fs;
use std::path::Path;

/// Vendored sources whose bytes matched every recorded digest and identity. The verified bytes
/// are kept so the build compiles exactly what was hashed, never a second read from disk.
pub struct VerifiedSources {
    pub source: Vec<u8>,
    pub header: Vec<u8>,
    pub extension_header: Vec<u8>,
    pub version: String,
    pub source_id: String,
    pub c_sha3_256: String,
}

/// Verifies `vendor/sqlite` under `repo`.
pub fn verify(repo: &Path) -> Result<VerifiedSources, Failure> {
    let dir = repo.join("vendor").join("sqlite");
    let manifest = Manifest::read(&dir.join("SOURCE-MANIFEST.txt"))?;
    let source = read_recorded(&dir, "sqlite3.c", "SQLITE3_C_SHA256", &manifest)?;
    let header = read_recorded(&dir, "sqlite3.h", "SQLITE3_H_SHA256", &manifest)?;
    let extension_header = read_recorded(&dir, "sqlite3ext.h", "SQLITE3EXT_H_SHA256", &manifest)?;

    let expected_sha3 = manifest.require("SQLITE3_C_SHA3_256")?.to_ascii_lowercase();
    let actual_sha3 = sha3_256_hex(&source);
    if actual_sha3 != expected_sha3 {
        return Err(Failure::Refused(format!(
            "vendored sqlite3.c SHA3-256 mismatch: expected {expected_sha3}, got {actual_sha3}"
        )));
    }

    let version = manifest.require("SQLITE_VERSION")?.to_string();
    let version_number = manifest.require("SQLITE_VERSION_NUMBER")?;
    if !contains(
        &header,
        format!("SQLITE_VERSION_NUMBER {version_number}").as_bytes(),
    ) {
        return Err(Failure::Refused(format!(
            "vendored sqlite3.h is not SQLite {version} ({version_number})"
        )));
    }
    let source_id = manifest.require("SQLITE_SOURCE_ID")?.to_string();
    for (file, bytes) in [("sqlite3.c", &source), ("sqlite3.h", &header)] {
        if !contains(bytes, source_id.as_bytes()) {
            return Err(Failure::Refused(format!(
                "vendored {file} does not contain the recorded SQLite source ID"
            )));
        }
    }
    Ok(VerifiedSources {
        source,
        header,
        extension_header,
        version,
        source_id,
        c_sha3_256: actual_sha3,
    })
}

/// Reads `file` and refuses it unless its SHA-256 equals the manifest's `key`.
fn read_recorded(
    dir: &Path,
    file: &str,
    key: &str,
    manifest: &Manifest,
) -> Result<Vec<u8>, Failure> {
    let path = dir.join(file);
    let bytes = fs::read(&path).map_err(|error| Failure::io(&path, error))?;
    let expected = manifest.require(key)?.to_ascii_lowercase();
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(Failure::Refused(format!(
            "vendored {file} SHA-256 mismatch: expected {expected}, got {actual}"
        )));
    }
    Ok(bytes)
}

/// Whether `haystack` contains `needle` as a byte substring.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vendored_sources_verify() {
        let repo = Path::new(
            &std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the manifest directory"),
        )
        .join("../..");
        let verified = verify(&repo).expect("vendored SQLite verifies");
        assert!(!verified.source_id.is_empty());
    }
}
