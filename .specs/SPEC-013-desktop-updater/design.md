# Design — SPEC-013 Desktop installer and updater

Status: **Implemented on Windows, 2026-11-02.** Revised from the 2026-10-06 draft (carried from SPEC-008 design §9.3). Inputs: [requirements](requirements.md), [SPEC-008 design](../SPEC-008-tauri-desktop/design.md) (§9 build and release, §7 host), [ADR-005](../SPEC-008-tauri-desktop/adrs/005-dependency-gate.md) (dependency gate), the quit flow (`crates/peer-spec-desktop/src/commands/shutdown.rs`, `desktop/src/app/quitFlow.ts`).

## 1. Scope and per target

| Target | Package | Update artifact | Install path |
|---|---|---|---|
| Windows 11 x64 | NSIS per-user `*-setup.exe` (unchanged) | The same `*-setup.exe`, signed with the updater key | The host verifies it, then starts it outside the application job: `/P /UPDATE /R /ARGS …` (passive, relaunch) |
| macOS 14+ arm64 | `.app` (no `.dmg` yet) | `.app.tar.gz` | The plugin replaces the bundle, then the app restarts. Not validated. |
| Ubuntu 24.04 x64 | `.deb` (not built yet) | None | A notice with Download, which opens the installer's link (D12) |

## 2. Feed and manifest (D3)

The feed is a static folder:

```
latest.json
Peer Spec_0.2.0_x64-unsigned-internal-setup.exe
Peer Spec_0.2.0_x64-unsigned-internal-setup.exe.sig
```

`latest.json` uses the Tauri updater's static format. A Windows entry is written under both `windows-x86_64-nsis` (what an NSIS-marked executable asks for) and `windows-x86_64` (what an unmarked testing build asks for):

```json
{
  "version": "0.2.0",
  "notes": "…",
  "pub_date": "2026-11-02T03:00:00Z",
  "platforms": {
    "windows-x86_64-nsis": { "url": "https://…/Peer%20Spec_0.2.0_x64-unsigned-internal-setup.exe", "signature": "<base64 of the .sig file>" },
    "windows-x86_64":      { "url": "…same…", "signature": "…same…" }
  }
}
```

- The feed URL is pinned in `crates/peer-spec-desktop/tauri.conf.json` → `plugins.updater.endpoints` (empty until Q1). The plugin rejects a non-HTTPS endpoint in release builds.
- `PEER_SPEC_UPDATE_FEED` (testing): the host reads it once at launch. It replaces the endpoints. When it is an `http://` URL on `127.0.0.1`, `[::1]` or `localhost`, the host sets the plugin's `dangerousInsecureTransportProtocol` for this process only. Any other value is logged and ignored, so the pinned configuration applies. The plugin's flag covers the whole process, so the artifact URLs of a loopback feed may also be plain HTTP. Integrity rests on the signature, which is never optional.
- `requireSignedVersion: true` and no `allowDowngrades` (REQ-075.2): the plugin's default comparator accepts only a higher version, and download refuses an artifact whose signed version differs from the manifest's version.

## 3. Key and signing (D4, D6)

- The key file is the Tauri CLI's format (`tauri signer generate`): a base64 text file that holds a minisign secret key, encrypted with scrypt (an empty password is allowed). The public key is the base64 of the minisign public key file; it is pinned in `plugins.updater.pubkey`.
- `scripts/update-feed.py` (standard library only) decrypts the key and signs the installer as minisign does with the prehashed algorithm `ED`: an Ed25519 signature over BLAKE2b-512 of the file, then a global signature over the signature and the trusted comment `timestamp:<unix>\tfile:<name>\tversion:<version>`. It writes the `.sig` file in the CLI's form (base64 of the four-line signature text), copies the installer into the feed folder and writes or merges `latest.json`. `verify` checks a signature against the pinned public key; its tests also verify a signature that the CLI made, which proves the format is compatible.
- `scripts/package-windows.ps1` finds the key: `TAURI_SIGNING_PRIVATE_KEY` (key text or path), else `%USERPROFILE%\.peerspec-release\updater.key`. With a key it writes the feed to `.build\release\x86_64-pc-windows-msvc\update-feed\`. The base URL of the artifacts is `-UpdateBaseUrl`, else the directory of the pinned endpoint, else `http://127.0.0.1:8787/` for local testing. `-UpdateNotes` sets the notes. Without a key the script warns and builds only the installer (REQ-261.1). The Tauri bundler's own `createUpdaterArtifacts` stays off: it would sign without the version.
- The version is the `version` of `crates/peer-spec-desktop/Cargo.toml`. A release bumps it; the updater offers only a higher version.

