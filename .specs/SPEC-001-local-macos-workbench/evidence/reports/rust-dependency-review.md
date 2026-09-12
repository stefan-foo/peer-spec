# Peer Spec M0 Rust dependency audit

Date: 2026-09-13

This is a read-only dependency review. Neither Cargo.lock was modified.
The audit artifacts are under `/private/tmp/peer-spec-m0-rust-audit/`.

## Main native lockfile

Input: `/private/tmp/peer-spec-m0-rust/final/Cargo.lock`

- SHA-256: `6756d3abf9ad5eaff814b83db789e2c28202f72a60e2be84755440b1e11b2d5c`
- 102 package stanzas: 100 crates.io registry packages and 2 local workspace crates.
- The local packages are `peer-spec-core` and `peer-spec-ffi`; both use the repository LICENSE.
- Direct registry dependencies are `pulldown-cmark = 0.13.4` (MIT), `rusqlite = 0.40.2` (MIT, `bundled`), and `uniffi = 0.32.1` (MPL-2.0).

### Advisory query

`cargo` and `cargo-audit` are unavailable in this audit shell, so I used the official OSV exact-version batch API rather than implementing advisory matching. The generated request is `osv-querybatch.json`; the response is `osv-results.json`.

```text
POST https://api.osv.dev/v1/querybatch
Content-Type: application/json

100 queries, each with ecosystem=crates.io, exact package name, and exact locked version.
```

Result: 100 response objects, all empty, zero advisory IDs. This is a known-advisory result for the queried OSV/RustSec data; it cannot establish that an undisclosed or not-yet-indexed issue does not exist.

- Response SHA-256: `944db654f4a1bde30f0266bfad6de1f77f99d4db288b2d45764262cb91b25686`

### License/checksum inventory

The official crates.io exact-version endpoints were queried for all 100 registry packages. The inventory is `license-summary.tsv`; the raw responses are in `crates-io-metadata.json`.

- 100/100 metadata responses.
- 100/100 lock checksums matched the crates.io version checksums.
- 0 exact versions yanked.
- No GPL, AGPL, or SSPL expression occurred.

License expression counts:

- `MIT OR Apache-2.0`: 58
- `MIT`: 17
- `MPL-2.0`: 8 (the UniFFI 0.32.1 stack)
- `MIT/Apache-2.0`: 6
- `Apache-2.0 OR MIT`: 5
- `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`: 2
- `MIT OR Apache-2.0 OR LGPL-2.1-or-later`: 1 (`r-efi`; the MIT or Apache-2.0 option is available)
- `Unlicense OR MIT`: 1 (`memchr`)
- `Zlib`: 1 (`foldhash`)
- `(MIT OR Apache-2.0) AND Unicode-3.0`: 1 (`unicode-ident`)

These expressions permit commercial use when their notice, attribution, and
source obligations are met. The eight MPL-2.0 UniFFI crates require preserving
MPL notices and making source available for modifications to MPL-covered files;
this is file-level copyleft and does not by itself prohibit commercial
application distribution. The repository LICENSE covers the local workspace crates.

## Bundled SQLite evidence

The resolved feature set for `libsqlite3-sys = 0.38.2` is:

```text
bundled, bundled_bindings, cc, default, min_sqlite_version_3_34_1, pkg-config, vcpkg
```

The exact crate archive was downloaded from crates.io and saved as
`libsqlite3-sys-0.38.2.crate`:

- Cargo registry checksum and archive SHA-256: `f1d20bef17f513b9b3004532233187769cd072d790971f4e4da0e346eb6401e8`
- `sqlite3/sqlite3.h` defines `SQLITE_VERSION` as `3.53.2`, number `3053002`.
- `SQLITE_SOURCE_ID` is `2026-06-03 19:12:13 d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24`.
- `README.md` independently states the bundled source is SQLite 3.53.2 for rusqlite 0.40.2/libsqlite3-sys 0.38.2.
- `build.rs` compiles the bundled `sqlite3/sqlite3.c`; its flags include `SQLITE_DEFAULT_FOREIGN_KEYS=1`, API armor, FTS3/FTS5, JSON1, RTREE, STAT4, threadsafe mode, and URI support.
- The SQLite amalgamation contains its public-domain notice. The Rust wrapper license is MIT (`LICENSE`). The SQLCipher license file is present in the archive but SQLCipher features are not enabled in the resolved graph.

Maintenance check against crates.io at audit time:

- `libsqlite3-sys` max/max-stable version: `0.38.2`, published 2026-08-08, not yanked; repository `https://github.com/rusqlite/rusqlite`.
- `rusqlite` max/max-stable version: `0.40.2`, published 2026-08-08, not yanked; same repository.
- The crate archive records upstream VCS commit `e88f112bef7899234a497baed5cc3c3d553deeb8`.

## UniFFI generator lockfile

Input: `/private/tmp/peer-spec-m0-rust/final/tools/uniffi-cli/Cargo.lock`

- SHA-256: `e25b9d7256fe37a4532458ab36c32f2e6d6a8a8775f53c4a8bfa37d6e46abf80`
- 81 package stanzas: 80 crates.io registry packages and 1 local tool crate.
- The local tool is `peer-spec-uniffi-bindgen`, covered by the repository LICENSE.
- Its direct dependency is `uniffi = 0.32.1` with the `cli` feature.

The generated request is `generator-osv-querybatch.json`; the response is
`generator-osv-results.json`:

- 80 exact OSV queries and 80 empty response objects.
- Zero advisory IDs.
- Response SHA-256: `6bddd51639e3a15a0cf608b066b4bcdb20a152d213a3ad11f738c5741053edba`.

