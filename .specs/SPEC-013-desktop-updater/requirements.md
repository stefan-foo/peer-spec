# SPEC-013 — Desktop installer and updater

Status: **Authorized and implemented on Windows, 2026-11-02** (see [tasks](tasks.md) for what was and was not verified). The user asked for "a specification, then implement it for the installer and the updater", without hosting: "I do not yet host application anywhere … I would still like to be able to build the app as I am right now". This revises the draft of 2026-10-06, which was split from [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) by SPEC-008 D40. Its carried clauses keep their IDs. Read the [design](design.md) and [tasks](tasks.md).

## History

- 2026-10-06: split from SPEC-008 (D1). Carried REQ-058.3, REQ-058.5, SCN-179, SCN-232 and SCN-233; added REQ-075, SCN-263 and SCN-264. Waited on hosting (Q1) and key custody (Q2).
- 2026-11-02: the user authorized implementation without hosting and widened the scope to the installer and uninstalling (D2). Q1 no longer blocks: the release origin is a build setting that stays empty until the user chooses a host (D3). Q2 has a working default (D4). New requirements REQ-261 to REQ-264; new scenarios SCN-589 to SCN-597.

## Decisions

### Recorded with the user — 2026-10-06

| ID | Decision |
|---|---|
| D1 | The updater is a separate specification, delivered after SPEC-009 and SPEC-010. Nothing is hosted until the app is tested and revised and the user decides where to host it. |

### Recorded from the user's request — 2026-11-02

