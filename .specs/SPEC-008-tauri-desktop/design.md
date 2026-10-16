# Design — SPEC-008 Tauri desktop app

Status: **Approved 2026-10-05; the Windows parts are implemented (2026-10-16 review).** The Tauri 3 + CEF app, the portable core for Windows and macOS, the containment policy and probe, Git hardening and the unsigned Windows installer exist on main; Linux, signing, macOS and Linux packaging and most cross-target verification are open (see [tasks](tasks.md)). This document keeps the current design; the planning history, the review narrative and the withdrawn cloud-placeholder, native-app and updater designs were removed. The `DR-nn` labels cite the 2026-10-05 independent design review; its resolutions are in §0 and in the sections they changed. Inputs: [requirements](requirements.md), [SPEC-007](../SPEC-007-core-foundations/design.md) and the project [engineering rules](../../AGENTS.md). Architecture decisions: [ADR-001](adrs/001-tauri-shell-in-process-core.md), [ADR-003](adrs/003-portable-source-application.md), [ADR-004](adrs/004-uniform-agent-containment.md), [ADR-005](adrs/005-dependency-gate.md), [ADR-006](adrs/006-central-platform-module.md); the former ADR-002 moved to [SPEC-007 ADR-001](../SPEC-007-core-foundations/adrs/001-core-execution-lanes-and-change-feed.md). The updater is [SPEC-013](../SPEC-013-desktop-updater/design.md): SPEC-008 ships none and makes no update checks.

## 0. Approved resolutions (2026-10-05)

The user approved this design together with the resolution directions of the design review and the decisions D15–D27 in the [requirements](requirements.md#decisions-recorded-with-the-user--2026-10-05-design-approval). The sections below carry the resolutions.

| Area | Resolution | Source |
|---|---|---|
| Schema | One transactional upgrade 11 → 12 (§12). | D18, DR-03 |
| Policy | Versioned policy; existing contexts resume under their recorded version. Integrations keep today's switches and defaults. Credential catalog; Peer Spec does not filter the agent environment (it is the user's own Codex configuration). Mechanisms follow the installed Codex per OS. | D14, D19–D21, DR-04–DR-07 |
| Provider seam | Closed `ProviderKind` enum with a test-only fake variant; Codex code under `agent/providers/codex/`. | D22, DR-09 |
| Linux packaging | `.deb` only. The download-link update notices moved to SPEC-013 (D40). | D23, DR-10 |
| Content surface | Sandboxed iframe plus Tauri's Isolation pattern and host-side message validation, checked by P5 per engine (D37: bridge-absence check); separate webview where the bridge is reachable. `style-src 'unsafe-inline'`. Both renderer message directions versioned in `protocol.json`; one asset URL grammar. | D24, DR-17, DR-36 |
| File events | Core-owned `notify` source on all three OSes. | D25, DR-16 |
| UI state | Reading positions per session; WebView data and window state under the data directory; single instance keyed by data directory. | D25, DR-20, DR-22 |
| Git | In-memory checkout reservations; progress through `ChangeKind::OperationProgressed`; repositories are trusted (D32, D33, D38). | D26, DR-18 |
| Bindings | `specta` derives behind an optional core feature. tauri-specta has no Tauri 3 release, so `specta-typescript` generates the bindings and the call wrappers are hand-written (§2, T2.2 deviation). | D27, DR-34, D29 |
## 1. Overview

SPEC-008 started after [SPEC-007](../SPEC-007-core-foundations/requirements.md) (service layer, change feed, typed errors, baseline store, journaled operations, the shared `renderer/`). It has two parts:

1. **Portable core**: per-platform file identity, file access, durable writes, the Windows application steps, process ownership, Git hardening and agent containment with an enforcement matrix, for Windows 11, Ubuntu 24.04 and macOS 14 (Windows and macOS are built; Linux has no platform module yet). SPEC-007's guarantees are delivered on Windows and Linux (REQ-073).
2. **Tauri application**: a thin host crate, a React/TypeScript interface, the shared renderer in a contained surface, packaging and signing for a team pilot. In-app updates are SPEC-013 (D40).

```mermaid
flowchart LR
  subgraph Tauri app (Windows, Linux, macOS)
    UI[React/TS interface] -- invoke / Channel --> H[peer-spec-desktop host]
    UI --- C[Content surface: shared renderer in sandboxed iframe]
  end
  H --> SV[Core service layer from SPEC-007]
  SV --> W[Workbench domain operations]
  W --> FS[Platform file safety]
  W --> DB[(Baseline store)]
  W --> AG[Codex provider module + enforcement matrix]
  W --> G[Hardened Git CLI]
  AG --> P[Codex app-server process tree]
```

## 2. Repository layout

```text
crates/
  peer-spec-core/        existing; one internal platform/ module (macos, windows, linux, shared unix) is the only
                         place with cfg(target_os), libc or std::os imports (ADR-006); domain modules call it
  peer-spec-ffi/         legacy UniFFI adapter for the native app; no longer maintained, not a contract
  peer-spec-desktop/     new Tauri 3 host crate (alpha, pinned exactly; D29): commands, change-feed channels,
                         protocols, capabilities, web engine selection (CEF on Windows and Linux, system WebKit on macOS)
desktop/                 new Vite + React + TypeScript interface
  src/features/          projects, reader, conversations, agent, review, repository, settings
  src/components/        shared controls on native elements, and the icon set (`icons/`)
  src/ipc/               hand-written typed call wrappers; the only code that imports `@tauri-apps/api`
  src/theme/             design tokens and per-OS theme layer
  src/generated/         TypeScript types generated from Rust DTOs (`specta`, `specta-typescript`)
renderer/                shared renderer (moved by SPEC-007)
tools/renderer-bundle/   lockfile + recipe that rebuilds vendored Mermaid/DOMPurify/highlight.js
tools/fake-codex/        portable fake provider binary for tests
tools/cef-fetch/         pinned CEF binary distribution: archive hashes, fetch and verification (D29)
tools/sqlite-build/      std-only builder of the reviewed SQLite per target (own workspace)
.github/workflows/       CI matrix (extends the SPEC-007 macOS job)
```

