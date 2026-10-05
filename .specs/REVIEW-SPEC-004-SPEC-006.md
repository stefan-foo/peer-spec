# Independent review: SPEC-004 (Tauri desktop) and SPEC-006 (Claude Code provider)

> **Renumbered 2026-10-05.** This review predates the renumbering: "SPEC-004" here is now SPEC-008-tauri-desktop and "SPEC-006" is SPEC-010-claude-code-provider. The text is kept as recorded.

| | |
|---|---|
| Date | 2026-10-04 |
| Reviewer | Fable 5.1 (read-only analysis) |
| Subjects | `.specs/SPEC-008-tauri-desktop/`, `.specs/SPEC-010-claude-code-provider/` |
| Baseline | Code directories are identical between commit `8f4b50b` and the working tree, so every cited line applies. |
| Validation | Read-only review. No builds, tests or app runs. Code facts were checked by reading the cited lines. Documentation facts come from code.claude.com, learn.chatgpt.com, v2.tauri.app and docs.rs as fetched on the review date. |

---

## 1. Verdicts

### SPEC-004 (Tauri desktop): **Not ready**

The analysis register is accurate. Of 93 findings spot-checked against the cited lines, **78 are confirmed as written**, **15 need corrections of scope or location**, and **only one sub-claim is refuted**.

The requirements are mostly testable, but two foundations of the containment story are unsound:

1. The revised D5 rests on "no OS sandbox exists for agent commands on Windows". OpenAI's current Codex documentation contradicts this.
2. The "deny list inside broad reads" policy that REQ-053, three scenarios and SPEC-006 depend on has only negative evidence in this repository, and the shipped probe asserts the opposite property.

The design also:

- leaves the schema 9 object-store move outside the transaction it claims,
- sequences the renderer relocation after the increment that needs it,
- never designs the parity ledger.

Each of these is fixable in the documents without changing the user's decisions, **except D5, which needs the user again.**

### SPEC-006 (Claude Code provider): **Not ready**

The research record is honest about what it did not verify, but four requirements depend on capabilities that Anthropic's current documentation either does not provide or provides differently:

- No model-listing capability exists for REQ-065.
- Clarifying questions in print mode are denied unless a permission host answers them (REQ-067.4).
- Streamed input is documented as queueing, not steering (REQ-067.3).
- The "OS-enforced on macOS/Linux" claim in E3 / REQ-066.2 is false for Claude Code's file tools on every OS.

Disabling telemetry (E6) also changes the run's default permission mode, which the requirements do not account for. The legal position the analysis lists as an open proof is already documented and should be quoted.

With those requirements rewritten and a design that names the exact flag set, this spec can move to Ready with fixes quickly.

---

## 2. Findings

Severity: **Blocker** > High > Medium > Low. Confidence: Confirmed / Likely / Needs proof.

### Blockers

#### REV-1 — Windows sandbox assumption is stale for Codex
- **Where:** SPEC-004 D5 (revision), ADR-004, REQ-053.1/.4, SCN-185; SPEC-006 E3, REQ-066.2
- **Evidence:** The Codex config reference lists `windows.sandbox = unelevated/elevated/mxc` (learn.chatgpt.com/docs/config-file/config-reference). The approvals page documents native Windows sandbox modes in `[windows]`. The project already tests Codex 0.154.0 (SPEC-001 ADR-003). For Claude Code: "On native Windows, Claude Code runs commands unsandboxed" (code.claude.com/docs/en/sandboxing).
- **Problem:** The revised D5 assumes no provider has an OS sandbox on Windows. That is true for Claude Code and stale for Codex. A single OS-keyed label would understate Codex. "This applies to every provider" cannot hold.
- **Recommended change:** Replace the per-OS label with a per-provider, per-property enforcement matrix recorded by the probe for each run. Make Phase 0 test Codex's Windows sandbox. Restate D5 as conditional on that proof and take it back to the user.
- **Confidence:** Likely

#### REV-2 — Deny-within-broad-read policy is unproven and the probe asserts the opposite
- **Where:** SPEC-004 REQ-053.1-2, SCN-166/167, design §6.1-6.2, ADR-004; SPEC-006 SCN-190
- **Evidence:** `policy.rs:402-406` grants `":root"="read"`. The probe at `policy.rs:188-191` dies with *required read* unless reads of outside paths and `/private/tmp` succeed. SPEC-001 ADR-003 records Codex 0.154.0 permitting temp reads "despite explicit denies". The Codex config reference documents `permissions.<name>.filesystem.<glob> = "deny"`.
- **Problem:** A deny surface exists in Codex, but the only evidence in the repo shows it leaking, and the shipped probe enforces account-wide readability. The design treats proof failure as an edge case, yet D5 says a failure redesigns the policy for both OSes. All containment scenarios and SPEC-006 E3 are gated on this.
- **Recommended change:** Make proof 1 the first exit gate of increment 0. Invert the probe so denied reads must fail. Define the fallback now: reads limited to repository, specification, skill roots and user-added folders (Claude Code has `permissions.blockReadsOutsideWorkingDirectories`). Ask the user to pre-approve the fallback.
- **Confidence:** Likely

