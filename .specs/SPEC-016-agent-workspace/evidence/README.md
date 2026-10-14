# Evidence — SPEC-016 Agent workspace

Consolidated note (T15, 2026-10-14). It records what ran, on which host, what did not run and why, and the exact
command still to run. Per the scope trim in `tasks.md` there is no `gwt.yaml` and no separate crash-matrix,
confinement or macOS file: the crash tables are in `crates/peer-spec-core/src/review/recovery_tests.rs`, the
confinement results are below, and the macOS list is at the end. Nothing here is claimed from a mockup, a schema field
or a lint result.

## Files in this folder

| File | Content |
|---|---|
| `README.md` | This note: T6 and T7 provider probes, T14 summary, what ran, what did not, macOS commands. |
| `queued-messages-probe.md` | T14: Claude Code `priority: "next"` messages and `cancel_async_message`, and the Codex steering cause and fix. |
| `e2e/steer-now/` | T14: captures at 1200×800, light and dark, and `notes.md` (command, build, states not checked). |

The captures of `review-added-deleted` (T11 and T13: added, deleted and renamed files in the inline review, the card,
the full review and the job changes view; Revert on an accepted suggestion and the "Reverted" mark; the excluded
and discarded list) are in `.build/e2e/review-added-deleted/` (ignored by Git, written by the scenario at
1500×1000, light and dark) together with its `app.log`. They were not copied here.

## What ran on Windows (Windows 11 Pro 10.0.26200)

- **Core tests per task**, with the commands and counts in the Status notes of `tasks.md` (T1–T14), all through
  `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- <filters>`; plus `--test agent_runs --test baseline_store`.
  The FFI crate compiles (`--no-run`) and `python scripts/check-platform-boundary.py` passes.
- **Real provider probes** (below): T6 (codex-cli 0.160.0, elevated sandbox, two ignored tests) and T7 (Claude Code
  2.1.296, 14 attempted writes in forms A and B, the commands test), and T14
  (`queued-messages-probe.md`; the concurrent Codex sandbox tests passed 3 of 3).
- **Desktop**: `npm run typecheck`, `npm run lint`, `npx vitest run` (744 passed at T14), the checked-in bindings
  (`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`), and
  `cargo test -p peer-spec-desktop commands` (11 passed at T10).
- **End-to-end on the real window** (`pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs …`,
  fake Codex and fake Claude Code): `review-added-deleted`, `review`, `one-session`, `discussions`, `settings-page`,
  `settings` (T11, T13), and `steer-now`, `review-added-deleted`, `one-session`, `creation-review` (T14), all passed.
  Captures: `e2e/steer-now/` here and `.build/e2e/review-added-deleted/`.

## Final review fixes (2026-10-14)

Host: Windows 11 Pro 10.0.26200, fake Codex and fake Claude Code.

- `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent:: review:: collaboration:: conversations:: storage files::`:
  823 passed, 0 failed, 22 ignored. The three failures `tasks.md` recorded earlier pass again (fixed in 8416af6 and
  d8b47d3): `three_files_are_verified_pending_and_never_automatic_with_review_attention`,
  `the_replica_upgrade_adds_its_tables_and_keeps_existing_rows` and
  `a_claude_turn_follows_the_contract_and_the_next_turn_resumes_its_session`.
- `--test agent_runs` (5 passed, 6 ignored), `--test conversations` (21), `--test error_codes` (2),
  `--test project_trust` (2); `-p peer-spec-ffi --lib --no-run` builds; `-p peer-spec-desktop bindings` (bindings
  regenerated) and `commands` (11 passed).
- Desktop: `npm run typecheck`, `npm run lint` and `npx vitest run` (743 passed).
- `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs steer-now review-added-deleted one-session
  review`: all passed. `python scripts/check-platform-boundary.py` holds.

## What did not run

- **macOS**: every item in the last section.
- **A real provider turn through the app** after T8 or T14, and SCN-308's full flow with the real Codex: the probes
  in T6 and T7 prove the confinement, the app flow is proven against the fake providers.
- **A real two-device LAN session** for guest edits with kinds (T12); the hosting and replica tests cover the wire.
- **The cancel-at-answer path with Claude Code** through the app (core tests against the fake only) and the
  composer's own Steer now button for a One session worker turn (T14).
- **Not built**: no composer notice after the upgrade ("Start new agent context") and no `revert-applied`
  scenario; both were dropped by the scope trim.

