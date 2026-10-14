# Evidence — SPEC-016 Agent workspace

Each file records what ran, on which host and version, what did not run and why, and the exact command still to
run. "Written, not run" items name their macOS command (REQ-109.3). Nothing here is claimed from a mockup, a schema
field or a lint result.

| File | Produced by | Must contain |
|---|---|---|
| `provider-confinement.md` | T6 (Codex), T7 (Claude Code); gate G2 | Per provider: installed version, host OS release, sandbox state (Codex elevated on Windows), policy version 3 / contract 2. The exact overrides or argv and `--settings` JSON used (design A6). A table of attempted writes (workspace, scratch, temp, live specification, repository, capture, data directory outside the workspace, credential location) with expected and observed result. Windows: files written by the elevated sandbox are readable, renameable and removable by the core under the owner-only DACL. Claude Code: which form (A or B) confined Edit and Write, Windows path spellings tried (case, 8.3 short name, junction), and the chosen form; or the recorded fallback (read-only tools on Windows). Whether each provider already loads repository `AGENTS.md`/`CLAUDE.md` from its read grant (DD-07). SCN-308 run once with the real Codex. The macOS Seatbelt check and SCN-322 as written, not run. |
| `recovery-crash-matrix.md` | T5 | For a mixed proposal (`Deleted`, `Modified`, `Added` with a new folder), every crash point `(StepKind, phase, occurrence)` from the crash tables with the expected and observed classification (Failed, Applied, Recovery required with its actions) and the result of Complete, Revert and Abandon where offered. Windows rows run (SCN-316, SCN-317 after admission); macOS exchange rows written, not run (SCN-321). The test names and the command used. |
| `queued-messages-probe.md` | T14 (repeats analysis §7 under contract 2) | Claude Code version and the full argv. Raw `system/init` capabilities. Raw JSON of one user message with `uuid` and `priority: "next"`, its `command_lifecycle` events (`queued`, `started`, `completed`) and the `result` with `user_message_uuids`. A batch written just before `result`: the cancel-queued control request and its `control_response`, verbatim. A session without `msg_lifecycle_v1` (or a note that none was available). These settle the "unverified" items of design A8. |
| `e2e/review-added-deleted/` | T11 | The scenario's screenshots from `.build/e2e/review-added-deleted/` at 1200×800, light and dark: inline review, suggestion card, full review dialog and job changes view with an added file, a deleted file and a rename as one block; the excluded and discarded list on the work line (SCN-310); the Storage page row. A short `notes.md`: command, build, pass or fail, states not checked. |
| `e2e/revert-applied/` | T13 | Screenshots of Revert enabled on an applied proposal, Revert disabled with each reason shown, history after a revert ("Reverted by …"), the commands switch in Settings › Agent › Safety (or its absence on Windows), and the D19 composer notice; light and dark at 1200×800; `notes.md` as above. |
| `e2e/steer-now/` | T14 | Steer now on the real window at 1200×800, light and dark: two follow-ups with Steer now enabled during a fake Codex turn, one row Sending (nothing posted), the steered message posted with the row's id after release, and a fake Claude Code session without `msg_lifecycle_v1` with Steer now disabled and its reason; plus the full review of a rename showing its unchanged text. `notes.md` as above. |
| `macos-not-run.md` | T4, T5, T6, T7, T10, T15 | Every macOS item written but not run: the atomic-exchange steps and their crash rows (T4, T5), the Seatbelt grant proof (T6), Claude Code's Bash sandbox and SCN-322 (T7), the Swift binding regeneration and minimal Swift adaptation (T10, REQ-109.4). Per item: the test or check name and the exact command, for example `./scripts/test-core.sh -p peer-spec-core source_changes`, `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, `./scripts/test-native-proposals.sh`. |

The tasks' own `Done when` lists name the focused tests; this folder holds only what a test run does not show by
itself.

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
