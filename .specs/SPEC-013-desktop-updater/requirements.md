# SPEC-013 — Desktop app updater

Status: **Draft, not authorized (2026-10-16 review): nothing is implemented.** No updater plugin, update check or update-hosting code exists in the repository; the app makes no update requests and a newer release is installed over the existing installation ([installation and upgrade](../../docs/features/installation-and-upgrade.md)). Split from [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) by the user's decision [SPEC-008 D40](../SPEC-008-tauri-desktop/requirements.md#decisions-recorded-with-the-user--2026-10-06). It is delivered after [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) (LAN collaboration) and [SPEC-010](../SPEC-010-claude-code-provider/requirements.md) (Claude Code provider), and after any API work the user adds between them. Prerequisite: the user's hosting decision for the update manifest and artifacts (Q1). Read the [design](design.md) and [tasks](tasks.md).

## Origin and numbering, 2026-10-06

The user decided: "Split the updater into another spec that will be implemented after the peer collab feature. The next step after Windows is the peer-to-peer part of the app. After that Claude Code integration, maybe even some APIs. The updater will come later, as I need to host it somewhere and I'd like the app tested and revised first before hosting anything."

The content below was approved with SPEC-008 on 2026-10-05 and moved here unchanged in substance. Carried requirement clauses and scenarios keep their SPEC-008 IDs (REQ-058.3, REQ-058.5, SCN-179, SCN-232, SCN-233); SPEC-008 marks each one as moved in place. New content has new IDs (REQ-075, SCN-263, SCN-264). Because the hosting decision is open and the app is to be tested and revised first, this specification must be re-reviewed before implementation; the carried text is a starting point, not an approval.

