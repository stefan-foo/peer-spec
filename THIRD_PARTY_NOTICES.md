# Third-party notices

Peer Spec ships the local renderer resources and the pinned Rust/SQLite build
listed below. The exact Rust package/version/license inventory is
`vendor/rust-license-inventory.tsv`; the consolidated license and notice text
is `vendor/RUST_NOTICES.txt`. Both are generated from the committed
`Cargo.lock`. The application lock has 120 registry packages and the isolated
UniFFI generator lock has 80 registry packages. Both exact OSV batch audits
returned zero advisory IDs and zero missing license expressions:

- `vendor/rust-osv-audit.txt`
- `vendor/uniffi-generator-osv-audit.txt`
The exact Cargo metadata, OSV query/result JSON, and generator license
inventory used for this review are retained under `vendor/build-metadata/`.
The app bundle copies `RUST_NOTICES.txt` into its third-party notices so every
Rust registry package attribution and license text ships with the app.
The metadata is regenerated with locked offline manifests; its absolute build
directory fields are audit provenance and are not runtime paths.


The build is offline after dependencies are present in Cargo's cache. Runtime
builds do not download crates or JavaScript, start Node, or fetch a renderer
resource.

## Direct Rust dependencies

The application directly pins these crates in `Cargo.toml`:

| Crate | Version | License expression | Responsibility |
| --- | --- | --- | --- |
| `rusqlite` | 0.40.2 | MIT | SQLite access; `bundled` feature is linked to the reviewed vendored SQLite prefix. |
| `pulldown-cmark` | 0.13.4 | MIT | Markdown parsing. |
| `serde` | 1.0.229 | MIT OR Apache-2.0 | Typed Rust/FFI data serialization. |
| `serde_json` | 1.0.151 | MIT OR Apache-2.0 | JSON values at owned boundaries. |
| `sha2` | 0.11.0 | MIT OR Apache-2.0 | SHA-256 source/object identities. |
| `similar` | 3.2.0 | Apache-2.0 | Bounded discussion-anchor diff mapping; only `std` and `text` enabled. No runtime dependencies in the selected feature graph. Cargo additionally locks its optional `bstr` 1.13.1 (MIT OR Apache-2.0), which is included in the license/advisory inventory but is not built. |
| `uuid` | 1.26.1 | Apache-2.0 OR MIT | Stable record identities, feature `v4` (and `serde`). |
| `unicode-normalization` | 0.1.25 | MIT OR Apache-2.0 | NFD/diacritic normalization. |
| `unicode-casefold` | 0.2.0 | MIT/Apache-2.0 | Unicode case folding. Its API is verified, but its generated tables target Unicode 9.0; review that staleness before relying on it for current Unicode behavior. |
| `libc` | 0.2.189 | MIT OR Apache-2.0 | Narrow platform FFI where a concrete boundary requires it. |
| `uniffi` | 0.32.1 | MPL-2.0 | Generated Swift bridge runtime. |
| `rustls` | 0.23.45 | Apache-2.0 OR ISC OR MIT | LAN collaboration TLS 1.3 (SPEC-009); features `ring` and `std` only. Brings `rustls-webpki` 0.103.15 (ISC), `rustls-pki-types` 1.15.1, `subtle` 2.6.1 (BSD-3-Clause) and `untrusted` 0.9.0 (ISC). |
| `ureq` | 3.4.2 | MIT OR Apache-2.0 | Blocking HTTP/1.1 client of the OpenCode 2.x driver, to its server on 127.0.0.1 only; default features off, `json` only (no TLS, no compression). Brings `ureq-proto` 0.6.4, `http` 1.5.0, `utf8-zero` 0.8.1, `base64` 0.23.1, `percent-encoding` 2.3.2 and `log` 0.4.34 (all MIT OR Apache-2.0, already locked). |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | Crypto provider for rustls; SHA-256, HMAC-SHA-256 and system randomness for LAN pairing. |
| `rcgen` | 0.14.10 | MIT OR Apache-2.0 | Generates the LAN device key and self-signed certificate; features `crypto`, `ring`, `zeroize`. Brings `yasna` 0.6.0 (MIT OR Apache-2.0). |
| `zeroize` | 1.9.0 | Apache-2.0 OR MIT | Wipes device-key bytes and pairing secrets after use. |
| `zip` | 9.0.1 | MIT | Reads extension packages (SPEC-022); default features off, `deflate-flate2-zlib-rs` only (no encryption, bzip2, zstd, lzma or time support). Brings `typed-path` 0.12.3 (MIT OR Apache-2.0) and, on macOS, `nix` 0.31.3 (MIT). |
| `toml` | 1.1.6+spec-1.1.0 | MIT OR Apache-2.0 | Parses extension manifests (`plugin.toml`, SPEC-022); features `parse`, `serde` and `std`. Already locked with `toml_parser`, `toml_datetime`, `serde_spanned` and `winnow`. |

