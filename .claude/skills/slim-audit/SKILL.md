---
name: slim-audit
description: Audit Peer Spec for memory leaks, race conditions, bloat, agent-written slop, dead code (including test-only code and worthless tests), shipped size, install time, startup time, real performance problems and maintainability; report with measured evidence, and with --fix remove and refactor the proven items using subagents in separate worktrees (no Haiku for restructuring). Use only when the user runs /slim-audit.
argument-hint: [--fix] [upgrade] [areas: core host desktop renderer scripts deps] [push]
disable-model-invocation: true
---

# /slim-audit

Keep the app small, fast to install, fast to start and free of agent-written drift. Measure first; every change cites a
measurement, a tool proof, or a reproduced failure. Judge speed by a **slow laptop**, not this workstation.

## Arguments and authorization

- none: audit only. Measure, find, write the report. No code changes.
- `--fix` (or `-fix`): after the report and a one-screen list of what will be changed (post it in chat, then continue),
  fix Tier 1, up to five Tier 2 and up to three Tier 2F items on the integration branch `chore/slim-<date>`. Nothing
  else: not Tier 3, not upgrades, not a new dependency, not a contract or schema change.
- `upgrade` (with `--fix`): also bump existing pinned libraries (Tauri, CEF family, others) per section 5.
- area names: `core` = `crates/peer-spec-core`; `host` = `crates/peer-spec-desktop` + `crates/peer-spec-probe`;
  `desktop` = `desktop/`; `renderer` = `renderer/`; `scripts` = `scripts/` + `tools/`; `deps` = manifests and locks.
  Default is all.
- `push`: the only authorization to push. Without it, merge lanes into `chore/slim-<date>` only, never into `main`.

`AGENTS.md` wins over this skill.

## 0. Safety (applies to every run)

- Never install over, repair or uninstall the owner's real copy at `%LOCALAPPDATA%\Peer Spec`. Ask before any
  installer run; install to a scratch dir (`/D=`), remember the HKCU uninstall entry is shared, and never touch
  Defender or any system setting to speed up a measurement. `scripts/check-idle-network.ps1` refuses to run while Peer
  Spec runs: ask the owner to close it.