| Carried from SPEC-008 | What moved | Where it is here |
|---|---|---|
| REQ-058.3 | The update clauses: signature verification against the pinned key, TLS manifest from a pinned origin, see and postpone, Linux download-link notice, data directory kept on update. The uninstall and reinstall clause stays in SPEC-008. | REQ-058.3 |
| REQ-058.5 | The update-check parts: update checks as permitted application traffic, and disabling them. No telemetry and the disclosure of provider and web-engine traffic stay in SPEC-008. | REQ-058.5 |
| SCN-179 | The update half ("later receives an update"). The installer half stays in SPEC-008. | SCN-179 |
| SCN-232 | All of it. | SCN-232 |
| SCN-233 | The update-check aspect ("with update checks disabled"). The idle no-connection check stays in SPEC-008. | SCN-233 |
| T5.4 | The task objective. | [T1](tasks.md#t1-updater) |
| D7, D23, D31 | Signed updates (D7), the Linux update notification (D23), the in-app update path for Chromium fixes (D31). | Carried decisions below |
| Design §9.3 | The updater design, DR-21 (quit flow before installing) and DR-37 (signed version, no downgrades). | [Design](design.md) |
| G4, G5 | The updater plugin approval and the updater key. | [Tasks](tasks.md#gates-before-implementation) |

## Decisions

### Recorded with the user — 2026-10-06

| ID | Decision |
|---|---|
| D1 | The updater is a separate specification, delivered after SPEC-009 and SPEC-010 (and possibly API work). The order is SPEC-008 → SPEC-009 → SPEC-010 → possibly APIs → SPEC-013 (SPEC-008 D40). Nothing is hosted until the app is tested and revised and the user decides where to host it. |

### Carried from SPEC-008 (approved 2026-10-05)

| SPEC-008 ID | Carried part |
|---|---|
| D7 | The team pilot was to include signed updates. SPEC-008 now pilots with signed installers only; signed updates are this specification. |
| D23 | Linux (`.deb`) installations receive an in-app notification with a download link instead of updating themselves. |
| D31 | Because Peer Spec ships Chromium (SPEC-008 D29), the in-app update path is how CEF and Chromium security fixes reach installed apps. Whether D31's 14-day rule applies again once updates exist is open (Q3). |

## Terms

| Term | Meaning |
|---|---|
| Update manifest | The document the app fetches to learn the latest version, its artifact URLs and signatures. The Tauri updater does not sign it. |
| Update artifact | The signed package the app downloads and installs. |
| Updater key | The key pair whose public half is embedded in the app and whose private half signs update artifacts. Separate from the platform signing identities (Authenticode, Developer ID, GPG). |
| Release origin | The pinned HTTPS origin serving the manifest and artifacts (Q1). |

## Requirements

### REQ-058: Distribute for team pilots (update clauses carried from SPEC-008)

3. THE app SHALL install an update only after verifying the update artifact's signature against the pinned updater key. The update manifest SHALL be fetched over TLS from a pinned origin. Users SHALL be able to see and postpone updates. Linux installations SHALL be notified with a download link instead of updating themselves. Updating SHALL preserve the data directory. *(Carried from SPEC-008 REQ-058.3; the uninstall clause stays there.)*
5. Update checks SHALL be the only application traffic besides explicit Git network operations, and update checks SHALL be possible to disable. *(Carried from the update-check parts of SPEC-008 REQ-058.5; no telemetry and the disclosure of provider and web-engine traffic stay there.)*

### REQ-075: Install updates safely

1. Installing an update SHALL run the application's quit flow first (active turns, queued and running jobs, Git and source operations, unsaved drafts), with the same warning, bounded stop or drain and cancellation as quitting. Cancelling the quit SHALL cancel the installation. (SPEC-008 DR-21.)
2. THE app SHALL refuse an update whose signed version does not match the manifest's version, and SHALL refuse a version lower than the installed one. (SPEC-008 DR-37.)

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-179 | 058.3 | A pilot release is installed on each target (*update half, carried from SPEC-008*) | A newer release is published and the user receives the update | The update artifact verifies its signature before it installs; the data directory is preserved. |
| SCN-232 | 058.3, 058.5 | An update is available (*carried from SPEC-008*) | The user postpones it, then disables update checks | The app reminds later only while checks are enabled; after disabling, it makes no update request. |
| SCN-233 | 058.5 | The app is idle with update checks disabled and no agent turn (*update-check aspect, carried from SPEC-008*) | Network activity is recorded for ten minutes | The application process makes no connections, as in SPEC-008 without an updater. |
| SCN-263 | 075.2 | The release origin serves a manifest that pairs a higher version with an older, validly signed artifact | The app checks for updates | The update is refused and the installed version is unchanged. |
| SCN-264 | 075.1 | An agent turn is running and a draft is unsaved | The user chooses to install an update | The quit warning lists the turn and the draft; cancelling it leaves the app running and the update uninstalled; confirming stops or drains the work before installation. |

## Out of scope

- Hosting itself: choosing, paying for or operating the release origin is the user's decision (Q1).
- Self-updating Linux formats (AppImage, Flatpak, Snap); SPEC-008 D23 keeps `.deb` only.
- Updating the native macOS app, which is no longer maintained.
- Updating the agent provider (Codex, Claude Code); providers are installed and updated by the user.
- Telemetry, crash reporting and licence or seat checks.

## Open questions for the user

| ID | Question | Why it blocks |
|---|---|---|
| Q1 | **Hosting.** Where are the manifest and artifacts hosted: GitHub Releases (SPEC-008's earlier assumption), another static host, or a private origin per pilot team? Is the repository or release channel public? | The origin is pinned into the app; changing it later needs an update through the old origin. |
| Q2 | **Updater key custody.** Who generates and holds the updater private key, where it is stored (outside the repository; hardware token, password manager or CI secret), how it is backed up, and how it is rotated. | The public key is embedded in shipped apps. A lost key strands every installation on manual reinstalls; a leaked key lets anyone sign an update. |
| Q3 | **Chromium/CEF security cadence.** Once updates exist, does SPEC-008 D31's 14-day rule for high- and critical-severity Chromium fixes apply again, and may such an update be marked so that postponing is limited? | REQ-058.3 lets users postpone any update; a security cadence may need an exception. |
| Q4 | *Closed 2026-10-16:* the native macOS app is no longer maintained, so an update cannot strand it on a shared store. | |
