# Windows update, end to end — 2026-11-02

Windows 11 Pro 10.0.26200, branch `feature/SPEC-013-installer-updater`. Both installers were built from this branch with a test identity (`productName` "Peer Spec Update Test", `identifier` `local.peerspec.updatetest`, versions 0.1.0 and 0.1.1 set by an overlay configuration), so the developer's own Peer Spec installation was not touched. The feed was signed with the real updater key (D4) by `scripts/update-feed.py` and served by `python -m http.server 8787 --bind 127.0.0.1`. The installed app got the feed through `PEER_SPEC_UPDATE_FEED=http://127.0.0.1:8787/latest.json`.

| Step | Scenario | Result |
|---|---|---|
| `update-feed.py feed` for 0.1.1, then `verify --version 0.1.1` and `--version 0.1.2` | SCN-590 | The real key decrypts and signs; the trusted comment ends `version:0.1.1`. Verify accepts 0.1.1 and refuses 0.1.2 ("signed for version 0.1.1, not 0.1.2"). |
| `Peer Spec Update Test_0.1.0_x64-setup.exe /S /D=%LOCALAPPDATA%\pst-update-install` | REQ-261.2 | Exit 0, per user, no elevation. The Uninstall registry entry reads 0.1.0. The developer's "Peer Spec" entry is unchanged. |
| Launch the installed 0.1.0 with `--data-directory` | SCN-592 | The feed log shows `GET /latest.json` about 60 s after launch, with no interaction. The title bar shows **Update** ([installed-010.png](installed-010.png)), and its dialog shows "Peer Spec 0.1.1 is available" with the notes ([installed-dialog.png](installed-dialog.png)). |
| **Install and restart** | SCN-179, SCN-595, REQ-263.2 | The installer is downloaded (`GET /Peer%20Spec%20Update%20Test_0.1.1_x64-setup.exe`) and verified, and the quit flow ends without a question (nothing was in flight). The old process exits 3 s after the click. The installer runs outside the application job and finishes: 30 s after the click the installed executable is 0.1.1. Peer Spec relaunches as `"…\pst-update-install\peer-spec-desktop.exe" --data-directory …\pst-update-data`, with the same data directory. The registry reads 0.1.1. |
| The feed then announces 0.1.2 with the 0.1.1 installer and signature | SCN-263, SCN-596 | The automatic check of the relaunched 0.1.1 offers "0.1.2". **Install and restart** shows "Could not download the update: The update was signed for version 0.1.1 but the update endpoint announced version 0.1.2…" ([refused.png](refused.png)). The app keeps running at 0.1.1. |
| Quit (close request), then `uninstall.exe /S` | SCN-597 | Exit 0. The program files and the Uninstall entry are removed; the data directory is kept. The developer's own entry and shortcut remain. |

Also on this branch:
- `scripts/package-windows.ps1` (the real identity, version 0.1.0) found the key in `%USERPROFILE%\.peerspec-release` and wrote `.build\release\x86_64-pc-windows-msvc\update-feed\` (`latest.json`, the installer and its `.sig`); `update-feed.py verify --version 0.1.0` accepted it (SCN-590).
- After an independent review, these were fixed: the installer is written before the data directory is released (a write failure keeps storage open and the update ready), and a start failure after the release offers only Quit; statuses carry a revision so an older command answer cannot replace a newer event; a download starts only from an available update, never during a check, and keeps the verified bytes with their update; the switch is read and saved on the core lanes; Later during a download keeps the quit flow from starting. The installed end-to-end run above predates these fixes; the focused tests and the `updates` scenario ran again after them.
- `node scripts/e2e/run.mjs updates` passed against the debug build: Check now, the available state in Settings, the title-bar button and dialog, Later, and the switch kept off across reopening Settings.
- A development build without the override shows the version, a disabled Check now and a disabled switch, and no title-bar button (SCN-591).

Not run:
- SCN-264 (a warning before installing while work is in flight) on the real window. The quit-flow unit tests cover the wording and the order (`npx vitest run src/app/quitFlow.test.ts`).
- SCN-232 and SCN-233 network recordings with checks turned off.
- macOS and Linux.
