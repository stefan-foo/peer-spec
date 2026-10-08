# Design — SPEC-008 Tauri desktop app

Status: **Approved for implementation by the user on 2026-10-05** with the resolutions in §0. Proposed 2026-10-04 and revised the same day after the [independent review](../REVIEW-SPEC-004-SPEC-006.md). Inputs: [requirements](requirements.md) (decisions D1–D13 and defaults G1–G3), [analysis](analysis.md), [SPEC-007](../SPEC-007-core-foundations/design.md) and the project [engineering rules](../../AGENTS.md). Architecture decisions: [ADR-001](adrs/001-tauri-shell-in-process-core.md), [ADR-003](adrs/003-portable-source-application.md), [ADR-004](adrs/004-uniform-agent-containment.md), [ADR-005](adrs/005-dependency-gate.md), [ADR-006](adrs/006-central-platform-module.md) (proposed 2026-10-05); ADR-002 moved to [SPEC-007 ADR-001](../SPEC-007-core-foundations/adrs/001-core-execution-lanes-and-change-feed.md). Implementation follows the approved [tasks](tasks.md).

**Revised 2026-10-05** for the upstream editing-coordination commits (`ec906b1`–`a8f2823`): lease porting (§4.6), provider-neutral editing types (§5.6), the Activity interface (§7.2), native work outside maintenance (§8), parity rows (§10) and the schema number (§12). Upstream specifications are cited by folder name. This specification was renumbered from SPEC-004 to SPEC-008 on 2026-10-05 (SPEC-007 Q1; see the requirements header).

**Proposed revision 2026-10-05 ([ADR-006](adrs/006-central-platform-module.md)):** platform code moves into one internal `platform` module of the core instead of submodules of `files/`, `agent/` and `repository/` (§2, §11 increment 1). Approved with the rest of this design on 2026-10-05.

**Revised 2026-10-06 (D40):** the updater moved to [SPEC-013](../SPEC-013-desktop-updater/design.md). SPEC-008 ships no updater and makes no update checks (§7, §9.3, §11, §13).

## 0. Approved resolutions (2026-10-05)

The user approved this design together with the [design review](design-review.md)'s resolution directions and the decisions D15–D27 in the [requirements](requirements.md#decisions-recorded-with-the-user--2026-10-05-design-approval). The resolution of each `DR-nn` finding is binding where a later section is less specific; the sections below were updated for the decisions that change them.

| Area | Resolution | Source |
|---|---|---|
| Sequencing | Increment 0: proofs and gates without portable-core code (P1 Linux, then macOS in an early Mac session; P2, P5, P7, P8; tool-class inventory; gate; CI skeleton). Increment 1 starts with the ADR-006 extraction; P3, P4 and P6 are acceptance proofs of its submodules; the SQLite build step is in increment 1. | D17, DR-08 |
| Schema | One transactional upgrade 11 → 12 (§12). | D18, DR-03 |
| Policy | Versioned policy; existing contexts resume under their recorded version. Integrations keep today's switches and defaults. Credential catalog plus environment allowlist. Mechanisms follow the installed Codex per OS. | D14, D19–D21, DR-04–DR-07 |
| Provider seam | Closed `ProviderKind` enum with a test-only fake variant; Codex code under `agent/providers/codex/`. | D22, DR-09 |
| Linux packaging | `.deb` only. The download-link update notices moved to SPEC-013 (D40). | D23, DR-10 |
| Content surface | Sandboxed iframe plus Tauri's Isolation pattern and host-side message validation, checked by P5 per engine (D37: bridge-absence check); separate webview where the bridge is reachable. `style-src 'unsafe-inline'`. Both renderer message directions versioned in `protocol.json`; one asset URL grammar. | D24, DR-17, DR-36 |
| File events | Core-owned `notify` source on all three OSes. | D25, DR-16 |
| UI state | Reading positions per session; WebView data and window state under the data directory; single instance keyed by data directory. | D25, DR-20, DR-22 |
| Git | In-memory reservations plus startup lock detection; confirmation naming any non-neutralisable program before a network operation; progress through a new `ChangeKind` variant. | D26, DR-18 |
| Cloud files | Own reads never open non-local data; race accepted; Git and agents documented with a project warning. *Superseded 2026-10-08 (D43): cloud files are ordinary files, see §4.3.* | D26, DR-24 |
| Bindings | `specta` derives behind an optional core feature. tauri-specta has no Tauri 3 release, so `specta-typescript` generates the bindings and the call wrappers are hand-written (§2, T2.2 deviation). | D27, DR-34, D29 |
| Other findings | DR-11–DR-15, DR-19, DR-21, DR-23, DR-25–DR-33, DR-35, DR-37, DR-38 as written in the review and traced in the tasks. | Review |

