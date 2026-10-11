# Proof P8 — Provider executable resolution (macos)

| Field | Value |
|---|---|
| Proof | P8 |
| Date | 2026-10-10 16:04 UTC |
| Build commit | `437b0fabde4bbccaecff4e7a9b609dd9d1c9c07a` (UNCOMMITTED CHANGES in `scripts/proof.py`) |
| Target | Darwin 24.1.0 (Darwin Kernel Version 24.1.0: Thu Oct 10 21:06:57 PDT 2024; root:xnu-11215.41.3~3/RELEASE_ARM64_T6041), arm64 |
| Target triple | aarch64-apple-darwin |
| Codex on PATH | codex-cli 0.152.0 |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Enumerate candidates in the design §5.5 order without a shell for target triple `aarch64-apple-darwin`: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, official installer locations (MSIX packages newest first), `PATH` (absolute entries, quotes stripped; on Windows only `.exe`), then npm package layouts resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.
2. For each existing candidate: classify it by header bytes only, including the PE machine type (x64 vs arm64) against the target; record the identity (size, mtime, SHA-256); run `--version`; then decide config loading with three `features list` runs: a temporary `CODEX_HOME` with an empty `config.toml` (baseline), one with invalid TOML (must fail with a config error, proving the file is read), and the user's own environment. The user's `~/.codex` is only read, never written.
3. Record `.cmd`, `.bat`, `.ps1` and extensionless shims on `PATH` without executing or reading them.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Standalone installer: `$HOME/.local/bin/codex` | absent, or a native executable for the target (config state recorded) | absent | yes |
| Codex native package: `/Applications/Codex.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex` | absent, or a native executable for the target (config state recorded) | absent | yes |
| Codex package launcher: `/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex` | absent, or a native executable for the target (config state recorded) | absent | yes |
| Codex legacy bundle: `/Applications/Codex.app/Contents/Resources/codex` | absent, or a native executable for the target (config state recorded) | absent | yes |
| ChatGPT native package: `/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.162.0-alpha.17.2; loads the user's config (Mach-O aarch64; reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) and loads the user's configuration); identity: 246046384 bytes, mtime 2026-10-08T20:50:13Z, sha256 0d5ac7aae20c4eda; helpers: none found beside the binary | yes |
| ChatGPT legacy bundle: `/Applications/ChatGPT.app/Contents/Resources/codex` | absent, or a native executable for the target (config state recorded) | absent | yes |
| `PATH`: `/opt/homebrew/bin/codex` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.152.0; **cannot load the user's config** (Mach-O aarch64; reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) but the user's configuration fails to load: exit 1: Error: failed to load bootstrap configuration Caused by: invalid type: map, expected a boolean in `features`); identity: 217812496 bytes, mtime 2026-09-01T01:44:10Z, sha256 166e0593c333c1c6; helpers: rg | yes |
| `PATH`: `/opt/homebrew/bin/codex` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.152.0; **cannot load the user's config** (Mach-O aarch64; reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) but the user's configuration fails to load: exit 1: Error: failed to load bootstrap configuration Caused by: invalid type: map, expected a boolean in `features`); identity: 217812496 bytes, mtime 2026-09-01T01:44:10Z, sha256 166e0593c333c1c6; helpers: rg | yes |
| `PATH`: `/opt/homebrew/bin/codex` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.152.0; **cannot load the user's config** (Mach-O aarch64; reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) but the user's configuration fails to load: exit 1: Error: failed to load bootstrap configuration Caused by: invalid type: map, expected a boolean in `features`); identity: 217812496 bytes, mtime 2026-09-01T01:44:10Z, sha256 166e0593c333c1c6; helpers: rg | yes |
| `PATH`: `/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex` | absent, or a native executable for the target (config state recorded) | native; codex-cli 0.162.0-alpha.17.2; loads the user's config (Mach-O aarch64; reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) and loads the user's configuration); identity: 246046384 bytes, mtime 2026-10-08T20:50:13Z, sha256 0d5ac7aae20c4eda; helpers: none found beside the binary | yes |
| Shims on `PATH` | listed, never executed or parsed | none | yes |
| First native candidate in resolution order | native for the target and proven to load the user's configuration | ChatGPT native package codex-cli 0.162.0-alpha.17.2, loads the user's config | yes |

## Notes

- Resolution launches the native binary in place beside its helpers; `.cmd`/`.bat`/`.ps1` shims are only recorded. The MSIX enumeration sorts installs newest first so the current desktop app wins.
- MSIX install locations are version-stamped (`...\WindowsApps\OpenAI.Codex_<version>_<arch>__<publisher>\`), so a saved path stops existing when the desktop app updates and re-verification of a saved path fails after every update; resolution must re-resolve through the package (`Get-AppxPackage OpenAI.Codex` or its package family) rather than trust the saved path.
- A PE machine type that differs from the target (for example an x64 build on an arm64 host, which Windows can emulate) is reported as not native for the target.
- Config-load answers are `unknown` whenever the baseline or the invalid-TOML run is inconclusive; a non-zero plain run alone (for example a build without `features`) is not taken to mean that the configuration cannot be loaded.
- Identity (size, mtime, SHA-256 prefix) is recorded per candidate as design §5.5 requires, so a saved path can be re-verified against the resolved executable.

## Decision

2 candidate(s) are native and proven to load the user's configuration. The resolution order selects a native executable that loads the user's configuration first.