#### REV-3 — "OS-enforced" is false for Claude Code file tools
- **Where:** SPEC-006 E3, REQ-066.1-2, SCN-190/191; SPEC-004 ADR-004
- **Evidence:** Sandboxing doc: "The sandbox covers shell commands only. Claude's file tools, MCP servers, and hooks run outside it"; "A denyRead entry doesn't stop the Read tool". Permissions doc: Read/Edit deny rules cover file tools and recognised Bash commands (`cat`, `head`, `sed`, redirections) but not `grep -r` or scripts that open files.
- **Problem:** For Claude Code the OS sandbox never governs Read, Edit, WebFetch or WebSearch on any OS. "Enforced by Claude Code's OS sandbox" is false for file tools. On Windows, Bash is unsandboxed and only recognised commands honour deny rules, so the residual risk is larger than the spec states.
- **Recommended change:** Rewrite REQ-066.2 as a matrix: shell commands (OS sandbox on macOS/Linux, none on Windows), file tools (provider rules everywhere), network (sandbox proxy for shell; web tools removed with `--tools`). Label each run by its weakest property.
- **Confidence:** Confirmed

### High

#### REV-4 — No model-listing capability for REQ-065
- **Where:** SPEC-006 REQ-065.1-2, SCN-188; analysis open proof 4
- **Evidence:** CLI reference has no `--list-models`; the model-config page offers no programmatic listing and says availability depends on plan; `--model` and `--effort` exist.
- **Problem:** "Settings SHALL list its available models" depends on an undocumented capability. The analysis marks it "reported"; it is unverified.
- **Recommended change:** Ship a curated model allowlist per tested Claude Code version, confirm the model from `system/init`, and show anything else as unavailable under REQ-065.4.
- **Confidence:** Confirmed

#### REV-5 — Clarifying questions have no documented mechanism in print mode
- **Where:** SPEC-006 REQ-067.4, SCN-193
- **Evidence:** Headless doc: in `-p`, prompts go to "the Agent SDK host or the `--permission-prompt-tool` tool"; with no host they are denied; `--permission-prompts none` removes AskUserQuestion; `dontAsk` denies it even with an allow rule. The stream-json control protocol (`control_request` / `can_use_tool`) appears only in SDK internals and community code (anthropics/claude-code issue 94741).
- **Problem:** Same-turn clarifying questions need either a Peer-Spec-owned MCP permission tool or an undocumented protocol. The fallback "turn ends with the pending question" has no mechanism: a denied tool just lets the model continue.
- **Recommended change:** Choose the primary mechanism: (a) a local app-owned stdio MCP `--permission-prompt-tool`, exempt from the "MCP off" rule, or (b) the control protocol behind `system/init.capabilities` feature detection with a fake-provider test. Rewrite REQ-067.4 to name it and the denied-tool behaviour.
- **Confidence:** Confirmed / Needs proof

#### REV-6 — Project skills/CLAUDE.md without project hooks, MCP and env is not a documented combination
- **Where:** SPEC-006 REQ-066.3 vs REQ-067.5; SCN-190
- **Evidence:** Permissions doc, "What runs before you trust a folder": under `-p`, project hooks, env, `apiKeyHelper` and `.mcp.json` servers run without a trust dialog. Documented mitigations: `--setting-sources user`, `--settings '{"disableAllHooks": true}'`, `--strict-mcp-config`, `disabledMcpjsonServers`. The project `env` block still applies under `--bare`. Managed settings outrank `--settings`. Skills from added directories load "through the project setting source".
- **Problem:** Keeping project skills and CLAUDE.md while excluding project hooks, MCP and env (which can set `ANTHROPIC_BASE_URL`) is not documented. An organisation's managed settings can re-enable hooks or MCP and Peer Spec cannot override them.
- **Recommended change:** Add a proof that enumerates the flag set. Verify what loaded through `system/init` (`mcp_servers`, plugins, hook events) and refuse the turn when anything unexpected is present. Extend REQ-069.2 accordingly.
- **Confidence:** Confirmed / Needs proof

#### REV-7 — Disabling telemetry changes the default permission mode
- **Where:** SPEC-006 E6, REQ-068.1, SCN-196
- **Evidence:** Permission-modes doc: `-p` starts in `default` when feature flags are fetched and in `auto` (classifier) on v2.1.285+ when "telemetry off". Data-usage doc: `DISABLE_TELEMETRY` also disables feature-flag evaluation. Tools reference: Monitor is unavailable with `DISABLE_TELEMETRY`.
- **Problem:** Without an explicit `--permission-mode`, runs would start in auto mode, which sends transcript portions to a classifier model.
- **Recommended change:** Require an explicit `--permission-mode` on every invocation in REQ-066. Record the side effects in the analysis.
- **Confidence:** Confirmed

