# T10 and T18 interface increment

Branch: `spec015/agentui`. Implements REQ-091 and the composer/destination part of REQ-099.

- Tauri exposes bounded nullable `run_work_steps`; generated bindings include `session_position` without changing core enum values or schema.
- Replies and live run areas show reported work metadata. No raw reasoning or output is introduced. Completion gaps are explicit; duration measures the reported observation window, because AgentRun has no turn timestamps.
- Core bell/inbox counts now use NeedsInput only; reviews remain separate. Agent work shows both attention and running counts and shared inline question sessions. Vertical question options already existed; number keys were added.
- Own-agent addressing uses only `@agent`; Ask/Edit and Home/project-page messages address the sender's agent. Message.person provides completed-reply authorship. Runs do not expose a person; active work does not invent one. Local replies use their run identity as message identity; peer runs have no local work capture.
- One session is selectable in the shared picker and app defaults. Origin composers follow worker runs; queued receipts and destination use session_position. `sessionJobLabel` is available for the concurrent Discussions-row integration; those row/layout files were not edited. The session strip/context meter is outside this increment.
- SCN-301 assertions in creation-review cover live evidence and the folded committed answer. SCN-305 one-session uses a fake-provider release gate, checks second place including the active Edit, shared context and exact answer identity in the origin discussion. E2E execution and real-window light/dark/resizing/accessibility checks are deferred at the user's request.

## Validation

- Shared target clean ran first: `cargo clean -p peer-spec-core -p peer-spec-ffi -p peer-spec-desktop`; every Cargo invocation cleared RUSTC_WRAPPER. CEF_PATH pointed to the verified peerspec-cef root.
- Core: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter> --lib` with `conversations::inbox::` (6 passed, 1 deliberate measurement ignored), `conversations::marks::` (2 passed), `conversations::summaries::bell_tests::` (5 passed). Initial sandbox attempts failed at fixture creation; the core deliberately uses Public Documents outside the enclosing home Git repository. The authorized elevated retry passed.
- Bindings: `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` with `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`: 2 passed, including exact checked-in/source equality and wide integers.
- Interface: `npm run typecheck` and `npm run lint` passed (the installed npm CLI was invoked directly because the npm/npx PowerShell shims selected an inaccessible roaming prefix). Full `npx vitest run` equivalent ran 114 files: 113 passed, 564 tests passed, one old Submit work wording assertion failed. After correcting the wording and finishing the affected changes, the scoped agent/composer/editing/discussions rerun passed all 30 files and 165 tests. No product dependency was installed.
- All four changed E2E modules passed `node --check`. They were not executed. Handwritten-file diff checks passed; the generator's pre-existing whitespace style adds a trailing space to the newly wrapped EditingMode line, retained verbatim so bindings equality stays valid.
- Real-window layout, focus, resizing, appearances and provider behavior are not verified by these checks. Next: build the desktop app/fake-codex, then run `node scripts/e2e/run.mjs creation-review one-session project-discussions` and capture the affected surfaces in light/dark at representative sizes.
