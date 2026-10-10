# SPEC-009 dependency shortlist for approval

Status: **Research for the user's decision, 2026-10-08. The user approved the shortlist the same day (D7); only `mdns-sd` has been added to a `Cargo.toml` and the lockfile so far (update note below).** Requirements D6 proposes `rustls`, `rcgen` and `mdns-sd`; [ADR-002](adrs/002-self-signed-pinned-identity-and-pairing.md) records why. AGENTS.md requires the user's approval for new dependencies with exact versions and licenses; D5 limited the authorized P0 start to the dependency-free codec.

**Update 2026-10-08 (`mdns-sd` added, D7):** `mdns-sd` is now a dependency of `peer-spec-core`, pinned `=0.21.4` with default features off, recorded in `supply-chain/approvals.toml`. 0.21.4 (released 2026-09-21) is the newest release at least two weeks old; 0.21.5 (2026-10-04) fixes monotonic timers, cache TTLs after system sleep, the IP-check interval and a multicast-join retry, with no security fix, so it waits for the two-week soak. `Cargo.lock` gained exactly `mdns-sd`, `flume` 0.12.0, `spin` 0.9.9, `if-addrs` 0.15.0 and `socket-pktinfo` 0.4.1; `cargo deny 0.20.2` through `scripts/dependency-gate.py cargo` reports advisories, bans, licenses and sources ok. The other shortlist crates are still not added by this change. Behaviour found in the source that matters for review: the library joins the multicast group on every interface when its thread starts (the core then disables all and enables only admitted interfaces before any query or announcement), it swallows socket errors unless its `logging` feature is on, it collapses duplicate TXT keys before the caller sees them, and its browse queue blocks the library thread when full (the core drains it and drops the receiver before shutdown).
Status: **Approved by the user under D7 on 2026-10-08; the identity and TLS crates were added the same day (final versions below).** The research text that follows is kept as written for the decision. `mdns-sd` is added by the discovery lane.

How this was checked: crates.io metadata and owners, the downloaded crate sources in the local cargo registry (`cargo generate-lockfile` in a scratch crate outside the repository, with the exact versions and feature sets below), `cargo tree` per target (`x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`), the repository's `Cargo.lock`, and `cargo deny 0.20.2` against the RustSec database (fetched 2026-10-08) with the repository's licence allowlist (advisories, bans and sources passed; licences passed for every dependency, the scratch crate itself being unlicensed). **Not done:** a build on any target, a run of `scripts/dependency-gate.py` on the real workspace, or any runtime test. The repository's Rust is 1.98.1; every MSRV below is lower.

## Final selection (2026-10-08, identity and TLS lane)

| Crate | Version | Features | License | Built new |
|---|---|---|---|---|
| `rustls` | 0.23.45 | default off; `ring`, `std` (no `tls12`, `logging`, `aws_lc_rs`) | Apache-2.0 OR ISC OR MIT | no (was build-only, now shipped) |
| `ring` | 0.17.14 | default (`alloc`, `dev_urandom_fallback`), as rustls and rcgen enable them | Apache-2.0 AND ISC | no (now shipped) |
| `rcgen` | 0.14.10 | default off; `crypto`, `ring`, `zeroize` (no `pem`) | MIT OR Apache-2.0 | yes, with `yasna` 0.6.0 |
| `zeroize` | 1.9.0 | default off; `alloc` | Apache-2.0 OR MIT | no (already shipped through rustls-pki-types; the locked 1.9.0 kept instead of 1.9.1) |
| `windows-sys` | 0.61.2 | adds `Win32_Security_Credentials` | MIT OR Apache-2.0 | no |

