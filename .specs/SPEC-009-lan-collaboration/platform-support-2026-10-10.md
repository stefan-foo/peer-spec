# SPEC-009 v1 on macOS and Linux: what is missing

Status, 2026-10-10. The v1 collaboration work packages (WP-A to WP-H, see [revision](revision-2026-10-10.md)) and SPEC-010 increment 1 were built and validated on Windows with the Tauri app. This note lists what macOS and Linux still need to do the same. It is a gap list, not authorization to implement.

## Already portable (no platform work)

These parts contain no Windows-specific code and should work unchanged once the app builds and runs on the platform. None of them has been run there yet.

- **Transport and identity.** TLS 1.3 with `rustls`/`ring`, `rcgen` certificates, key pins and pairing codes.
- **Sockets.** Non-blocking sockets with backoff, using `std` only. This is the fix for the Windows socket-timeout corruption.
- **Protocol and the session domain.** Hosting, the replica, the outbox, receipts, Resume and snapshots, presence, people and attribution, peer proposals, and the code-context divergence rule (Git through the core).
- **Storage.** Schema upgrades 19 to 24 are plain SQLite.
- **Discovery.** `mdns-sd` is pure Rust. The VPN and virtual-interface filter already lists the macOS names (`utun`, `awdl`, `llw`, `anpi`, `bridge`) and the Linux names (`docker`, `veth`, `br-`, `virbr`, `wg`, `tailscale`).
- **Tauri UI.** The React screens in `desktop/src/features/collaboration/` (Share, Join, pairing code, avatars, attribution, Retry, divergence warning) and the provider settings.

## Blocker on both: the device key store

`collaboration::identity` keeps the device's private key only in the OS credential store, through `platform::credential_{write,read,delete}`. It never falls back to a file (ADR-002, design "Cross-platform considerations"). Without a store, **Share and Join show "unavailable" with the reason**. Nothing else in collaboration works without it.

| OS | Today | Needed |
|---|---|---|
| macOS | `platform/macos/credentials.rs` returns `CredentialStoreError::Unavailable` | Store the key as a Keychain generic-password item. **Decision needed:** use the `security-framework` crate (new dependency, needs approval, version and license) or write the Security.framework calls by hand. **Decision needed:** whether the native app and the Tauri app share one item, which requires the same signing team and a shared access group. If they don't share it, each app has its own identity, so a colleague pairs each app separately (REQ-074.5). Map a locked or denied Keychain to `CredentialStoreError::Os`. Mirror the Windows unit test (`a_generic_credential_is_written_read_replaced_and_deleted`). |
| Linux | No platform module at all (next section) | Use the Secret Service over D-Bus (OQ-6). **Decision needed:** which crate to use (for example `secret-service` or `zbus`, a new dependency that needs approval). Headless and minimal sessions often have no Secret Service or a locked one. That must show "unavailable" with the reason, never fall back to a file. |

## Linux: the core does not compile yet

`platform/mod.rs` has only `macos` and `windows` modules (plus the shared `unix` code). Linux "arrives as its own submodule (SPEC-008 T1.6)", and a target without a module fails to compile. So on Linux there is no Tauri app at all, and collaboration on Linux first needs the SPEC-008 Linux work:

1. **T1.6 Linux platform module.** It provides:
   - the `linux-v1` file identity (`statx`, filesystem UUID, generation);
   - `openat2` with no-follow;
   - `renameat2` (no-replace and exchange);
   - filesystem kinds;
   - `HOST_OS = Linux`;
   - Codex search locations;
   - the credential store from the table above.
2. **The rest of the SPEC-008 Linux work:**
   - T1.7: identity matrix on ext4, LUKS, btrfs and xfs.
   - T1.14: data directory.
   - T1.15: leases.
   - T0.11: package contents.
   - T1.29: measurements.
3. **Claude Code search.** The Linux arm of `agent/providers/claude/executable.rs` adds nothing beyond `~/.local/bin` and `PATH`. It needs proven package-manager locations, if there are any.
4. **Tauri on Linux.**
   - The app uses CEF on GTK 4 (`crates/peer-spec-desktop/Cargo.toml`).
   - It needs a build-and-run script equivalent to `scripts/run-desktop.ps1`, and the same for preparing CEF and SQLite.
   - The e2e runner (`scripts/e2e`, CDP over CEF) should mostly carry over, but its README lists Linux as untested.
5. **Network.**
   - mDNS port 5353 is shared with `avahi-daemon`; check that both receive announcements.
   - Write help for `ufw`/`firewalld`, which may block the listener ports and multicast. The app explains and never changes firewall rules (REQ-018.4).