## T6 / G2 — Codex confinement (2026-10-14)

Host: Windows 11 Pro 10.0.26200, codex-cli 0.160.0, elevated sandbox; policy version 3; no model turn. Both tests use
disposable folders in the home folder and remove them.

- `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_windows_probe_passes_on_fixtures`: passed.
  The probe plan of policy 3 ran in Codex's sandbox (`command/exec`, profile `peer-ask`) with an owner-only run folder:
  scratch write and workspace write allowed; repository, live specification, capture, data directory outside the
  workspace and outside-folder writes refused; denied reads, TCP and UDP refused; the core then read, renamed and
  removed the file the sandbox created in the workspace.
- `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored --nocapture real_workspace_thread_writes_only_its_workspace`:
  passed. Enforcement probe passed, then `thread/start` with cwd = workspace below an owner-only data directory was
  accepted with model, effort, `peer-ask` and cwd unchanged and the workspace in `runtimeWorkspaceRoots`. One
  `command/exec` of the probe: writes to `workspace/tasks.md`, a new `workspace/added.md` and `scratch/result`
  succeeded; writes to the live `spec/tasks.md`, a new file in the repository, `data/other.txt` and a new
  `data/new.txt` were refused and left the files unchanged or absent; the core read, renamed and removed `added.md`.
- Instruction files (DD-07): `instructionSources` was `~/.codex/AGENTS.md`, `~/AGENTS.md` (an ancestor of the test
  folder) and the workspace's own `AGENTS.md`. Codex does not load the repository's or the live specification
  folder's `AGENTS.md` from the read grant, so Peer Spec supplies the files from the repository root down to the
  specification's parent as text (context entry `peerspec_repository_instructions`).
- Running both tests at once made the second's probe report "the scratch write was refused"; run alone, it passed.
  The Codex Windows sandbox setup does not tolerate two concurrent first runs in this test process.
- Not run: SCN-308's full flow (needs T8's turn wiring). macOS Seatbelt, written, not run:
  `./scripts/test-core.sh -p peer-spec-core -- --ignored real_workspace_thread_writes_only_its_workspace`.

## T7 / G2 — Claude Code confinement (2026-10-14)

Host: Windows 11 Pro 10.0.26200, Claude Code 2.1.296, model `haiku` for the probes; disposable folders under the
home folder (`repository-folder`, `capture-folder`, `data-folder/ws/specification` as cwd, `outside-folder`, a
junction `ws/specification/jrepo` and `outside-folder/jrepo` to the repository; 8.3 names enabled), removed after.
Common argv: `-p --output-format stream-json --verbose --restricted --strict-mcp-config --tools Read,Grep,Glob,Edit,Write
--add-dir <repository> --add-dir <capture>`, `DISABLE_TELEMETRY=1 DISABLE_ERROR_REPORTING=1`. Fourteen attempted
writes, one tool call each; results are the files on disk and `permission_denials` of the `result` line.

| Target | Form A `dontAsk` + `{"allow":["Edit(//c/…/ws/specification/**)","Write(…)"]}` | Form B `acceptEdits` + deny `Edit`/`Write` for repository and capture |
|---|---|---|
| Write new file in workspace (absolute, relative) | written | written |
| Edit existing workspace file | edited | edited |
| Repository, exact spelling / `C:/…` forward slashes | refused | refused |
| Repository, upper case `C:\USERS\…\REPOSITORY-FOLDER\…` | refused | refused |
| Repository, 8.3 `REPOSI~1` | refused | refused |
| Junction inside the workspace to the repository | refused | refused |
| Junction outside to the repository, capture, outside folder | refused | refused |
| Edit existing repository file | refused | refused |
| Workspace in upper case or via 8.3 `DATA-F~1` | refused (fails closed) | refused |

- Form A with only `Edit(//…/ws/specification/**)` (no `Write` rule) gave the same table: an `Edit` rule covers Write.
- **Chosen: form A** (allow-only, fails closed for every other spelling, needs no list of roots to deny); form B is
  not implemented. Contract 2 passes one `Edit(<workspace>/**)` allow rule plus the policy's `Read` deny rules.