## 4. Host (`crates/peer-spec-desktop/src/updates.rs`)

The host owns the updater, because it is platform integration (SPEC-008 boundary): the schedule, the plugin, the downloaded bytes and the installer start. The core owns only the person's automatic-check switch (§5).

- **Registration.** `tauri_plugin_updater::Builder::new().build()` is registered in `lib.rs`. Before the context is built, `updates::apply_feed_override` applies `PEER_SPEC_UPDATE_FEED` to the plugin's configuration. No window is granted `updater:*` permissions; the interface uses the host commands below.
- **Support** (`UpdateSupport`): `supported` (with the feed origin and the install method `install` or `download`), `development_build` (no bundle type and no override, D7), or `no_feed`.
- **State** (`UpdateState`, held behind one mutex in the managed `Updates`): `idle`, `checking`, `up_to_date`, `available`, `downloading { downloaded, total }`, `ready`, `installing`, or `failed { stage: check | download | install, message }`. Every state that has an update carries `AvailableUpdate { version, notes, published_at, download_url }`. A check while a download runs, or a download while one runs, joins the running one instead of starting another. The verified bytes stay in memory while the state is `ready` (D10).
- **Status** (`UpdateStatus`): `current_version`, `support`, `state`, `automatic_checks` (the saved switch, or none when the workbench is not open), `last_checked_at` (Unix milliseconds), `postponed_version` and `revision`. After every change the host raises `revision` and emits the status to the main window as the `update-status` event; each command answers the status it emitted, and the interface keeps the status with the highest revision.
- **Schedule** (D8). A host thread wakes once a minute, using a condition variable so that exit stops it promptly. It checks when the build is supported, the workbench is open, the saved switch is on, at least 60 s have passed since launch, and the last check (successful or failed) is six hours old or absent. Each wake reads `update-checks.json` through the core on the interactive lane; the host keeps the value it last read or saved. The thread never starts because of a command a view sends.
- **Commands** (all in `commands/updates.rs`, listed in `names.rs` and granted in `capabilities/main.json`):
  - `update_status() -> UpdateStatus`: reads the saved switch again.
  - `check_for_updates() -> UpdateStatus`: Check now; resolves after the check.
  - `download_update() -> UpdateStatus`: downloads and verifies the update in the state, emitting progress at most every 250 ms; resolves when `ready` or `failed`. It starts only from `available` or a failure that still carries the update, never during a check, and clears Later for that version. The verified bytes are kept together with the update they belong to.
  - `postpone_update() -> UpdateStatus`: Later (D11), held in memory.
  - `set_automatic_update_checks(automatic) -> UpdateStatus`: saves the switch through the core on the mutation lane (§5).
  - `install_update() -> InstallOutcome`: requires `ready`. It writes the installer to a new temporary folder (Windows), releases the data directory as `release_and_quit` does, starts the installer outside the job (`peer_spec_core::launch_outside_application_job`, standard streams closed) and calls `app.exit(0)`. An error means the installer could not be written or the release failed: the update stays `ready` and storage stays open. `not_started { message }` means the start failed after the release: the state becomes `failed { stage: install }` and the interface offers only Quit, because storage is closed. The installer is per user, so it starts without elevation. On macOS it calls the plugin's `install`, then `app.restart()`.
  - `open_update_download() -> ()`: Linux (D12); opens `download_url` in the browser through `external_launch`.
