# Provider startup diagnostics — 2026-09-15

User-authorized diagnostic increment for repeated five-minute Preparing failures. The inherited signal-mask failure was reproduced and fixed on 2026-09-15; verification follows below.

## Captured evidence

Diagnostics are now opt-in through **Provider Settings → Debug diagnostics**, off by default. Existing JSON and TOML settings without `debug_diagnostics` load as false. The selection applies to new runs and discovery processes; active runs retain their captured selection. When disabled, no `provider-startup-*.jsonl` or `provider-context.json` files are created. Normal source captures, conversation history and user-facing failure messages remain part of the application. Previously generated diagnostic files are retained. This preference is excluded from the continuity boundary, so changing it does not require a new agent context. The generated native configuration record adds the matching Boolean and must be rebuilt with the core; no database migration is needed. The file descriptions below apply only when enabled.

Opt-in validation: 39 agent tests passed (two explicit live probes ignored; the previously verified 31-second deadline test excluded). The disabled trace test creates neither a directory nor a file; settings tests cover saved true, legacy false and malformed-value rejection. A rebuilt native Swift/Rust run completed in 29.511 seconds and asserted that its entire disposable state contained neither diagnostic file type. The relaunched application's Provider Settings displayed the native Debug diagnostics switch as off. Full build and signature verification passed.

Each run retains `agent-runs/<run-id>/provider-context.json`: run/discussion/context identity, selected model/effort and capability switches, repository/cwd, capture digest/paths, developer instructions and the exact prepared app prompt. The existing `capture/turn-context.json` contains the supplied discussion grounding. A prepared prompt does not establish delivery: match `request_sent` for `turn/start` and its response in the transport trace.

Each provider process writes `scratch/provider-startup-<uuid>.jsonl` with wall-clock origin, monotonic elapsed times, process ID, request send boundaries, response IDs, startup notification metadata, ten-second wait checkpoints, timeouts, transport disconnects and slow cancellation checkpoints (including application state-lock waits). High-volume model/tool payloads, provider error text, raw stderr, credentials and complete configuration responses are excluded. Files are created exclusively with mode 0600; each transport trace is capped at approximately 512 KiB with a truncation marker. Logs in provider-writable scratch are troubleshooting evidence, not an immutable security audit. Existing retention of run directories applies; no database or FFI format change is needed.

The instrumented app must be relaunched to capture new runs. Normal state lives in `~/Library/Application Support/PeerSpec`; custom data directories retain logs beneath their own `agent-runs` directory.

## Validation and investigation

- Agent library tests: 38 passed, 2 explicit live probes ignored. Includes privacy/budget checks, cancellation, delayed responses, continuity and preparation regressions.
- Complete Rust/Swift release build and local signature verification passed.
- The explicit `real_provider_startup_probe` runs discovery and thread creation through the production transport/policy with Luna Max and capabilities enabled. It sends no model turn, preserves traces under `.local/startup-probe-*`, and does not modify specification source.
- With normal provider-storage access, two independent-process starts in the affected example specification specification cwd completed in 1.429 s and 1.458 s. The thread/start RPCs took approximately 0.2 s.
- Repeating with inherited CODEX_* desktop environment variables removed (preserving CODEX_HOME if present) completed in 1.485 s and 1.383 s. This is not a complete reproduction of Finder's environment or the native app's concurrent state access.
- The first sandboxed probe exited during initialization; normal provider-storage access was required. Its failure is distinct from the reported five-minute thread/start/resume timeouts.

These results weaken the hypothesis that fresh processes inherently require minutes. A failing native run with the new trace remains required to identify the blocking operation. The trace distinguishes provider waiting from slow application cancellation/state checkpoints without changing deadlines, permissions or enabled integrations.

## Reproduced cause and fix — 2026-09-15

Two native runs recorded successful initialization/configuration within 26 ms, sent `thread/start` at 31–32 ms, then timed out at 300 seconds without a response. Equivalent terminal starts, including Terra Low, disabled integrations, minimal environment and the exact failed-run capture paths, completed thread creation in 0.2–0.3 seconds.

A Swift Dispatch probe showed `SIGCHLD` unblocked on the main thread and blocked on Dispatch workers. Rust workers inherit the creating thread's signal mask. Launching the same Codex thread-start probe with `SIGCHLD` blocked reproduced the stall after successful initialization/configuration. The native process sample was consistent with waiting, but did not identify the specific internal Codex child operation.

The Rust transport now unblocks only `SIGCHLD` in the child immediately before exec using async-signal-safe operations. The parent thread's mask, other blocked signals, provider permissions, binary pins, deadlines and continuity rules remain unchanged. No Codex update, dependency, database or FFI contract change is required.

Validation:

- The signal-inheritance regression failed before the fix and passed afterward. It verifies child-exit delivery is unblocked, another blocked signal remains blocked, and the parent's mask is preserved.
- All five transport tests passed, including cancellation and the delayed 31-second response. The remaining agent suite passed: 38 passed, two explicit live probes ignored, with the already-run delayed test excluded from this second invocation.
- The real production startup probe inherited blocked `SIGCHLD` and completed twice after the fix: 1.434 s and 1.357 s total.
- A disposable native Swift probe using the generated async bridge and rebuilt release library confirmed its Swift caller had `SIGCHLD` blocked. A real Terra Low action reached Running in 0.518 s and Completed in 25.903 s. Local evidence: `.local/native-startup-EF812793-2F67-49AA-9D38-5711251C9B81`; probe source: `.local/startup-matrix/NativeProbe.swift`. This validates the native bridge/provider path, not UI button interaction.
- The complete Rust/Swift app build, generated bindings, packaging and local ad-hoc signature verification passed.

Previously failed contexts retain their uncertain-start fence. Use the existing explicit Start new agent context action before retrying those discussions; do not clear their history or silently retry an uncertain provider operation.