#### REV-8 — Increment order is infeasible; parity ledger is undesigned
- **Where:** SPEC-004 design §9, §11, REQ-046.1
- **Evidence:** §9 schedules renderer relocation and the host shim in Mac session 2, after increment 6, but increment 4 needs the shared `renderer/` with scheme-neutral references and `protocol.json`. REQ-046.1 needs the ledger before Tauri work; no Mac session records native baseline evidence. The ledger appears only in §11 and §13, with no design section.
- **Problem:** The increment order is infeasible as written and the parity contract is undesigned.
- **Recommended change:** Move renderer relocation into Mac session 1 or a dedicated session before increment 4. Add a ledger section: location, columns, evidence form, who records the baseline and when.
- **Confidence:** Confirmed

#### REV-9 — Catalog snapshot publication can lose updates
- **Where:** SPEC-004 design §3.1, §3.4, REQ-050.1/.4
- **Evidence:** Design: `RwLock<Arc<CatalogSnapshot>>` swapped on change. Today the snapshot is rebuilt from the DB under the lock (`projects.rs:126-128`, `lib.rs:452-466`).
- **Problem:** Two concurrent scans each publishing a snapshot derived from their base lose each other's update unless publication rebuilds from the DB inside the commit section. Lock order between the catalog lock and the store mutex is unspecified. Change notices must be published after commit or subscribers refetch stale data and never get another notice. Four interactive threads share one connection, so DB reads stay serialised.
- **Recommended change:** State: snapshot rebuilt from the DB inside the commit; lock order Store then Catalog; notices emitted post-commit carrying the committed version; justify four interactive threads or include the read connection from the start.
- **Confidence:** Likely

#### REV-10 — REQ-050.2 contradicts SCN-162; no numeric budgets
- **Where:** SPEC-004 REQ-050.2 vs SCN-162; REQ-050.1, REQ-053.6, REQ-055.2
- **Evidence:** §3.2: "A full queue … returns `NotAdmitted`". SCN-162: "no request fails because the core is busy".
- **Problem:** Direct contradiction. No numeric bound appears anywhere (queue depth, wait, lock-hold budget, teardown time), so these SHALLs are not testable.
- **Recommended change:** Define budgets (for example p99 lock hold, interactive queue wait, teardown bound). Specify that interfaces retry `NotAdmitted` transparently N times. Change SCN-162 to "no visible failure".
- **Confidence:** Confirmed

#### REV-11 — Schema 9 migration is not transactional for the object-store move
- **Where:** SPEC-004 design §5.2-5.3, REQ-051.5, SCN-176/177, §12
- **Evidence:** `storage.rs:63-73`: the shipped gate accepts versions 0, 7, 8 and tells users of any other version to "Delete the data directory". Design: sharding runs "during the migration (resumable, bounded batches)".
- **Problem:** Object sharding is filesystem work outside the SQLite transaction, so "one transactional migration" is false for it. There is no layout marker and no defined lookup for a half-moved store. SCN-177 cannot hold for the already-shipped native build.
- **Recommended change:** Add an object-store layout version file, dual-layout lookup until completion, and a journaled move. State in §12 that existing builds advise deletion, which is why the backup exists.
- **Confidence:** Confirmed / Likely

#### REV-12 — Staging journal steps are incomplete; Windows rename semantics unspecified
- **Where:** SPEC-004 design §4.5, ADR-003, REQ-049.1-2, SCN-159
- **Evidence:** Code creates the staging directory before journaling its identity (`staging.rs:29` then `:36`) and stage files before their identity (`source_changes.rs:187` then `:207`). Recovery requires a full-spec copy (`source_changes.rs:155`, `:510`, `:592`) and recognises only all-before or all-after (`:463-481`).
- **Problem:** The design says every transition is journaled before the next step but does not name staging-directory and stage-file creation as steps. It does not specify `FILE_RENAME_FLAG_POSIX_SEMANTICS`, without which the Windows rename fails with a sharing violation while an editor holds the target. Failure paths that need a full-spec copy fail on large specs and then keep the reservation.
- **Recommended change:** Enumerate every journaled step including staging creation. Specify POSIX-semantics rename and the sharing-violation outcome. Make failure and recovery paths independent of a full-spec copy.
- **Confidence:** Confirmed / Likely

