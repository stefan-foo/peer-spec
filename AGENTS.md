# Peer Spec

Peer Spec is a desktop application for authoring and reviewing implementation specifications with local coding agents (Codex, Claude Code, OpenCode). A reusable Rust core owns domain rules, persistence and agent orchestration; a Tauri app (Rust host and React interface) presents it on Windows, Linux and macOS. User-facing behavior is documented in [docs/features](docs/features/README.md).

## Ground rules

- Implement only the increment the user authorizes. A task plan, design or proposed plan is not authorization to implement it, and a proposed dependency list is not authorization to install it. Ordinary requests (bug fixes, small features, UX fixes, refactors, simplifications) need no specification: implement them directly.
- New external dependencies (Cargo, npm, vendored JS, tools) require user approval. Keep exact versions and record licenses when approved.
- Stop and ask before changing anything ambiguous that affects contracts, persistence, security, provider behavior or scope. Proceed on minor ambiguity with the safest assumption and state it.
- Commit only when appropriate or asked. Push only when the user explicitly requests it, including explicit invocation of the project [implement workflow](.agents/skills/implement/SKILL.md), which authorizes committing the task, merging to `main` and pushing it. Preserve other people's uncommitted work.
- Agent-created commits, including merge commits, use the locally configured Git identity (do not override it). Do not add assistant, co-author or sign-off attribution; do not rewrite existing commits to change their identity.
- Report validation honestly: what ran, what was skipped and why, and the exact command still to run.
- Do not modify the parent workspace or sibling projects.

## Dependency and tool supply-chain safety

- Before adding or updating dependencies, vendored code, build tools or downloaded executables/scripts, verify the exact package name, publisher and upstream repository against official project documentation. Check maintenance activity, relevant security advisories, license, install/build scripts and newly introduced transitive dependencies. Do not treat popularity or registry presence alone as proof of trust.
- Prefer established, actively maintained dependencies with a small dependency footprint. Avoid obscure, abandoned, suspicious or unnecessarily risky packages; explain any necessary exception and obtain approval before installation or execution. Existing dependency-approval requirements still apply.
- Download only from official upstream HTTPS endpoints or trusted registries linked by the project. Verify redirects and publisher identity; avoid unofficial mirrors, repackaged binaries, shortened links and lookalike package names. Never pipe a remote download directly into a shell; download, inspect and verify it first.
- Pin exact resolved versions and retain lockfiles and integrity metadata. For downloaded or vendored artifacts, verify SHA-256 or stronger hashes against trusted upstream checksums when available, and verify publisher signatures or provenance attestations when provided and supported. A locally computed hash without a trusted expected value is not authenticity verification.
- Never bypass integrity or signature failures. Stop on mismatches or suspicious provenance. If verification is unavailable, explicitly report what could not be checked and the remaining risk; obtain approval before proceeding when source authenticity cannot be established or material risk remains.
- Record the source URL, version, license and verification evidence in the project's existing dependency/vendor records when present, otherwise in the task report. Use existing approved audit tooling where available; do not download an unverified tool to perform verification. Report checks actually performed and their limitations; do not claim an artifact is safe solely because an audit reports no known vulnerabilities.

## Worktrees and coordination

- Prefer a task-owned worktree for substantial feature implementation. Small, isolated changes may use the primary worktree when they preserve unrelated work; worktree overhead should fit the task.
- When delegating independent features or coherent implementation slices, prefer a separate branch and worktree for each worker. Agree on interfaces and shared-file ownership first; sequence tightly coupled changes instead of creating avoidable merge conflicts.
- One coordinator owns integration and expensive validation. Combine worker changes on a task integration branch, review and validate the combined result, then merge to `main` when authorized. Worker checks do not replace validation of the integrated result. Worktree use alone never authorizes a merge or push.

## Specifications

- Specifications live in `.specs/<ID>/` (`requirements.md`, `design.md`, `tasks.md`, `adrs/`, `gwt.yaml`, `evidence/`).
- A specification is needed only for substantial work the user asks to specify; simple changes, fixes and small features need none and are not blocked on one.
- The user names the current specification. Ask for it only when the work actually depends on specification context and none is named; do not guess from recency.
- Implemented specifications are frozen background. Do not edit them to match new work. When a newer specification conflicts with an older one, the current specification wins.
- Do not renumber requirement or scenario IDs.