| ID | Decision |
|---|---|
| D2 | Implement now. The standalone per-user setup `.exe` stays the way to install. The app checks a remote for updates, installs them itself and can be uninstalled. Building the app needs no host and no key, as before. |
| D3 | **Update feed.** A feed is one static folder: `latest.json` (the Tauri updater's static format) and the signed installers it names. Any HTTPS static host can serve it: a public GitHub Releases page, object storage or a web server. The app's configuration pins the feed URL. The URL is empty until the user chooses a host (Q1); an app without a feed says so and never checks. For testing, the environment variable `PEER_SPEC_UPDATE_FEED` replaces the pinned URL; it can use plain HTTP only on the loopback address. The app always verifies an update against the pinned key. |
| D4 | **Updater key.** The release script uses the key at `%USERPROFILE%\.peerspec-release\updater.key` (outside the repository and OneDrive), or `TAURI_SIGNING_PRIVATE_KEY`. The matching public key is committed in `tauri.conf.json`. A key pair without a password was generated at that path on 2026-11-02. Until the first public release the key can be replaced freely, because no installation depends on it yet. After that release, a lost key forces manual reinstalls. Without a key the script builds the installer as before and skips only the feed. |
| D5 | **Mechanism.** The Tauri updater plugin (`tauri-plugin-updater` 3.0.0-alpha.3, the release for the pinned Tauri 3 alpha) checks, downloads and verifies updates. Only the host's Rust code calls it: no window gets an updater command or permission. On Windows the host starts the installer itself, outside the application job. The plugin would start it inside the app's kill-on-close job, and the app's exit would then end the installer. |
| D6 | **Signed version.** The pinned Tauri CLI (3.0.0-alpha.4, and also alpha.5) does not record the app version in an updater signature. So the release script signs installers itself with `scripts/update-feed.py` (Python standard library only, the same minisign format) and writes the version into the trusted comment. The updater can then require the signed version (REQ-075.2). |
| D7 | **Installed builds only.** Only a build that its installer installed is offered updates; the bundler marks such an executable. A development build from `run-desktop.ps1` shows its version and no update actions, unless `PEER_SPEC_UPDATE_FEED` is set for testing. |
| D8 | **Schedule.** Automatic checks are on by default. The host checks about one minute after launch and then every six hours, never because a view rendered. With automatic checks off, the app makes an update request only when the person selects Check now. The switch is a personal setting on this device, kept in the data directory as `update-checks.json` (no schema change). |
| D9 | **Presentation.** Settings → About → Updates shows the installed version and the update state: up to date, checking, available, downloading, ready or failed. It offers Check now, the automatic-check switch and Install and restart. When an update is available, a compact Update button appears in the main window's title bar. It opens a dialog with the version, its notes, Later and Install and restart. |
| D10 | **Installing.** Install and restart downloads and verifies the update while the app stays usable. It then runs the quit flow with update wording: the same warning, bounded stop and draft saving. Confirming releases the data directory, starts the installer in passive mode (progress only) with relaunch, and exits. Cancelling keeps the verified download for the rest of this session. |
| D11 | **Later.** Later hides the title-bar button for that version until the next launch. Settings still shows the update. Postponing saves nothing. |
| D12 | **Other targets.** A Linux `.deb` installation gets the same notice, with Download instead of Install. Download opens the installer's link in the browser (SPEC-008 D23). On macOS the plugin installs the signed `.app.tar.gz`, then the app restarts. This is best effort and not validated, because no macOS package exists yet. |
| D13 | **Uninstalling** stays the NSIS uninstaller: Windows Settings → Apps → Peer Spec → Uninstall, or `uninstall.exe` in the installation folder. It keeps `~/.peerspec`. Its **Delete the application data** box is unchecked by default; when checked, it removes only the per-user folders and registry keys of the web engine and the installer. The app has no uninstall action of its own. |

### Carried from SPEC-008 (approved 2026-10-05)

| SPEC-008 ID | Carried part |
|---|---|
| D7 | Signed updates for the pilot, now delivered by this specification. |
| D23 | A Linux (`.deb`) installation gets an in-app notification with a download link instead of updating itself (D12). |
| D31 | Updates in the app are how CEF and Chromium security fixes reach installed apps. Q3 stays open. |

## Terms

| Term | Meaning |
|---|---|
| Update feed | The folder that holds `latest.json` and the signed installers it names (D3). |
| Update manifest | `latest.json`: the version, notes, date, and the installer URL and signature for each target. The manifest itself is not signed. |
| Update artifact | The signed installer that the app downloads: `*-setup.exe` on Windows, `.app.tar.gz` on macOS. |
| Updater key | The minisign key pair whose public half is pinned in the app (D4). It is separate from the Authenticode, Developer ID and GPG identities. |
| Installed build | An executable that the bundler marked with its package type (D7). |

## Requirements

### REQ-058: Distribute for team pilots (update clauses carried from SPEC-008)

3. THE app SHALL install an update only after verifying the update artifact's signature against the pinned updater key. The app SHALL fetch the update manifest over TLS from a pinned origin. Users SHALL be able to see and postpone updates. THE app SHALL notify Linux installations with a download link instead of updating them. Updating SHALL preserve the data directory. *(Carried. D3 adds the loopback override for testing; the signature check has no exception.)*
5. Update checks SHALL be the only application traffic besides explicit Git network operations. Users SHALL be able to turn off automatic update checks. *(Carried.)*

### REQ-075: Install updates safely

1. Before installing an update, THE app SHALL run its quit flow, with the same warning, bounded stop or drain and cancellation as quitting. The quit flow covers active turns, queued and running jobs, Git and source operations, and unsaved drafts. Cancelling the quit SHALL cancel the installation.
2. THE app SHALL refuse an update whose signed version does not match the manifest's version. THE app SHALL refuse a version that is not higher than the installed one.

### REQ-261: Build and install without a host

1. Building the app and its installer SHALL need neither an update host nor the updater key. Without the key, the release script SHALL build the installer and report that it skipped the update feed.
2. THE Windows installer SHALL remain one standalone setup executable that installs per user, without administrator rights.
3. WHEN the updater key is available, the release script SHALL also write an update feed folder for the build's version: the signed installer, its signature and `latest.json`.

### REQ-262: Find updates

1. WHILE automatic checks are on, an installed build with a feed SHALL check for updates: shortly after launch and then at a fixed interval. The host SHALL start these checks; rendering a view SHALL never start one.
2. Check now SHALL run one check, whether or not automatic checks are on.
3. A build without a feed, or one that its installer did not install, SHALL show why it cannot update. Such a build SHALL make no update request.
4. WHEN a check finds a newer version, the main window SHALL show it until the person installs it or selects Later. Settings SHALL show it until it is installed.
5. WHEN a check fails, Settings SHALL show the failure and its reason, and other work SHALL continue. Automatic checks SHALL try again at the next interval.

### REQ-263: Install updates

1. Install and restart SHALL download the update and show progress, while the app stays usable. It SHALL then verify the update and run the quit flow (REQ-075.1). After that it SHALL start the installer, which asks no questions and reopens Peer Spec when it finishes.
2. On Windows, the installer SHALL run outside the application's process job, so that the app's exit does not end the installer.
3. WHEN the download or the verification fails, the installed version SHALL stay unchanged, and THE app SHALL show the failure and its reason.

### REQ-264: Uninstall

1. Users SHALL be able to remove Peer Spec through the operating system's list of installed apps or through the uninstaller in the installation folder. Uninstalling SHALL need no administrator rights and SHALL keep the data directory.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-179 | 058.3 | A release is installed | A newer release is published and the user installs it | The app verifies the artifact's signature before installing it; the data directory is preserved. |
| SCN-232 | 058.3, 058.5 | An update is available | The user selects Later, then turns automatic checks off | The title-bar button disappears for this launch; with checks off, the app makes no update request. |
| SCN-233 | 058.5 | The app is idle, automatic checks are off and no agent turn runs | Network activity is recorded for ten minutes | The application process makes no connections. |
| SCN-263 | 075.2 | The feed pairs a higher version with an older installer that has a valid signature | The user installs the announced update | The app refuses the update because the installer is not signed for that version; the installed version is unchanged. |
| SCN-264 | 075.1 | An agent turn is running and a draft is unsaved | The user selects Install and restart | The quit warning lists the turn and the draft. Cancelling leaves the app running and the update not installed but ready. Confirming stops the work, saves the draft and installs. |
| SCN-589 | 261.1 | No updater key exists | The release script runs | The script builds the installer as before and reports that it skipped the update feed. |
| SCN-590 | 261.3 | The updater key exists | The release script runs | The feed folder holds the installer, its `.sig` file and a `latest.json` whose version and signature match the installer. |
| SCN-591 | 262.3 | A development build, or a build without a feed | The person opens Settings → About | Updates shows why this build cannot update; the app makes no update request. |
| SCN-592 | 262.1, 262.4 | An installed build, and a feed with a newer version | The app has run for one minute | The title bar shows Update; Settings → About shows the new version and its notes. |
| SCN-593 | 262.2 | Automatic checks are off | The person selects Check now | One check runs and the app shows its result. |
| SCN-594 | 262.5 | The feed cannot be reached | A check runs | Settings shows that the check failed and why; other work continues. |
| SCN-595 | 263.1, 263.2 | An installed build, with nothing in flight | The person selects Install and restart | The download shows progress and the app closes. The installer shows only progress, then Peer Spec reopens with the new version and the same data. |
| SCN-596 | 263.3 | The feed's signature does not match the installer | The person installs the update | The app refuses the update and shows the reason; the installed version is unchanged. |
| SCN-597 | 264.1 | Peer Spec is installed | The person uninstalls it from Windows Settings → Apps | The program files, shortcuts and registry entries are removed; `~/.peerspec` remains. |

## Out of scope

- Choosing, paying for or operating a host (Q1), and publishing a release.
- Code signing of the installer (Authenticode, SPEC-008 T5.3) and macOS notarization.
- Self-updating Linux formats (AppImage, Flatpak, Snap), release channels (beta, nightly), delta updates and forced updates.
- Updating the agent providers (Codex, Claude Code, OpenCode).
- Telemetry, crash reporting and licence checks.

## Open questions for the user

| ID | Question | State |
|---|---|---|
| Q1 | **Hosting.** Where is the feed served? Options: a public GitHub repository for releases only (the source repository is private, so downloads from its releases need a sign-in), object storage, or a web server. | Open, but it no longer blocks (D3). When decided, set the URL in `plugins.updater.endpoints` of `tauri.conf.json`. |
| Q2 | **Updater key custody.** Keep the generated key? Or replace it before the first public release with a key that has a password, a backup and a documented rotation? | A default is in place (D4); revisit before the first public release. |
| Q3 | **Chromium/CEF security cadence.** Now that updates exist, does SPEC-008 D31's 14-day rule apply again? Can such an update limit postponing? | Open. |
