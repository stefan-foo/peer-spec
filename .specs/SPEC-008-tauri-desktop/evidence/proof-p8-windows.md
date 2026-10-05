# Proof P8 — Provider executable resolution (windows)

| Field | Value |
|---|---|
| Proof | P8 |
| Date | 2026-10-05 11:01 UTC |
| Build commit | `a069db3bdc74987cd3bca9505d56ff79a40aef78` (`scripts/proof.py` matches this commit; 34 other uncommitted path(s) in the checkout) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Target triple | x86_64-pc-windows-msvc |
| Codex on PATH | not launched (shims only) |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Enumerate candidates in the design §5.5 order without a shell for target triple `x86_64-pc-windows-msvc`: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, official installer locations (MSIX packages newest first), `PATH` (absolute entries, quotes stripped; on Windows only `.exe`), then npm package layouts resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.
2. For each existing candidate: classify it by header bytes only, including the PE machine type (x64 vs arm64) against the target; record the identity (size, mtime, SHA-256); run `--version`; then decide config loading with three `features list` runs: a temporary `CODEX_HOME` with an empty `config.toml` (baseline), one with invalid TOML (must fail with a config error, proving the file is read), and the user's own environment. The user's `~/.codex` is only read, never written.
3. Record `.cmd`, `.bat`, `.ps1` and extensionless shims on `PATH` without executing or reading them.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Codex desktop app package (MSIX `OpenAI.Codex`): `C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.160.0; loads the user's config (PE machine 0x8664 (x86_64); reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) and loads the user's configuration); identity: 326872368 bytes, mtime 2026-10-03T22:56:08Z, sha256 37762753b554982e; helpers: rg.exe, rg, codex-command-runner.exe, codex-windows-sandbox-setup.exe | yes |
| Standalone installer (assumed `%LOCALAPPDATA%\Programs\OpenAI\Codex`): `%USERPROFILE%\AppData\Local\Programs\OpenAI\Codex\codex.exe` | absent, or a native executable for the target (config state recorded) | absent | yes |
| npm package layout (@openai/codex-win32-x64): `%USERPROFILE%\AppData\Roaming\npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.144.6; **cannot load the user's config** (PE machine 0x8664 (x86_64); reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) but the user's configuration fails to load: exit 1: Error: %USERPROFILE%\.codex\config.toml:70:1: invalid type: map, expected a boolean Caused by: invalid type: map, expected a boolean in `features`); identity: 341225264 bytes, mtime 2026-07-20T22:58:54Z, sha256 4b76ded066d02391; helpers: codex-resources, codex-path | yes |
| Shims on `PATH` | listed, never executed or parsed | `%USERPROFILE%\AppData\Roaming\npm\codex.cmd`, `%USERPROFILE%\AppData\Roaming\npm\codex.ps1`, `%USERPROFILE%\AppData\Roaming\npm\codex` | yes |
| First native candidate in resolution order | native for the target and proven to load the user's configuration | Codex desktop app package (MSIX `OpenAI.Codex`) codex-cli 0.160.0, loads the user's config | yes |

## Notes

- Resolution launches the native binary in place beside its helpers; `.cmd`/`.bat`/`.ps1` shims are only recorded. The MSIX enumeration sorts installs newest first so the current desktop app wins.
- MSIX install locations are version-stamped (`...\WindowsApps\OpenAI.Codex_<version>_<arch>__<publisher>\`), so a saved path stops existing when the desktop app updates and re-verification of a saved path fails after every update; resolution must re-resolve through the package (`Get-AppxPackage OpenAI.Codex` or its package family) rather than trust the saved path. Observed here: `C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe`.
- A PE machine type that differs from the target (for example an x64 build on an arm64 host, which Windows can emulate) is reported as not native for the target.
- Config-load answers are `unknown` whenever the baseline or the invalid-TOML run is inconclusive; a non-zero plain run alone (for example a build without `features`) is not taken to mean that the configuration cannot be loaded.
- Identity (size, mtime, SHA-256 prefix) is recorded per candidate as design §5.5 requires, so a saved path can be re-verified against the resolved executable.

## Decision

1 candidate(s) are native and proven to load the user's configuration. The resolution order selects a native executable that loads the user's configuration first.