- Run the app only with a disposable `--data-directory` under `%LOCALAPPDATA%\peerspec-slim-audit\` and copies of
  `scripts/e2e/fixtures`, never the owner's data or projects.
- Only tracked files (`git ls-files`) are candidates. Untracked or ignored content, `tmp/` and `todo.txt` are the
  owner's: never touch them. Leave other people's uncommitted work and stashes alone.
- Out of scope for edits (findings only): `crates/peer-spec-ffi`, `macOS/`, `Package.swift`, `tools/uniffi-cli`,
  `vendor/`, `desktop/src/generated/bindings.ts` and `crates/peer-spec-desktop/gen/` (generated), `renderer/protocol.json`
  (generated from `renderer_protocol.rs`), `.specs/*/evidence/`, `supply-chain/` approvals and reviews, implemented
  `.specs/`, `Cargo.lock` except through cargo.
- No new tools, crates or npm packages. Use cargo, rustc, `dumpbin`, tsc, eslint, prettier, `vite build`, python, `rg`.
  If another tool (cargo-bloat, knip, Miri, loom) would pay off, name it and why in Tier 3. Never install it.
- **The app's behaviour stays unchanged**, except for bug fixes and improvements (Tier 2F defects, measurable
  speed/size/memory gains). That covers what users see (layout, density, wording, shortcuts, navigation, what is
  preserved across navigation such as drafts and reading positions) and what the core does (results, ordering, error
  kinds and messages, file and provider behaviour). No redesigns, no "while here" tweaks, no removed features. A bug
  fix or improvement is allowed only if it is listed in the report with before/after behaviour in one line each; any
  change a user could notice that is not clearly a bug (a different default, a removed option, a changed message)
  is Tier 3. When unsure whether something is a bug or intended, keep the current behaviour and list the question.
  Wire shapes, DB schema, settings, provider messages and logging semantics do not change. The schema version gate and the refusal of older stores are behaviour,
  not compatibility code; consolidating migrations is Tier 3.
- A failing baseline, package or measurement is reported and stops that step. Never patch scripts to make a
  measurement work.
- **Windows environment:** clippy, `dumpbin` and builds need the toolchain environment. Use a `pwsh` session that
  dot-sources `scripts/windows-build-environment.ps1` and calls `Initialize-WindowsBuildEnvironment`. Never run two
  worktrees against one cargo target at once; before testing in a worktree run `cargo clean -p peer-spec-core -p
  peer-spec-desktop` on the shared target (`scripts/test-core.ps1` does not clean). In worktrees pass `-SkipFrontend`
  to `run-desktop.ps1` / `package-windows.ps1` (`npm ci` would delete a junctioned `node_modules`).
- **Build budget (slow laptop):** at most 3 release builds per run, one lane building or running e2e at a time. Core
  stress tests: build once with `cargo test --no-run`, then run the test binary repeatedly.

## 1. Baseline (before any edit)

Write numbers and the exact commands to the **main checkout's** `.build/slim-audit/<YYYY-MM-DD>/baseline.md` (absolute
path, so cleaning a worktree cannot lose it). Repeat the same commands at the end.

**Size**
- Release build / installer (`pwsh scripts/package-windows.ps1`): sizes of the exe, probe helper, installer and
  installed tree, split into CEF, our code, frontend dist and other files (CEF is a pinned input; state its share).
- Frontend: `vite build` per-chunk raw and gzip, eager bundles that could load lazily, duplicated libraries, unused
  fonts/images in `desktop/dist/assets`.
- Rust: crate attribution via `cargo rustc --release -p peer-spec-desktop -- -C link-arg=/MAP` (not RUSTFLAGS, which
  rebuilds every dependency), `cargo tree -d`, `cargo tree -e normal` weight, features nothing uses.
- Profile: the workspace sets no `[profile.release]`. Try at most two variants without touching the manifest, e.g.
  `cargo build --release --locked -p peer-spec-desktop --config 'profile.slim.inherits="release"' --config
  'profile.slim.lto="fat"' --config 'profile.slim.codegen-units=1' --profile slim`. Report size and build time;
  changing the committed profile is Tier 3.
- Lines per crate and desktop feature folder (production vs tests), files over ~1,500 lines, functions over ~150.

**Install and startup (release build)**
- Install and uninstall time of the installer into a scratch dir (section 0), file count, what dominates.
- Start to first window and to loaded project, measured **from outside the process** (poll the main window handle,
  first log line); the host has no startup-phase instrumentation. "Cold" = first launch after packaging or reboot,
  "warm" = the next five; report median and worst and say how it was run. If a phase breakdown is needed, propose the
  instrumentation as a Tier 2 item instead of adding it in audit mode.
- Idle CPU, memory (all CEF processes summed) and network.

**Soak and stress** (the CDP port and e2e harness exist only in the debug build, so use it through `scripts/e2e`; trend
shapes count, absolute numbers do not)
- Only for flows the reading phase flagged, 30 iterations each: open/close project and conversation, a fake-provider
  turn completing, cancelled mid-way, provider killed, quick document switching, app start/quit. Sample working set,
  handles, threads and child processes. Rising after warm-up = leak candidate.
- Race candidates: the named core filters (lanes, change feed, cancellation, shutdown, collaboration, storage) run
  repeatedly, single- and multi-threaded; e2e scenarios repeated only if they failed once. A sometimes-failing test is a
  race candidate to triage, not to retry away.

## 2. Find (read-only; one module per reader)

Use `Explore` with `model: haiku` only for inventory (counts, `rg` lists). Slop, leak and race reading goes to
`worker-sonnet-high` or `worker-opus-medium` readers briefed read-only ("report only, do not edit"), one module each.
The codebase-memory graph is a lead, never proof: it does not see Tauri invokes, specta, serde or `cfg`. Confirm
every claim with `rg` and source.

1. **Dead code.** Count as users: production callers on **every** `cfg` (windows, unix, macOS, Linux: search with
   `rg`; Windows warnings are not proof; if available also `cargo check --target x86_64-unknown-linux-gnu` and
   `aarch64-apple-darwin`), e2e scripts and scenario step files, generators that run as tests (`bindings`,
   `renderer_protocol`), `tools/`, `build.rs`, serde-only fields and specta-exported types, debug hooks, and the
   `tasks.md`/`design.md` of drafted or in-progress specs. Callers only in `peer-spec-ffi`/`macOS/` are a Tier 3 question.
   Code reachable only from ordinary tests is dead (and so are `#[cfg(test)]`/`pub(crate)` seams added only for a
   test). Also: warnings, `cargo clippy --locked -p <crate> --all-targets`, `#[allow(dead_code)]`, tsc (already runs
   `noUnused*`), eslint, files nothing imports, unused Tauri commands, unrendered components and CSS.
2. **Dependencies:** unused crates/packages, default features to disable, unifiable duplicates. Removal needs the
   dependency-gate checklist (section 5); approvals are Tier 3.
3. **Duplication:** logic repeated per provider (Codex, Claude Code, OpenCode, ACP), lane or interface; repeated
   parsing/validation; near-identical components and hooks.
4. **Replaced legacy:** always-one-value flags, compatibility branches, stale tracked scripts/fixtures/docs, committed
   logs or generated output.
5. **Slop** (agent-written patterns; read the code, metrics alone do not show it): pass-through wrappers, single-use
   traits and builders, defensive branches hiding invalid data, catch-and-ignore, stringly-typed state, parallel types
   mirroring each other, copy-paste with drift, narrating comments, dead parameters, vague names, `unwrap`/`expect` on
   external input, inconsistent error handling between sibling modules, fixes stacked on a wrong boundary. Say what the
   right shape is.
6. **Maintainability hot spots:** largest production files and modules mixing responsibilities (dependency direction
   per `AGENTS.md`; note `check-platform-boundary.py` only checks OS constructs outside `core/src/platform/`), god
   structs, tests with copy-pasted setup that deserve one fixture.
7. **Worthless tests**, against the `AGENTS.md` bar. Delete a test only if it asserts only a getter/setter,
   constructor or `Default`, a constant, a mock's own behaviour, derived trait behaviour of a plain struct, restates the
   code line by line, duplicates other coverage, or tests dead code. **Keep** anything reachable from `wire`,
   `bindings.rs`/specta, `storage`, settings files, `renderer_protocol`, parsers of external input, state machines,
   error paths, concurrency and cancellation. Before deleting any test, `rg` its name in `.specs/` and
   `docs/features/`: a frozen spec citing it means keep or ask; a feature doc naming it means update the command.
   Each deletion gets a one-line reason; unsure means keep and list. A test that exists only for code deleted in the
   same change goes in that commit; a test guarding code being refactored stays until after. Record test count and run
   time before and after.
8. **Performance (real only):** deferrable work on the startup path, synchronous disk/SQLite on an interactive lane,
   repeated scans where a change notice exists, O(n²) over large inputs, unbounded growth, oversized or chatty
   host IPC, render storms and unwindowed long lists, heavy first-paint bundles. A finding needs a measured cost a
   user would feel on a slow machine (about 100 ms or more, visible stutter, clear memory/CPU drain). **No caches or
   micro-optimizations for marginal gains**; a cache needs a measured hot path, an invalidation rule and an owner.
   Prefer removing the work.
9. **Leaks:** collections that only grow (per-conversation/project/run maps, transcripts, change-feed backlog, replica
   state), subscribers and channels never dropped, unjoined threads, provider processes outliving their session or the
   app, handles and watchers, timers and listeners without cleanup, `Rc`/`Arc` cycles, `Box::leak`/`mem::forget`,
   stores holding data after a view closes. Reading finds candidates; the soak run confirms.
10. **Races:** lock ordering and locks held across blocking waits, the serialized SQLite writer and execution lanes,
    check-then-act on files, completion or writes inferred from timing, double start/stop, cancel vs start, changes
    during review or acceptance, out-of-order change-feed notices, `unsafe`/`Send`/`Sync`, detached tasks; frontend
    stale responses, effects without cleanup, double submits, lost drafts. **A finding states the interleaving that
    breaks it**; a suspicion without one is not a finding.

## 3. Report and triage

Write `.build/slim-audit/<date>/report.md` (main checkout) and summarize it in chat in under 40 lines. Per finding:
what, where, evidence, payoff, risk, validation, tier, and the lane and model `--fix` would use.

- **Tier 1:** removal proven by tools and the user lists above: dead code (incl. test-only code with its tests), unused
  files/exports/dependencies, dead flags, stale tracked scripts/docs, worthless tests with reasons.
- **Tier 2:** behaviour-preserving refactors and slop fixes, each with pinning tests and a result that is smaller,
  flatter or clearer (module splits along real responsibilities, provider/lane dedup, one shared fixture, feature or
  asset trimming that measurably shrinks the build).
- **Tier 2F:** reproduced leak, race or performance defects. Each has a failing-first test or before/after measurement.
- **Tier 3 (never fixed by the flag):** profile changes; deleting `peer-spec-ffi`/`macOS/`; tools to install;
  contracts, schema or migration consolidation; supply-chain approvals and `vendor/` changes (draft them in the report);
  anything adding a crate or package; Miri/loom/TSan. Also **the web runtime**: what moving from CEF (SPEC-008 D29,
  one engine on every OS) to the system WebView would do to size, install time and startup, what it costs (rendering
  differences, CEF-specific code, DevTools-protocol e2e), and a recommendation. Do not start it.

Give the numbers (non-CEF installed MB, install seconds, cold/warm start, frontend gzip, production lines and share in
files over 1,500 lines, slop count) and a short "is the app drifting?" judgement; the caps above apply regardless.
Without `--fix`, stop here (the report is the deliverable).

## 4. Fix lanes (`--fix` only)

Create the integration worktree after a fast-forward: `git worktree add ../peer-spec-slim-<date> -b chore/slim-<date>
main`; each lane is a `git worktree add` from it (the Agent tool's `isolation: "worktree"` cuts from the caller's HEAD,
so do not rely on it). One writer per set of files. Brief each subagent with owned files, the finding and evidence,
behaviour to preserve (name the pinning tests), these rules, and the exact validation. A worker's summary is a claim:
read the diff.

| Agent | Use for |
|---|---|
| `Explore` (haiku) | Read-only inventory. Never edits. |
| `worker-light` | Deleting code already proven dead by compiler/tsc/eslint **and** the user checks in section 2.1, renames. Stops if not trivially safe. |
| `worker-sonnet-high` | Frontend refactors and dedup, scripts and docs, dependency/feature trimming with a checklist. |
| `worker-opus-medium` | Every Rust core refactor, every Tier 2F fix, platform/concurrency/persistence code. |
| `Plan` then `worker-opus-medium` | A refactor whose target layout is not settled. |

- Risky area without pinning tests: a characterization test first (core/collab/provider code; UI is covered by e2e),
  never refactor and rewrite tests in one step.
- Tier 2F: failing-first test (deterministic interleaving, bounded-growth assertion or repeatable stress), then fix.
  Perf: same scenario, same constrained setup, before/after numbers; a change that does not clear run-to-run noise is
  reverted.
- A refactor that does not make the code smaller, flatter or clearer is reverted, not defended.
- Every worker is told: behaviour must not change; if the refactor seems to need a behaviour change, stop and report
  instead of making it. Reviewers check the diff for unintended behaviour changes first (changed defaults, error
  kinds, ordering, timing of side effects, dropped edge cases), not style.

## 5. Upgrades (`upgrade` only)

Tauri (`3.0.0-alpha.*`), `tauri-runtime-cef`, `cef-dll-sys` and `tools/cef-fetch/cef-archives.json` move together as one
family per lane; other libraries one family per lane. Read the release notes (researcher agent or WebFetch), list
breaking changes and the effect on size, startup and dependency tree; upgrade only if it helps (smaller, faster,
fewer dependencies, a needed fix). A bump that adds or removes crates lists them and stops for approval. Ask before
downloading a new CEF distribution (~170 MB). Exact pins stay; the dependency gate must pass:
`python scripts/dependency-gate.py consistency`, `... cargo`, `... npm desktop/package-lock.json`, and after packaging
`... bundle <release dir>`, plus `python scripts/test-dependency-gate.py` and `python scripts/test-release-inventory.py`.
Notices and SBOM come from `scripts/release-inventory.py`; approvals and `vendor/` are Tier 3.

## 6. Validate and merge

Finish a coherent set of edits, then check once; repeat only after a failure or relevant change.

- Rust: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` for touched modules, plus clippy (section 0
  environment). macOS script cannot run here: report it as not run with the exact command.
- Desktop (`desktop/`): `npm run typecheck`, `npx eslint <paths>`, `npx prettier --check <paths>`, `npx vitest run <paths>`.
- UI-visible lanes: `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend` (as appropriate), then
  `node scripts/e2e/run.mjs <scenario>` yourself, one lane at a time.
- Per merge batch of two or three lanes: `/csimplify` and `/code-review --fix` over the combined diff, then re-run the
  touched checks. Add one independent reader (`worker-opus-medium`, briefed read-only: "report only, do not edit",
  looking only for new deadlocks, orderings and behaviour changes) for Tier 2F fixes. Merge into `chore/slim-<date>`.
- After the last merge, repeat the section 1 measurements with the same commands and put before/after side by side;
  items that did not move their number are called out.

## 7. Done

- A "Behaviour changes" section in the report: every bug fix or improvement with its before/after, and the checks
  that show nothing else moved (the pinning tests and the e2e scenarios that ran, and any UI state not verified).
- Report (also for audit-only runs): baseline, after-numbers if fixed, changes per tier, what was left, Tier 3
  questions with a recommendation each, a proposal for any guard that would keep the gain (size budget, lint) not added.
- Worktrees cleaned up; the report stays in the main checkout. With `push`: merged to `main` and pushed. Without it:
  the branch name and the commands to merge it.
- Final answer in the `AGENTS.md` format: summary, changed areas, validation run and not run (exact commands), risks.