## 1. Overview

SPEC-008 starts after [SPEC-007](../SPEC-007-core-foundations/requirements.md) is complete. By then the core has its service layer, change feed, typed errors, baseline store, journaled operations, the editing scheduling with its Activity state computed in Rust, the domain rules moved from Swift, the shared `renderer/` and the parity ledger baseline. SPEC-008 has two parts that land in order:

1. **Portable core**: per-platform file identity, file access, durable writes, the Windows application steps, process ownership, Git hardening and agent containment with an enforcement matrix, proven on Windows 11, Ubuntu 24.04 and macOS 14. SPEC-007's guarantees are delivered on Windows and Linux (REQ-073).
2. **Tauri application**: a thin host crate, a React/TypeScript interface, the shared renderer in a contained surface, packaging and signing for a team pilot. In-app updates are SPEC-013 (D40).

```mermaid
flowchart LR
  subgraph Tauri app (Windows, Linux, macOS)
    UI[React/TS interface] -- invoke / Channel --> H[peer-spec-desktop host]
    UI --- C[Content surface: shared renderer in sandboxed iframe]
  end
  subgraph Native app (macOS)
    S[SwiftUI/AppKit] --> F[peer-spec-ffi UniFFI]
  end
  H --> SV[Core service layer from SPEC-007]
  F --> SV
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
  peer-spec-ffi/         existing UniFFI adapter (mapping only after SPEC-007)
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
xtask/                   cross-platform build driver (SQLite, licences, notices, SBOM, packaging)
.github/workflows/       CI matrix (extends the SPEC-007 macOS job)
```

Generated outputs (UniFFI Swift bindings, TypeScript bindings, `renderer/protocol.json`) are regenerated by the build and never edited by hand.

## 3. Core service layer

