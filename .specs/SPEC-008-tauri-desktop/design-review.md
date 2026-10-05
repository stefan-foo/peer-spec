# SPEC-008 design review — 2026-10-05

Scope: [requirements](requirements.md), [design](design.md), ADR-001 and ADR-003–006, and [analysis](analysis.md). The review checks them against the code at `078dc87` (branch `feature/SPEC-008-tauri-desktop`), the implemented and read-only [SPEC-007](../SPEC-007-core-foundations/design.md), and primary external documentation. It is a falsification review: it records defects, unsupported premises and missing decisions, not approval. The [tasks](tasks.md) trace each finding (`DR-nn`) to the work that resolves or proves it.

Evidence labels: **verified** (read in the code at `078dc87`), **explicit decision** (a recorded user decision), **external** (primary vendor or kernel documentation; listed under [External sources](#external-sources)), **assumption**, **unknown**.

## Verdict

> **Resolved 2026-10-05.** The user answered the open decisions (requirements D15–D27) and approved the design with the resolution directions below; see design §0. The verdict is kept as recorded.

**Not ready.** Gate-blocking issues:

- **DR-01:** SPEC-007's exit evidence is missing.
- **DR-02:** the design is unapproved, and the native parity target is unbounded.
- **DR-03:** the design claims no schema change but requires persisted-format changes.
- **DR-05:** the design's sandbox expectations are wrong per OS; the design must be revised to decision D14 (use whatever the installed Codex supports).
- **DR-08:** increment sequencing contradicts itself.
- **DR-09:** the provider seam is contradictory and unscheduled.
- **DR-36:** the content surface's isolation from application commands relies on a per-frame capability rule that Tauri does not provide.

The other findings can be carried as recorded follow-ups once their decisions are made.

## Findings

### DR-01 — SPEC-007 exit evidence is missing, and its implementation deviates where SPEC-008 depends on it

- **Severity:** blocker. **Type:** decision required.
- **Evidence (verified):**
  - SPEC-007 `tasks.md` has every "Verified on macOS" box open. T2.10 (budgets) and T6.3 (parity baseline) are not implemented. `.specs/PARITY-LEDGER.md` says "Not started" and has no rows.
  - The design (§1, §11) and REQ-046.1 require SPEC-007 to be complete, including the ledger baseline, before SPEC-008 work.
  - The implementation deviates from SPEC-007's design where SPEC-008 builds on it:
    - `AgentChoice.model` is a plain `String` (`agent/choice.rs:39-44`) where SPEC-007 §5.1 specifies `ModelRef`.
    - `AgentModel`, `AgentConfiguration`, `InlineChatDefaults` and `AgentRun` carry no provider.
    - Interface DTOs lack serde: `ChangeNotice`, `ChangeKind`, `OperationOutcome`, `ShutdownPreparation`, `SubmitRequest`, `RecoveryBlocker*` and `WorkbenchError`; the discussion filter types are serialize-only (SPEC-007 §3.5).
    - `AgentRuntime::drop` reports after 5 s and then joins without bound (`agent.rs:149-184`; SPEC-007 F-04).
- **Failure scenario:** SPEC-008 is built on an unverified core. A macOS regression found later cannot be attributed to SPEC-007 or to the ADR-006 extraction (T1.1). Tauri feature work has no ledger rows to prove parity against.
- **Resolution direction:** SPEC-007 is implemented and read-only, so SPEC-008 carries its open exit items as its own gated tasks (C1–C4). The deviations are fixed where SPEC-008 needs them: `ModelRef` in the provider seam (DR-09), DTO serde in C4, the bounded join in T1.17.

### DR-02 — The design is unapproved, and the native parity target has no cut-off

- **Severity:** blocker. **Type:** decision required.
- **Evidence (verified):** the design and ADR-001/003/004/005/006 are "Proposed". The requirements say no implementation is authorized. REQ-046.5 adds every native feature delivered after the baseline to the parity scope. D3 ("maintenance-only") is contradicted by upstream feature work, and Q4 (cut-off) is open. Upstream SPEC-011-macos-interface-alignment and SPEC-012-session-context-provider-usage are proposed native features. Q1 (specification numbering) is open. Q3 was answered on 2026-10-05: the Electron plan is retired.
- **Failure scenario:** each new native feature adds Tauri work and ledger rows before the pilot. The pilot exit (REQ-046.2) recedes as long as native work continues.
- **Resolution direction:** approve the design with the resolutions below, and decide Q4: a cut-off commit, or a rule that native features land in both interfaces.

### DR-03 — "SPEC-008 adds no schema change" contradicts the persisted data it requires

- **Severity:** high. **Type:** confirmed conflict.
- **Evidence (verified):**
  - Design §12 claims no schema change, yet SPEC-008 requires new persisted data:
    - REQ-053.8 per-run enforcement matrix, and REQ-053.3 integration record;
    - provider-carrying context references (§5.6), while `editing_specs.worker_provider_thread_id`, `agent_contexts.provider_thread_id`, `agent_continuity.provider_thread_id` and `agent_reconciliation_requests.provider_thread_id` carry none;
    - `ModelRef` in stored settings, preferences, runs and admissions;
    - new journal step kinds (§4.5);
    - the integration reset notice state (§12);
    - durable Git reservations (§6, REQ-055.6).
  - `settings.toml` parsing requires every key (`agent/persistence.rs:121-182`).
  - The skill package digest includes the executable bit (`agent/skills.rs:651,667`), so X-11's OS-neutral digest changes stored digests.
  - On macOS both apps share one store (D4) but are released through different channels (Tauri updater versus native builds).
- **Failure scenario:** the implementation either changes formats without the transactional upgrade that AGENTS.md requires, or invents ad-hoc JSON compatibility per field. After one app upgrades the shared store, the other refuses it.
- **Resolution direction:** list every persisted change and decide one transactional upgrade from schema 11 (T1.21), and say in §12 that older builds cannot open it. Release schema-changing versions of both macOS apps together, or record that a skewed native build is refused.

### DR-04 — The policy change reaches the native app and every stored agent context at once

- **Severity:** high. **Type:** confirmed conflict.
- **Evidence (verified):**
  - REQ-061.2: "until adoption, its existing behavior SHALL remain unchanged". Design §12: the policy change "also applies to the native app".
  - The policy is enforced in the core (`agent/policy.rs`).
  - Continuity compares the requested overrides and `developerInstructions` on resume and refuses on any difference with "The repository or agent permission settings changed. Start a new agent context explicitly." (`agent/continuity.rs:216-223`). The policy change rewrites both.
  - Single-worker contexts rotate whenever the serialized `AgentConfiguration` differs (`agent/scheduling/context.rs:25-41`), and new integration fields change it.
  - The native app has no UI for the matrix or for opt-in settings until Mac session A.
- **Failure scenario:** a core update silently disables MCP, plugins and web search for native users. Every discussion's agent context stops resuming, and every Single worker context rotates. A probe failure refuses turns with no native explanation.
- **Resolution direction:** land T1.23 and T1.24 together with native adoption (T1.27). State the continuity and worker-context invalidation in §12 as an accepted, one-time effect, or version the policy so that resume reports it explicitly.

### DR-05 — The expected sandbox mechanisms are wrong, and the D5b fallback cannot be enforced on Windows

- **Severity:** high. **Type:** confirmed conflict (external evidence); decision made (D14).
- **Evidence:**
  - **Linux:** design §5.2 expects deny-list reads enforced by Landlock. Codex's Linux sandbox uses bubblewrap with seccomp by default. Landlock is a deprecated opt-in fallback that Codex refuses for filesystem-restricted policies. Landlock can also only grant access, never deny below a granted tree, and the kernel patch that would allow it is not merged (external).
  - **Ubuntu 24.04:** bubblewrap needs unprivileged user namespaces, which Ubuntu 24.04 restricts through AppArmor by default. The AppArmor profile that would lift this for bubblewrap is not enabled by default (external). On a stock D2 Linux target the Codex sandbox may not start at all.
  - **Windows:** Codex's elevated sandbox enforces deny-read carve-outs with ACL deny entries, but it rejects read allow-lists because it requires `:root` read. The unelevated mode cannot enforce every carve-out and limits network only through environment controls (external, Codex source 0.160.0).
  - **Beta:** Codex permission profiles, including deny entries, are documented as beta (external).
  - **D5b conflict:** D5b applies scoped reads "for every provider on every OS". That is exactly the policy Codex's elevated Windows sandbox refuses, although it can enforce D5.
  - **D5b scope:** D5b names only the repository, specification, skill roots and added folders, omitting the platform paths every shell command needs. The current profile reads `":root"` and `":minimal"` with no deny entries (`agent/policy.rs:450-469`, verified).
- **Failure scenario:**
  - P1 fails on one OS, D5b is applied everywhere as pre-approved, and Codex refuses that policy on Windows, so agents are unavailable there.
  - On stock Ubuntu 24.04, bubblewrap cannot set up its namespace, so Codex has no OS sandbox and is unavailable under REQ-053.4.
  - D5b's literal read set breaks `rg` and `git`, or is widened silently during implementation.
- **Decided 2026-10-05 (D14):** Peer Spec uses whatever sandbox the installed Codex supports on each OS. Codex's installer or administrator sets it up; Peer Spec installs no OS components and runs no Codex setup. The policy may differ per OS.
- **Resolution direction:** revise design §5.2–5.4 to D14. P1 and P2 record what the installed Codex enforces on each OS, and the policy version records the per-OS result. Where scoped reads are used, define the platform read set (Codex's `:minimal` plus named toolchain locations). A machine whose Codex sandbox does not run gets refused turns with guidance to set Codex up (T0.5, T0.6).

### DR-06 — The credential deny list is incomplete and ignores credentials in the environment

- **Severity:** high. **Type:** high-risk omission (security).
- **Evidence:**
  - Design §5.1's list omits common token stores: `~/.npmrc`, `~/.cargo/credentials.toml`, `~/.pypirc`, the GitHub CLI's `hosts.yml` (`~/.config/gh`, `%APPDATA%\GitHub CLI`), shell and PowerShell histories, other agents' transcripts (`~/.codex/sessions`, `~/.claude/projects`), `.env` files in other checkouts, and Windows `%APPDATA%\Microsoft\Credentials` and `Protect` (DPAPI).
  - The provider process inherits the whole environment; the core sets only `TMPDIR` (`agent/transport/process.rs:45`, verified). No `shell_environment_policy` is configured, so environment tokens reach agent commands depending on Codex defaults.
- **Failure scenario:** a prompt injection in a repository file makes the agent read `~/.npmrc` or print `$GITHUB_TOKEN`. The secret goes to the model provider in tool output, and denying `~/.ssh` did not help.
- **Resolution direction:** a versioned, per-OS, user-extendable credential catalog owned by the core (T1.2). An explicit environment policy for agent commands, part of the policy version and probed. Prefer scoped reads (D5b) as the default if the catalog cannot be made credible.

### DR-07 — The matrix and probe cover only shell commands, and several provider spawns bypass the policy

- **Severity:** high. **Type:** unverified assumption and omission.
- **Evidence:**
  - Design §5.2 says "Codex runs every agent action through shell commands", and the probe runs through `command/exec` only (§5.3).
  - Codex's other tools behave differently (external, Codex documentation and source 0.160.0):
    - `apply_patch` writes and `view_image` reads go through a sandboxed helper process, unless the profile grants full-disk write or read; then they run inside the Codex process.
    - Web search is a hosted tool outside the command sandbox.
    - MCP stdio servers are child processes of Codex and do not run inside the command sandbox.
    - The app-server's experimental `process/spawn` runs commands without any sandbox.
  - Verified in code:
    - Discovery, `skills/list` and `generate-json-schema` spawn Codex without the `peer-ask` profile (`agent/policy.rs:250-298`, `agent/skills.rs:243-295`, `agent/prompt_protocol.rs:42-55`).
    - `skills/list` does not disable MCP.
    - The probe cache key is executable identity plus configuration digest, with no policy, probe or OS component (`agent/provider_cache.rs:230-252, 344-355`).
    - The current network check is one UDP connect to `127.0.0.1:9`.
- **Failure scenario:**
  - The run shows "OS-enforced" while image reads run inside the Codex process.
  - A user who enables MCP gets servers with full user access, still under the command sandbox's label.
  - A kernel or sandbox change keeps a stale "passed" result.
  - An MCP server starts during skills discovery although the user disabled MCP.
- **Resolution direction:**
  - Inventory tool classes per Codex version (T0.9).
  - Label in-process tools as provider-enforced at best, and label enabled integrations that run outside the sandbox (MCP, web search) as unenforced.
  - Never use `process/spawn`, and apply the policy's integration overrides to every spawn.
  - Add the policy version, the probe version and an OS enforcement fingerprint to the cache key (T1.24).

### DR-08 — The increment sequence contradicts itself

- **Severity:** high. **Type:** confirmed conflict.
- **Evidence (verified in the documents):**
  - P1 and P6 are increment-0 exit gates (§5.4, §11), but their macOS runs are scheduled in Mac session A "during increment 1" (§8). Containment work waits for P1 ("No other containment work starts until it settles the policy").
  - P3, P4 and P6 prove platform primitives that ADR-006 says are written in increment 1, so the proofs need throwaway prototypes outside `platform/`.
  - P5 needs Tauri, React and Vite approved and installed in increment 0.
  - Release builds refuse storage without the reviewed SQLite source ID (`storage/sqlite_build.rs`), and today only macOS scripts build it, yet the cross-platform build driver arrives with packaging in increment 5.
- **Failure scenario:** increment 0 cannot exit without a Mac session that is not scheduled. Proof code is written twice. Internal release builds of the Tauri app refuse their store until increment 5.
- **Resolution direction:**
  - Increment 0 keeps only the proofs that need no core code: P1 on Linux plus an early Mac session, P2, P5, P7 and P8.
  - The ADR-006 extraction comes first in increment 1, and P3, P4 and P6 become acceptance proofs of the platform submodules.
  - The SQLite build step moves to increment 1 (T1.3), and CI produces unsigned packages from increment 2.

### DR-09 — The provider seam contradicts itself and is not scheduled

- **Severity:** high. **Type:** confirmed conflict.
- **Evidence:**
  - §5.6: "SPEC-008 does not add an abstract provider framework". Yet SCN-235 and SCN-252 need a second fake provider that streams, asks, proposes and reports Compact unavailable through the same runner. That requires dispatch on the provider.
  - Verified in code:
    - no `providers/` module exists;
    - Codex protocol names (`thread/start`, `turn/start`, `thread/compact/start`, `command/exec`, `model/list`, `skills/list`) are spread across `agent/`;
    - Codex-shaped data is persisted (`Capture.skill_inputs` as Codex JSON, the continuity boundary fields, the `*provider_thread_id` columns);
    - `Actor::Provider` accepts only `codex` (`conversations/actor.rs:13-39`).
  - No increment in §11 schedules the move to `agent/providers/codex/`.
- **Failure scenario:** SCN-235 cannot be implemented without the framework the design forbids. Or the refactor lands unplanned inside the containment work and hits persisted formats (DR-03).
- **Resolution direction:** decide the minimal seam (a closed enum with a test-only variant, or one trait) and schedule it (T1.22). Otherwise move SCN-235 and SCN-252 to SPEC-010.

### DR-10 — The AppImage contradicts the "system runtimes are never shipped" rule

- **Severity:** high. **Type:** confirmed conflict (external evidence).
- **Evidence:**
  - D11, REQ-059.2 and ADR-005 say WebKitGTK and GTK are never shipped, and bundling one fails CI. REQ-058.1 nevertheless ships an AppImage.
  - Tauri's AppImage bundles all dependencies: the bundler copies the WebKit helper processes into the AppDir and runs linuxdeploy's GTK plugin. The `.deb` instead declares `libwebkit2gtk-4.1-0` and `libgtk-3-0` as dependencies (external, Tauri documentation and bundler source; T0.11 inspects a built package).
  - The AppImage is also the only self-updating Linux format in the design (§9.3).
- **Failure scenario:** the gate fails the Linux release by design, or the gate gets an exception that ships LGPL libraries without the legal review that D11 required.
- **Resolution direction:** the user decides one of three options. Drop the AppImage (`.deb` only, with update notifications). Add a reviewed "shipped dynamically linked LGPL" class. Or ship a different self-updating format.

### DR-36 — The iframe's isolation from commands rests on an unverified origin check, not on capabilities

- **Severity:** high. **Type:** confirmed conflict (external evidence).
- **Evidence:**
  - Design §7.1: "Only the main and discussion windows hold application-command capabilities; content iframes hold none." Tauri assigns capabilities to windows and webviews, not to frames. Its documentation warns that on Linux it cannot distinguish a request from an embedded iframe from one by the window itself (external).
  - On Windows, WebView2 always adds Tauri's scripts to subframes, so the IPC bridge exists inside the iframe there. Tauri's fix for an earlier advisory blocks iframe invocations except on Windows when origins match (external, GHSA-57fm-592m-34r7).
  - Whether a sandboxed opaque-origin frame (`Origin: null`) is rejected comes from reading Tauri's source, not from documented behaviour.
- **Failure scenario:** a renderer bug or a sanitiser bypass lets content script run in the frame, and on Windows or Linux it invokes application commands (accept a proposal, read another specification). REQ-056.1's main security boundary rests on an untested assumption.
- **Resolution direction:** P5 tests command invocation from the frame on each engine, including WebView2's subframe injection. Choose an isolation mechanism Tauri documents, such as content in a separate webview without IPC access, or the Isolation pattern, instead of "iframes hold no capabilities" (T0.10, T2.4).

### DR-11 — Process ownership cannot deliver "all descendants within a bounded time" as designed

- **Severity:** medium. **Type:** unverified assumption and omission.
- **Evidence:**
  - Verified in code:
    - Teardown sends SIGKILL only (`agent/transport/process.rs:159-194`).
    - The waits have no deadline: `child.wait()`, the drain loop and both reader joins, and the post-kill wait in `prompt_protocol.rs:75`.
    - `send()` is a blocking `write_all` on the provider's stdin (`:148-157`), so a provider that stops reading blocks stop.
    - Git reader joins have no deadline (`repository/process.rs:220-249`).
    - Group signals are sent after the leader may have been reaped.
  - Design §5.5 bounds reader joins but not stdin writes.
  - External:
    - Process groups do not contain descendants that call `setsid`.
    - `PR_SET_PDEATHSIG` fires when the spawning *thread* exits and covers only the direct child.
    - `CTRL_BREAK` can reach only processes that share the caller's console. A GUI app has none unless it first attaches to the child's console with `AttachConsole`, which the design does not mention.
- **Failure scenario:** an escaped daemon keeps the stdout pipe open, so stop hangs or orphans survive (SCN-169). A provider that never reads stdin blocks the run worker past any stop. On Windows the "graceful" step silently does nothing.
- **Resolution direction:** a writer thread with a deadline, deadline-bounded waits, and no reap before the group signal (T1.17). On Linux, a subreaper or descendant sweep, or narrow REQ-053.6's wording. On Windows, stdin EOF or protocol shutdown, then `TerminateJobObject`.

### DR-12 — Windows renames: the POSIX flag does not help, and transient sharing violations are not handled

- **Severity:** medium. **Type:** confirmed conflict (external evidence).
- **Evidence:**
  - REQ-048.8 says renames use POSIX semantics "so an editor holding the target open does not block them", and design §4.4–4.5 forbids `REPLACE_IF_EXISTS`.
  - The POSIX flag changes behaviour only together with replace-if-exists. Moving the target in step 4a needs DELETE access, so a handle opened without delete sharing blocks it whatever the flag (external).
  - Defender and the search indexer open files briefly, so object installs, step 4a and the replace of `settings.toml` and `workbench.holder` (`storage/settings.rs:22-31`, `std::fs::rename`) can fail transiently.
- **Failure scenario:** SCN-222's first branch never happens for editors that hold files without delete sharing. Antivirus scans turn into spurious conflicts or failed setting saves.
- **Resolution direction:** drop the POSIX-semantics rationale; the typed conflict is the designed outcome. Add a bounded retry for sharing violations at every Windows rename and replace before reporting (T1.9, T1.10).

### DR-13 — Windows Start fresh: the sibling-lock protocol is underspecified

- **Severity:** medium. **Type:** high-risk omission.
- **Evidence:** design §4.6 says any opener "checks the sibling lock first". A check is time-of-check to time-of-use: an opener can pass the check before Start fresh takes the sibling lock, then take the inner lock after Start fresh closes it. A directory rename on Windows also fails with access denied while any file inside the directory is open, whatever the share modes of those handles (the indexer, antivirus, an editor; external). SPEC-007's archive renames while holding the lock (`storage/data_directory.rs:99-150`), which Windows cannot do.
- **Failure scenario:** Start fresh fails intermittently, or a second process opens the store between the archive rename and the new lock (REQ-073.3).
- **Resolution direction:** every opener *acquires* the sibling lock before the inner lock. Start fresh holds it across close, rename, create and lock. A failure caused by a transient handle is retried and then reported, leaving the original directory untouched (T1.14).

### DR-14 — Windows identity and write admission have gaps

- **Severity:** medium. **Type:** high-risk omission.
- **Evidence:**
  - The volume component comes from a path (`GetVolumeNameForVolumeMountPointW`), not from the opened handle, which already reports its volume serial (`FileIdInfo`; external).
  - No proof matrix covers Windows identity persistence (NTFS, ReFS Dev Drive, BitLocker, removable drives, reboot, ID reuse), although P3 covers Linux.
  - Admission ("NTFS/ReFS with open-by-file-ID") does not exclude remote volumes, which report the remote filesystem's name.
  - Project and specification roots are not classified by filesystem kind today; only the data directory is (`storage/data_directory.rs`, verified).
- **Failure scenario:** source writes are admitted on an SMB share where file IDs and rename semantics are not the local NTFS ones. An identity taken through a remapped mount point does not match after remount.
- **Resolution direction:** handle-derived identity; a Windows identity proof matrix (T1.11); remote devices read-only with a reason (T1.8).

### DR-15 — The reparse-point policy would make ordinary files unreadable

- **Severity:** medium. **Type:** confirmed conflict (external evidence).
- **Evidence:** design §4.3 rejects "symlinks, mount points/junctions and other non-cloud tags". Files compressed with `compact /EXE` (WOF) and Data Deduplication files carry reparse tags yet are ordinary data (external).
- **Failure scenario:** a specification on a Dev Drive with deduplication, or a compressed folder, cannot be read.
- **Resolution direction:** reject name-surrogate tags (and AppExecLink and WSL symlinks), and accept data tags (T1.8).

### DR-16 — The file-event source has two owners, and the macOS Tauri build has none

- **Severity:** medium. **Type:** confirmed conflict.
- **Evidence (verified):**
  - The core has no event source; interfaces call `note_file_events` (`watch.rs:133`; native: `App/FileEventStream.swift`).
  - SPEC-007 §6 assigns event sources to interfaces, citing AGENTS.md.
  - SPEC-008 REQ-073.5 and §4.6 put a `notify` source *in the core*, for Windows and Linux only.
- **Failure scenario:** the macOS Tauri build never refreshes on file changes. Or the core gains a watcher that the native app does not use.
- **Resolution direction:** decide the owner. The recommendation is the Tauri host crate on all three OSes, while the native app keeps FSEvents (T1.16). Then reword REQ-073.5.

### DR-17 — The content-surface design breaks the shared renderer and leaves half its protocol undefined

- **Severity:** medium. **Type:** confirmed conflict.
- **Evidence (verified):**
  - The renderer's current CSP allows `style-src 'self' 'unsafe-inline'` (`renderer/index.html:6`). `discussion-find.js:37` creates a `<style>` element, and Mermaid's SVG output carries `<style>`.
  - The planned iframe CSP (§7.3) omits `'unsafe-inline'`.
  - The native app calls about 20 renderer globals directly (`peerSpecRender`, markers, inline slots, find, zoom, reveal); across an opaque-origin iframe these become `postMessage` traffic. `renderer/protocol.json` defines only the nine renderer-to-host messages.
  - The asset URL grammar lives in Swift (`ReaderAssetRequest.swift`).
  - §7.1 still says "retained asset bytes", but SPEC-007 made reads side-effect-free (SPEC-007 §2.5).
  - Overlays positioned outside the iframe cannot use ARIA relationships with anchors inside it, and their scroll ownership is not decided.
- **Failure scenario:**
  - Diagrams and find highlighting lose their styling under the planned CSP.
  - Host-to-renderer commands are unvalidated and unversioned.
  - A second copy of the asset URL parser drifts.
  - Overlays lag while scrolling, and screen-reader users lose the link between markers and discussion cards.
- **Resolution direction:** P5 decides the style policy. Version both message directions in `protocol.json`, and share one asset URL grammar. Decide scroll ownership and the accessible structure (T0.10, T2.4).

### DR-18 — Git: the reservations, progress and the P7 fallback do not match the delivered core

- **Severity:** medium. **Type:** confirmed conflict.
- **Evidence (verified):**
  - REQ-055.6 asks for durable reservations. SPEC-007 already removed the lock across Git with in-memory `CheckoutReservations` (`workbench_state.rs:150-171, 446-457`), so durability would need schema (DR-03) and crash classification that no section designs.
  - Under exclusive data-directory ownership, a durable reservation protects against no live process.
  - Progress (§6) needs a new `ChangeKind` variant, a change to the feed and FFI contract (`change_feed.rs:69-106`).
  - P7's fallback (REQ-055.7) covers passive inspection only; nothing covers network operations when a key cannot be neutralised.
  - Today Git is `/usr/bin/git` with only `hooksPath` and `fsmonitor` overridden, one 30 s limit and no version check (`repository/process.rs:159-256`).
- **Failure scenario:** schema work and recovery states get added for a protection with no adversary. Or a fetch keeps running a repository-configured program with no defined outcome.
- **Resolution direction:** keep in-memory reservations plus startup lock-file detection and reword REQ-055.6, or design durable reservations completely. Record the `ChangeKind` addition. Define P7's fail path for network operations (T1.20, T0.8).

### DR-19 — The owner-only data directory may conflict with Codex's Windows sandbox

- **Severity:** medium. **Type:** decision made (D14); technical check remains.
- **Evidence:**
  - REQ-073.2 requires an owner-only DACL. Run scratch and capture live under the data directory (`agent/capture.rs:711-722`, verified).
  - Codex's elevated Windows sandbox, the mode its documentation prefers, starts its setup through an administrator prompt. Setup creates the local users `CodexSandboxOffline` and `CodexSandboxOnline`, a `CodexSandboxUsers` group, firewall rules and WFP filters, and writes ACL entries on readable and writable roots. The app-server exposes `windowsSandbox/setupStart` so a client triggers it (external, Codex documentation and source 0.160.0).
  - The unelevated mode needs no administrator, but isolates network only through environment controls.
  - REQ-058.1 requires a per-user install without administrator rights.
- **Failure scenario:** sandboxed commands cannot write scratch, so every agent run fails on Windows. Or Codex rewrites ACLs inside `~/.peerspec` without the user knowing.
- **Decided 2026-10-05 (D14):** Peer Spec uses whichever Windows mode the Codex installation was set up with, and it never calls `windowsSandbox/setupStart`. Codex's administrator prompt and system changes belong to whoever installs Codex, so REQ-058.1's per-user, no-administrator install still holds for Peer Spec itself.
- **Resolution direction:** P2 checks that run scratch and capture under the owner-only `~/.peerspec` work with each Codex mode, including the ACL entries Codex adds for its sandbox users. If they do not, scratch moves to a location Codex can use. The matrix shows the configured mode's labels (T0.6).

### DR-20 — UI state contradicts D4 and claims native behaviour that does not exist

- **Severity:** medium. **Type:** confirmed conflict.
- **Evidence:**
  - D4 says application data lives in `~/.peerspec`. WebView profile data and the window-state plugin's files are expected to default to OS application-data folders, which an NSIS uninstall may remove (assumption; not checked against Tauri documentation).
  - REQ-057.5 and SCN-231 require reading positions restored after restart "as in the native app". The native app keeps them in memory only (`App/WorkbenchViewModel.swift:270, 849-854`, verified).
- **Failure scenario:** an implementation either invents an unowned persistence store or fails SCN-231. Uninstall deletes state that the design says is preserved.
- **Resolution direction:** decide whether reading positions persist. That is new behaviour with a core owner (preferences) and a parity divergence. Pin the WebView data and window-state locations (T2.7, T2.9).

### DR-21 — The updater bypasses the quit flow

- **Severity:** medium. **Type:** high-risk omission.
- **Evidence:** installing an update quits the app (§9.3), but no section routes it through `prepare_shutdown` (active turns, queued jobs, Git and source operations, drafts; SPEC-007 §5.3).
- **Failure scenario:** an update kills a running turn or a journaled application step. It recovers safely but surprises the user, and queued work pauses with no warning.
- **Resolution direction:** install updates only after the quit flow (T3.5, T5.4).
- **Moved 2026-10-06 (D40):** the update half moved to [SPEC-013](../SPEC-013-desktop-updater/requirements.md) (REQ-075.1, SCN-264). The quit flow itself stays T3.5.

### DR-22 — A single instance per app breaks separate data directories

- **Severity:** medium. **Type:** high-risk omission.
- **Evidence:** REQ-073.4 forwards a second launch to the running window. The documented run command and tests use `--data-directory` for disposable state (AGENTS.md; `App/WorkbenchViewModel.swift:114`). The single-instance plugin keys instances by the application identifier and always forwards the second launch's arguments, then exits. Only Linux offers an app-defined D-Bus ID (external, plugin source).
- **Failure scenario:** a test or demo instance with its own data directory is forwarded to the user's running app instead of starting.
- **Resolution direction:** key single instance by data directory, or disable forwarding when an override is given (T2.7).

### DR-23 — ADR-006's function set omits facts that domain code needs

- **Severity:** medium. **Type:** high-risk omission.
- **Evidence (verified):**
  - Domain code inspects errno (`ELOOP`, `ENOENT`, `ENOTDIR` in `catalog.rs:232`, `projects/root_completion.rs:50` and `storage_maintenance.rs:531-572`), `MetadataExt` timestamps and link counts (`files.rs`, `review/*`), exit signals (`repository/process.rs`), `HOME` and `TMPDIR`, macOS metadata names (`files.rs:218`, `creation.rs:34`) and executable search paths (`agent/policy.rs:43-90`).
  - ADR-006's eight functions cover none of these, and its CI rule forbids `cfg` outside `platform/`.
- **Failure scenario:** the extraction either breaks the rule or grows an undocumented platform surface.
- **Resolution direction:** extend ADR-006, which is still proposed, with neutral open-error classes, metadata, exit status and OS facts (T1.1, T1.2).

### DR-24 — The no-hydration guarantee has no documented Windows mechanism and does not cover Git or agents

- **Severity:** medium. **Type:** unverified assumption and decision required.
- **Evidence:**
  - Design §4.3 relies on `FILE_OPEN_NO_RECALL` so that "a no-recall read failure maps to `Unavailable(OnlineOnly)`". Microsoft documents that flag only for the open itself, not for later reads.
  - The Cloud Files documentation says ordinary file APIs hydrate transparently and describes no per-process way for an application to block hydration. Users can block an application in Settings (external).
  - `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` only tells the caller that a read would fetch content.
  - Outside the core's reads: Git status may read file contents, and agent commands such as `rg` or `cat` read whatever they reach.
- **Failure scenario:**
  - A file dehydrated between the attribute check and the read downloads anyway (SCN-219).
  - Selecting a project in OneDrive (status refresh), or asking an agent, downloads online-only files despite "nothing downloads" (SCN-155).
- **Resolution direction:** P6 must test the read path empirically before REQ-048.5 is promised. If no mechanism holds, narrow the requirement to "never reads a file whose attributes show it is not local" and accept the race explicitly. Limit the scope to the app's own reads and document Git and agent behaviour, or refuse repository features and agents on cloud roots (T1.12).

### DR-25 — Opening citations in an editor regresses from the native app's design

- **Severity:** medium. **Type:** confirmed conflict.
- **Evidence (verified):** the native app opens editors through URL schemes (`vscode://file/...`, `idea://...`; `Features/Reader/ExternalEditor.swift`). Design §7.4 switches to command forms (`code --goto`, `idea --line`). On Windows those commands are usually `.cmd` shims, which REQ-053.5 forbids launching.
- **Failure scenario:** on Windows, "open in editor" either runs a `.cmd` through `cmd.exe` or never works.
- **Resolution direction:** use registered URL schemes where the editor has one, and native executables resolved without a shell otherwise; never `.cmd` (T1.26).

### DR-28 — The primary Linux identity source is not in Ubuntu 24.04's kernel

- **Severity:** medium. **Type:** confirmed conflict (external evidence).
- **Evidence:**
  - Design §4.2 takes the filesystem UUID from `FS_IOC_GETFSUUID` "(kernel 6.5+, Ubuntu 24.04 ships 6.8)". The ioctl was merged in Linux 6.9, and `STATX_SUBVOL` in 6.10.
  - Ubuntu 24.04's GA kernel is 6.8; only later HWE kernels include both (external).
  - On the D2 target's GA kernel, every identity therefore comes from the block-device fallback. ADR-003 rejects that fallback as the only source for LUKS, LVM, bind mounts and btrfs subvolumes, and no design text names the btrfs subvolume source.
- **Failure scenario:** identities on stock 24.04 rest on an unproven path. Moving from the GA kernel to an HWE kernel changes the identity source and, unless both produce the same UUID, every identity on that machine.
- **Resolution direction:** specify the fallback precisely, for example the filesystem UUID resolved from `st_dev` through `/dev/disk/by-uuid` without reading raw devices. Require that both sources yield the same value. Run P3 on the GA and HWE kernels. Admit btrfs only with a named subvolume source (T1.6, T1.7).

### DR-37 — The updater manifest can pair a higher version with an older signed artifact

- **Severity:** medium. **Type:** high-risk omission (security; external evidence).
- **Evidence:** design §9.3 rests update integrity on TLS and the artifact signature, and states that the manifest is unsigned. The Tauri updater refuses downgrades by comparing the *manifest's* version. Unless `requireSignedVersion` is enabled (default off), the version inside the artifact's signature is not checked against the manifest (external, updater source).
- **Failure scenario:** whoever controls the release origin or its TLS, for example through a compromised GitHub account, serves an old, validly signed build labelled with a higher version. Pilots then roll back to a release with known vulnerabilities.
- **Resolution direction:** enable `requireSignedVersion`, keep `allowDowngrades` off, and test a mismatched manifest (T5.4).
- **Moved 2026-10-06 (D40):** to [SPEC-013](../SPEC-013-desktop-updater/requirements.md) (REQ-075.2, SCN-263).

## Minor findings (recorded follow-ups)

| ID | Finding | Evidence | Resolution |
|---|---|---|---|
| DR-26 | §4.4 says leases use std `try_lock`; §4.6 names `LockFileEx`/`flock`. `TemporaryFilesLease` (shared and exclusive, `storage_maintenance.rs:68-102`) is missing from REQ-073.6. | verified | One platform lock API for all three lock owners (T1.15). |
| DR-27 | §3: "NotAdmitted is retried by the host's command wrapper". The retry already runs inside `execution::submit` (`execution.rs:189`). A second layer would triple the budget. | verified | The host adds no retry (T2.2). |
| DR-29 | Windows names with unpaired surrogates are not covered (REQ-048.6 covers Linux only). | assumption | Skip with a warning (T1.8). |
| DR-30 | SCN-218's case collision exists only in case-sensitive Windows directories. | external | Test on a case-sensitive directory (T1.8). |
| DR-31 | tauri-driver supports only Windows and Linux, so Tauri macOS ledger evidence is manual unless a third-party embedded WebDriver (`@wdio/tauri-service`) passes the dependency gate. Wayland cannot restore window positions (SCN-231). | external | Budget Mac session B, or gate the third-party driver; restore size only on Wayland. |
| DR-32 | CI's `windows-2025` image is Windows Server, not Windows 11 (D2). | external | Manual Windows 11 evidence for OneDrive, Defender and Dev Drive. |
| DR-33 | Tauri's default `webviewInstallMode` is `downloadBootstrapper`, which fetches WebView2 at install time if it is missing. `embedBootstrapper`, `offlineInstaller` and `fixedRuntime` ship the runtime, which the system-runtime rule forbids. | external | Keep download or skip; make the gate fail on the shipping modes (T5.2). |
| DR-34 | TypeScript generation from core DTOs needs a derive in the core or a duplicate DTO layer. tauri-specta for Tauri 2 is a release candidate (2.0.0-rc.25) on pre-1.0 dependencies. | external | Decide the generator and where its derive lives (C4, T2.2). |
| DR-38 | Codex's npm package layout changed twice in 2026 (to `@openai/codex-win32-x64` with `vendor/<triple>/bin/codex.exe`), and the binary needs its sibling helpers (Windows sandbox setup, command runner, `rg`). A fixed "known package layout" (§5.5) breaks on a Codex update. | external | Resolve from the package's own metadata; accept only layouts proven in P8; launch in place without copying (T0.7, T1.25). |
| DR-35 | REQ-058.6 exports "redacted logs", but the design defines no application log. The core only prints warnings to stderr (`eprintln!` in `agent.rs`, `workbench_state.rs`, `storage/sqlite_build.rs`) and writes an opt-in provider startup trace (`agent/diagnostics.rs`); a GUI app loses stderr. | verified | Define a persistent, redacted log owned by the core or the host before T5.6. |

## Questions for the user (separate from defects)

1. Approve starting the parts of increment 0 that need no core change (T0.1–T0.10) before C1–C3 finish in a Mac session?
2. Q4: the cut-off for native feature work (DR-02).
3. DR-10: the AppImage's fate.
4. DR-03: approve one transactional schema upgrade after baseline 11?
5. DR-16 and DR-20: the owner of the file-event source, and whether reading positions persist across restart.
6. Q1: specification numbering, answered on 2026-10-05 (SPEC-008, SPEC-009 planned LAN, SPEC-010).

Answered on 2026-10-05 (D14): the read policy follows whatever the installed Codex sandbox supports on each OS. Peer Spec neither installs OS components such as AppArmor profiles nor runs Codex's Windows sandbox setup; whoever installs Codex sets it up (DR-05, DR-19).

## Not verified

- No code was built or run for this review. Codex sandbox behaviour, WebView CSP and iframe IPC handling, and Windows rename and hydration semantics rest on vendor documentation and source reading until P1, P2, P4, P5 and P6 run.
- Codex facts refer to Codex 0.160.0 (documentation and source). The host has 0.144.6, and the behaviour has changed between versions.
- No built AppImage or `.deb` was inspected (T0.11).
- Line numbers refer to `078dc87`.

## External sources

Fetched on 2026-10-05.

| Finding | Claim | Source |
|---|---|---|
| DR-05 | Landlock rules only grant access, and no carve-out is possible below a granted hierarchy (`LANDLOCK_ADD_RULE_NO_INHERIT` proposed, not merged) | https://docs.kernel.org/userspace-api/landlock.html ; https://man7.org/linux/man-pages/man2/landlock_add_rule.2.html ; LKML v9 series (mirror) https://ratatoskr.run/linux-security-module/2026/06/17157873/t |
| DR-05, DR-07 | Ubuntu 24.04 restricts unprivileged user namespaces through AppArmor by default, which affects sandboxes built on bubblewrap | https://documentation.ubuntu.com/release-notes/24.04/ ; https://bugs.launchpad.net/ubuntu/+source/apparmor/+bug/2046844 |
| DR-11 | `PR_SET_PDEATHSIG` follows the creating thread, and fork clears it for descendants | https://man7.org/linux/man-pages/man2/PR_SET_PDEATHSIG.2const.html |
| DR-11 | `GenerateConsoleCtrlEvent` reaches only processes sharing the caller's console; `AttachConsole` is the documented route | https://learn.microsoft.com/en-us/windows/console/generateconsolectrlevent ; https://learn.microsoft.com/en-us/windows/console/attachconsole |
| DR-12 | The POSIX-semantics rename flag is defined only together with replace-if-exists; renaming needs DELETE access, which conflicts with handles opened without delete sharing | https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information ; https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fscc/4217551b-d2c0-42cb-9dc1-69a716cf6d0c ; https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew |
| DR-13 | Renaming a directory that contains open files fails with access denied | https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/87f86c9b-6c2a-4803-84b7-131a74a434fa ; https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/133840e4-778e-44ca-9b41-da2323615075 |
| DR-14 | `FILE_ID_INFO` returns the volume serial and 128-bit file ID for the open handle; NTFS IDs carry a reuse sequence number but are not unique over time | https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info ; https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fscc/e4185a8a-ed8d-4f98-ab55-ca34dc8916e6 |
| DR-15 | WOF (single-file compression) and dedup reparse tags are data tags, not name surrogates | https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fscc/c8e77b37-3909-4fe6-a4ea-2b9d423b1ee4 ; https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-isreparsetagnamesurrogate |
| DR-24 | No documented per-process way to block Cloud Files hydration; `FILE_OPEN_NO_RECALL` is documented for the open only | https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntcreatefile ; https://learn.microsoft.com/en-us/windows/win32/cfApi/build-a-cloud-file-sync-engine ; https://learn.microsoft.com/en-us/windows/win32/fileio/file-attribute-constants |
| DR-28 | `FS_IOC_GETFSUUID` was merged in Linux 6.9 and `STATX_SUBVOL` in 6.10; Ubuntu 24.04's GA kernel is 6.8 | https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/commit/?id=41bcbe59c3b3fa7171dd2e3a365e6d5154198f30 ; https://man7.org/linux/man-pages/man2/statx.2.html ; https://ubuntu.com/kernel/lifecycle |
| DR-05, DR-19 | Codex's Windows sandbox runs commands under a restricted token, with readable-root and network options | `codex sandbox --help`, Codex CLI 0.144.6 on the review host |
| DR-05, DR-19 | Codex Windows sandbox modes: elevated (administrator setup, sandbox users, firewall and WFP rules, ACL entries; deny carve-outs only, read allow-lists rejected) and unelevated (no administrator; environment-level network controls) | https://developers.openai.com/codex/windows.md ; https://developers.openai.com/codex/config-reference.md ; https://github.com/openai/codex/blob/rust-v0.160.0/codex-rs/windows-sandbox-rs/src/setup.rs |
| DR-05 | Codex's Linux sandbox uses bubblewrap and seccomp by default; Landlock is a deprecated fallback | https://developers.openai.com/codex/sandboxing.md ; https://github.com/openai/codex/blob/rust-v0.160.0/codex-rs/linux-sandbox/README.md |
| DR-05 | Permission profiles with `read`, `write` and `deny` entries, documented as beta; unenforceable policies are refused | https://developers.openai.com/codex/permissions.md ; https://github.com/openai/codex/blob/rust-v0.160.0/codex-rs/protocol/src/permissions.rs |
| DR-07 | `command/exec` runs one command under the server sandbox; `process/spawn` runs without one; `apply_patch` and `view_image` go through a sandboxed helper unless the profile has full-disk access; MCP stdio servers and web search run outside the command sandbox | https://developers.openai.com/codex/app-server.md ; https://developers.openai.com/codex/agent-approvals-security.md ; https://github.com/openai/codex/blob/rust-v0.160.0/codex-rs/core/src/tools/handlers/view_image.rs ; https://github.com/openai/codex/blob/rust-v0.160.0/codex-rs/core/src/tools/runtimes/apply_patch.rs |
| DR-10 | The AppImage bundles all dependencies (WebKit helper processes, the linuxdeploy GTK plugin); the `.deb` declares WebKitGTK and GTK | https://v2.tauri.app/distribute/appimage/ ; https://v2.tauri.app/distribute/debian/ ; https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/linux/appimage/linuxdeploy.rs |
| DR-22 | Single instance is keyed by the application identifier; only Linux has an app-defined D-Bus ID | https://v2.tauri.app/plugin/single-instance/ ; https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/single-instance/src/lib.rs |
| DR-31 | tauri-driver supports Windows and Linux only | https://v2.tauri.app/develop/tests/webdriver/ |
| DR-33 | NSIS `webviewInstallMode` options and default | https://v2.tauri.app/distribute/windows-installer/ |
| DR-34 | tauri-specta 2.0.0-rc.25 is a pre-release | https://github.com/specta-rs/tauri-specta/releases/tag/v2.0.0-rc.25 |
| DR-36 | Capabilities apply to windows and webviews; on Linux Tauri cannot tell iframe requests from the window's own; WebView2 injects scripts into subframes; iframe invocations are blocked except on Windows with matching origins | https://v2.tauri.app/security/capabilities/ ; https://v2.tauri.app/concept/inter-process-communication/isolation/ ; https://github.com/tauri-apps/tauri/security/advisories/GHSA-57fm-592m-34r7 |
| DR-37 | The update manifest is unsigned; `requireSignedVersion` (default off) binds the signed version; downgrades are refused by manifest version | https://v2.tauri.app/plugin/updater/ ; https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/updater/src/config.rs |
| DR-38 | Codex npm layout and launcher environment | https://github.com/openai/codex/blob/rust-v0.160.0/codex-cli/bin/codex.js |