## macOS: the Tauri app

The React UI is the same, so the work is platform plumbing and proof:

1. **Keychain.** See the store section above.
2. **Local Network permission.**
   - The bundle needs `NSLocalNetworkUsageDescription` and `NSBonjourServices` = `_peerspec._tcp` in its Info.plist (set through `tauri.conf.json`). The repository has neither key today.
   - Without them, macOS blocks discovery and LAN connections silently.
   - Permission is tied to a stable code signature: ad-hoc builds may ask again after each build, or be denied.
   - Join and Share need help text for a denied permission. `NetworkStatus` already separates "no interface" from "join failed".
3. **mDNS next to `mDNSResponder`.**
   - Check that `mdns-sd`'s own socket on port 5353 coexists with the system responder: announcements must be seen both ways, including by the native app.
   - The alternative is the system DNS-SD API, which would be a new platform primitive.
4. **Build and run script.** A macOS counterpart to `run-desktop.ps1` for the Tauri app, which uses WebKit through wry.
5. **End-to-end tests.** The e2e runner drives CEF over the Chrome DevTools protocol. WebKit has no CDP, so the `share`/`share-join` scenarios can't run on macOS as they are. Choose another driver (for example WebDriver through `tauri-driver`, which is not available on macOS) or a debug-only test bridge. **Decision needed.**

## macOS: the native Swift app

The native app has none of the v1 collaboration surface. The Rust core is shared, so the work is the FFI boundary and SwiftUI screens:

1. **Build it first.**
   - `build-app.sh` has not run since schema 19, so the core changes are unverified on macOS: schemas 19 to 24, `Message.person`/`sync`, `ProposalOrigin`, the `ShareChanged` change notice in `peer-spec-ffi/src/changes.rs`, and the Claude provider.
   - The one Swift edit from WP-E (`ConversationSessionDriver.swift`) has never been compiled.
2. **FFI module.** Add `crates/peer-spec-ffi/src/collaboration.rs`.
   - It maps the Workbench operations the Tauri commands use: share, status, options, access, admit/decline, code, invitation, stop/resume, browse/nearby, join/cancel/leave/reconnect, replica status, open-file presence, profile, `retry_message`, and the WP-G checkout link.
   - It maps their DTOs.
   - It forwards only, with no rules (AGENTS.md boundary).
3. **Attribution in the existing conversation views.**
   - Author names.
   - "Codex · ‹Name›'s agent".
   - "You" for your own messages.
   - Sending… and Not sent — Retry.
   - Only the host deletes a shared discussion.
   - Viewer and Commenter read-only states.
4. **`Features/Collaboration/` (design §144):**
   - Share toolbar button and Share sheet: People with access, roles, General access, Copy invite link, Stop sharing, Apply agent edits automatically.
   - Join… and Join with link.
   - Pairing code sheet.
   - Avatar row.
   - Divergence warning and the checkout-link chooser.
   - Settings → Collaboration switch.
   - Local Network permission help.
   - All of it native SwiftUI, sentence case, following the HIG.
5. **Bundle.** Add `NSLocalNetworkUsageDescription` and `NSBonjourServices` to `scripts/PeerSpecInfo.plist`.
6. **Provider settings parity.** Add Claude Code to the native settings and composer picker (SPEC-010) with the same per-provider layout as WP-S, including every provider being optional.
7. **Tests.**
   - Add `scripts/test-native-collaboration.sh` with drivers in `macOS/PeerSpecAppTests/`.
   - Add a `docs/features/collaboration.md` entry for the native app.

## Validation still owed on both

- **Two physical computers, then five people.** Measure the REQ-041 budgets (comment delivery within 200 ms, join within 3 s) on Windows↔macOS↔Linux and in sessions mixing the native and Tauri apps (design §320).
- **Network conditions.** Firewall prompts and profiles, Local Network denial, missing multicast (the invite-link fallback), and AP isolation.
- **Platform core tests.** `./scripts/test-core.sh -p peer-spec-core collaboration` on macOS. On Linux, an equivalent runs after T1.6, since `test-core.sh` forces `aarch64-apple-darwin`.

## Suggested order

1. **macOS Keychain plus the Tauri app's Info.plist keys.** These are the smallest change that lets Windows↔macOS Tauri sessions run.
2. **The native app.** Build check, FFI module, attribution, then the Collaboration screens.
3. **Linux.** SPEC-008 T1.6 first, then the Secret Service and the Linux Tauri script.

The decisions marked above (Keychain crate and sharing between the two apps, the macOS e2e driver, the Secret Service crate) are the user's to make.