The crates.io delta metadata for the six packages absent from the main
inventory is `generator-crates-io-metadata.json`:

```text
anstyle 1.0.14       MIT OR Apache-2.0
clap 4.6.6            MIT OR Apache-2.0
clap_builder 4.6.6    MIT OR Apache-2.0
clap_derive 4.6.4     MIT OR Apache-2.0
clap_lex 1.1.0        MIT OR Apache-2.0
strsim 0.11.1         MIT
```

All six checksums match the lockfile and none is yanked. The complete
80-package inventory is `generator-license-summary.tsv`; it has no license
expressions outside those already summarized above.

## Clearance and remaining actions

The exact-version OSV checks found no known advisories in either lockfile, all
registry checksums and license metadata resolved, and the bundled SQLite source
is current at the locked rusqlite/libsqlite3-sys release pair. Native tool
compilation may proceed. Before production redistribution, retain third-party
notices, document MPL-2.0 handling for UniFFI, and include the repository LICENSE.

## SQLite 3.53.2 versus official 3.53.3/3.53.4

Follow-up source review was performed against the official SQLite release logs,
security guidance, release timeline, and 3.53.4 amalgamation:

- [SQLite 3.53.3 release log](https://www.sqlite.org/releaselog/3_53_3.html)
- [SQLite 3.53.4 release log](https://www.sqlite.org/releaselog/3_53_4.html)
- [SQLite 3.53 release timeline](https://sqlite.org/src/timeline?from=version-3.53.0&to=version-3.53.4&to2=branch-3.53&y=ci)
- [SQLite security guidance](https://www.sqlite.org/security.html)
- [Official 3.53.4 download page](https://www.sqlite.org/download.html)

The locked amalgamation is verified as SQLite 3.53.2:

```text
SQLITE_SOURCE_ID: 2026-06-03 19:12:13 d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24
SHA3-256 sqlite3.c: 44fd61b9f93b4155105cb2d80c957ae6c64a8b5bd6ed51a4992f0dbd438e4e11
```

The official release chronology records 3.53.3 on 2026-06-26 and 3.53.4 on
2026-07-24. The exact official 3.53.4 amalgamation was downloaded into
`sqlite-3.53.4/` and its published source hash was reproduced:

```text
SQLITE_VERSION: 3.53.4
SQLITE_SOURCE_ID: 2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
SHA3-256 sqlite3.c: 67f423e9ebbbdc473cbc4772c872ee6b89f31fde4ed0279a5c25d5f65c043a16
```

The official release logs describe the patch releases generally as fixes for
problems in 3.53.0 through 3.53.2/3.53.3, without assigning CVE identifiers.
The official timeline gives concrete fixes that matter to a local persistence
application:

- 3.53.3 fixed crafted hot-journal handling that could otherwise unlink an
  arbitrary file (`9471fa2c9c`), long URI input integer-overflow defenses
  (`a9cea5b555`), a super-journal-name buffer overrun (`aa756c8038`), and
  corrupt page-size handling in read-only WAL/SHM (`9a79ca31ff`). It also fixed
  an ATTACH/backup use-after-free and a malicious recursive-schema stack
  overflow. The sessions, RBU, FTS3/FTS5, and extension-specific fixes in the
  same release are relevant only if those facilities are used or exposed to
  untrusted database content.
- 3.53.4 fixed crash-recovery handling when a process crash leaves a malformed
  super-journal record (`bf70dadc2d`), safer double-to-64-bit-integer
  conversion (`a210f6f939`), and additional malformed-input/OOB validation in
  FTS5, JSONB, RBU, the session module, and related extensions. It also fixed
  the interaction between expression indexes, subtypes, and unary `+`
  (`5d7c6fe1e9`).

These are source-level corruption, memory-safety, and crash-recovery fixes,
not a claim of a published CVE. The current build enables URI handling,
FTS3/FTS5, JSON1, RTREE, and STAT4 in the amalgamation, while the Rust feature
set does not request the session or backup APIs. Core journal/WAL/URI fixes
therefore remain relevant even though many extension fixes may not be reached
by current application behavior.

### Production packaging conclusion

The existing 3.53.2 build is sufficient for the M0 bridge/FFI feasibility probe;
it does not block the native probe result. Production should establish a
3.53.4-or-newer SQLite baseline before release because 3.53.3 and 3.53.4 carry
core crash-recovery and malformed-input fixes that are avoidable to omit. This
conclusion comes from SQLite's own source timeline and hashes, not from the
rusqlite wrapper's latest-version metadata.

The minimal safe packaging candidate, without editing generated crate sources,
is:

1. Build the official 3.53.4 (or newer) amalgamation in a deterministic private
   prefix, preserving the current `libsqlite3-sys` compile flags and verifying
   `sqlite3_source_id()` at runtime.
2. Use the supported linked-library path in `libsqlite3-sys` with
   `LIBSQLITE3_SYS_USE_PKG_CONFIG=1`, `SQLITE3_LIB_DIR=<prefix>/lib`,
   `SQLITE3_INCLUDE_DIR=<prefix>/include`, and `SQLITE3_STATIC=1` (or an
   equivalent private pkg-config file). Remove or explicitly override the
   bundled feature for that production profile so a system fallback cannot be
   selected accidentally; do not replace files inside the crate archive.
3. Re-run the existing WAL/FULL-sync/foreign-key/incremental-vacuum and crash
   recovery probes against the linked 3.53.4 library, and retain the source
   ID/hash in the build record. For database files of uncertain provenance,
   follow SQLite's guidance to disable trusted schema and defensive features as
   the application boundary permits.

The official SQLite source is public domain. The source archive and downloaded
amalgamation are retained only under this disposable audit directory; no
repository or generated dependency source was changed.
