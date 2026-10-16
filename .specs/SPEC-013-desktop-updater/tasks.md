# Implementation Tasks — SPEC-013 Desktop app updater

## Status, scope and inputs

- Status: **Draft, not authorized; no task started (2026-10-16 review).** Delivered after SPEC-009 and SPEC-010 (D1, SPEC-008 D40). The tasks are carried from SPEC-008 T5.4 and T5.5 and are revised after the design is re-reviewed.
- Inputs: [requirements](requirements.md), [design](design.md), [SPEC-008 tasks](../SPEC-008-tauri-desktop/tasks.md) (T3.5 quit flow, T5.2 packaging, T5.3 signing, T5.5 network discipline).
- Boxes follow SPEC-008: **Implemented** means code written and type-checked; each **Verified on <target>** box means that target's listed tests passed.

## Gates before implementation

- **H1 Hosting decision (user).** The release origin for the manifest and artifacts is chosen and pinned (Q1).
- **H2 Updater key.** The updater key pair exists and its custody is decided (Q2). Carried from SPEC-008 G5.
- **H3 SPEC-008 delivered.** Packaging (T5.2), signing (T5.3) and the quit flow (T3.5) are done on all three targets.
- **H4 Dependency approval.** The Tauri updater plugin passes the gate and is recorded (ADR-005, D27). Carried from SPEC-008 G4.
- **H5 Design re-review.** The user reviews the requirements and design again, including Q3, and authorizes implementation.

## T0 Updater plugin availability

- [ ] Implemented
- Objective: confirm that an updater plugin release exists for the pinned Tauri version and works with the CEF runtime on Windows and the WKWebView runtime on macOS; record the result in `evidence/`. If none exists, return the choice to the user.
- Traceability: design §6.
- Depends on: H4.

## T1 Updater

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective (carried from SPEC-008 T5.4): the Tauri updater with a pinned public key and a pinned HTTPS origin; `requireSignedVersion` enabled and `allowDowngrades` off, so a manifest that pairs a higher version with an older signed artifact is refused (DR-37); postpone and disable; a download link for `.deb` installations. Installation proceeds only after the quit flow (SPEC-008 T3.5, DR-21). The data directory is preserved.
- Traceability: REQ-058.3, REQ-075; SCN-179, SCN-232, SCN-263, SCN-264; REV-20; DR-21, DR-37.
- Depends on: T0, H1–H3, H5.

## T2 Network discipline with update checks

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: extend SPEC-008 T5.5's idle no-connection check to the updater: with update checks disabled the app makes no connection; with them enabled, the only application connections are to the release origin and explicit Git operations. Settings and the documentation name the release origin.
- Traceability: REQ-058.5; SCN-232, SCN-233.
- Depends on: T1.

## T3 Documentation

- [ ] Implemented
- Objective: `docs/features/settings-and-storage.md` describes update checks, postponing, disabling and the Linux notice, with the focused validation command; the release procedure documents signing with the updater key and publishing the manifest.
- Depends on: T2.

## Traceability

| Requirement | Tasks |
|---|---|
| REQ-058.3 | T1 |
| REQ-058.5 | T2 |
| REQ-075 | T1 |

| Scenario | Tasks |
|---|---|
| SCN-179 | T1 |
| SCN-232 | T1, T2 |
| SCN-233 | T2 |
| SCN-263, 264 | T1 |