`rustls-webpki` 0.103.15 and `rustls-pki-types` 1.15.1 are used through rustls' re-exports (`rustls::server::ParsedCertificate`, `rustls::pki_types`), so neither is a direct dependency. Release ages: rustls 2026-09-14, rcgen 2026-08-28, ring 2025-03-11. Cargo additionally locks optional dependencies of `rcgen` and `yasna` that this feature set does not build (`x509-parser`, `asn1-rs` and its derive crates, `der-parser`, `oid-registry`, `num-bigint`, `num-integer`, `bit-vec` 0.9.1, `data-encoding`, `lazy_static`, `rusticata-macros`, `synstructure`). `python scripts/dependency-gate.py cargo` (cargo-deny 0.20.2) passed advisories, bans, licences and sources on the workspace. The macOS Keychain route and the Linux store remain open (questions 5 and 6).

## What the gate requires

From [SPEC-008 ADR-005](../SPEC-008-tauri-desktop/adrs/005-dependency-gate.md), `supply-chain/policy.toml`, `deny.toml` and `supply-chain/approvals.toml`:

- Class first. A crate compiled into the app is **shipped** and its licence must be on the allowlist (Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2/3-Clause, CC0-1.0, ISC, MIT, MPL-2.0 unmodified, Unicode-3.0, Zlib). GPL, AGPL, LGPL, SSPL, BUSL and non-commercial licences fail.
- Source and pin: crates.io registry only (no git, no foreign registry), an exact version in the lockfile (the workspace pins with `=x.y.z`), `yanked = "deny"`, no unresolved RustSec advisory (each ignore needs an id and reason).
- Record: every direct dependency, and notable transitive ones, gets an entry in `supply-chain/approvals.toml` before installation (name, ecosystem, version, class, license, source, maintenance, purpose, approval). D27 gives standing approval to MIT, Apache-2.0, BSD-2/3-Clause, ISC or Zlib crates that pass the gate and are actively maintained; AGENTS.md and D6 still ask for your approval of these three.
- Checks: `python scripts/dependency-gate.py cargo` (cargo-deny with `deny.toml`) and `consistency`; notices and the CycloneDX SBOM are generated per release; a lawyer chosen by the user reviews the final inventory before the first public release.

## Shortlist

All crates are on crates.io, MIT or Apache-2.0 or ISC compatible, and need no async runtime. "New" means not in `Cargo.lock` today. Versions are the latest stable on 2026-10-08.