## Commands

The macOS rows require an Apple Silicon Mac (Rust 1.98.1 from `rust-toolchain.toml`, Python 3.11+, Node, macOS Command Line Tools); builds run offline from the checked-in locks and `vendor/`. The Windows rows need PowerShell 7, Visual Studio Build Tools (MSVC x64 and its CMake tools), Python 3.11.4+, Node and Rust.

| Host | Purpose | Command |
|---|---|---|
| macOS | Build and run the Tauri desktop app (reviewed SQLite, probe, ad-hoc signed development bundle using the system WebKit; `--data-directory`, `--skip-frontend`, `--build-only`) | `./scripts/run-desktop.sh` |
| macOS | Focused core tests (args forwarded to `cargo test`; serial by default) | `./scripts/test-core.sh -p peer-spec-core <test-filter>` |
| Windows | Build and run the Tauri desktop app (prepares CEF and the reviewed SQLite under `%LOCALAPPDATA%`, reuses them when they verify; disposable state in `%LOCALAPPDATA%\peerspec-demo-data`, outside the repository; `-DataDirectory`, `-SkipFrontend`, `-BuildOnly`) | `pwsh scripts/run-desktop.ps1` |
| Windows | End-to-end scenarios that drive the real debug app window over the DevTools protocol (after `run-desktop.ps1 -BuildOnly`); screenshots in `.build/e2e/<scenario>/`, see `scripts/e2e/README.md` | `node scripts/e2e/run.mjs [scenario...]` |
| Windows | Focused core tests (loads MSVC and the reviewed SQLite; shared target dir; never the full suite while other builds run) | `pwsh scripts/test-core.ps1 [-p <crate>] [<test-filter>]` |

On a non-macOS host the macOS scripts cannot run (`test-core.sh` forces `aarch64-apple-darwin`, and the core uses Darwin APIs). Do not work around the target or stub platform code to make them run; report validation as not run and give the macOS command. Windows core tests run through `scripts/test-core.ps1`, which loads the MSVC environment itself.

## Repository map

