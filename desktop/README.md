# Peer Spec desktop interface

The React and TypeScript interface of the Tauri desktop app (SPEC-008). The Tauri host is
[`crates/peer-spec-desktop`](../crates/peer-spec-desktop); it links the Rust core in process.

## Rules

- TypeScript holds no domain rules. Ordering, eligibility, validation and state transitions come
  from the core; the interface renders what commands return (REQ-045.3).
- Features reach the core only through `src/ipc/`. Nothing else imports `@tauri-apps/api`; ESLint
  enforces this.
- `src/generated/bindings.ts` holds the TypeScript types of every command argument and result,
  generated from the Rust definitions (`specta` derives, exported by
  `crates/peer-spec-desktop/src/bindings.rs`) and never edited by hand. A host test fails when it is
  out of date; regenerate it with
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test -p peer-spec-desktop bindings` (with the build
  environment of `scripts/run-desktop.ps1`). tauri-specta (D27) has no release for Tauri 3, so the
  typed call wrappers in `src/ipc/` are written by hand over these types; each names its Rust command
  and passes snake_case arguments (D28).
- Data: each window reads `latest_change_sequence`, loads its snapshots, then follows changes over a
  Tauri channel (`src/app/workbenchData.tsx`). `src/app/entityCache.ts` keeps snapshots by core
  identity and version and tells subscribers when a notice makes theirs stale; `Resync` makes every
  snapshot stale.
- Labels, menus and messages use sentence case.

## Layout

| Path                   | Contents                                                                                                                                                                     |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/app/`             | Entry point and the window shell (title-bar toolbar, layout)                                                                                                                 |
| `src/features/<area>/` | One folder per feature area (`projects`, `reader`, `discussions`, `composer`, `agent`, `editing`, `review`, `settings`, ...); components, hooks and their tests side by side |
| `src/theme/`           | Design tokens (`tokens.css`), appearance and the per-OS theme layer                                                                                                          |
| `src/components/`      | Shared controls on native elements and the icon set (`icons/`, by meaning) (T2.6, DESIGN.md)                                                                                 |
| `src/ipc/`             | Typed calls to host commands and channels                                                                                                                                    |
| `src/generated/`       | Generated bindings (T2.2)                                                                                                                                                    |

## Build and run on Windows

From the repository root, in PowerShell 7:

```powershell
pwsh scripts/run-desktop.ps1                    # build everything and launch with %LOCALAPPDATA%\peerspec-demo-data
pwsh scripts/run-desktop.ps1 -DataDirectory C:\path\to\data -SkipFrontend -BuildOnly
```

The script loads the MSVC x64 environment, prepares or re-verifies CEF and the reviewed SQLite under
`%LOCALAPPDATA%` (`peerspec-cef`, `peerspec-sqlite`), builds into the short `%LOCALAPPDATA%\peerspec-target`
and starts the executable. It needs Visual Studio Build Tools (with CMake tools), Python 3.11.4+, Node and cargo,
and no administrator rights. The first run takes several minutes; later runs about a minute.

## Commands

Run from `desktop/`. Install with `npm ci --ignore-scripts`; new dependencies follow
`supply-chain/approvals.toml` and must pass `python scripts/dependency-gate.py npm desktop/package-lock.json`.

| Command             | Purpose                                                                                     |
| ------------------- | ------------------------------------------------------------------------------------------- |
| `npm run typecheck` | Strict TypeScript check                                                                     |
| `npm run lint`      | ESLint and Prettier check                                                                   |
| `npm test`          | Vitest                                                                                      |
| `npm run build`     | Type check, then build `dist/` for the host to package                                      |
| `npm run dev`       | Development server on `127.0.0.1:5173`, used by host builds without `tauri/custom-protocol` |

Tauri decides development mode by the `tauri/custom-protocol` feature, not by the Cargo profile.
Build the host with `--features tauri/custom-protocol` after `npm run build` to load the packaged
`dist/`; a build without it loads the development server, and `build.rs` refuses such a build in the
release profile. CEF keeps its profile under `<data directory>/webview/cef`. The host starts Chromium with
`--disable-extensions` and `--disable-component-extensions-with-background-pages`, so no browser
extension runs in the app, including extensions registered on the machine for Chrome (for example a
PDF reader's); a fresh profile has no `Default/Extensions` folder.

The Tauri CLI finds the host through `TAURI_APP_PATH`, for example
`TAURI_APP_PATH=../crates/peer-spec-desktop npm run tauri -- build` from `desktop/`. On Windows and
Linux the host runs Tauri's CEF runtime and builds only against the pinned CEF distribution: run
`python tools/cef-fetch/cef_fetch.py prepare` first and build with the `CEF_PATH` it prints
([tools/cef-fetch](../tools/cef-fetch/README.md)).