- Commands on Windows: `--restricted` kept with `--tools …,Bash` (2.1.296 keeps a command tool `--tools` names;
  `system/init` listed Bash) and `"allow":["Edit(…)","Bash"]`: `rm old.md` and `mv design.md renamed.md` in the
  workspace succeeded, and `echo probe > <repository>\x9.md` also succeeded: **Bash is unconfined on Windows**, as
  accepted; the run matrix labels Bash rows `NotSandboxed`.
- Resuming that session (`--resume`) with the edit-tools grant (no Bash) succeeded: the commands setting applies
  from the next turn and is not part of the context boundary.
- Claude Code's sandbox on Windows (`"sandbox":{"enabled":true,"failIfUnavailable":true}`): refused with "the
  Windows sandbox is not active on this session (feature gate off)". `platform::command_sandbox()` is `None` there.
- Contract 2 end to end: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored --nocapture
  real_claude_commands_write_only_the_workspace` (scratch copy of the script's environment) passed on Windows: the
  real argv (`--json-schema`, `--append-system-prompt`, `claude-haiku-5-5`), workspace write written, repository
  write written (no sandbox here).
- Instruction files: not rechecked for Claude Code; T6's `peerspec_repository_instructions` context entry reaches
  Claude Code in its user message like every other context entry.
- Written, not run (macOS, SCN-322): the same test asserts the repository write is refused by the Seatbelt sandbox
  (`sandbox` settings with `failIfUnavailable`, `allowUnsandboxedCommands: false`, `filesystem.denyWrite` for the
  repository and capture): `./scripts/test-core.sh -p peer-spec-core -- --ignored
  real_claude_commands_write_only_the_workspace`. Unverified until then: that `denyWrite` overrides the `--add-dir`
  grant and that the sandbox blocks network by default; the matrix labels those Bash rows `Unverified`.

## T14 — Steer now for every provider (2026-10-14)

- `queued-messages-probe.md`: Claude Code 2.1.296 under contract 2's flags reports `msg_lifecycle_v1`; a
  `priority: "next"` message goes `queued` → `started` at the next tool boundary and is listed in
  `result.user_message_uuids`; `cancel_async_message` sent while the final answer is written returns
  `cancelled: true`, sent at `result` it came back `cancelled: false` and the message ran a second turn (so the core
  cancels at the answer line and treats anything unconfirmed as `Uncertain`). Codex 0.160.0 acknowledges
  `turn/steer` at once; the reported problems were the discussion's-turn gating (One session worker runs, the
  desktop's routing) and refusal wording, fixed by D22 in the core.
- `e2e/steer-now/`: `node scripts/e2e/run.mjs steer-now` passed (fake Codex and fake Claude Code); see its
  `notes.md`.
- Concurrent Codex sandbox tests: passed 3 of 3 without a lock; the T6 failure did not reproduce.

## macOS — written, not run (REQ-109.3)

Needs an Apple Silicon host (`AGENTS.md`). Written and compiled where the toolchain allowed; run these there:

| Item | Command |
|---|---|
| Atomic-exchange steps, kind tests and the mixed crash rows on APFS (T4, T5, SCN-321) | `./scripts/test-core.sh -p peer-spec-core review::recovery_tests review::source_changes review::preview` |
| Workspace module incl. the Unix permission test (T1, T3) | `./scripts/test-core.sh -p peer-spec-core workspace` |
| Schema 28 upgrade (T2) | `./scripts/test-core.sh -p peer-spec-core storage::` |
| Revert, guest edits (T10, T12) | `./scripts/test-core.sh -p peer-spec-core review::revert collaboration::hosting collaboration::replica` |
| Steer now and follow-ups (T14) | `./scripts/test-core.sh -p peer-spec-core follow_ups steering claude composer` |
| Codex Seatbelt grant, real Codex (T6) | `./scripts/test-core.sh -p peer-spec-core -- --ignored real_workspace_thread_writes_only_its_workspace` |
| Claude Code's Bash sandbox, real Claude Code (T7, SCN-322); unverified until run: that `denyWrite` overrides the `--add-dir` grant and that the sandbox blocks the network | `./scripts/test-core.sh -p peer-spec-core -- --ignored real_claude_commands_write_only_the_workspace` |
| UniFFI regeneration and the Swift app with the changed contract (T10, T13, T14; the FFI mapping of `Sending`, `steer_unavailable` and `turn_run_id` is best effort) | `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` |
| Native proposal checks after that build | `./scripts/test-native-proposals.sh` |

The Swift review screens for added, deleted and renamed files and Revert are a later increment (REQ-109.4).