- `crates/peer-spec-core/` — Rust core. `Workbench` (`src/lib.rs`) owns the serialized SQLite writer, catalog and agent runtime; the core owns the execution lanes and the change feed. Modules: `agent` (Codex process, policy, transport; `choice`, `opening`, `provider_cache`, `submission` (`submit_and_act`), `shutdown`, `stop`, `composer`, `workspace` (the private copy an agent edits; proposals derive from it)), `execution` (interactive/mutation/background/control lanes), `operations` (cancellable long operations), `change_feed` (typed change notices and long-poll), `workbench_state` (shared state by access pattern), `instrumentation`, `catalog`/`projects` (discovery), `catalog_view` (ordering, archive and repository rules), `watch` (watch roots and coalescing), `files` (exact source and filesystem identity), `digest` (`digest-v2`), `journal`/`recovery` (filesystem-step journal, recovery blockers), `conversations`/`discussions`/`anchors`, `heading_anchor` (anchor and slug grammar), `skill_mentions`, `renderer_protocol`, `review` (proposals, source changes), `own_changes` (a person's own edits, undo and restore, written at once), `local_history` (versions kept on this device, retention and clearing), `repository` (Git), `storage` (baseline schema and version gate), `storage_maintenance`, `wire` (JSON format of interface DTOs, SPEC-008 D28), `plugins` (extensions: manifest, package, registry, `program` (one-shot program requests), `validation` (the review gate)), `bounded_process` (bounded one-shot processes), `agent::extensions` (agent notes and MCP servers of extensions), `agent::corrections` (automatic fixes of validator problems, bounded correction attempts). Unit tests sit in `*_tests.rs` beside modules; integration tests in `tests/`.
- `crates/peer-spec-desktop/` — the Tauri host: commands that forward to the core, windows, menus, the renderer and asset protocols, and platform integration. `crates/peer-spec-probe/` — the containment probe shipped with the app.
- `desktop/` — the React and TypeScript interface (see `desktop/README.md` and `desktop/DESIGN.md`).
- `sdk/plugins/` — the extension SDK (manifest, viewer messages, `viewer.js`, `peer-spec.css`, `package.mjs`); `examples/plugins/` — sample extensions.
- `renderer/` — the shared renderer for document and message presentation, served into a sandboxed frame. It talks to its host only through `window.peerSpecHost.post(name, payload)`; `renderer/hosts/tauri.html` and `renderer/hosts/tauri.js` are the Tauri host document and shim. `renderer/protocol.json` (message schemas, limits, reference attributes) is generated from `crates/peer-spec-core/src/renderer_protocol.rs`; after changing that module run `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol` (Windows: set the variable, then `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol`).
- `scripts/` — build, test and vendoring scripts; `scripts/e2e/` real-window scenarios. `tools/` — the reviewed SQLite builder, CEF fetcher, fake providers and the fake extension program (`fake-plugin`) for tests.
- `vendor/` — verified third-party inputs (SQLite, renderer JS, license and audit records). Do not edit or reformat.
- `docs/features/` — user guide by area. `.specs/` — specifications and evidence.
- Generated, never edit by hand: `renderer/protocol.json`, `desktop/src/generated/bindings.ts` (regenerate as `desktop/README.md` describes). Build output and caches: `.build/`.

## Architecture boundaries

- Rust owns domain rules, source/history, persistence and agent orchestration. The Tauri host forwards commands and owns platform integration; the interface in `desktop/` owns presentation and holds no domain rules. The shared renderer only presents document and message content.
- Put file authority, persistence and provider process behavior in their owning Rust modules, not in the interface or the host's command code.
- Application navigation, project tree, settings, composers and decision controls belong to the interface, not to the shared renderer.
- Do not add frameworks, service containers, event buses, abstract repository hierarchies or platform abstractions for hypothetical future work.
- Use value types and enums for finite state. Rust owns asynchronous core state with explicit ownership, bounded work and cancellation.
- Do not silence concurrency problems with detached tasks, unsafe `Send`/`Sync` or unchecked unwrapping. Limit `unsafe` to documented FFI/platform operations with an explicit safety contract.

## Invariants

- Contracts are explicit: source bytes and identities, the database schema and provider messages. A change to one needs matching validation and compatibility work.
- Database schema: `SCHEMA_VERSION` in `crates/peer-spec-core/src/storage.rs`. A schema change needs a transactional upgrade from the previous version that preserves existing data, and a note that older builds cannot open upgraded state. The SPEC-007 baseline (schema 11) replaced the earlier development schemas without migration as a one-time exception (ADR-002); an older store is refused unmodified and archived by Start fresh. Schema changes after the baseline need a transactional upgrade again.
- Never infer successful disk writes, provider completion or authorship from timing alone.
- Local specification discussions edit canonical files directly, with Git-backed turn snapshots, review and guarded Undo. Isolated alternatives and joined-specification changes retain their acceptance boundaries. A person's own changes are written at once and kept in local history. Source history, run and proposal evidence are immutable.
- Rendering a view never starts an agent, a scan outside configured roots, a network listener or a destructive action.
- Preserve drafts and reading positions through navigation.
- Preserve invalid or missing states explicitly. Use typed errors and clear domain names. No catch-and-ignore, implicit defaults, duplicated validation or vague `Manager`/`Helper`/`Util` types.

## Validation

- Choose checks by the changed behavior. Run the narrowest relevant check once after the final coherent edit; repeat only after a relevant change or failure.
- Rust changes: `pwsh scripts/test-core.ps1 -p <crate> <test-filter>` (macOS: `./scripts/test-core.sh -p <crate> <test-filter>`). Full workspace tests only for broad core changes or when asked.
- Interface changes: from `desktop/`, `npm run typecheck` and `npx vitest run <paths>`; real-window checks with `node scripts/e2e/run.mjs <scenario>` (listed per feature in `docs/features/`). A successful app build does not mean every scenario should run.
- Real provider/model calls and mounted GUI checks are deliberate choices, not routine.
- Script- or documentation-only changes need no product suites.
- Keep `.build` caches. Do not clean them or rebuild dependencies as routine validation.
- Builds are slow. Rebuild as few times as possible: finish all edits first, then build and validate once at the end. Do not rebuild after each small edit or to confirm a change you can verify by reading. Rebuild again only after a failure or a relevant change.
- Treat build and E2E capacity as machine-wide across agents and worktrees. The coordinator schedules expensive commands; workers must obtain a slot before starting them. Run only one heavy build or compilation-bearing test command at a time, including Cargo tests, and do not overlap it with E2E runs. Do not create private target directories merely to bypass this limit or shared-target locking.
- Keep E2E serial by default. When useful, use one runner with `--jobs 2`, counting active scenarios rather than runner processes; permit a third simultaneous scenario only when the user explicitly allows it, and never exceed three. Respect exclusive scenarios across all runners. Inspect known active runs and coordinate before launching; do not stop another session's work to free capacity. See `scripts/e2e/README.md`.
- With multiple implementation workers, normally wait for their changes to be integrated before building and running E2E from the integration checkout. Use the executable built from that combined revision and keep it unchanged during the run. Schedule earlier focused checks only when needed to unblock work. Investigate failures, confirm suspected contention failures serially, fix locally or delegate a bounded correction, then integrate and rerun affected checks; report initial failures and rerun outcomes.
- Never claim a UI, security or recovery property from a mockup, schema field or lint result.

## Definition of done

- Feature work: focused behavioral test; when the work belongs to a specification, its tasks/evidence updated with what was and was not validated; the matching `docs/features/<area>.md` entry added or updated (with its focused validation command).
- Bug fixes and refactors: focused regression test; update the feature doc only if user-visible behavior changed.
- Write tests for source safety, persistence, provider lifecycle, discovery/filtering and important UI flows. Do not test every accessor or mirror implementation details.
- Work in reviewable vertical increments. Finish and demonstrate one authorized increment, report validation and remaining risks, then stop.

## Code documentation

- Add concise rustdoc `///` documentation to production types (structs, enums, traits): role, state ownership, lifecycle, invariants, and isolation where callers need it.
- Document public or non-obvious method contracts, side effects, errors and cancellation, and each module's purpose and dependency direction.
- Do not narrate obvious code, repeat property names or document trivial accessors. Inline comments explain a non-obvious reason or constraint.
- Follow standard Rust and TypeScript idioms.

## Desktop UI

- Follow `desktop/DESIGN.md` and each OS's conventions (Apple's Human Interface Guidelines on macOS) for layout, control placement, spacing, hierarchy, animation and native look. Explicit user requirements take precedence.
- Before changing UI, inspect the existing screen, neighboring controls and shared components, including other screens that reuse them. Preserve working behavior and visual relationships unless asked to change them.
- After each coherent set of UI edits, review the complete affected UI: alignment, available space, truncation, clipping, overflow, resizing, navigation, focus and accessibility, at representative window sizes, content states and appearances. Do not fix one layout problem by breaking another.
- Make small improvements directly related to the change; report broader ones separately.
- Verify visual changes in the rebuilt app with its real window and toolbar configuration. Regression fixtures must match production configuration. A successful build or isolated control test does not prove the UI is correct; report unverified states.
- Use sentence case for labels, menus, buttons, headings and messages ("Last update time", "Sort projects").
- Keep self-explanatory features concise. Put optional explanations behind a small info icon with a native popover, not persistent paragraphs. Keep actionable errors and required decisions visible.
- Use the shared components, semantic text and colors, menus, keyboard shortcuts, focus behavior, system file dialogs and accessibility. Respect Reduce Motion.

## Searching

- Use `rg --files --hidden -g '!.git'` for discovery. Exclude `vendor/` and `.build/` from broad searches unless they are the subject.
- `README.md` is an overview. Read the current specification's design/tasks and the relevant `docs/features/<area>.md` for behavior instead of reading everything.