Delivered by [SPEC-007 design §3](../SPEC-007-core-foundations/design.md#3-core-service-layer-req-050-adr-001). The Tauri host is a second adapter: each command submits to a core lane, and the host forwards `ChangeNotice` values over one Tauri `Channel` per window. `NotAdmitted` is retried by the host's command wrapper with the same budget as the native adapter.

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

**Cloud placeholders (REV-23).** No open may hydrate a file:

| Platform | Open | Check | At read |
|---|---|---|---|
| Windows | `FILE_OPEN_NO_RECALL` together with `FILE_OPEN_REPARSE_POINT` | `FileAttributeTagInfo` on the opened handle: cloud tags accepted only without `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE` | Attributes and identity are re-read from the same handle used for the data read; a no-recall read failure maps to `Unavailable(OnlineOnly)`. |
| macOS | Process I/O policy `IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES` set to off | `SF_DATALESS` in `st_flags` | A dataless read fails instead of downloading and maps to `Unavailable(OnlineOnly)`. |
| Linux | No placeholder system; FUSE-backed mounts are network filesystems | — | — |

Amendment 2026-10-08 (T1.12): the Windows row's open is replaced. `FILE_OPEN_NO_RECALL` is rejected with "invalid parameter" together with the handle-relative options on NTFS here, so the entry is first opened for `FILE_READ_ATTRIBUTES` only with `FILE_OPEN_REPARSE_POINT` and refused as `Unavailable(OnlineOnly)` when its attributes carry `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE`; only then is the same file object reopened for reading and the check repeated on that handle. There is no no-recall read failure: a dehydration between that check and the read downloads the file (the race D26 accepts; P6 measures the OneDrive case).

Amendment 2026-10-08 (D43, supersedes the cloud-placeholder table and the T1.12 amendment above): Peer Spec no longer classifies or refuses cloud placeholders. On Windows `open_child` is again one handle-relative `NtCreateFile` with `FILE_OPEN_REPARSE_POINT` and read access; the reparse-point policy (data tags such as cloud files accepted, name surrogates refused), the 8.3 short-name alias refusal and the identity checks around a read are unchanged. Directory enumeration returns names only. A read of an online-only file leaves fetching its data to the sync engine, as any application does; listing and watching never read file data, so data is fetched only for a document the user opens, an image a rendered document shows, or an agent capture. A fetch that fails is an ordinary read error for that entry. `OpenRefusal::OnlineOnly`, `platform::Residency`, `Inventory::online_only` and the Windows `placeholders` module are removed. On macOS the dataless I/O policy and the `SF_DATALESS` check are not built. Not verified: a read through a `FILE_OPEN_REPARSE_POINT` handle of a dehydrated OneDrive file was not observed on this host (OneDrive did not free the probe file's space); `FILE_ATTRIBUTE_OFFLINE` stands in for it in the regression test.

Inventories classify entries from directory metadata without opening data. A placeholder entry is `Unavailable(OnlineOnly)` with guidance. A document that references it as an image renders an unavailable-image block with the same guidance (SCN-219, SCN-220). *Withdrawn 2026-10-08 (D43): placeholders are inventoried and read like other files.* An entry that fails to open becomes a per-entry warning (R-03). On Linux a non-UTF-8 name is skipped with a warning. Membership checks for a single path walk only that path's components (P-02).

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
| Cloud-root refusal | Under `%OneDrive%`, `%OneDriveCommercial%` or `%OneDriveConsumer%`, or an ancestor carrying cloud-provider attributes | None detectable; documented |
| Owner-only | Protected DACL granting the user only | `0700` / `0600` |
| Start fresh | The archive rename needs the lock handle closed first. The app takes a sibling `<dir>.start-fresh.lock`, closes the inner lock, renames, creates the new directory and its lock, then releases the sibling. Any process opening `<dir>` checks the sibling lock first. | Same as macOS (rename while holding the lock) |
| Watch events | Core-owned `notify` source feeding the core watch set, on every OS including macOS (D25) | Same |
| Second launch | One instance per data directory: a second launch for the same directory focuses the existing window (SCN-238); a different directory starts normally (D25, DR-22) | Same |
| Run and queue leases (REQ-073.6) | `RunLease` today uses `flock(LOCK_EX \| LOCK_NB)` on a file opened with `O_NOFOLLOW \| O_CLOEXEC`, mode `0600` (`agent/ownership.rs`). Windows: `LockFileEx(LOCKFILE_EXCLUSIVE_LOCK \| LOCKFILE_FAIL_IMMEDIATELY)` on a handle opened without following reparse points and not inherited by provider processes; the OS releases it when the process exits. | `flock` as on macOS, with `O_NOFOLLOW \| O_CLOEXEC` |

Amendment 2026-10-08 (D43): the cloud-root refusal row is withdrawn on every OS, including the macOS home-relative roots `~/Library/CloudStorage` and `~/Library/Mobile Documents` and the project cloud-folder warning that reused the rule (DR-24); `StoreRefusal::CloudProviderRoot` is removed. Network refusal and the default directory are unchanged, and the default directory stays outside synced folders. Accepted risk: a data directory that the user places in a synced folder can see sync conflicts or conflicting copies of its SQLite database and lock files while Peer Spec holds it.

Leases are used by run recovery, queue dispatch and activation, storage cleanup and source admission. The handle must never be inherited by a provider child, or a stopped app would leave a lease held by an orphan. SCN-251 covers a kill during `Applying` on each OS.

## 5. Agent provider (REQ-053, ADR-004)

### 5.1 Containment policy

One policy version applies on every OS:

| Property | Rule |
|---|---|
| Reads | Everything the user can read **except** the deny list: `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.azure`, `~/.config/gcloud`, `~/.kube`, `~/.docker/config.json`, `~/.netrc`, `~/.git-credentials`, Git credential stores, browser profile directories, OS credential stores (Keychain files, Windows Credential Manager/DPAPI folders, Secret Service), `~/.codex/auth.json`, `~/.claude/.credentials.json` and other provider authentication files, and `~/.peerspec` except the current run's capture. **Fallback D5b:** if proof P1 fails, reads are limited to the repository, specification, skill roots and user-added folders, with the deny list still applied inside them. |
| Writes | Only the run's scratch directory. |
| Network | None for agent commands. Model traffic is the provider's own. |
| Integrations | MCP servers and plugins/apps keep today's Settings switches and per-turn overrides (existing values kept, new installs on); web search follows the user's Codex configuration (D19). Recorded on each run and shown in its details; enabled integrations that run outside the command sandbox are labelled not sandboxed. Every provider spawn uses the same settings (F-03, DR-07). |
| Environment | Agent commands receive an explicit environment allowlist; credential variables are removed (D21, DR-06). |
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

### 5.4 Increment-0 containment proofs, in order

| # | Proof | Pass | Fail |
|---|---|---|---|
| P1 | Codex deny-within-broad-read on macOS and Linux with `permissions.<name>.filesystem.<glob> = "deny"`, including temporary-directory reads (SPEC-001 ADR-003 recorded a leak) | D5 policy on that OS | D5b scoped reads with a named platform read set on that OS (D14) |
| P2 | Codex `[windows] sandbox` modes (`unelevated` first, because the installer is per-user without administrator rights; then `elevated`) against the selected policy | Windows shell class OS-enforced | Windows release decision returns to the user |

P1 is the first exit gate of increment 0 (REV-2). No other containment work starts until it settles the policy.

### 5.5 Executable resolution and process ownership

Resolution per OS without a shell, in order: saved path, the provider's install-directory variable (`CODEX_INSTALL_DIR`), official installer locations, `PATH` (on Windows only entries with `.exe`), then known package layouts (for an npm global install, the native binary at its fixed path inside the package, verified as a native executable). `.cmd` and `.bat` shims are never executed or parsed (REV-33, S-09, SCN-168). The executable's identity is recorded.

| Platform | Ownership | Teardown |
|---|---|---|
| macOS | Process group | Close stdin → `SIGTERM` group → grace → `SIGKILL` group, only while the leader is unreaped (F-06) |
| Linux | Process group + `PR_SET_PDEATHSIG`; `pidfd` for waits and signals | Same sequence through the pidfd |
| Windows | Job Object with `KILL_ON_JOB_CLOSE`; child created suspended, then assigned | Close stdin → `CTRL_BREAK` → grace → `TerminateJobObject` |

Reader threads are joined with a deadline and detached afterwards; the run settles with an explicit diagnostic. `TMPDIR`/`TEMP`/`TMP` point to scratch. Developer instructions describe the actual policy and no longer encourage disabled integrations. Continuity no longer reads or hashes provider-named files (A-10, F-07).

### 5.6 Provider seam (REQ-062)

Codex-specific code stays under `core/agent/providers/codex/` (transport, policy translation, protocol, discovery, matrix expectations). Runs, answers, questions, steering, proposals, policy and enforcement matrices are provider-neutral types. Model choices are `ModelRef { provider, model_id }` values shown in one provider-agnostic selector. SPEC-010 introduces the provider interface when Claude Code is implemented; SPEC-008 does not add an abstract provider framework. SCN-235 uses a test-only second fake provider to prove the types are neutral.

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
- **Driver neutralisation (REV-14):** before running, the core lists configured driver names with `git config --name-only --get-regexp '^(filter|diff|merge)\.'`, which only reads configuration files including includes. For each name it passes `-c filter.<n>.clean= -c filter.<n>.smudge= -c filter.<n>.process= -c filter.<n>.required=false -c diff.<n>.textconv= -c diff.<n>.command= -c merge.<n>.driver=`.

**Passive inspection** (status, branches, worktree list, `ls-tree` previews) adds `-c protocol.allow=never`, `-c credential.helper=` (an empty value resets the helper list), `-c core.askPass=`, `-c core.sshCommand=false`.

**User-started network operations** (fetch, and switch or worktree creation that fetch) reset the helper list with `-c credential.helper=` and then re-add only the values read from `git config --global --get-all credential.helper` and `--system`. The same applies to `core.askPass` and `core.sshCommand`, with `ssh -o BatchMode=yes` as the default. Repository-local values never run (G2, SCN-228). `protocol.ext.allow=never` is always set.

**Proof P7 (increment 0):** for Git 2.36 and the current Git for Windows, a hostile repository fixture configures every program-valued key in Git's configuration documentation (filters, textconv, merge drivers, fsmonitor, hooks, helpers, askpass, sshCommand, `diff.external`, `core.alternateRefsCommand`, `gpg.program`). Each key writes a marker file if run. Passive inspection and network operations must leave no marker. If any key cannot be neutralised, REQ-055.7 applies: automatic status becomes an explicit refresh with a warning.

**Time and cancel.** Inspection keeps a short limit. Network and checkout operations have no fixed short limit, stream `--progress` to an operation notice and are cancelled by the user. Cancellation stops gracefully, then forcefully, signalling only an unreaped group or job. Afterwards the core checks for `index.lock` and ref locks and reports them with guidance (R-10).

**Locking.** Mutations take the in-memory checkout reservation for affected projects (delivered by SPEC-007), release every core lock, run Git, then reconcile in a short transaction. At startup, leftover `index.lock` and ref locks are detected and reported (D26).

**Non-neutralisable programs.** If P7 finds a repository-configured program that cannot be neutralised for a network operation, that operation asks for an explicit confirmation naming the program (D26). Progress reaches interfaces through a new `ChangeKind` variant, a recorded change-feed and FFI contract change (DR-18).

**Paths.** Git paths pass through the shared normalization (verbatim prefix removed, identity compared), and pathspecs are built with `/` and `--literal-pathspecs` (SCN-229).

## 7. Tauri application (REQ-045, REQ-056, REQ-057)

### 7.1 Host crate

`peer-spec-desktop` contains: application setup; one `#[tauri::command]` wrapper per core operation submitting to core lanes; the change-feed channel; the renderer and asset protocols (serving retained asset bytes by resource ID, never JSON-encoded); window management for main and detached discussion windows; and capabilities. Only the main and discussion windows hold application-command capabilities. Because Tauri scopes capabilities to windows and webviews, not frames, the app enables Tauri's Isolation pattern and the host validates every IPC message. P5 checks per engine that the content frame has no usable Tauri bridge. It does not actively probe command calls, and the residual risk is accepted (D24, D37, DR-36). Where the bridge is reachable, content moves to a separate webview without IPC. The host selects the web engine per target (D29): Tauri's CEF runtime (`tauri-runtime-cef`, embedded Chromium) on Windows and Linux, the system WKWebView through wry on macOS. Windows and Linux therefore ship one engine, and Peer Spec patches it (D31). The CEF profile lives under `<data directory>/webview/cef`, and Chromium extensions are disabled. About and diagnostics show the engine, the pinned Chromium and CEF versions and the renderer sandbox state (D31, D35). The planned plugins are dialog, opener (restricted to the core's external-open decisions), clipboard, single-instance and window-state; the tasks track which are in use. The updater plugin belongs to SPEC-013 (D40). The folder dialog uses the system dialog, and on Linux the XDG portal only (T2.2).

Tauri 3 is alpha and APIs can change between alphas, so upgrades are taken deliberately and each re-checks the D34 gate findings (D29, D34). Known alpha risks are accepted: idle CPU use on Linux CEF and installers about 170 MB larger (D29).

**Typed commands (T2.2, D28).** The core's serde format is the wire format: snake_case fields, externally tagged enums and snake_case command arguments. The optional core feature `specta` adds type derives; `specta-typescript` generates `desktop/src/generated/bindings.ts`, and a host test fails when it is stale. tauri-specta (D27) has no Tauri 3 release, so the call wrappers in `desktop/src/ipc` are hand-written over the generated types. This is revisited when tauri-specta supports Tauri 3.

### 7.2 Interface architecture

- React 18+ with strict TypeScript; features reach the core only through `src/ipc/`; feature folders mirror the native app's features.
- **Data:** a small versioned entity cache keyed by core IDs. Commands return snapshots. `ChangeNotice` invalidates or refetches, and `Resync` refetches visible data. There is no TypeScript copy of domain rules.
- **Activity:** an Activity popover per specification with the native contents: mode header and pending switch, Pause and Resume, the request list with positions and reorder, detail with inline changes, questions, revise, Run now with its warning, Skip and resume, and worker context actions. A specification's agent mode lives in Settings → Agent edits. Queue position, blockers, Run now and move eligibility, and composer send gating come from the core fields that SPEC-007 §6 adds; the interface only renders them. `EditingChanged` notices replace the native 1 s revision polling.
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

## 8. Native macOS app maintenance (REQ-061)

- CI builds the native app on macOS for every change, including UniFFI regeneration (SPEC-007 REQ-072.1).
- SPEC-007 has already moved the renderer, adopted the data-directory lock, the baseline store, the change feed, typed errors and `submit_and_act`, and removed the duplicated Swift rules.
- Mac session A (during increment 1): containment matrix display, enforcement labels and the external-open policy in the native app; macOS proofs P1 and P6.
- Mac session B (before the pilot): signing, notarization and installed-app checks for the macOS Tauri build; macOS parity-ledger evidence for the Tauri build; native-app regression suite.
- Native-only findings tracked in the analysis (A-09, C-12, C-13, T-05, P-11) are scheduled into these sessions when time allows.
- **Decided 2026-10-05 (D16):** no new native features before SPEC-008 is delivered; SPEC-011 and SPEC-012 follow SPEC-008 and land in both apps. The core-owned file-event source (D25) replaces FSEvents in a Mac session. History: upstream native feature work did not follow D3: editing coordination shipped on 2026-10-03/04, and SPEC-011-macos-interface-alignment and SPEC-012-session-context-provider-usage are proposed. Each feature that lands before the parity baseline becomes baseline rows. Each later one is added under REQ-046.5 with its own Tauri evidence. SPEC-012-session-context-provider-usage needs a schema change, which must follow the baseline rule of SPEC-007 §2.3 if it lands after the baseline. The user decides whether D3 still holds (Q4).

## 9. Build, release and supply chain (REQ-058, REQ-059, REQ-060)

### 9.1 Build driver

`cargo xtask` (Rust, so no extra runtime is needed on any OS) replaces the macOS-only scripts for shared steps: SQLite compilation with the reviewed flags and per-target output, SQLite source verification, licence inventory from `.crate` archives, notices, SBOM, renderer manifest verification and packaging. CEF preparation is a separate step in `tools/cef-fetch`: it downloads the pinned binary distribution, verifies its archive hashes and prints the `CEF_PATH` that builds need. Builds run offline from the recorded artifact (D29). On Windows, `scripts/run-desktop.ps1` prepares or re-verifies CEF and the reviewed SQLite under `%LOCALAPPDATA%`. `scripts/build-app.sh` calls the same xtask steps for the native app. `.gitattributes` adds `* text=auto eol=lf` (vendor stays `-text`). The SQLite startup assertion is SPEC-007's, applied on every target.

### 9.2 Dependency gate (ADR-005; REV-13)

Components are classified before the licence check:

| Class | Examples | Rule |
|---|---|---|
| Shipped | Rust crates and npm packages compiled or bundled into an artifact; vendored renderer libraries | Allowlist: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0; MPL-2.0 and EPL-2.0 for listed unmodified components. Anything else, including GPL, AGPL, LGPL, SSPL, BUSL and non-commercial licences, fails CI. |
| System runtime | GTK4 and its libraries on Linux (dynamically linked, provided by the OS package manager, declared as `.deb` dependencies); the system WebKit on macOS (provided by the OS) | Not shipped. Listed in a separate notices section with licence and source. Included in the legal review. A component in this class that the build tries to bundle fails CI. |
| CEF distribution | The pinned CEF binary archive (Chromium, CEF and their notices) that Windows and Linux builds ship (D29) | Exact version and verified archive hashes; offline builds from a recorded artifact; BSD-3-Clause CEF notices and the Chromium credits file in product notices. Not a system runtime: it is bundled. |
| Build only | Toolchains, xtask helpers, test tools, the CEF download tool | Gate applies (licence, source, pin, advisories); not listed in product notices. |

- `cargo-deny` for licences, banned sources, duplicate checks and RustSec advisories, with OSV queries retained. Accepted Tauri 3 findings (build-only `bzip2-1.0.6` and `CDLA-Permissive-2.0`, RUSTSEC-2025-0057, RUSTSEC-2024-0370) are recorded in `deny.toml` and `supply-chain/approvals.toml` and re-checked on every Tauri upgrade (D34). MPL-2.0 is allowed for unmodified registry dependencies, with the source location in the notices (D30).
- npm: committed lockfile, `npm ci --ignore-scripts`, registry signature verification, licence check from the lockfile, exact versions.
- CycloneDX SBOM per release for shipped components, with system runtimes listed as external dependencies and the CEF distribution as a shipped component. Notices are generated per target from the actual package set.
- MPL/EPL components (UniFFI, elkjs inside Mermaid, and the MPL packages that come in through Tauri and Vite, D30) are recorded as replaceable: UniFFI disappears if the native app is retired, and Mermaid can be bundled without ELK layout.
- Legal review of the final inventory, including the system-runtime class, before the first public release is a user-owned release prerequisite.

### 9.3 Packaging and signing (REV-28); updates moved to SPEC-013

| Target | Packages | Signing |
|---|---|---|
| Windows 11 x64 | NSIS per-user installer, carrying the CEF files (about 170 MB larger, D29) | Authenticode via Azure Trusted Signing or an OV certificate (user procures) |
| macOS 14+ arm64 | `.app` in `.dmg` | Developer ID + notarization (user procures Apple Developer Program) |
| Ubuntu 24.04 x64 | `.deb` only; carries the CEF files and declares GTK4 dependencies, not WebKitGTK (D23, D29); must provide a working renderer sandbox (D35) | GPG-signed checksums |

SPEC-008 ships no updater and makes no update checks (D40). A newer release is installed over the existing installation; installing over it and uninstalling keep `~/.peerspec`. The updater design that was here (signature verification against a pinned key, a TLS manifest from a pinned origin, `requireSignedVersion` and no downgrades (DR-37), postpone and disable, the Linux download-link notice, and installing only after the quit flow (DR-21)) is now [SPEC-013 design](../SPEC-013-desktop-updater/design.md) (REV-20). Release notices are available with the installed app. No telemetry; the diagnostics export is generated locally with redaction tests.

Because Peer Spec ships Chromium, each release tracks CEF and Chromium security releases, and About and diagnostics show the pinned CEF version (D31). Until SPEC-013, a high- or critical-severity fix ships as a rebuilt signed installer within 14 days of the upstream CEF build that contains it. Installed apps are not notified, so users stay on the vulnerable build until they reinstall; this is an accepted risk (§13).

Settings and the documentation disclose network traffic the app does not control: model and tool traffic by the agent provider, and the web engine's own traffic (the shipped Chromium on Windows and Linux, the system WebKit on macOS) (REQ-058.5, SCN-233).

### 9.4 CI

GitHub Actions on `windows-2025`, `ubuntu-24.04` and `macos-14`:

| Job | Contents |
|---|---|
| gate | fmt, clippy `-D warnings`, cargo-deny, npm licence/signature checks, component classification, notices/SBOM generation |
| core | `cargo test --locked` on all three OSes, using the fake provider and an isolated Git environment |
| native | UniFFI generation and SwiftPM release build of the native app (macOS; from SPEC-007) |
| desktop | Tauri build on all three OSes, with CEF prepared by `tools/cef-fetch` on Windows and Linux; component tests (Vitest); end-to-end tests on Windows and Linux (the driver for CEF is open; the earlier tauri-driver plan assumed WebView2 and WebKitGTK; on Windows `scripts/e2e/` drives debug builds over the DevTools protocol, T2.12) |
| renderer | Renderer tests on CEF (Windows and Linux) and WebKit (macOS) |
| proofs (manual/self-hosted) | Identity matrix, containment probe with a real Codex, cloud placeholders, Git neutralisation, installed-package and signing checks |

Tests use `tools/fake-codex` instead of shebang scripts. Git tests isolate `HOME`, `GIT_CONFIG_NOSYSTEM` and `GIT_*`. Fault hooks are process-global (from SPEC-007).

## 10. Parity ledger (REQ-046)

The ledger and its baseline are defined in [SPEC-007 design §8](../SPEC-007-core-foundations/design.md#8-parity-ledger-req-0714-rev-8). SPEC-008 adds three evidence columns (Tauri macOS, Tauri Windows, Tauri Linux), filled by the increment that delivers the behavior: reading in increment 2, discussions, agents and editing coordination (modes, queue, Activity, worker context) in increment 3, review, conflict policies, reconciliation and recovery in increment 4. Evidence is an automated end-to-end test name, or a manual check record (date, build, target, observer) for behavior CI cannot reproduce. An empty disposition blocks the team pilot (REQ-046.2).

## 11. Delivery increments

Prerequisites (D17): SPEC-007 exit item C1 passes before increment-1 code merges, and the parity baseline C3 exists before increments 2–4 (REV-8). The [tasks](tasks.md) were approved with this design on 2026-10-05 and follow the review's order (DR-08).

| Increment | Outcome | Exit evidence |
|---|---|---|
| 0. Proofs and gates (D17) | P1 deny-within-read (Linux, then macOS in an early Mac session; selects the per-OS policy); P2 Codex Windows sandbox; P5 renderer CSP, bridge absence, IME and accessibility on CEF and WKWebView; P7 Git neutralisation; P8 executable resolution; Codex tool-class inventory; Linux `.deb` contents including the renderer sandbox (D35). Also the dependency gate with component classes, the CI skeleton on three OSes and `.gitattributes`. | Each proof passes, applies its pre-agreed fallback, or returns a named decision to the user. |
| 1. Portable core | Existing macOS calls moved behind `platform/` with no behavior change (ADR-006), then the reviewed SQLite build per target, platform modules for files, durability, Windows application steps, processes, run and queue leases, the file-event source, Git and provider policy; P3, P4 and P6 as acceptance proofs; schema 12; provider seam; enforcement matrix and probe; REQ-073 guarantees | Core tests and proofs on all three OSes; Mac session A |
| 2. Tauri read workbench | Catalog, reader, source, find, zoom, repository inspection, external opening, settings | Ledger reading entries on three OSes |
| 3. Discussions and agents | Conversations, composers, questions, steering, refinement, skills, notifications, matrix display | Ledger agent entries on three OSes |
| 4. Review and recovery | Proposal review/accept/reject, recovery blockers and resolve actions, repository mutations | Ledger review and recovery entries |
| 5. Team pilot | Packaging, signing, notices/SBOM, diagnostics export, accessibility and scaling checks (the updater is SPEC-013, D40) | Signed installs, and installs over an earlier release, on three OSes; Mac session B; ledger complete |

Tauri work (increments 2–4) can start on macOS and Linux before Windows file safety is complete, but the release ships all three targets together (D2) and waits for every proof.

## 12. Compatibility, migration and rollout

- Local state: the baseline store and Start fresh come from SPEC-007. SPEC-008 adds **one transactional upgrade from schema 11 to 12** that preserves data (D18): run enforcement matrices and integration records, the policy version per agent context, provider-carrying model and context references, the Windows journal step kinds and any persisted probe cache. Older builds cannot open schema 12. Both macOS apps that write schema 12 are released together; a skewed native build is refused, never corrupted. `settings.toml` parsing tolerates the old format.
- `macos-v1` identities and SPEC-007 journals remain valid; `windows-v1`, `linux-v1` and the Windows journal rows are additive.
- The containment policy change also applies to the native app: new agent contexts lose access to denied credential locations (or to everything outside the scope under D5b) and receive the environment allowlist. Integration settings are unchanged (D19). Existing contexts keep resuming under their recorded policy version with a notice (D20). The native app shows the matrix after Mac session A, which lands together with the policy change.
- The README statement that agents read any file the account can read changes to the selected policy.
- AGENTS.md gains a Tauri section (one design with OS conventions, React Aria controls, content isolation rules, validation commands) while keeping the native-UI rules for the native app.
- The former SPEC-002 is not edited here; [SPEC-009](../SPEC-009-lan-collaboration/design.md), which absorbed it, supersedes its transport and platform decisions.
- The baseline store is schema 11 (SPEC-007 §2.3), because upstream builds already wrote schemas 9 and 10; SPEC-008 upgrades it to 12.

## 13. Risks

| Risk | Mitigation |
|---|---|
| Codex cannot enforce deny-within-read | P1 first; D5b pre-approved, so increment 0 still exits |
| Codex Windows sandbox fails the policy | P2 early; Windows release decision returns to the user (D5) |
| Provider-enforced properties leak (Claude Code file tools, integrations) | Probe per tool class; matrix labels; documented residual risk; tool classes removed when unenforceable |
| Linux identity cannot be made persistent on some filesystems | P3 matrix; those filesystems stay read-only; ext4 required |
| CEF alpha instability, idle CPU on Linux, X11/XWayland only, installer growth | Accepted (D29); exact pin, deliberate upgrades, re-checked gate findings (D34) |
| Unsandboxed CEF renderers on Windows | Accepted (D35); strict CSP and sandboxed frame stay; sandbox state in diagnostics; switched on when supported |
| Chromium security fixes lag | 14-day rule for a rebuilt signed installer (D31). Without an updater, installed apps are not notified and stay vulnerable until reinstalled; accepted until SPEC-013 (D40) |
| Content frame reaches the Tauri bridge on an engine | P5 bridge-absence check, Isolation and host validation; residual risk accepted; separate webview where reachable (D24, D37) |
| CEF rendering, CSP, IME or accessibility problems | P5; recorded and worked around within Tauri; no Electron fallback (D37) |
| Windows application leaves a missing-target window | Journaled 4a/4b rows, POSIX renames, crash tests, explicit resolve actions |
| Git neutralisation incomplete | P7 hostile fixture; explicit-refresh fallback (REQ-055.7) |
| Cloud placeholder hydrates despite flags | P6; such files are refused before any data read. *Withdrawn 2026-10-08 (D43): hydration on read is intended; P6 is removed.* |
| Signing identities or legal review delayed | Unsigned internal builds clearly labeled; pilot gated on user-owned prerequisites |
| Scope size | SPEC-007 split; increments with exit evidence; tracked findings stay out of scope |
| Native parity target keeps moving (upstream feature work despite D3) | Baseline fixed at a named commit; later native features added as ledger rows (REQ-046.5); D3 returned to the user (Q4) |
| A lease handle inherited by a provider child keeps a specification locked after the app stops | Non-inheritable handles on every OS (§4.6); kill-and-restart test per OS (SCN-251) |
