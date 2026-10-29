# Windows

Read `scripts/package-windows.ps1`, `crates/peer-spec-desktop/tauri.package-windows.conf.json` and the Windows sections of `docs/features/installation-and-upgrade.md`.

Use a verified current NSIS installer, or build once from the repository root with `pwsh scripts/package-windows.ps1`. `-SkipFrontend` is appropriate only when `desktop/dist` is known current. The script prints the exact output path, normally `%LOCALAPPDATA%\peerspec-target\release\bundle\nsis\Peer Spec_<version>_x64-unsigned-internal-setup.exe`. Do not substitute the debug executable from `run-desktop.ps1` for the installer. Existing approved pinned packaging inputs may be fetched by this script; do not introduce new dependencies.

Discover the actual installed location and launch options from the existing shortcut, running executable or per-user uninstall registration. The default is `%LOCALAPPDATA%\Peer Spec`, but the user can choose another directory. Preserve that choice; do not uninstall first or assume the default is the current target.

Before upgrade, verify the installer with the documented dependency gate and available archive inspection: `python scripts/test-dependency-gate.py`, then `7z l <installer>`. Confirm the containment probe, CEF runtime and third-party notices are present and WebView2 is absent. If required inspection tooling is missing, report it rather than installing a tool without approval.

Close the existing app through its normal UI, retaining unfinished work. Copy the existing program directory to a unique `.build/application-backups/` subdirectory and verify that copy before running the installer. Upgrade over the existing installation using its per-user flow, retaining its directory and preferences. Use computer-use tooling for installer UI decisions; do not allow an installer to force-close active work. Do not use the uninstaller or select data deletion.

Installation replaces program files only. Keep `~/.peerspec`, any `PEERSPEC_HOME` or `--data-directory` override, and app settings intact. Check successful installer completion and the installed executable, probe, CEF and notices, then launch the installed executable or verified existing shortcut and inspect the real app window. Retain the backup; recovering program files does not reverse database migrations on launch.
