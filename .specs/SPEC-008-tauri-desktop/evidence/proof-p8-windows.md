# Proof P8 — Provider executable resolution (windows)

| Field | Value |
|---|---|
| Proof | P8 |
| Date | 2026-10-05 09:18 UTC |
| Build commit | `36020de5588fe62a52015938bb306ba464f196c3` (uncommitted changes present) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Codex on PATH | not launched (shims only) |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Enumerate candidates in the design §5.5 order without a shell: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, official installer locations, `PATH` (on Windows only `.exe` entries), then npm package layouts resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.
2. For each existing candidate: check the file is a native executable by its header, run `--version`, and run `features list` from a neutral directory to see whether it loads the user's `~/.codex/config.toml`.
3. Record `.cmd`, `.bat` and `.ps1` shims on `PATH` without executing or reading them.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Codex desktop app package (MSIX `OpenAI.Codex`): `C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` | absent, or a native executable | native; codex-cli 0.160.0; config loads; helpers: rg.exe, rg, codex-command-runner.exe, codex-windows-sandbox-setup.exe | yes |
| Standalone installer (assumed `%LOCALAPPDATA%\Programs\OpenAI\Codex`): `%USERPROFILE%\AppData\Local\Programs\OpenAI\Codex\codex.exe` | absent, or a native executable | absent | yes |
| npm package layout (@openai/codex-win32-x64): `%USERPROFILE%\AppData\Roaming\npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe` | absent, or a native executable | native; codex-cli 0.144.6; config **does not load**; helpers: codex-resources, codex-path | yes |
| Shims on `PATH` | listed, never executed or parsed | `%USERPROFILE%\AppData\Roaming\npm\codex.cmd`, `%USERPROFILE%\AppData\Roaming\npm\codex.ps1`, `%USERPROFILE%\AppData\Roaming\npm\codex` | yes |
| First candidate in order | native and loads the user's configuration | Codex desktop app package (MSIX `OpenAI.Codex`) codex-cli 0.160.0, config loads | yes |

## Notes

- Launching the npm platform binary directly versus through `bin/codex.js` (0.144.6): the launcher only sets `CODEX_MANAGED_PACKAGE_ROOT` and `CODEX_MANAGED_BY_NPM=1` and adds nothing to `PATH`. `codex doctor --json` run both ways differed only in install context and update target; the binary finds `codex-resources` and `codex-path` beside itself either way.
- On this host `PATH` has only npm shims (`codex`, `codex.cmd`, `codex.ps1`) and no `codex.exe`; the Codex desktop app (Store package) adds App Execution Aliases for helpers but none for `codex.exe`.
- `%LOCALAPPDATA%\OpenAI\Codex\bin\<hash>\` holds older copies extracted by the desktop app (0.153.4 here); it is an app-internal cache and is not a resolution source.

## Decision

1 usable candidate(s). The resolution order finds a native executable that loads the user's configuration first.