| Crate | Version | License | Class | Why | MSRV | Crates it adds |
|---|---|---|---|---|---|---|
| `rustls` | 0.23.45, `default-features = false`, features `ring`, `std`, `logging` | Apache-2.0 OR ISC OR MIT | shipped (locked today as build-only via `ureq`) | TLS 1.3 server and client over `std::net::TcpStream` with a blocking API, custom certificate verifiers for pinning, `export_keying_material` for the pairing code. Omitting `tls12` makes it TLS 1.3 only. Needs 0.23.45 or later for RUSTSEC-2026-0285 | 1.71 | about 11 including `ring`, `rustls-webpki`, `rustls-pki-types`, `subtle`, `zeroize`, `once_cell`, `log`; all already locked |
| `ring` (direct) | 0.17.14 | Apache-2.0 AND ISC | shipped (locked today as build-only) | The crypto provider for rustls and the source of HMAC-SHA-256 (`ring::hmac`) and the system random generator for the pairing code and nonces, so no separate `hmac`/`rand` crate is needed | 1.66 | none beyond rustls' set |
| `rustls-webpki` (direct) | 0.103.15 | ISC | shipped (locked today as build-only) | Parses a peer certificate to take its SubjectPublicKeyInfo for the key pin (`EndEntityCert` and `Cert::subject_public_key_info`), which rustls does not expose | 1.71 | none (already in rustls' set) |
| `rcgen` | 0.14.10, `default-features = false`, features `crypto`, `ring` | MIT OR Apache-2.0 | shipped | Generates the key pair and the self-signed certificate once per installation; `KeyPair::serialize_der` gives the PKCS#8 bytes for the credential store | 1.88 | 2 new: `rcgen`, `yasna`; `time`, `ring`, `pki-types` and the rest are locked |
| `mdns-sd` | **0.21.4** (final, see the update note above; 0.21.5 was the latest on 2026-10-08), `default-features = false` | Apache-2.0 OR MIT | shipped | DNS-SD advertise and browse for `_peerspec._tcp` on Windows, macOS and Linux with one implementation; runs its own `std::thread` daemon and `flume` channels, no async runtime; `enable_interface` and `disable_interface` restrict it to chosen interfaces | 1.71 | 5 new: `mdns-sd`, `flume`, `spin`, `if-addrs`, `socket-pktinfo`; `mio`, `socket2`, `fastrand`, `lock_api` are locked |
| `zeroize` (direct, optional) | 1.9.1 (locked as 1.9.0 today) | Apache-2.0 OR MIT | shipped | Wipes key bytes after a handshake (ADR-002); already a transitive dependency of rustls and rcgen | 1.85 | none |
| `windows-sys` features | 0.61.2 (existing), add `Win32_Security_Credentials` | MIT OR Apache-2.0 | shipped | `CredWriteW`, `CredReadW`, `CredDeleteW`, `CredFree` for Windows Credential Manager. `Win32_Foundation` and `Win32_Security` are already enabled in `peer-spec-core` | n/a | none |
| `security-framework` (macOS only, optional) | 3.7.0, `default-features = false` | MIT OR Apache-2.0 | shipped | Keychain access without hand-written unsafe FFI | 1.85 | 2 new: `security-framework`, `security-framework-sys`; `core-foundation`, `core-foundation-sys`, `bitflags` are locked |

Total for the three requested crates plus their direct helpers: **7 new crates** (`rcgen`, `yasna`, `mdns-sd`, `flume`, `spin`, `if-addrs`, `socket-pktinfo`) across all three targets, with `security-framework` adding 2 on macOS. The three libraries reach 31 distinct crates over the three targets (11 to 14 per library on one target); 24 of them are already locked.

Count notes: the probe resolved `cfg-if` 1.0.5, `libc` 0.2.190 and `zeroize` 1.9.1, where the repository locks 1.0.4, 0.2.189 (pinned `=0.2.189` in the workspace) and 1.9.0; the workspace pins win and these are version selections, not new crates. `pem` is off because `rcgen` runs without its `pem` feature.

## Crypto provider: `ring` or `aws-lc-rs`

| | `ring` 0.17.14 | `aws-lc-rs` 1.18.1 (with `aws-lc-sys` 0.45.0) |
|---|---|---|
| License | Apache-2.0 AND ISC | ISC AND (Apache-2.0 OR ISC); `aws-lc-sys` ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0); all on the allowlist |
| Build on Windows MSVC | A C compiler (MSVC) only. The packaged crate ships pregenerated assembly objects, so no NASM and no Perl; it already builds in this workspace as a build-time dependency | `aws-lc-sys` compiles a large C library (the crate source is about 69 MB). It needs a C compiler, may use CMake as a fallback, and needs NASM on x86_64 Windows unless the `prebuilt-nasm` feature is used (rustls' `aws_lc_rs` feature enables it). Not built here |
| macOS and Linux | C compiler | C compiler, CMake possibly |
| Maintenance | Last release 2025-03-11. The author announced an indefinite hiatus in February 2025 and handed access to the rustls team, which committed to security-only maintenance for the foreseeable future (RUSTSEC-2025-0007, withdrawn) | Active, AWS; releases every few weeks in 2026 |
| RustSec | RUSTSEC-2025-0009 (AES overflow panic, fixed in 0.17.12; not in use here). No open advisory for 0.17.14 | Five advisories on `aws-lc-sys` in 2026 (RUSTSEC-2026-0044 to 0048), all fixed in 0.38/0.39 and earlier than 0.45.0 |
| Pros | Smallest and simplest build on all three targets; already exercised in this workspace | Faster development, FIPS option, rustls' default |
| Cons | Maintenance mode: new primitives and non-security fixes are unlikely | Heavier toolchain on Windows (the primary target, D3), longer builds, larger notices |

**Recommendation: `ring`.** It builds with the toolchain the Windows row of AGENTS.md already requires, adds no crate that is not already locked, and rustls takes the provider as an explicit value (`rustls::crypto::ring::default_provider()` with `ClientConfig::builder_with_provider`), so moving to `aws-lc-rs` later is a feature and constructor change that does not touch the protocol. The risk to accept is ring's security-only maintenance. Choose `aws-lc-rs` instead if you value an actively developed provider over a simpler Windows build.

## Records for `supply-chain/approvals.toml` (to add only after approval)

```toml
[[dependency]]
name = "rustls"
ecosystem = "cargo"
version = "0.23.45"
class = "shipped"
license = "Apache-2.0 OR ISC OR MIT"
source = "crates.io; direct dependency of peer-spec-core with default features off and features ring, std, logging (TLS 1.3 only). Already locked as a build-only dependency of ureq <- download-cef; becomes shipped. Brings ring, rustls-webpki, rustls-pki-types, subtle, zeroize, once_cell, log"
maintenance = "rustls project (ctz, djc, cpu; ISRG/Prossimo funded); the most used pure-Rust TLS library; 0.23.45 released 2026-09-14, about monthly releases"
purpose = "Core-owned TLS 1.3 for LAN collaboration (SPEC-009 D6, protocol section 2)"
approval = "pending the user's approval"

[[dependency]]
name = "ring"
ecosystem = "cargo"
version = "0.17.14"
class = "shipped"
license = "Apache-2.0 AND ISC"
source = "crates.io; direct dependency of peer-spec-core; already locked as a build-only dependency of rustls"
maintenance = "briansmith, with the rustls team providing security-only maintenance since February 2025; 0.17.14 released 2025-03-11"
purpose = "rustls crypto provider; HMAC-SHA-256 and system randomness for the pairing code and nonces"
approval = "pending the user's approval"

[[dependency]]
name = "rustls-webpki"
ecosystem = "cargo"
version = "0.103.15"
class = "shipped"
license = "ISC"
source = "crates.io; direct dependency of peer-spec-core; already locked as a dependency of rustls"
maintenance = "rustls project; 0.103.15 released 2026-08-21; RUSTSEC-2026-0049, 0098, 0099 and 0104 are all fixed by 0.103.13"
purpose = "Read the SubjectPublicKeyInfo of a peer certificate for the key pin"
approval = "pending the user's approval"

[[dependency]]
name = "rcgen"
ecosystem = "cargo"
version = "0.14.10"
class = "shipped"
license = "MIT OR Apache-2.0"
source = "crates.io; direct dependency of peer-spec-core with default features off and features crypto, ring. Brings yasna 0.6.0 (MIT OR Apache-2.0); pki-types, ring, time are locked"
maintenance = "rustls organisation (est31 and the rustls publishers); 0.14.10 released 2026-08-28; no RustSec advisories"
purpose = "Generate the device key pair and self-signed certificate (SPEC-009 D6)"
approval = "pending the user's approval"

[[dependency]]
name = "mdns-sd"
ecosystem = "cargo"
version = "0.21.4"
class = "shipped"
license = "Apache-2.0 OR MIT"
source = "crates.io; direct dependency of peer-spec-core with default features off. Brings flume 0.12.0 (Apache-2.0/MIT), spin 0.9.9 (MIT), if-addrs 0.15.0 (MIT OR BSD-3-Clause), socket-pktinfo 0.4.1 (MIT); mio, socket2, fastrand, lock_api are locked"
maintenance = "keepsimple (single maintainer); crate since 2021, about 5.9 million downloads, 0.21.x releases roughly weekly since August 2026; 0.x API; no RustSec advisories"
purpose = "DNS-SD advertisement and browsing of _peerspec._tcp on Windows, macOS and Linux (SPEC-009 D6, protocol section 2.3)"
approval = "pending the user's approval"
```

`windows-sys` already has a record; the new feature `Win32_Security_Credentials` needs only a mention in its entry. `security-framework`, if chosen, gets a record like the others (MIT OR Apache-2.0, kornelski and djc).

## Credential stores without new crates

| OS | Route | Needed |
|---|---|---|
| Windows | Credential Manager through `windows-sys`: `CredWriteW` (generic credential, `CRED_TYPE_GENERIC`, persist `CRED_PERSIST_LOCAL_MACHINE`), `CredReadW`, `CredDeleteW`, `CredFree`, all in `advapi32.dll` | Add the feature `Win32_Security_Credentials` (it needs `Win32_Foundation` and `Win32_Security`, already on). A credential blob holds at most 2,560 bytes, enough for a PKCS#8 P-256 key (about 140 bytes). Items are protected by DPAPI for the user; any process of the same user can read them. `Win32_Security_Cryptography` (`CryptProtectData`) is not needed |
| macOS | Keychain through the Security framework: `SecItemAdd`, `SecItemCopyMatching`, `SecItemUpdate`, `SecItemDelete` | Either hand-written `extern "C"` declarations plus `core-foundation-sys` (already locked through other crates, but it would become a direct dependency) or the `security-framework` crate (2 new crates, less unsafe code, 3.7.0). I recommend the crate; the choice is yours. Whether the native app and the Tauri app can share one item depends on signing and access groups (REQ-074.5) and is a P0 finding |
| Linux | Secret Service over D-Bus | D6 does not name it (OQ-6). The `secret-service` 5.2.0 crate (MIT OR Apache-2.0, MSRV 1.87) with feature `rt-async-io-crypto-rust` adds about 14 crates (RustCrypto `cbc`, `hkdf`, `hmac`, `num-*`) on top of `zbus`, which is already locked for Linux through Tauri plugins, but it brings an async stack. Without a running Secret Service, hosting and joining are unavailable on Linux. Decide when Linux enters the proof matrix (last, D3) |

## Async runtime and threads

None of `rustls`, `rcgen`, `ring` or `mdns-sd` needs an async runtime. `rustls` runs over a blocking `std::net::TcpStream` (`Connection` with `read_tls`/`write_tls` or `StreamOwned`); the session runtime keeps one thread per connection path with bounded queues, as the design requires. `mdns-sd` starts its own daemon thread and uses `flume` channels (its `async` feature, disabled here, only adds `Future` support). `tokio` is in the lockfile for Tauri and is not used by the core.

Two behaviours to prove in P0: `mdns-sd`'s `ServiceDaemon::new` must be created lazily, because REQ-043 forbids any discovery browser or advertisement while Collaboration is disabled; and its multicast sockets must follow the chosen interfaces (`enable_interface`/`disable_interface`).

## Risks and questions for you

1. **Approve the three requested crates and their direct helpers** (`ring`, `rustls-webpki`, optional `zeroize`) as listed? The class change of `rustls`, `ring` and `rustls-webpki` from build-only to shipped adds their licence texts to the product notices (ring bundles ISC and Apache-2.0 files plus code from `once_cell`).
2. **`ring` or `aws-lc-rs`?** Recommendation `ring` (simplest Windows build, maintenance mode); see the table.
3. **`mdns-sd` maturity.** One maintainer, 0.x, many recent releases. The alternative with no new crate is each OS's own DNS-SD (Windows `DnsServiceRegister`/`DnsServiceBrowse` through `windows-sys`, macOS Bonjour, Linux Avahi), which is three implementations behind one core interface. Keep `mdns-sd` for the proof and decide after the Windows firewall and multicast tests (Windows has its own mDNS responder, so sharing UDP port 5353 is something to test, not assume).
4. **Certificates or raw public keys (OQ-10).** Dropping the self-signed certificate for RFC 7250 raw public keys would remove `rcgen` and `yasna`; D6 chose certificates.
5. **macOS Keychain route:** `security-framework` (2 crates) or hand-written FFI.
6. **Linux store (OQ-6):** `secret-service` (about 14 crates, async stack) or defer Linux hosting.
7. **Pinning the update discipline.** Exact pins (`=0.23.45`) mean a rustls security release needs a deliberate bump; RUSTSEC-2026-0285 shows the cadence.
8. **Elliptic curve (OQ-5):** ECDSA P-256 is assumed; Ed25519 works with both `rcgen` and `ring` too.