The SPEC-022 rows (`zip`, `toml`) were added on 2026-10-25 and are not in the generated files yet either.
The SPEC-009 rows above were added on 2026-10-08; `vendor/rust-license-inventory.tsv`,
`vendor/RUST_NOTICES.txt` and the OSV audit are regenerated from `Cargo.lock` at the next
release inventory and do not list them yet.

The standalone generator in `tools/uniffi-cli` pins UniFFI 0.32.1 with the
CLI feature and has its own lock and audit. Its eight UniFFI crates are MPL-2.0.

## Renderer resources

The packaged resources under `vendor/renderer/vendor` are copied from the
reviewed M0 tree and are pinned by SHA-256 in `vendor/renderer/manifest.json`:

- Mermaid 11.17.2, MIT (`vendor/renderer/licenses/mermaid-LICENSE`). Its reviewed dependency obligations include ELK.js EPL-2.0 and khroma 2.1.0 MIT; corresponding source/license references are retained in `elkjs-LICENSE` and `khroma-license`.
- DOMPurify 3.4.17, Apache-2.0 or MPL-2.0 (`dompurify-LICENSE`, `dompurify-LICENSE-MPL`).
- highlight.js 11.12.0, BSD-3-Clause (`highlight.js-LICENSE`).

The build copies only these audited local resources into the app bundle. HTML,
CSP and renderer host code remain under the native reader target and are not
replaced by vendor JavaScript.

## SQLite

`vendor/sqlite` contains the official SQLite 3.53.4 amalgamation and headers.
SQLite source is public domain. `SOURCE-MANIFEST.txt` records the official
archive URL, archive SHA-256, source SHA3-256/SHA-256, source ID and header
hashes. The `libsqlite3-sys` wrapper license is retained in
`libsqlite3-sys-wrapper-LICENSE`.

The private static prefix is compiled locally by `scripts/prepare-sqlite.sh`
with loadable extensions omitted, thread safety enabled, defensive mode,
trusted schema disabled, default foreign keys, and FULL WAL synchronous mode.
The build exports `LIBSQLITE3_SYS_USE_PKG_CONFIG=1`, `SQLITE3_LIB_DIR`,
`SQLITE3_INCLUDE_DIR`, and `SQLITE3_STATIC`; it never silently selects the
older bundled amalgamation or a host SQLite library.

## License text handling

The source license files in this tree are distributed with the packaged
resources and are included in the app's `Contents/Resources/THIRD_PARTY_NOTICES`
copy. Eleven audited registry archives omitted license/notice files, so
`vendor/RUST_NOTICES.txt` carries canonical SPDX text for `r-efi 6.0.0`,
`rsqlite-vfs 0.1.1`, `unicode-casefold 0.2.0`, and the eight UniFFI 0.32.1
packages (`uniffi`, `uniffi_bindgen`, `uniffi_core`,
`uniffi_internal_macros`, `uniffi_macros`, `uniffi_meta`, `uniffi_pipeline`,
and `uniffi_udl`) together with each exact archived README. Cargo package
license expressions and exact checksums remain tied to the committed lockfiles
and inventory; a release process must keep this notice and inventory
synchronized whenever a dependency lock changes.