#### REV-13 — Licence gate would reject the Linux target's own runtime
- **Where:** SPEC-004 REQ-059.2, ADR-005, §10.2
- **Evidence:** WebKitGTK and GTK are LGPL (Tauri's Linux runtime). The WebView2 runtime is proprietary. UniFFI is MPL-2.0 and elkjs is EPL-2.0 (`vendor/renderer/manifest.json` licences).
- **Problem:** "LGPL … SHALL be rejected automatically in CI" with no scope would reject the Linux target's own runtime. The gate does not distinguish shipped components from dynamically linked system libraries.
- **Recommended change:** Scope the gate to components shipped in the artifact. Add an explicit class for dynamically linked system libraries with notices. Include it in the legal review.
- **Confidence:** Confirmed

#### REV-14 — "gitoxide runs no filters/hooks/helpers" is a configuration claim, not a property
- **Where:** SPEC-004 design §7, REQ-055.1-2, SCN-171/172
- **Evidence:** docs.rs `gix-filter`: `Driver` is "A declaration of a driver program" and `Pipeline` has "support for external filters". Current CLI (`process.rs:95-118`) strips `GIT_*` but sets no overrides for `credential.helper`, `core.sshCommand` or `core.askPass`.
- **Problem:** gix can run repository-configured filter drivers. For CLI mutations, an environment allowlist does not neutralise programs configured in `.git/config`.
- **Recommended change:** Add a Phase 0 proof that the gix configuration runs no driver. Define `-c` overrides for mutation commands (`core.sshCommand`, `core.askPass`, `credential.helper`) and decide whether the user's global helper is allowed.
- **Confidence:** Likely

#### REV-15 — Native app is stranded between increment 1 and Mac session 1
- **Where:** SPEC-004 §12, REQ-061.3, D3
- **Evidence:** §12: "Both apps must be updated together on a Mac that runs both".
- **Problem:** The Tauri app ships schema 9 from increment 1; the native app adopts it in Mac session 1. A user running both loses the native app until then.
- **Recommended change:** Make "native app opens schema 9" an exit criterion of increment 1.
- **Confidence:** Confirmed

### Medium

#### REV-16 — Claude steering is queue-based, not in-turn
- **Where:** SPEC-006 REQ-067.3, SCN-194, E4
- **Evidence:** Streaming-input doc: "Queued messages: send multiple messages that process sequentially, with ability to interrupt". CLI reference on `--max-turns`: a queued message "starts a new turn". `system/init.capabilities` advertises `interrupt_receipt_v1` and `interrupt_cancel_queued_v1`.
- **Problem:** Documented behaviour is queue then new turn. In-turn steering as Codex does it is not documented. "Parity" is undefined.
- **Recommended change:** Define Claude steering as "interrupt the current turn, feature-detected, then send the queued message", or as plain queueing. Adjust E4.
- **Confidence:** Confirmed / Needs proof

#### REV-17 — Legal position is already documented
- **Where:** SPEC-006 E1, REQ-064.3; analysis constraint 1 and open proof 10
- **Evidence:** Legal page: running Claude Code in products "requires agreeing to our Commercial Terms" with conditions: binary unmodified; customers "may not remove, disable, or restrict any authentication method built into it"; each end user authenticates with their own credentials. "Nor does it prevent an end user from signing in to the unmodified Claude Code binary with their own Claude subscription, including where a platform hosts Claude Code". Headless doc: `--bare` "will become the default for `-p` in a future release".
- **Problem:** The analysis says the docs only prohibit and lists the position as an open proof; it is documented. "Restrict any authentication method" means Peer Spec must never pass `--bare`, strip `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN` or `CLAUDE_CONFIG_DIR`, or force a login method.
- **Recommended change:** Quote the position in the analysis. Add a requirement for auth pass-through, no `--bare`, and detection of the future bare default. Keep the written-confirmation gate but scope it to Commercial Terms acceptance.
- **Confidence:** Confirmed

#### REV-18 — Scratch-only writes are expressible but the mechanism is absent
- **Where:** SPEC-006 REQ-067.1, SCN-192; analysis open proof 7
- **Evidence:** Sandboxing doc: default writes are the working directory, temp and added directories; `allowWrite`/`denyWrite` exist. Permissions doc: `Write(...)` and `NotebookEdit(...)` path rules are ignored; use `Edit(...)`.
- **Problem:** Scratch-only writes work only with cwd set to scratch (or `denyWrite` on the spec folder), `Edit` deny rules for everything else, and `dontAsk`. The requirement is fine; the mechanism is missing.
- **Recommended change:** Record the mechanism in the analysis and make scratch the working directory.
- **Confidence:** Confirmed

#### REV-19 — No minimum version, sign-in check or executable identity rule
- **Where:** SPEC-006 REQ-069.1-3, REQ-063.2
- **Evidence:** Headless doc: `capabilities` requires v2.1.205+; `--permission-prompts` v2.1.259+. CLI reference: `claude auth status` prints JSON with `authMethod` and exits 1 when signed out. Setup doc: native installs auto-update in the background through a symlinked launcher.
- **Problem:** No minimum version is stated. The documented sign-in check is not named. Executable identity must follow the symlink target or the compatibility cache never invalidates after an auto-update.
- **Recommended change:** Add a minimum version, name `claude auth status` as the sign-in check, and define identity as the resolved binary.
- **Confidence:** Confirmed

#### REV-20 — Tauri updater model does not match REQ-058.3
- **Where:** SPEC-004 REQ-058.3, §10.3
- **Evidence:** Tauri updater docs: artifact signatures cannot be disabled; the update manifest itself is not signed; no `.deb` support.
- **Problem:** "Update itself only from signed update metadata" does not match Tauri's model.
- **Recommended change:** Reword to signed artifacts verified before install plus a TLS-fetched manifest from a pinned origin.
- **Confidence:** Confirmed

#### REV-21 — CSP / sandbox behaviour differs across three engines
- **Where:** SPEC-004 §8.3, REQ-056.1
- **Evidence:** Design: iframe `sandbox="allow-scripts"`, opaque origin, CSP `script-src 'self'`; three engines.
- **Problem:** `'self'` with an opaque origin and iframe loading from custom schemes behave differently across WebKitGTK, WebView2 and WKWebView. `font-src` is missing although REQ-056.1 lists fonts.
- **Recommended change:** Add CSP and sandbox behaviour per engine to the Phase 0 renderer proof. Use the explicit asset origin instead of `'self'`. Add `font-src`.
- **Confidence:** Needs proof

#### REV-22 — Linux identity derivation is brittle and refuses common filesystems
- **Where:** SPEC-004 §4.2 linux-v1, REQ-048.2
- **Evidence:** Design: UUID "from the mount's block device"; generation via `FS_IOC_GETVERSION`; ext4 only.
- **Problem:** Path to mount to block device to UUID is brittle (LUKS, LVM, containers, bind mounts, btrfs subvolumes). Refusing non-ext4 blocks users with btrfs, XFS or ZFS homes.
- **Recommended change:** Prefer `FS_IOC_GETFSUUID` (kernel 6.5+, Ubuntu 24.04 ships 6.8) with the block-device path as fallback. State the refusal UX and the proof matrix.
- **Confidence:** Needs proof

#### REV-23 — Cloud placeholder handling is underspecified
- **Where:** SPEC-004 §4.3, D9, REQ-048.5, SCN-155
- **Evidence:** Design: accept cloud tags unless recall or offline attributes are set.
- **Problem:** The open itself must avoid hydration (reparse-point or no-recall semantics). Attributes can change between inventory and read, so the read must re-check with identity. Nothing says how a placeholder referenced as an image is presented.
- **Recommended change:** Specify open flags, a re-check at read time, and the per-entry unavailable presentation. Add a dehydration-between-check-and-read scenario.
- **Confidence:** Needs proof

#### REV-24 — `submit_and_act` idempotency gaps
- **Where:** SPEC-004 §6.5, REQ-054.1, SCN-164
- **Evidence:** Design text of `submit_and_act`.
- **Problem:** The same `submission_id` with a different payload returns the stored receipt instead of being rejected. After `OutcomeUnknown` the client must query the receipt before posting a new revision or both texts post. "Steering target ended, starts a new turn" silently changes the requested action.
- **Recommended change:** Add a payload digest check, an explicit receipt query, and a typed outcome for "started a new turn instead of steering".
- **Confidence:** Likely

#### REV-25 — Cloud-folder detection is untestable; schema backup window too short
- **Where:** SPEC-004 REQ-051.3, REQ-051.5
- **Evidence:** §5.1 detection: Windows drive type and cloud attributes; Linux `statfs` type.
- **Problem:** "Inside a cloud-synchronized folder" is undetectable in general on Linux and macOS (rclone, File Provider, iCloud), so the SHALL is untestable. Deleting the schema backup at the next successful start is too short a window.
- **Recommended change:** Limit REQ-051.3 to network filesystems and known provider roots. Keep the backup for a fixed period or until the user clears it.
- **Confidence:** Confirmed

#### REV-26 — "No network" claim covers behaviour Peer Spec does not control
- **Where:** SPEC-004 REQ-058.5
- **Evidence:** `policy.rs:242` already passes `check_for_update_on_startup=false` to Codex; Claude WebFetch performs a hostname check regardless of settings; web engines have their own traffic.
- **Problem:** The network claim covers behaviour Peer Spec does not control.
- **Recommended change:** Reword to "the application itself" and disclose provider traffic.
- **Confidence:** Confirmed

#### REV-27 — Scenarios do not reference requirements; many REQs have no scenario
- **Where:** SPEC-004 acceptance scenarios
- **Evidence:** SCN rows cite no REQ IDs. REQs with no scenario: 045.4, 047.3-4, 048.4, 049.5, 050.3/.5/.7, 051.3-4, 052.1-2, 053.5/.7, 054.4, 055.4-5, 057.1-5, 058.3 (postpone), 058.5, 060.3, 062.2-4.
- **Problem:** Traceability inside the spec is weaker than SPEC-001's; gaps hide untested requirements.
- **Recommended change:** Add REQ references to every SCN and scenarios for the gaps listed in section 4.
- **Confidence:** Confirmed

#### REV-28 — AppImage on stock Ubuntu 24.04 needs FUSE 2
- **Where:** SPEC-004 §10.3, REQ-058.1
- **Evidence:** AppImage type-2 runtimes need FUSE 2 (`libfuse2t64`), not installed by default on Ubuntu 24.04; Tauri's AppImage page is silent on runtime requirements.
- **Problem:** A pilot user on stock Ubuntu double-clicks the AppImage and nothing happens.
- **Recommended change:** Document the dependency or build a static-runtime AppImage. Consider `.deb` as the primary Ubuntu package.
- **Confidence:** Likely

#### REV-29 — Analysis register needs correcting before it drives scope
- **Where:** SPEC-004 analysis register
- **Problem:** Fifteen entries overstate or mislocate (polling restarts, core refuses steering a finished run, Mermaid sanitises front-matter config, 100 not 136 waits, Git cancellation exists in core). D12 uses severity to decide scope. See section 3.
- **Recommended change:** Correct the register before it drives scope.
- **Confidence:** Confirmed

#### REV-30 — Over-generalised Windows claim in analysis
- **Where:** SPEC-004 analysis "Second-provider research"; SPEC-006 analysis sandbox row
- **Problem:** "Windows has no Claude Code OS sandbox" is right; generalising it to every provider in D5 is not. See REV-1.
- **Confidence:** Confirmed

### Low

| ID | Where | Problem | Recommended change | Conf. |
|---|---|---|---|---|
| REV-31 | README lines 5 and 48; TRACEABILITY line 25; SPEC-003 `design.md` title, §"Windows-native delivery decision", line 42; SPEC-003 `tasks.md` V3.1/V3.2 | README still says "three delivery specifications"; SPEC-003 design and tasks still own Windows delivery and state "Tauri, React and Rust are not mandated", contradicting D1; TRACEABILITY REQ-017 still says "Windows conventions in v3". | Add the transfer note to SPEC-003 design and tasks (not implemented, so allowed). Fix the README and TRACEABILITY lines. | Confirmed |
| REV-32 | SPEC-004 §3.4 `wait_for_changes` | A UniFFI long-poll must not occupy a lane worker or it recreates C-02. | State that it waits on its own waiter, not a lane. | Likely |
| REV-33 | SPEC-004 §6.3 | Codex now ships an official standalone Windows installer; Claude npm installs are native binaries behind npm shims. Following a `.cmd` shim to its target is fragile. | Prefer known install locations and PATHEXT `.exe` resolution only. | Likely |
| REV-34 | SPEC-006 REQ-068.2, REQ-067.7 | Data-usage doc: transcripts under `~/.claude/projects/` for 30 days; `--no-session-persistence` exists for print mode. Correct as written, but disabling persistence would break resume. | Add one sentence. | Confirmed |
| REV-35 | SPEC-006 REQ-064.4 | Legal page: you may say in plain text that your product "runs Claude Code" but not use the names or logos in product or feature names. Consistent; the rule should be quoted so UI copy can be checked. | Cite it in the analysis. | Confirmed |
| REV-36 | SPEC-004 requirements, SCN-185 placement | Row sits between SCN-167 and SCN-168. Cosmetic. | Move or annotate. | Confirmed |

---

## 3. Findings-register audit

Ninety-three register entries plus four flow traces were checked.

### Confirmed as stated (78)

A-01 (all nine sub-claims), A-02, A-05, A-06, A-08, A-09, A-10, A-11 not checked, C-01, C-02, C-03, C-05, C-06, C-07, C-08, C-09, C-11, C-13, C-14, C-16, P-01 through P-09, P-10 through P-15, R-01, R-02, R-03, R-04, R-05, R-06, R-07, R-08, R-09, R-11, R-12, R-13, R-14, R-16, S-01, S-02, S-03, S-04, S-07, S-08, S-10, X-01, X-02, X-04 through X-12, B-02 through B-08, T-02, T-03, T-04, T-06, D-01, D-02, D-03, D-04, D-06, D-07, D-08, D-10, D-11, D-12.

Noteworthy sharpening:

- **C-03** is worse than written: two panics leave zero workers and every later call fails with `Limit` forever.
- **R-01**: the journal does record per-file stage identity but no swap flag, and any error inside recovery observation also keeps the reservation.
- **R-02**: recovery returns on the first bad row, so later journals in the same project are never examined.
- **B-01**: the mechanism is the notices file's lock hash (`prepare-rust-licenses.py:146-148`), while `cargo --locked` itself is unaffected, so High holds only for autocrlf checkouts.

### Corrected (15)

| ID | Correction |
|---|---|
| A-03 | The rewritten file is Peer Spec's own data-directory `settings.toml` (`persistence.rs:93-110`), not Codex's global config. The race and the per-Ask discovery relaunch are real. |
| A-04 | Polling stops on error but restarts on the next load or begin-action (`ConversationSession.swift:265`, `:299`). Not permanent. |
| A-07 | Anchors use struct equality (`anchors.rs:227-244`), not a sha256 digest; the shape coupling is the same. |
| C-10 | The core refuses steering a finished run with `Conflict` (`steering.rs:85-88`); the user-visible consequence is a posted comment with no turn and a cleared composer. |
| C-12 | The generation guard at `WorkbenchViewModel.swift:1079` exists (sub-claim refuted); the weak guard is at `:1085`. |
| C-15 | rusqlite installs a default 5 s busy timeout, so cross-process writers do not fail immediately. |
| D-05 | `draft_versions` is indexed by its primary key; `drafts` and `source_operations` lack indexes. |
| D-09 | Growth is unbounded only for drafts never posted or cleared (`drafts.rs:200-209` prunes on post). |
| R-10 | Core cancellation exists (`process.rs:144` polls the token; `ffi/repository.rs:265` cancels on drop); what is missing is a UI control and progress. |
| R-15 | Plain reading of a spec with a large video is unaffected; inventory, capture and conflict retention fail (`source_changes.rs:19-24`, `capture.rs:300-331`). |
| S-05 | Mermaid 11.17.2 runs front-matter config through its directive sanitiser and scopes CSS under the diagram id; downgrade to Low. |
| S-06 | No author path reaches DOMPurify unescaped (`reader.rs:20`, `:309-311`); defence in depth only. |
| S-09 | `-c` values are passed as argv (`transport/process.rs:52-53`), and the crate cannot compile on Windows today (unconditional unix imports), so the scenario is moot until the port. |
| T-01 | `review/tests.rs:261-270` does inject SQLite failures; the gap is Git timeouts, SIGKILL and provider crashes. |
| T-05 | 100 time-based waits (108 with run-until and `asyncAfter`), not 136. |
| X-03 | Linux `RENAME_EXCHANGE` is implemented (`source_changes.rs:376-386`); only Windows is missing. |

### Refuted

None wholesale. One sub-claim of C-12 (above).

### Important defects the register misses (from the flow traces)

- Startup is fail-stop on agent recovery too: `storage.rs:141` runs `agent::recover`, and `persistence.rs:216-222` propagates lease and discard errors; R-04 cites only the review path.
- The probe mandates account-wide readability (`policy.rs:188-191`), so any read hardening will be reported as a failed proof and make the provider unavailable; policy and proof are coupled the wrong way.
- `discover()` runs Codex with only base overrides (`policy.rs:245-260`); user-disabled MCP, plugins and skills apply to turn processes only.
- `AgentRuntime::drop` ignores a poisoned mutex (`agent.rs:54-64`) and detaches live provider workers that keep writing to the store.
- A cross-instance stop is not observed during provider setup phases (`transport.rs:112-121`), so it can lag up to seven 30 s timeouts.
- `kill(-pgid)` is sent after the leader was reaped (`transport/process.rs:166-176`; `repository/process.rs:156-161`), a PID-reuse hazard the safety comments deny.
- `continuity.rs:238-264` hashes provider-named absolute paths without `O_NOFOLLOW` and never compares the result.
- Staging artefacts are created before their identity is journaled (`staging.rs:29` then `:36`; `source_changes.rs:187` then `:207`), producing an orphaned directory or a perpetual cleanup diagnostic after a crash.
- Recovery never completes or reverts a mixed state even though stage and before identities are journaled (`source_changes.rs:463-481`).
- The accept path discards the preview error (`review.rs:578-583`) and reports a generic conflict.
- Posting resets the transcript to page 1 (`ConversationSession.swift:977`, `:863`), hiding the new message above 50 messages.
- Standalone-spec refresh has no generation guard (`WorkbenchViewModel.swift:1473-1480`), so an older scan can overwrite a newer snapshot.
- A steering poll error leaves the composer disabled (`ConversationSession.swift:304-306`, `:324`).
- The 300 ms watcher debounce has no maximum wait (`ProjectWatchSet.swift:91-92`), so a steady writer starves refresh.
- Slug grammar differs three ways (`reader.rs:146-170`, `WorkbenchViewModel.swift:57-62`, `renderer.js:1370`): byte versus code-point limits and mark handling.
- Crash windows in the accept flow today (for ADR-003):
  - After the journal commit but before the first swap, recovery settles Failed correctly except that an un-journaled staging directory is never cleaned.
  - After the first of two swaps, recovery produces a permanent reservation and copies the whole spec as evidence.
  - After all swaps but before finalize, recovery completes correctly unless the user removed `.peer-spec/`, which drops it into the permanent-reservation case.

---

## 4. Missing items

### SPEC-004 should add

**Requirements and design**

- A per-provider, per-property enforcement matrix and the label derivation rule (replaces the OS-keyed label).
- The pre-agreed fallback read policy and the scenario in which the deny proof fails.
- Measurable budgets for lock hold, queue wait, teardown and the change-feed queue depth.
- The parity ledger: location, format, baseline evidence source, and the Mac session that records it.
- An object-store layout marker and the rule that both layouts resolve during migration.
- The Git mutation hardening config (`-c` overrides) and the gix "no driver execution" proof.
- An explicit rule that CI builds of the native app must pass with schema 9 before any Tauri build with schema 9 is distributed.
- A gate-scope definition for dynamically linked system libraries and the WebView2 runtime licence.
- Linux packaging dependency statement (FUSE 2) or a static-runtime AppImage decision.

**Scenarios**

- Schema upgrade interrupted by power loss.
- Object-store move interrupted.
- Two instances racing for the directory lock.
- A crash between the Windows original-move and install steps.
- A placeholder dehydrated between inventory and read.
- A target held open by an editor during the Windows rename.
- `PEERSPEC_HOME` pointing at a read-only or network location.
- Cancelling a long operation (REQ-050.3).
- A panic in a lane job (REQ-050.5).
- Git version below minimum (REQ-055.4).
- Postponing an update and disabling update checks (REQ-058.3/.5).
- The SQLite source assertion refusing a wrong build (REQ-060.3).
- Reserved Windows names and case collisions (REQ-048.4).
- v1 digests still verifying after digest v2 ships (REQ-049.5).

### SPEC-006 should add

- Minimum Claude Code version and the `capabilities` strings relied on.
- The exact invocation set (permission mode, setting sources, hooks off, strict MCP config, tools list, deny rules, sandbox settings, environment) as a versioned contract checked by the fake provider.
- Auth pass-through: no `--bare`, no stripping of auth or config-dir environment, no forced login method; detection of a future bare default.
- Sign-in check via `claude auth status` and executable identity following the launcher symlink.
- Handling of managed settings that override the run configuration (detect via `system/init`, refuse).
- Side effects of `DISABLE_TELEMETRY` (permission-mode default, Monitor tool) recorded as accepted trade-offs.
- A statement that Claude steering is queue-based unless the interrupt control request is proven.
- Scenario: a repository `.claude/settings.json` with a hook, an `env` block and a `.mcp.json`; a Peer Spec Ask runs; none of them take effect.
- Scenario: the model requested is not available to the user's plan; the turn is refused with the reason rather than falling back to another model (Claude Code has automatic fallback on safety flags; decide whether runs may switch models).

---

## 5. Questions for the user

Recommended answer first in each case.

1. **D5 on Windows.** Codex documents a native Windows sandbox. Keep "provider-enforced protection" as a per-provider label, applied to Claude Code on Windows, and require the Codex Windows sandbox to pass the probe for an "OS-enforced" label?
   *Recommended: yes, replace the OS-keyed rule with a per-provider matrix.*
2. **Fallback read policy.** If the deny-within-broad-read proof fails for Codex, pre-approve "reads limited to repository, specification, skill roots and user-added folders" for both providers on all OSes?
   *Recommended: yes, approve it now so increment 0 has a defined exit either way.*
3. **Non-uniform enforcement.** Accept that Codex and Claude Code enforce the same rules by different means and the UI labels each property?
   *Recommended: yes; uniform rules, non-uniform enforcement.*
4. **Clarifying questions in SPEC-006.** Primary design: an app-owned local permission tool, or the stream-json control protocol behind feature detection, or end-and-resume only?
   *Recommended: end-and-resume as the guaranteed path, control protocol as an opt-in proof.*
5. **Steering parity.** Define Claude steering as interrupt-then-queue?
   *Recommended: yes, and say so in E4.*
6. **Model list.** Curated per-version allowlist shipped with Peer Spec instead of provider-reported lists?
   *Recommended: yes for Claude Code; keep Codex discovery.*
7. **Pilot scope.** Defer gitoxide (keep a hardened Git CLI), object-store sharding (ship GC first), and digest v2 (unless schema 9 forces it) to after the pilot?
   *Recommended: defer all three; they are not on the critical path and each adds proof burden.*
8. **Target staging.** Release Windows and macOS first and Linux after the WebKitGTK and identity proofs?
   *Recommended: yes, as a release order within the three-target decision.*
9. **Licence gate scope.** Allow dynamically linked LGPL system libraries (WebKitGTK, GTK) and the proprietary WebView2 runtime as runtime dependencies with notices?
   *Recommended: yes, subject to the lawyer's review.*
10. **Schema backup retention.** Keep the pre-upgrade backup for 30 days or until the user clears it, instead of until the next start?
    *Recommended: 30 days.*

---

## 6. Validation honesty

This was a read-only review. No builds, tests or the app were run. Code facts were checked by reading the cited lines in the working tree; documentation facts come from code.claude.com, learn.chatgpt.com, v2.tauri.app and docs.rs as fetched on the review date.

Two code claims remain **unverified** on the review host:

- UniFFI's Swift cancellation behaviour (generated bindings are absent on Windows).
- Whether the acceptance digest refuses a block computed differently under load (C-16).

---

## 7. Disposition

Each item above was dispositioned on 2026-10-04: see [SPEC-004 analysis, "Independent review disposition"](SPEC-008-tauri-desktop/analysis.md#independent-review-disposition-2026-10-04). The core foundations moved to the new [SPEC-007](SPEC-007-core-foundations/requirements.md), sequenced before SPEC-004.
