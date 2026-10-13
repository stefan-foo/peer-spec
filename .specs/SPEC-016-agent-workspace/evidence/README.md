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
