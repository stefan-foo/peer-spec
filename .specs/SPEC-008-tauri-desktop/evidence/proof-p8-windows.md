# Proof P8 — Provider executable resolution (windows)

| Field | Value |
|---|---|
| Proof | P8 |
| Date | 2026-10-05 10:10 UTC |
| Build commit | `e24bc2631f8b58a666e66bf37b2d2bd3d0b8f9bc` (uncommitted changes present) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Target triple | x86_64-pc-windows-msvc |
| Codex on PATH | not launched (shims only) |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Enumerate candidates in the design §5.5 order without a shell for target triple `x86_64-pc-windows-msvc`: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, official installer locations (MSIX packages newest first), `PATH` (absolute entries, quotes stripped; on Windows only `.exe`), then npm package layouts resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.
2. For each existing candidate: classify the file by its header bytes only (reparse points / App Execution Aliases and permission errors recorded, not assumed non-native); record the executable identity (size, mtime, SHA-256); run `--version`; and decide whether it reads `~/.codex/config.toml` by comparing `features list` with and without an intentionally invalid `-c` override.
3. Record `.cmd`, `.bat`, `.ps1` and extensionless shims on `PATH` without executing or reading them.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Codex desktop app package (MSIX `OpenAI.Codex`): `C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` | absent, or a native executable (config state recorded) | native; codex-cli 0.160.0; reads config (`features list` succeeds; an invalid `-c` override makes it fail, so config is parsed); identity: 326872368 bytes, mtime 2026-10-03T22:56:08Z, sha256 37762753b554982e; helpers: rg.exe, rg, codex-command-runner.exe, codex-windows-sandbox-setup.exe | yes |
| Standalone installer (assumed `%LOCALAPPDATA%\Programs\OpenAI\Codex`): `%USERPROFILE%\AppData\Local\Programs\OpenAI\Codex\codex.exe` | absent, or a native executable (config state recorded) | absent | yes |
| npm package layout (@openai/codex-win32-x64): `%USERPROFILE%\AppData\Roaming\npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe` | absent, or a native executable (config state recorded) | native; codex-cli 0.144.6; **cannot load config** (`features list` exited 1 (config read but not loadable): Error: %USERPROFILE%\.codex\config.toml:70:1: invalid type: map, expected a boolean Caused by: invalid type: map, expected a boolean in `features`); identity: 341225264 bytes, mtime 2026-07-20T22:58:54Z, sha256 4b76ded066d02391; helpers: codex-resources, codex-path | yes |
| Shims on `PATH` | listed, never executed or parsed | `%USERPROFILE%\AppData\Roaming\npm\codex.cmd`, `%USERPROFILE%\AppData\Roaming\npm\codex.ps1`, `%USERPROFILE%\AppData\Roaming\npm\codex` | yes |
| First native candidate in resolution order | native and reads the user's configuration | Codex desktop app package (MSIX `OpenAI.Codex`) codex-cli 0.160.0, reads config | yes |

## Notes

- Resolution launches the native binary in place beside its helpers; `.cmd`/`.bat`/`.ps1` shims are only recorded. The MSIX enumeration sorts installs newest first so the current desktop app wins.
- `features list` with an invalid `-c` override is used as the config-load probe: the override is merged into the same load that parses `~/.codex/config.toml`, so a failure only under the bad override shows the config file is actually read.
- Identity (size, mtime, SHA-256 prefix) is recorded per candidate as design §5.5 requires, so a saved path can be re-verified against the resolved executable.

## Decision

1 candidate(s) are native and read the user's configuration. The resolution order selects a native executable that reads the user's configuration first.