Generated outputs (TypeScript bindings, `renderer/protocol.json`) are regenerated by the build and never edited by hand.

## 3. Core service layer

Delivered by [SPEC-007 design §3](../SPEC-007-core-foundations/design.md#3-core-service-layer-req-050-adr-001). The Tauri host is an adapter: each command submits to a core lane and awaits it without blocking the async runtime, and the host forwards `ChangeNotice` values over one Tauri `Channel` per window.

## 4. Platform file safety (REQ-048, REQ-073)

### 4.1 Specification paths

`SpecPath` is a validated relative path with `/` separators and normalized components. It is the only path type in storage, DTOs and the renderer. Conversion to `PathBuf` happens only inside `files`. Nested-specification checks compare components instead of string ranges. Comparisons for collision detection use the volume's case sensitivity reported by the platform layer (A-06, X-10, X-12).

### 4.2 Identity formats

| Platform | Format | Source | Admission |
|---|---|---|---|
| macOS | `macos-v1:<volume-uuid>:<file-id>` (unchanged) | `fgetattrlist` | Volume advertises persistent 64-bit object IDs. |
| Windows | `windows-v1:<volume-guid>:<128-bit-file-id-hex>` | `GetFileInformationByHandleEx(FileIdInfo)`; volume GUID via `GetVolumeNameForVolumeMountPointW` | NTFS/ReFS with `FILE_SUPPORTS_OPEN_BY_FILE_ID`. FAT/exFAT: read-only. |
| Linux | `linux-v1:<fs-uuid>:<subvolume>:<inode>:<generation>` | `statx`; filesystem UUID from `ioctl(FS_IOC_GETFSUUID)` (kernel 6.5+, Ubuntu 24.04 ships 6.8), falling back to the block device's UUID; generation from `FS_IOC_GETVERSION`; subvolume ID on btrfs, otherwise `0` | ext4 required. btrfs and xfs added only if the proof passes. tmpfs, overlayfs and network filesystems: read-only. |

`RecordedIdentity::parse` accepts all three prefixes; comparisons only ever match the same prefix. The btrfs subvolume component exists because inode numbers repeat across subvolumes. A filesystem without admission stays readable, and source writes show as unavailable with the reason (REQ-048.2, SCN-217).

**Proof matrix (increment 0, P3):** ext4 on a plain partition, on LUKS and on LVM; remount; reboot; inode reuse after delete; bind mount of the same tree; btrfs subvolume; xfs. ext4 must pass for the Linux release. Each other row either passes and is admitted, or stays read-only.

### 4.3 File access

Unix keeps descriptor-relative `openat` with `O_NOFOLLOW`; Linux may use `openat2(RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS)` where available. Windows opens each component relative to the parent handle with `NtCreateFile` (`RootDirectory`, `FILE_OPEN_REPARSE_POINT`), then:

- rejects reparse tags for symlinks, mount points/junctions and other non-cloud tags;
- reads with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` so editors are not blocked;
- rejects reserved device names, `:` stream syntax, trailing dots or spaces, and names whose short-name alias collides. Case collisions are reported per entry (SCN-218).

**Cloud files (D43).** Peer Spec does not classify or refuse cloud placeholders. `open_child` is one handle-relative `NtCreateFile` with `FILE_OPEN_REPARSE_POINT` and read access; the reparse-point policy (data tags such as cloud files accepted, name surrogates refused), the 8.3 short-name alias refusal and the identity checks around a read apply. Directory enumeration returns names only. A read of an online-only file leaves fetching its data to the sync engine, as any application does; listing and watching never read file data, so data is fetched only for a document the user opens, an image a rendered document shows, or an agent capture. A fetch that fails is an ordinary read error for that entry.

An entry that fails to open becomes a per-entry warning (R-03). On Linux a non-UTF-8 name is skipped with a warning. Membership checks for a single path walk only that path's components (P-02).

### 4.4 Durable writes

| Primitive | macOS / Linux | Windows |
|---|---|---|
| Publish without replace | `renameatx_np(RENAME_EXCL)` / `renameat2(RENAME_NOREPLACE)` | `SetFileInformationByHandle(FileRenameInfoEx)` with `FILE_RENAME_FLAG_POSIX_SEMANTICS`, without `REPLACE_IF_EXISTS`, `RootDirectory` handle |
| Directory durability | `fsync` on the directory | Not available; file `FlushFileBuffers` plus write-through rename |
| Object install | stage + no-replace publish | stage + no-replace publish |
| Private permissions | `0700`/`0600` | Owner-only DACL on creation; read-only attribute cleared before deletion |
| Leases | std `File::try_lock` | std `File::try_lock` |

### 4.5 Windows application steps (REQ-048.8, ADR-003)

Windows has no atomic exchange. The SPEC-007 journaled steps ([SPEC-007 design §4.1](../SPEC-007-core-foundations/design.md#41-journaled-steps)) replace step 4 (`SwapIntent` → `Swapped`) with:

| # | Intent row (before) | Filesystem step | Completion row (after) |
|---|---|---|---|
| 4a | `OriginalMoveIntent{file, .peer-spec/<op>/original-N}` | rename the target to the original slot, POSIX semantics, no replace | `OriginalMoved{identity}` |
| 4b | `InstallIntent{file}` | rename the stage to the target, POSIX semantics, no replace | `Installed{identity}` |

- **Editor holding the target (REV-12, SCN-222).** POSIX-semantics renames succeed while other handles are open with delete sharing. If a handle without delete sharing blocks step 4a, the result is `ERROR_SHARING_VIOLATION`: nothing moved, so the operation settles as a typed conflict before any target change, and the reservation is released. If step 4b fails because something appeared at the target name (an editor recreated it), both files are kept and the operation becomes a recovery blocker.
- **Crash between 4a and 4b (SCN-221).** Recovery finds the target name empty and the original at its journaled slot. It shows Complete (install the stage), Revert (move the original back) and Abandon (keep both files where they are), as for any mixed state.
- Crash-injection tests cover every row on Windows (P4).

### 4.6 SPEC-007 guarantees on Windows and Linux (REQ-073)

| Guarantee | Windows | Linux |
|---|---|---|
| Default directory | `FOLDERID_Profile\.peerspec` (not inside OneDrive Known Folder Move, which redirects Documents and Desktop only) | `$HOME/.peerspec` |
| Network refusal | `GetDriveTypeW` = `DRIVE_REMOTE`, or a UNC path | `statfs` type NFS, SMB/CIFS/SMB2, 9P, AFS, Ceph or FUSE |
| Owner-only | Protected DACL granting the user only | `0700` / `0600` |
| Start fresh | The archive rename needs the lock handle closed first. The app takes a sibling `<dir>.start-fresh.lock`, closes the inner lock, renames, creates the new directory and its lock, then releases the sibling. Any process opening `<dir>` checks the sibling lock first. | Same as macOS (rename while holding the lock) |
| Watch events | Core-owned `notify` source feeding the core watch set, on every OS including macOS (D25) | Same |
| Second launch | One instance per data directory: a second launch for the same directory focuses the existing window (SCN-238); a different directory starts normally (D25, DR-22) | Same |
| Run and queue leases (REQ-073.6) | `RunLease` today uses `flock(LOCK_EX \| LOCK_NB)` on a file opened with `O_NOFOLLOW \| O_CLOEXEC`, mode `0600` (`agent/ownership.rs`). Windows: `LockFileEx(LOCKFILE_EXCLUSIVE_LOCK \| LOCKFILE_FAIL_IMMEDIATELY)` on a handle opened without following reparse points and not inherited by provider processes; the OS releases it when the process exits. | `flock` as on macOS, with `O_NOFOLLOW \| O_CLOEXEC` |

Cloud-synced data directories are not refused on any OS (D43); the default directory stays outside synced folders, and a data directory that the user places in a synced folder can see sync conflicts on its SQLite and lock files while Peer Spec holds it.

Leases are used by run recovery, queue dispatch and activation, storage cleanup and source admission. The handle must never be inherited by a provider child, or a stopped app would leave a lease held by an orphan. SCN-251 covers a kill during `Applying` on each OS.

## 5. Agent provider (REQ-053, ADR-004)

### 5.1 Containment policy

One policy version applies on every OS:

| Property | Rule |
|---|---|
| Reads | Everything the user can read **except** the deny list: `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.azure`, `~/.config/gcloud`, `~/.kube`, `~/.docker/config.json`, `~/.netrc`, `~/.git-credentials`, Git credential stores, browser profile directories, OS credential stores (Keychain files, Windows Credential Manager/DPAPI folders, Secret Service), `~/.codex/auth.json`, `~/.claude/.credentials.json` and other provider authentication files, the Peer Spec store files and `user-key`, and `~/.peerspec` outside the current run's capture (on Windows a deny entry above the capture also denies it, so the data directory as a whole is not denied). The list is a per-OS, user-extendable catalog (`containment.json`) in the core. **Fallback D5b:** where the installed Codex cannot enforce deny entries inside broad reads, reads are limited to the repository, specification, skill roots and user-added folders, with the deny list still applied inside them. |
| Writes | Only the run's scratch directory. |
| Network | None for agent commands. Model traffic is the provider's own. |
| Integrations | MCP servers and plugins/apps keep today's Settings switches and per-turn overrides (existing values kept, new installs on); web search follows the user's Codex configuration (D19). Recorded on each run and shown in its details; enabled integrations that run outside the command sandbox are labelled not sandboxed. Every provider spawn uses the same settings (F-03, DR-07). |
| Version | The policy is versioned. A context resumes under the version it recorded and shows when a newer version is available; new contexts use the current version (D20). |

### 5.2 Enforcement matrix and labels (D5 second revision)

Each property is checked per **tool class**, because a provider can enforce one class by an OS mechanism and another only in-process. Labels:

| Label | Meaning |
|---|---|
| OS-enforced | An OS mechanism configured by the provider enforces it: Seatbelt (macOS), Landlock/seccomp or bubblewrap (Linux), a Windows sandbox token. |
| Provider-enforced | Only the provider's own permission checks enforce it. Linked to the documented residual risk. |
| Unavailable | Neither applies. The tool class is removed from the run, or the turn is refused if the provider cannot run without it (REQ-053.4). |

Under D14 the mechanism is whatever the installed Codex provides: on Linux bubblewrap with seccomp (not Landlock), set up by whoever installs Codex (on stock Ubuntu 24.04 an AppArmor profile may be needed); on Windows the elevated or unelevated mode Codex was set up with; on macOS Seatbelt. P1 and P2 record the per-OS result in the policy version. The expected matrix for Codex, to be confirmed by the probe:

| Property (Codex shell commands) | macOS | Linux | Windows |
|---|---|---|---|
| Deny-list reads (or D5b scope) | OS (Seatbelt), P1 | OS (bubblewrap), P1 | Elevated: OS deny carve-outs if P2 passes; unelevated: per P2; otherwise unavailable |
| Writes only to scratch | OS | OS | OS if P2 passes |
| No network | OS | OS (seccomp) | Elevated: OS if P2 passes; unelevated: environment controls only (provider-enforced) |
| Integrations as configured | Provider (configuration); enabled MCP and web search not sandboxed | Same | Same |
| `apply_patch`, `view_image` | Sandboxed helper unless the profile grants full-disk access, then provider-enforced (T0.9) | Same | Same |

Codex runs every agent action through shell commands, so on Windows "unavailable" for the shell class means Codex cannot run there. Under D5 that returns the Windows release decision to the user. SPEC-010 defines Claude Code's matrix (file tools are provider-enforced on every OS).

Each run stores its matrix with the probe results. The run, its details and Settings show the matrix, and the run header shows the weakest label (REQ-053.8, SCN-185).

### 5.3 Probe (REV-2)

The Perl probe is replaced by `peer-spec-probe`, a small Rust helper shipped with the app and executed through the provider's command interface (Codex `command/exec`). The probe is **inverted** relative to the shipped `policy.rs:188-191`: it must observe that denied reads **fail**, and never requires reads outside the allowed scope to succeed. Per tool class it checks:

1. An allowed read succeeds (inside the repository fixture).
2. A denied read fails, for one fixture per deny-list category.
3. A write outside scratch fails; a scratch write succeeds.
4. An outbound connection fails.
5. Disabled integrations are absent from the provider's reported tool list.

File-tool checks for providers that have file tools (SPEC-010) use the provider's own tools against the same fixtures. Results are cached per provider executable identity (path, size, modification time, content hash), configuration digest and policy version; any change reruns the probe.

### 5.4 Containment proofs

- **P2 (Windows, Codex 0.160.0, `evidence/proof-p2-windows.md`).** Elevated mode enforces the `peer-ask` profile: repository reads succeed, deny entries fail, writes outside scratch fail and a non-loopback connection is refused; loopback stays reachable (matrix label Partial). Unelevated mode refuses every command when deny entries are present (it fails closed), so turns with a shell are refused with guidance to set up Codex's elevated sandbox; Peer Spec never runs that setup (D14).
- **P1 (macOS and Linux deny-within-broad-read)** has not been run; D5b is the pre-approved fallback where it fails.
- **P7 (Git neutralisation)** passed on Windows with Git 2.42 (`evidence/proof-p7-windows.md`); the Git 2.36 run is open. **P8 (executable resolution)** passed on Windows and macOS (`evidence/proof-p8-windows.md`, `proof-p8-macos.md`). **P5 (content surface)** passed on Windows (`evidence/proof-p5-windows.md`).


### 5.5 Executable resolution and process ownership

Resolution per OS without a shell, in order: saved path, the provider's install-directory variable (`CODEX_INSTALL_DIR`), official installer locations, `PATH` (on Windows only entries with `.exe`), then known package layouts (for an npm global install, the native binary at its fixed path inside the package, verified as a native executable). `.cmd` and `.bat` shims are never executed or parsed (REV-33, S-09, SCN-168). The executable's identity is recorded.

| Platform | Ownership | Teardown |
|---|---|---|
| macOS | Process group | Close stdin → `SIGTERM` group → grace → `SIGKILL` group, only while the leader is unreaped (F-06) |
| Linux | Process group; `pidfd` for waits and signals (not built; no Linux module yet) | Same sequence through the pidfd |
| Windows | Job Object with `KILL_ON_JOB_CLOSE`; child created suspended, then assigned | Close stdin → grace → `TerminateJobObject` (no graceful signal exists for a console-less child) |

Reader threads are joined with a deadline and detached afterwards; the run settles with an explicit diagnostic. `TMPDIR`/`TEMP`/`TMP` point to scratch. Developer instructions describe the actual policy and no longer encourage disabled integrations. Continuity no longer reads or hashes provider-named files (A-10, F-07).

### 5.6 Provider seam (REQ-062)

Codex-specific code stays under `core/agent/providers/codex/` (transport, policy translation, protocol, discovery, matrix expectations). Runs, answers, questions, steering, proposals, policy and enforcement matrices are provider-neutral types. Model choices are `ModelRef { provider, model_id }` values shown in one provider-agnostic selector. Claude Code is the second variant (SPEC-010); there is no abstract provider framework. SCN-235 uses a test-only second fake provider to prove the types are neutral.

Upstream editing coordination added Codex-specific mechanisms that sit behind the same seam:

| Mechanism | Codex today (*upstream*) | Neutral contract |
|---|---|---|
| Worker-context compaction | `thread/compact/start`, then the correlated `turn/started`, `item/started` (`contextCompaction`), `item/completed` and `turn/completed`, within 120 s (`agent/runner/context.rs`) | A provider capability `compact_context`, either available with a correlated success or unavailable. An uncertain or unsupported compaction blocks the editing turn, as upstream does. |
| Reconciliation decision | A structured output field `reconciliation_decision` = Compatible, NeedsClarification or InsufficientEvidence (`agent/output.rs`) | The same enum in core types. A missing or invalid decision is treated as InsufficientEvidence and goes to human review. |
| Worker continuity | Spec-owned provider thread (`editing_specs.worker_provider_thread_id`), rotated on configuration change, 20 jobs, inactivity or Fresh | Stored as a provider context reference that carries its provider. A provider change rotates the context. |

SCN-252 checks the unavailable path with the second fake provider.

## 6. Git (REQ-055; G1, G2)

All Git work uses the Git CLI, resolved per OS (`git.exe` from Git for Windows, `PATH` elsewhere) with a minimum version of 2.36 checked once (R-13, SCN-227). gitoxide inspection is deferred (G1).

**Every invocation:**

- Environment allowlist plus `GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never` (passive only), `GIT_PAGER=cat`; no window on Windows; a new session on Unix.
- `-c core.hooksPath=<empty app-owned directory>`, `-c core.fsmonitor=false`, `-c diff.external=`, `-c core.pager=cat`, `--no-optional-locks` for inspection.
- **Driver neutralisation (REV-14, D32):** before running, the core lists driver names from the repository's local and worktree scope (`git config -z --show-scope --name-only --get-regexp '^(filter|diff|merge)\.'`, including `include.path` targets) and passes `-c filter.<n>.clean= -c filter.<n>.smudge= -c filter.<n>.process= -c filter.<n>.required=false -c diff.<n>.textconv= -c diff.<n>.command= -c merge.<n>.driver=`; a name containing `=` goes through `GIT_CONFIG_KEY_n`. Drivers from the user's global and system configuration (such as Git LFS) keep working.

**Passive inspection** (status, branches, worktree list, `ls-tree` previews) adds `-c protocol.allow=never`, `-c credential.helper=` (an empty value resets the helper list), `-c core.askPass=`, `-c core.sshCommand=false`.

**User-started network operations** (fetch, and switch or worktree creation that fetches) use Git's normal credential helpers, askpass and SSH configuration from every scope (D33). Fetch runs one remote per call as `fetch --upload-pack=git-upload-pack --no-recurse-submodules <remote> --prune --no-tags` (never `--all`, which drops `--upload-pack`); switch and fetch pass `-c submodule.recurse=false -c fetch.recurseSubmodules=false -c core.alternateRefsCommand=`; `protocol.ext.allow=never` and `protocol.git.allow=never` are always set.

**Time and cancel.** Inspection keeps a short limit. Network and checkout operations have no fixed short limit, stream `--progress` to an operation notice and are cancelled by the user. Cancellation stops gracefully, then forcefully, signalling only an unreaped group or job. Afterwards the core checks for `index.lock` and ref locks and reports them with guidance (R-10).

**Locking.** Mutations take the in-memory checkout reservation for affected projects, release every core lock, run Git, then reconcile in a short transaction. No startup scan for leftover lock files (D38); after a stopped user command the core reports `index.lock`, `HEAD.lock`, `packed-refs.lock` and `refs/**/*.lock` with guidance and deletes nothing.

**Paths.** Git paths pass through the shared normalization (verbatim prefix removed, identity compared), and pathspecs are built with `/` and `--literal-pathspecs` (SCN-229).

## 7. Tauri application (REQ-045, REQ-056, REQ-057)

### 7.1 Host crate

`peer-spec-desktop` contains: application setup; one `#[tauri::command]` wrapper per core operation submitting to core lanes; the change-feed channel; the renderer and asset protocols (serving retained asset bytes by resource ID, never JSON-encoded); window management for main and detached discussion windows; and capabilities. Only the main and discussion windows hold application-command capabilities. Because Tauri scopes capabilities to windows and webviews, not frames, the app enables Tauri's Isolation pattern and the host validates every IPC message. P5 checks per engine that the content frame has no usable Tauri bridge. It does not actively probe command calls, and the residual risk is accepted (D24, D37, DR-36). Where the bridge is reachable, content moves to a separate webview without IPC. The host selects the web engine per target (D29): Tauri's CEF runtime (`tauri-runtime-cef`, embedded Chromium) on Windows and Linux, the system WKWebView through wry on macOS. Windows and Linux therefore ship one engine, and Peer Spec patches it (D31). The CEF profile lives under `<data directory>/webview/cef`, and Chromium extensions are disabled. About and diagnostics show the engine, the pinned Chromium and CEF versions and the renderer sandbox state (D31, D35). The planned plugins are dialog, opener (restricted to the core's external-open decisions), clipboard, single-instance and window-state; the tasks track which are in use. The updater plugin belongs to SPEC-013 (D40). The folder dialog uses the system dialog, and on Linux the XDG portal only (T2.2).

Tauri 3 is alpha and APIs can change between alphas, so upgrades are taken deliberately and each re-checks the D34 gate findings (D29, D34). Known alpha risks are accepted: idle CPU use on Linux CEF and installers about 170 MB larger (D29).

**Typed commands (T2.2, D28).** The core's serde format is the wire format: snake_case fields, externally tagged enums and snake_case command arguments. The optional core feature `specta` adds type derives; `specta-typescript` generates `desktop/src/generated/bindings.ts`, and a host test fails when it is stale. tauri-specta (D27) has no Tauri 3 release, so the call wrappers in `desktop/src/ipc` are hand-written over the generated types. This is revisited when tauri-specta supports Tauri 3.

### 7.2 Interface architecture

- React 18+ with strict TypeScript; features reach the core only through `src/ipc/`; feature folders mirror the native app's features.
- **Data:** a small versioned entity cache keyed by core IDs. Commands return snapshots. `ChangeNotice` invalidates or refetches, and `Resync` refetches visible data. There is no TypeScript copy of domain rules.
- **Activity:** the desktop queue works as D41 describes: queued requests are pending items by the composer, modes are "At the same time" and "One at a time", and every eligibility value (position, blockers, Retry, Resume, composer gating) is a core field that the interface only renders; `EditingChanged` notices drive updates.
- **Presentation state:** local component state and narrow stores for selection, panels, overlay geometry and in-flight drafts. Drafts persist through core `save_draft` with request IDs.
- **Controls:** React Aria Components for the tree (with drag ordering), menus, dialogs, popovers, tabs and comboboxes; CodeMirror 6 read-only for source view and search; TanStack Virtual for long lists and transcripts, with find, selection and reading position preserved. The shared controls so far are built on native elements (`desktop/src/components/`); adopting React Aria Components remains open and is tracked by the tasks.
- **Design system:** tokens for color, type, spacing, radii and motion; a per-OS theme layer (font stack, window chrome, menu placement, focus ring); light, dark and system appearance; reduced motion honored.
- **OS conventions:** native menu bar on macOS and window menus on Windows/Linux; Cmd/Ctrl shortcut mapping from one keymap; native file dialogs; OS external-open conventions.

### 7.3 Content surface (REV-21)

The shared renderer runs in an iframe with `sandbox="allow-scripts"` (no `allow-same-origin`, so the frame has an opaque origin). The iframe document is loaded from the renderer protocol, not `srcdoc`, and the protocol response carries the CSP header. Because `'self'` behaves differently for opaque-origin frames across engines, the policy names explicit origins. The sandboxed frame and the strict CSP stay even where the engine's own renderer sandbox is off (D35):

```text
default-src 'none'; script-src <renderer-origin>; style-src <renderer-origin> 'unsafe-inline';
font-src <renderer-origin>; img-src <asset-origin>; connect-src 'none';
frame-src 'none'; form-action 'none'; base-uri 'none'
```

| Engine | Renderer origin | Asset origin |
|---|---|---|
| CEF (Windows, Linux) | `http://peerspec-renderer.localhost` (P5 Windows, 2026-10-05) | `http://peerspec-asset.localhost` |
| WKWebView (macOS Tauri) | `peerspec-renderer://localhost` | `peerspec-asset://localhost` |

CEF serves every custom scheme as `http://<scheme>.localhost`; P5 on Windows recorded the pair above (`evidence/proof-p5-windows.md`), and Linux CEF is expected to match. The host generates `host-definitions.js` with the asset origin, and the host shim maps scheme-neutral references to it.

**Proof P5 (increment 0, T0.10)** checks on CEF (Windows and Linux) and WKWebView (macOS): scripts, styles and fonts load from the explicit origin inside the opaque-origin frame; inline script, remote fonts and remote images are blocked and reported (SCN-236); `postMessage` to the host works; and the content frame has no Tauri bridge (`window.__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__` and the `ipc:` channel are absent or unusable), together with Isolation and host-side validation (D37, D24). IME composition and screen-reader access are checked on Linux CEF. T0.11 checks the Linux renderer sandbox: the `.deb` must provide a working one, through the setuid `chrome-sandbox` or user namespaces (D35). On Windows, Tauri's CEF runtime currently runs Chromium renderers without Chromium's sandbox. This is accepted as an alpha risk, diagnostics show the state, and the sandbox is switched on once the runtime supports it (D35). A failure on any engine is recorded and worked around within Tauri; there is no Electron fallback (D37).

Renderer changes in SPEC-008: the host shim maps scheme-neutral references to the origins above; Mermaid loads only when a diagram is present; front-matter `config` is rejected like `%%{init}%%`; `<style>` elements in diagram SVG are removed or scoped (S-05, now Low); DOMPurify uses an attribute allowlist and forbids renderer-owned attributes in content (S-06, defence in depth). The outer React layer positions discussion cards, proposal controls and diagram controls from iframe geometry messages; overlays are ordinary DOM. Transcripts render all messages of a conversation in one content surface (no per-message web view).

### 7.4 External opening and citations

The core's `resolve_reference` returns `OpenInEditor{path, line}`, `RevealOnly{path}` or `Unavailable`. Executable and launcher types (`.command`, `.terminal`, `.app`, `.fileloc`, `.webloc`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.hta`, `.url`, `.lnk`, `.exe`, `.msi`, `.sh`, `.desktop`, `.AppImage`, …) are always `RevealOnly`. Editors open through their registered URL schemes (`vscode://file/...`, `idea://...`), as the native app does, or through native executables resolved without a shell (a configured custom command with an argument array); `.cmd` shims are never launched; otherwise the file is revealed (S-02, DR-25).

### 7.5 Accessibility and input

Every action has a keyboard path. Focus is visible, and ARIA roles come from React Aria. Screen-reader checks run with Narrator, Orca and VoiceOver. IME composition is handled in composers. Display scaling is checked at 100/150/200 % on Windows, and Linux CEF runs on X11 or XWayland only (D29), so Ubuntu is checked in an X11 session and under XWayland (SCN-230).

## 8. Native macOS app (REQ-061)

The native SwiftUI app and `peer-spec-ffi` are no longer maintained. Nothing in the core is kept compatible with them, and the macOS Tauri build (WKWebView) is the macOS interface. Core macOS paths (atomic exchange, Seatbelt, the file-event source) are kept working best-effort.


## 9. Build, release and supply chain (REQ-058, REQ-059, REQ-060)

### 9.1 Build driver

SQLite compilation with the reviewed flags per target is `tools/sqlite-build` (SHA-256 and SHA3-256 source verification against `vendor/sqlite/SOURCE-MANIFEST.txt`, refuses an archive that exports the extension-loading symbols). Licence inventory, notices, SBOM and renderer manifest verification are `scripts/release-inventory.py`; the dependency gate is `scripts/dependency-gate.py`; packaging is `scripts/package-windows.ps1`. CEF preparation is `tools/cef-fetch`: it downloads the pinned binary distribution, verifies its archive hashes and prints the `CEF_PATH` that builds need; builds run offline from the recorded artifact (D29). On Windows `scripts/run-desktop.ps1` prepares or re-verifies CEF and the reviewed SQLite under `%LOCALAPPDATA%`. `.gitattributes` sets `* text=auto eol=lf` (vendor stays `-text`). The SQLite startup assertion is SPEC-007's, applied on every target.

### 9.2 Dependency gate (ADR-005; REV-13)

Components are classified before the licence check:

| Class | Examples | Rule |
|---|---|---|
| Shipped | Rust crates and npm packages compiled or bundled into an artifact; vendored renderer libraries | Allowlist: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0; MPL-2.0 and EPL-2.0 for listed unmodified components. Anything else, including GPL, AGPL, LGPL, SSPL, BUSL and non-commercial licences, fails CI. |
| System runtime | GTK4 and its libraries on Linux (dynamically linked, provided by the OS package manager, declared as `.deb` dependencies); the system WebKit on macOS (provided by the OS) | Not shipped. Listed in a separate notices section with licence and source. Included in the legal review. A component in this class that the build tries to bundle fails CI. |
| CEF distribution | The pinned CEF binary archive (Chromium, CEF and their notices) that Windows and Linux builds ship (D29) | Exact version and verified archive hashes; offline builds from a recorded artifact; BSD-3-Clause CEF notices and the Chromium credits file in product notices. Not a system runtime: it is bundled. |
| Build only | Toolchains, build helpers, test tools, the CEF download tool | Gate applies (licence, source, pin, advisories); not listed in product notices. |

- `cargo-deny` for licences, banned sources, duplicate checks and RustSec advisories, with OSV queries retained. Accepted Tauri 3 findings (build-only `bzip2-1.0.6` and `CDLA-Permissive-2.0`, RUSTSEC-2025-0057, RUSTSEC-2024-0370) are recorded in `deny.toml` and `supply-chain/approvals.toml` and re-checked on every Tauri upgrade (D34). MPL-2.0 is allowed for unmodified registry dependencies, with the source location in the notices (D30).
- npm: committed lockfile, `npm ci --ignore-scripts`, registry signature verification, licence check from the lockfile, exact versions.
- CycloneDX SBOM per release for shipped components, with system runtimes listed as external dependencies and the CEF distribution as a shipped component. Notices are generated per target from the actual package set.
- MPL/EPL components (elkjs inside Mermaid, and the MPL packages that come in through Tauri and Vite, D30) are recorded as replaceable: Mermaid can be bundled without ELK layout.
- Legal review of the final inventory, including the system-runtime class, before the first public release is a user-owned release prerequisite.

### 9.3 Packaging and signing (REV-28); updates moved to SPEC-013

| Target | Packages | Signing |
|---|---|---|
| Windows 11 x64 | NSIS per-user installer, carrying the CEF files (about 170 MB larger, D29) | Authenticode via Azure Trusted Signing or an OV certificate (user procures) |
| macOS 14+ arm64 | `.app` in `.dmg` | Developer ID + notarization (user procures Apple Developer Program) |
| Ubuntu 24.04 x64 | `.deb` only; carries the CEF files and declares GTK4 dependencies, not WebKitGTK (D23, D29); must provide a working renderer sandbox (D35) | GPG-signed checksums |

SPEC-008 ships no updater and makes no update checks (D40). A newer release is installed over the existing installation; installing over it and uninstalling keep `~/.peerspec`. The updater design is [SPEC-013](../SPEC-013-desktop-updater/design.md). Release notices are available with the installed app. No telemetry; the diagnostics export is generated locally with redaction tests.

Because Peer Spec ships Chromium, each release tracks CEF and Chromium security releases, and About and diagnostics show the pinned CEF version (D31). Until SPEC-013, a high- or critical-severity fix ships as a rebuilt signed installer within 14 days of the upstream CEF build that contains it. Installed apps are not notified, so users stay on the vulnerable build until they reinstall; this is an accepted risk (§13).

Settings and the documentation disclose network traffic the app does not control: model and tool traffic by the agent provider, and the web engine's own traffic (the shipped Chromium on Windows and Linux, the system WebKit on macOS) (REQ-058.5, SCN-233).

### 9.4 CI

GitHub Actions on `windows-2025`, `ubuntu-24.04` and `macos-14`:

| Job | Contents |
|---|---|
| gate | fmt, clippy `-D warnings`, cargo-deny, npm licence/signature checks, component classification, notices/SBOM generation |
| core | `cargo test --locked` on all three OSes, using the fake provider and an isolated Git environment |
| desktop | Tauri build on all three OSes, with CEF prepared by `tools/cef-fetch` on Windows and Linux; component tests (Vitest); end-to-end tests on Windows and Linux (on Windows `scripts/e2e/` drives debug builds over the DevTools protocol (debug builds only, `PEER_SPEC_E2E_CDP_PORT`); the Linux and macOS drivers are open) |
| renderer | Renderer tests on CEF (Windows and Linux) and WebKit (macOS) |
| proofs (manual/self-hosted) | Identity matrix, containment probe with a real Codex, Git neutralisation, installed-package and signing checks |

Tests use `tools/fake-codex` instead of shebang scripts. Git tests isolate `HOME`, `GIT_CONFIG_NOSYSTEM` and `GIT_*`. Fault hooks are process-global (from SPEC-007).

## 10. Parity ledger (REQ-046)

The ledger and its baseline are defined in [SPEC-007 design §8](../SPEC-007-core-foundations/design.md#8-parity-ledger-req-0714-rev-8). SPEC-008 adds three evidence columns (Tauri macOS, Tauri Windows, Tauri Linux), filled by the increment that delivers the behavior: reading in increment 2, discussions, agents and editing coordination (modes, queue, Activity, worker context) in increment 3, review, conflict policies, reconciliation and recovery in increment 4. Evidence is an automated end-to-end test name, or a manual check record (date, build, target, observer) for behavior CI cannot reproduce. An empty disposition blocks the team pilot (REQ-046.2).

## 11. Delivery state

| Increment | State (2026-10-16) |
|---|---|
| 0. Proofs and gates | P2, P5, P7 (Git 2.42), P8 and the tool-class inventory done on Windows; P1, P3, the Git 2.36 run, the Linux `.deb` contents and the macOS/Linux runs open. The dependency gate, CI skeleton and `.gitattributes` exist. |
| 1. Portable core | Platform module, reviewed SQLite builder, canonical paths, Windows identity/traversal/writes/application steps, data directory, leases, file events, Git hardening and operations, schema 12 (since extended by later specifications), provider seam, containment policy, probe and executable resolution done on Windows (macOS partly); the Linux module, P3, measurements and core CI on three targets open. |
| 2–4. Tauri workbench | Built and in daily use on Windows: catalog, reader, discussions, composers, agent runs, editing queue, review, recovery and repository controls, redesigned by SPEC-015; verified by the `scripts/e2e` scenarios on Windows. Linux and macOS evidence open; the parity-ledger columns were not filled. |
| 5. Team pilot | Licence inventory, notices and SBOM, the unsigned per-user Windows NSIS installer, network audit and diagnostics export done on Windows; signing, macOS and Linux packaging, accessibility and scaling checks, and the legal review handoff open. |

The release ships all three targets together (D2) and waits for every proof.


## 12. Compatibility, migration and rollout

- Local state: the baseline store and Start fresh come from SPEC-007. SPEC-008 added one transactional upgrade from schema 11 to 12 that preserved data (D18); later specifications added further steps (read `SCHEMA_VERSION` in `storage.rs`). Older builds cannot open upgraded state. `settings.toml` parsing tolerates the old format.
- `macos-v1` identities and SPEC-007 journals remain valid; `windows-v1`, `linux-v1` and the Windows journal rows are additive.
- The containment policy applies to new agent contexts; existing contexts keep resuming under their recorded policy version with a notice (D20). Integration settings are unchanged (D19).
- [SPEC-009](../SPEC-009-lan-collaboration/design.md) builds on this core and supersedes the transport and platform decisions of the former SPEC-002.


## 13. Risks

| Risk | Mitigation |
|---|---|
| Codex cannot enforce deny-within-read | P1 on macOS and Linux (open); D5b is pre-approved |
| Codex Windows sandbox fails the policy | P2 passed in elevated mode only; unelevated mode refuses turns with guidance (D5, D14) |
| Provider-enforced properties leak (Claude Code file tools, integrations) | Probe per tool class; matrix labels; documented residual risk; tool classes removed when unenforceable |
| Linux identity cannot be made persistent on some filesystems | P3 matrix; those filesystems stay read-only; ext4 required |
| CEF alpha instability, idle CPU on Linux, X11/XWayland only, installer growth | Accepted (D29); exact pin, deliberate upgrades, re-checked gate findings (D34) |
| Unsandboxed CEF renderers on Windows | Accepted (D35); strict CSP and sandboxed frame stay; sandbox state in diagnostics; switched on when supported |
| Chromium security fixes lag | 14-day rule for a rebuilt signed installer (D31). Without an updater, installed apps are not notified and stay vulnerable until reinstalled; accepted until SPEC-013 (D40) |
| Content frame reaches the Tauri bridge on an engine | P5 bridge-absence check, Isolation and host validation; residual risk accepted; separate webview where reachable (D24, D37) |
| CEF rendering, CSP, IME or accessibility problems | P5; recorded and worked around within Tauri; no Electron fallback (D37) |
| Windows application leaves a missing-target window | Journaled 4a/4b rows, POSIX renames, crash tests, explicit resolve actions |
| Git neutralisation incomplete | P7 hostile fixture; explicit-refresh fallback (REQ-055.7) |
| Signing identities or legal review delayed | Unsigned internal builds clearly labeled; pilot gated on user-owned prerequisites |
| Scope size | SPEC-007 split; increments with exit evidence; tracked findings stay out of scope |
| A lease handle inherited by a provider child keeps a specification locked after the app stops | Non-inheritable handles on every OS (§4.6); kill-and-restart test per OS (SCN-251) |