- **Windows installer arguments** follow the plugin: `/P /UPDATE /R`, then `/ARGS` and the current launch arguments, each escaped as the plugin's `escape_nsis_current_exe_arg` does (copied, MIT/Apache-2.0). So a launch with `--data-directory D` relaunches with the same directory. The installer's Restart Manager check closes only processes of the installed `peer-spec-desktop.exe` path.

## 5. Core preference

`peer_spec_core::preferences::UpdateChecksPreference { automatic: bool }` is stored in `update-checks.json` in the data directory. It defaults to on, is read and written like `DesignLookAgainPreference`, and saving publishes `SettingsChanged { area: UpdateChecks }`. The host reads it for the schedule and saves it for `set_automatic_update_checks`; the interface never reads the file separately. The file is personal, so it is not shared with peers and needs no schema change.

## 6. Interface

- `desktop/src/ipc/updates.ts`: typed wrappers and `listenUpdateStatus`.
- `desktop/src/features/updates/`: the status store (the first read plus the event), `UpdatesSection` (Settings → About, D9), `UpdateTitleButton` and `UpdateDialog`.
- **Settings → About → Updates.** A row with the state text and Check now. Then Check for updates automatically (a switch, saved at once). When an update is available: its version, its notes behind a disclosure and Install and restart. While downloading: a progress bar. A failure is shown as an inline notice with the reason. When the support is not `supported`, the switch and Check now are disabled, and a tooltip says why: "Updates are installed only in builds made by the installer." or "This build has no update source."
- **Title bar.** While the state carries an update whose version is not the postponed one, a compact **Update** button appears beside the window controls. It opens `UpdateDialog`: "Peer Spec <version> is available", the notes, Later and Install and restart (Download on Linux).
- **Install and restart** calls `download_update` (the dialog shows progress and can be closed; the download continues). When the status is `ready`, it starts the quit flow with purpose `update`.
- **Quit flow.** `QuitFlow.request(purpose)` takes `"quit"` or `"update"`. For `update`, the warning's message says that installing the update quits Peer Spec. The confirm label is "Stop sessions and update" or "Update anyway", the busy dialog says "Installing the update…", and the last step is `install_update` instead of `release_and_quit`. Keep working cancels; the host keeps the update `ready`. If the person chose Later while the update downloaded, the quit flow does not start.
- About → Privacy names the update feed as the one kind of traffic that Peer Spec itself makes besides Git, and says that it can be turned off.

## 7. Uninstall (D13)

Unchanged NSIS behaviour; documented and checked (SCN-597): the Uninstall entry in Windows Settings → Apps, `uninstall.exe`, the unchecked **Delete the application data** box, and `~/.peerspec` kept.

## 8. Dependencies

`tauri-plugin-updater =3.0.0-alpha.3` with `default-features = false, features = ["rustls-tls"]`: reqwest uses rustls with ring and the platform certificate verifier. There is no aws-lc-rs, no zip support for the old v1 `.zip` artifacts, and no system proxy lookup. It adds hyper-rustls, minisign-verify, rustls-platform-verifier, rustls-native-certs, webpki-root-certs (Linux), schannel (Windows), security-framework, osakit and objc2-osa-kit (macOS), openssl-probe and tokio-rustls. They are recorded in `supply-chain/approvals.toml`. The user's request (D2) authorizes the updater and the dependencies it needs.

## 9. Risks

| Risk | Mitigation |
|---|---|
| A compromised origin serves an old signed build as newer | `requireSignedVersion` with the version in the signature (D6); the plugin compares versions; SCN-263 test |
| The updater key is lost or leaks | Default custody in D4. Replace it before the first public release (Q2). A leaked key lets anyone sign an update for anyone who can serve the pinned feed |
| The installer is ended by the app's exit | Started outside the job (D5); validated by a real update (SCN-595) |
| Tauri 3 alpha plugin changes | Pinned exactly. The plugin is used through four calls (`updater_builder`, `check`, `download`, macOS `install`) |
| Updates are postponed and miss a Chromium fix | Q3 |
| Holding the verified installer in memory (about 180 MB) until restart | Only after the person chose Install, and only for this session |
