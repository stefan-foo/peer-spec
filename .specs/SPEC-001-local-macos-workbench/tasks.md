# SPEC-001 delivery increments

Status: **V1 implementation authorized by the user, 2026-09-12. M0 passed; M1 native GUI/core implementation is in progress. Completion remains evidence-gated.** Inputs: [requirements](requirements.md), [design](design.md), [project engineering rules](../../AGENTS.md). All v1 increments M0–M5 are authorized. The user further authorized starting the native GUI immediately while core/provider verification continues in parallel (2026-09-13). This explicitly supersedes the earlier no-production-until-M0 sequencing gate. Preserve each required proof and do not mark incomplete behavior passed. This replaces the former monolithic M0–M8 checklist; it is not authority to build all three releases.

## Current direction — user clarification, 2026-09-13

The user requested this requirements/task update before further implementation. This update changes the worklist; it does not claim that the clarified workflows exist. Existing core/storage/native evidence remains valid only for its stated scope. Human-only chat, source-mode anchoring and a detached composer do not complete the requested MR-comment-style agent review experience.

The target has two first-class conversation scopes: inline threads on rendered passages/diagrams and global discussions for the whole specification. Both support continuing agent conversations and reviewable proposals. Global discussions also initiate explicit whole-spec iterations, optionally using selected/all-open inline and global discussions. See REQ-003–006/011/028/030/039 and SCN-113–122 in [requirements](requirements.md).

### Required alignment before resuming implementation

- [x] Reconcile `design.md` with the clarified requirements: source-context inline review, separately discoverable global discussions, proposal presentation/approval from either scope, global-discussion iteration entry and result linkage, and the project three-dot menu. Preserve Rust source/provider/persistence ownership and native controls. Identify affected schema/FFI/UI contracts and migration needs before changing them; requirements and tasks alone are not a resolved implementation design. The 2026-09-14 reconciliation specifies these boundaries and additive migration sequencing; the user then authorized implementation with refinement and code review.
- [x] Reconcile the existing `gwt.yaml` behavior manifest with REQ-039 and SCN-113–122 after review of this requirements update, preserving existing IDs, then run the manifest lint/gap checks. Draft reconciliation completed on 2026-09-14: REQ-039 and SCN-113–122 are included with existing IDs retained. Lint reports no issues; gaps reports 24 scenarios without native-test references. The user authorized continuing implementation after this reconciliation; the manifest remains proposed behavior context and these checks do not prove implemented behavior.
- [ ] Audit the existing human-chat/source-anchor implementation against these workflows. Reuse verified persistence and identity handling, but replace the document-replacing generic chat presentation where it blocks inline review. Preserve all existing saved conversations, source evidence and drafts during migration. The 2026-09-14 source audit is recorded in design.md under Compatibility with the current implementation: schema v4, draft-owned anchors, first-submit conversation binding, draft-keyed native sessions and existing persisted project labels. Implementation and migration validation remain pending.

### Delivery priority and end-to-end acceptance

Technical dependencies in M0–M5 still apply. Deliver connected review workflows across those areas rather than polishing a human-only chat surface as the product outcome. All tasks below remain open until the complete stated user flow has evidence.

- [ ] **Project controls:** visible three-dot menu → rename label or remove from opened projects → restart/reopen with files and histories preserved (M1; REQ-028; SCN-120–122).
- [ ] **Inline agent discussion:** rendered passage/diagram → open native inline thread with document visible → explicit Ask → real agent answer → follow-up in the same thread → dock/detach/return with one identity (M2/M3; REQ-003/004/009/012/039; SCN-113/119).
- [ ] **Proposal approval:** agent turn in an inline or global thread → exact versioned diff → accept/reject/request revision → verify saved source and retained proposal/thread history, including stale-base refusal (M3/M4; REQ-005–008/010; SCN-114/115).
- [ ] **Global discussion:** open a specification-level thread without selecting a passage → ask the agent specification-wide questions → continue replies and review proposals in that thread (M2/M3/M4; REQ-003/004/039; SCN-116).
- [ ] **Iteration from discussion:** global thread → review instruction, target spec and selected/all-open discussion versions → explicitly Run iteration → inspect verified changes and per-thread outcomes → Keep/Undo → continue the thread or explicitly start the next iteration (M3/M4/M5; REQ-007/011/025/030/033/039; SCN-117/118).

## Implementation and review workflow

User-selected workflow, 2026-09-13: keep this project in its own Git repository; commit completed tasks separately with plain, descriptive commit messages. Use independent Terra/high reviewers against committed changes while implementation continues on the next task. Review findings must be resolved in a focused follow-up commit before the affected increment is marked complete. Do not push.

## M0 — Prove the selected local architecture

- [x] Complete
- Current evidence: [M0 preflight](evidence/m0-preflight.md); native/renderer/CLI packaging and Rust bridge checks passed. A supported shell-preserving temporary-path configuration passed; matched Codex/code-mode-host Astra Ask/Iterate execution and cleanup also passed. M0 is complete; product workflows remain M1–M5.
- Outcome: reviewable macOS proof of native tree/rendering, storage/source recovery primitives and both Codex execution profiles.
- Areas: approved disposable probe and recorded dependency/provider/CLI toolchain versions; native GUI/core production work may now proceed in parallel under the user’s explicit 2026-09-13 instruction; required proof remains tracked.
- Work: verify the selected standalone Swift CLI toolchain and app-bundle packaging; resolve the proposed dependency set; render tables/code/Mermaid; prove UTF-8/UTF-16 anchors, actor/process cleanup and SQLite durability configuration. Verify restricted reads AND specification-only writes/exclusions on real macOS. Record source/byte fixtures, runtime schemas and actual failures.
- Trace: REQ-002/007/014/017/021–023/032/037/038.
- Acceptance: model tools cannot read/write outside their mode's grant; stop ends writers; renderer content has no privileged/network execution; native controls and database/file primitives function. Unsupported provider policy returns to design review, not broad access or claimed feature completion.
- Owner: one integration owner. Sequential; dependency/build/schema choices are shared inputs. No Windows/LAN/bridge proof in this increment.

### M0 execution progress

The entries below record bounded subtask outcomes, not completion of M0 or an application requirement. Evidence: [M0 preflight](evidence/m0-preflight.md). Last updated: 2026-09-13.

- [x] Confirm the target repository and full v1 authorization; remove the obsolete SDD-controller references from the invoked implementation skill. The skill frontmatter/reference checks passed; its bundled Python validator could not run because PyYAML is absent.
- [x] Prove native CLI feasibility with the installed Swift 6.0.3/macOS SDK 15.2: compile/link/run SwiftUI navigation, native controls and nonpersistent WebKit static table/code rendering; observe cooperative cancellation and close owned processes. This does not verify interactive filtering or full Markdown/Mermaid rendering.
- [x] Prove exact-source primitives in the disposable Swift fixture: preserve BOM/CRLF, reject invalid UTF-8, distinguish UTF-8/UTF-16 offsets, reject exclusive-create collision and classify same-content identity replacement as a third state.
- [x] Prove system SQLite primitive behavior: WAL/FULL/foreign_keys/incremental-vacuum configuration, reopen and SIGKILL of an uncommitted child transaction. Record that FULL/foreign_keys must be configured per connection. This does not verify GRDB, final SQLite packaging or production recovery.
- [x] Review commercial licenses and audit the exact JavaScript probe lock: reject the affected Mermaid 12 dependency tree; select Mermaid 11.17.2, DOMPurify 3.4.15 and highlight.js 11.12.0 with a compatible patched transitive dependency. Final audit: zero known vulnerabilities; 114 registry signatures verified. Distribution notices/source obligations remain an app-packaging task.
- [x] Investigate the installed provider schema and run the sentinel matrix. This investigation completed with a failed acceptance result: Codex 0.154.0-alpha.6.2 allows outside-grant temporary-directory access. Ordinary-path restrictions and command-child cleanup passed; no model turn was run.
- [x] Test the additional outer Seatbelt sandbox as a possible fix. It failed: the inner sandbox cannot initialize (exit 71). Explicit skill-disable configuration also left the bundled system skills enabled. Preserve this as rejected evidence, not accepted implementation.
- [x] Record the user-selected Rust core/native UI boundary (2026-09-13) in requirements/design, ADR-002 and project instructions. Replace Swift core ownership; native renderer probes remain applicable and GRDB/Swift Markdown remain superseded feasibility evidence.
- [x] Prove a shell-preserving fix for global temporary-path access on official Codex 0.154.0: retain platform runtime defaults, apply final deny globs to both canonical temporary trees, put scratch outside them and set TMPDIR. Shell and Python run while all four global temporary aliases reject listing/read/write. This bounded result does not replace final combined profile/model verification.
- [x] Run both final shell/Python profile sentinel matrices with Codex 0.154.0: Ask rejects specification writes; Iterate permits specification/scratch writes while protecting code/skills/exclusions; both deny siblings/link escapes/global temp/network. Terminate returned exit 137 and the recorded descendant was absent. Real-account integration inventories also passed with zero enabled unrelated skills/hooks/MCP tools/apps/plugins. Corrected actual-model execution evidence remains separate.
- [x] Establish both provider permission profiles with shell/Python retained: final temporary/ordinary-path, exclusion, link, descendant, network, effective integration inventory and termination checks passed. The outer sandbox and [tool-only alternative](adrs/003-app-owned-agent-file-tools.md) are rejected history. Actual model execution with captured personal instructions remains the separate acceptance task below.
- [x] Resolve/pin and build compatible Swift Markdown/GRDB packages and execute parser/source-span plus GRDB rollback/reopen fixture checks. Swift Markdown 0.7.1, swift-cmark 0.8.0 and GRDB 7.8.0 built with Swift 6.0.3; transitive licensing was inspected, and the unused DocC plugin was not built or executed. This proves the Swift candidate only; it does not select Swift storage over the pending Rust proposal or prove maintained SQLite packaging.
- [x] Install and verify the official Rust 1.98.1 CLI toolchain (rustup 1.29.1 installer SHA256 verified), rustfmt and clippy; leave shell startup files/PATH unchanged.
- [x] Resolve the Rust probe graph and query OSV for every exact registry package/version: 100 queries/results, zero known advisory matches; all registry packages have license expressions. Lock SHA256 `6756d3abf9ad5eaff814b83db789e2c28202f72a60e2be84755440b1e11b2d5c`. The separate UniFFI generator lock (`e25b9d7256fe37a4532458ab36c32f2e6d6a8a8775f53c4a8bfa37d6e46abf80`) also returned zero matches across 80 exact queries; checksums match and no package is yanked. Preserve required MPL/MIT/Apache/Unicode/Zlib notices; bundled SQLite patch-level review remains separate.
- [x] Prove the selected Rust core boundary with compiled Swift bindings: typed values/errors, real source spans, SQLite transaction/reopen and cancellation/lifetime behavior. Pin audited Rust dependencies and record exact license notices. The generated Swift 6 client now passed Unicode source spans, typed errors, byte comparison, SQLite transaction/reopen and explicit Swift-to-Rust cancellation. The same actual client passed again with reviewed SQLite 3.53.4; neither Cargo lock changed.
- [x] Verify the selected static SQLite 3.53.4 packaging through the actual Rust/Swift client: runtime version/source ID, WAL/FULL/foreign keys/incremental vacuum, transaction rollback and reopen all passed. Supported libsqlite3-sys build overrides select the reviewed private archive; binary linkage excludes system SQLite. Preserve these inputs in the production app bundle; this is M0 packaging feasibility, not the completed app.
- [x] Exercise the bundled Mermaid 11.17.2/DOMPurify 3.4.15/highlight.js 11.12.0 renderer inside native WebKit. Valid labels and syntax highlighting are visibly present; invalid diagrams fail, source scripts/configuration remain inert, privileged handlers are absent, remote navigation is blocked, and a controlled loopback fetch records zero hits versus one positive-control hit. Image loading failed without an image-specific CSP event; that event is not claimed.
- [x] Prove SwiftPM CLI app-bundle packaging, native launch, packaged resource loading and strict ad-hoc signature verification. Use a module-owned resource accessor under Contents/Resources: the synthesized SwiftPM accessor fell back to .build, and an app-root symlink failed strict signing. This does not prove Rust linking or distribution signing.
- [x] Address Terra/high review of baseline `cdf431c`: combine the Rust/UniFFI/SQLite runtime with the signed native .app, prove bundled library loading without DYLD_LIBRARY_PATH/build-directory fallback, and verify the current SQLite source ID after launch. The combined native app passed Launch Services startup, actual Rust parsing/current SQLite source ID, strict nested/outer signing and owned-process cleanup. Terra/high reviewed fix commit `7c9eb2d` and confirmed the finding closed, with no remaining defect in that scope.
- [x] Exercise both complete profiles with real `gpt-6-astra`/low on the pinned bundled Codex 0.154.0-alpha.6.2 plus matched code-mode host: each ran the captured Python command, persisted exit-0 evidence and passed exact-byte/sentinel checks. Selected global instructions remained stable; no project documents or unrelated integrations were enabled. Provider/host/descendant cleanup passed.
- [x] Review the combined M0 evidence: native signed Rust app, renderer/source/storage/bridge proofs, real Astra profiles and lifetime cleanup satisfy M0. Terra independently closed the packaging finding. This does not claim M1–M5 behavior. Terra reviewed final evidence commit `b07413c`; its stale standalone-runtime wording was corrected so only the matched pair is selected.

## M1 — Native projects, automatic discovery and reading

- [ ] Complete
- Outcome: open/add projects, automatically see specs from `.specs` and `specs`, filter the native tree and read a selected document.
- Areas: `macOS/PeerSpecApp/App`, `Features/Projects`, `Features/Reader`; Rust `domain`, `files/catalog`, `rendering`, `storage` and typed FFI catalog/read operations.
- Work: establish app/local-package targets and dependency direction; add specification-location settings, canonical identity deduplication, bounded FSEvents refresh, cancellation generations, Add specification exclusive creation, source inventory and controlled reader/source mapping.
- Trace: REQ-001/002/007/014/016/017/028/035–038.
- Verify: dual roots, missing/inaccessible root, add/rename/delete, overlapping-root rejection and repeated Open/scan deduplication, link rejection, scan limit/cancel, all three filter scopes, parent context/expansion restoration, active draft preservation, creation collision/restart and zero provider/network startup on navigation.
- Sequencing exception: user authorized native GUI/core work immediately while final M0 checks continue. Owner: one Rust catalog/native shell integration owner; core identity, generated bridge and initial schema changes are ordered, not parallel churn.

### M1 project-menu work — required, not implemented

- [ ] Add a visible three-dot menu to each project row with Rename and Remove from Opened Projects; provide equivalent keyboard/context-menu actions and accessible labels.
- [ ] Implement persisted label changes in the catalog owner. Verify unchanged canonical project/spec identities, paths, settings, source bytes and discussion history, including restart and filtering by the new name.
- [ ] Implement removal as an opened-project catalog operation with retained history/settings, not source/session deletion. Stop discovery watches, cancel/invalidate pending scans and prevent late callbacks from restoring the row. Preserve or visibly block on unsaved input and retain active-run/recovery ownership.
- [ ] Reopen the same verified folder without duplicating projects/specifications/conversations. Verify removal across restart, explicit reopen, concurrent scans and isolation from other projects; implement the additive opened-state/catalog-generation migration and verify retained-record recovery independently of tree visibility. Include a remove/reopen cycle with identical roots while an old scan completes.

### M1 execution progress

- [x] Exercise real Rust catalog/source commands: dual-root discovery, cached scoped filtering, alias/replacement identities, UTF-8/CRLF and escaped Markdown, immutable asset capture, exclusive creation and stale-parent rejection. The first four persisted workflow tests passed against the reviewed SQLite 3.53.4 archive.
- [x] Add and verify storage schema v2 migration: preserve existing catalog/content, retain a consistent v1 database/object backup before additive journal columns, and refuse an unknown future schema. Legacy missing creation evidence remains explicitly absent.
- [x] Verify creation interruption after source publication but before catalog registration: roll back the catalog transaction, finalize unchanged published bytes exactly once on restart, and preserve an externally edited README with a recovery warning. Six integrated workflow tests passed; no automatic source rewrite occurs during restart recovery.
- [x] Compile the actual generated Swift bindings and native UI in optimized Swift 6 strict-concurrency mode; launch with isolated app storage. Native WebKit verified bundled Markdown/Mermaid/highlighting, captured asset loading, typed local links, inert source scripts and no privileged message handlers. Final signed-bundle/control-interaction validation remains below.
- [x] Implement and behavior-test the fix for main-thread FFI blocking: two bounded Rust workers, a 16-request queue, async startup, cooperative scan/read cancellation, scan observation outside the SQLite mutex and atomic publication after revalidation. Eight core checks (seven persisted workflows plus active-scan cancellation) and one polled-Future/drop bridge check passed. Independent commit review and actual native integration remain below.
- [x] Build the native SwiftUI/AppKit shell with project/specification navigation, search scopes, file selection, reader/source view and native add/open/create actions. Optimized strict Swift 6 build, relocated signed launch and real fixture rendering passed; see [native evidence](evidence/reports/m1-native.md). Committed as `fff4b97`; independent Terra/high review found the three tracked native defects below. Native interaction acceptance remains open.
- [x] Implement the Rust catalog/files/storage operations and generated Swift bridge for real project discovery and document reading. Committed as `ed61a9e` (Add the Rust workbench and safe source storage); independent Terra/high review confirmed both material findings closed in that exact commit.
- [x] Package/link the production app with the verified Rust/SQLite/resources layout and exercise real native fixture/filesystem workflows. Final normal-cache offline build, nested strict signing, renderer/notices verification and relative private-library linkage passed; see [packaging evidence](../../vendor/build-metadata/production-build.md). This does not claim native control interaction.
- [x] Address native review findings: empty specification locations pass the public workbench workflow; repeated same-heading requests pass the compiled native driver; FSEvents watch paths remain within verified project paths when an ancestor is missing or becomes a symlink, as checked by the compiled scope driver.
- [x] Refine the native information hierarchy and controls: use one Project → Specification → File sidebar, make the outline opt-in, use native list selection and bordered/prominent action styles, and present creation as Add Specification. The strict release build, signed bundle and app-owned dark-mode window/reader captures passed; Accessibility interaction remains part of the acceptance task below.
- [x] Generate collision-safe Markdown heading aliases, rewrite same/cross-file authored fragments once and compile the exact native reveal contract. The public renderer workflow and app-owned WebKit capture passed. Standalone opened specifications now register the same bounded native directory watcher used by projects; deterministic registration/scope checks passed, while actual standalone event delivery remains part of native acceptance.
- [ ] Commit and independently review completed tasks; resolve material findings before marking M1 complete.
- [x] Repair the canonical locator when a verified project identity is reopened after a folder move; preserve labels, roots and specification identities. The public workbench regression failed before the fix and passed afterward, including same-path replacement isolation. Committed as `a68dc07`; independent Terra/high review confirmed that exact commit has no material finding.
- [x] Apply the user’s 2026-09-13 clarification removing task-ID conventions from v1; keep explicit title/folder creation and align REQ-028/design. No application schema or source-folder migration is needed because that convention was not implemented.
- [x] Exercise the production 10,000-entry discovery limit through public workbench commands: preserve prior rows across an incomplete scan/restart, publish a new spec in the other configured root, then correctly mark the removed document unavailable after a complete refresh. `cargo test --locked --offline -p peer-spec-core --target aarch64-apple-darwin --test discovery_limits` passed (one filesystem workflow, reviewed SQLite prefix). This is boundary evidence, not a performance benchmark.
- [ ] Complete remaining M1 acceptance: native control interaction and file/fragment navigation, remaining discovery bounds and native state preservation. Accessibility-driven verification currently requires a macOS permission grant; app-owned fixture snapshots do not count as control interaction.

## M2 — Durable conversations and formatted agent-ready views

- [ ] Complete
- Outcome: inline passage/diagram discussions and separately named global specification discussions share durable drafts, versioned replies, resolve/reopen and formatted messages. Their native composition works without a provider; the complete agent-review experience additionally requires M3–M5.
- Areas: Rust `storage/conversations`, `workbench/conversations`, domain anchors and typed FFI conversation operations; native `Features/Conversations` and transcript presentation.
- Trace: REQ-003/004/009/010/013/016/025/031/032.
- Verify: delayed callbacks preserve newer drafts, first message creates chat once, disk-full is unsaved, changed/duplicate anchors are unattached, Enter/menu/IME precedence, native multi-window focus, safe diagram errors, narrow/scaled/VoiceOver behavior and bounded history paging.
- Depends: M1. Owner: conversation integration owner; schema/message/anchor changes are sequential. No agent launch or peer outbox.

### M2 interaction alignment — required, not implemented

- [ ] Model inline and global discussion scope explicitly. Keep a global thread usable without a document selection; retain existing named chats as global conversations and existing anchored threads as inline discussions without losing IDs/history.
- [ ] Start/reopen threads from rendered passages and whole diagrams; keep source context and native thread controls visible together. Add discoverable markers, attached/open/unattached discussion navigation, and verified reveal/reattachment behavior. Source mode remains available but is not the required entry path.
- [ ] Preserve one thread/draft/agent binding through inline, docked and detached presentation. Verify selection/navigation, concurrent replies and recovery without redirecting late results or replacing the document with a generic chat screen.
- [ ] Expose named global discussions at specification scope and keep them distinct from inline threads. Provide references to inline discussions without copying their histories; preserve drafts and independent agent bindings when switching scopes.

### M2 execution plan

These bounded tasks implement the authorized M2 behavior while the remaining native M1 checks proceed. M1 and M2 remain incomplete until their respective acceptance evidence passes.

- [ ] Implement core-owned source anchors and a checked UTF-16/UTF-8 selection map. Retain original revision/range/context, return attachment separately, and refuse duplicate, removed or unverified-renamed text. The core API, identity-checked Files integration, expected displayed-revision check, UTF mapping and public Workbench behavior now pass; schema-v4 persisted original evidence and typed FFI now pass restart, stale revision, duplicate, missing-source and corruption workflows. Source-mode selection opens a shared discussion composer; rendered selections, whole-diagram validation and explicit reattachment remain before this task is complete. No UI/provider buffer gains source authority.
- [x] Add an additive backed-up conversation schema migration and explicit Rust records for drafts, conversations, message versions and resolution events. Inspect and preserve the current v2 catalog/creation records; unknown future schemas remain read-only rejected. Schema v3 conversations followed by additive schema v4 anchors and real v1/v2/v3 upgrades, catalog/object-backup and future-schema tests pass in `tests/conversations.rs` and `tests/workbench_flows.rs`.
- [x] Implement persistent draft identities and compare-and-set revisions. First submit creates the named conversation and first message in one transaction. A stable submission identity reconciles retries; an older acknowledgement cannot clear a newer draft. Failed commits issue no saved acknowledgement. Public SQLite workflows pass for restart/retry identity, stale saves, newer draft preservation and an injected transactional failure without partial conversation/message rows.
- [ ] Implement human replies/corrections with retained attribution and ordered versions, latest-message checks for explicit Resolve/Reopen, and reopening on a new human reply. Use independent resolution and message versions to detect stale actions. Core and typed FFI workflows pass for human chats and source discussions. Native correction/history controls and the real-bridge driver pass; resolution event history and interaction acceptance remain open.
- [ ] Add bounded conversation/transcript/history paging with stable sequence cursors, typed async FFI and cancellation/lifecycle handling. Provider runs remain absent from Message mode. Fifty-row core/FFI pages and native chat paging are implemented; broader history/lifecycle acceptance remains open.
- [ ] Build native Chat/Discussion composition and transcript presentation using one shared draft/thread identity across docked and detached views; preserve selection, drafts, reading position and origin on navigation. Native named chats now use shared docked/detached sessions, autosave and awaited quit flushing; the real-bridge driver passes autosave, duplicate Send, restart, immediate-close and concurrent initial-list/New Chat workflows. Source-mode anchored discussions and native correction/history are connected; rendered selection, whole-diagram/reattachment flows and native interaction acceptance remain open. See [M2 conversation evidence](evidence/reports/m2-conversations.md).
- [ ] Exercise first-submit retry/restart, failed commit and newer draft races, correction/resolve ordering, unique/unattached anchors and transcript page boundaries through public app commands. Run actual native Enter/IME/picker/focus and formatted-transcript checks; distinguish permission-blocked interaction from model/renderer validation.
- [ ] Commit completed tasks and resolve independent review findings before marking M2 complete. Human-chat implementation is committed as `4ce1025`; its two native review findings were closed. Source-discussion continuation passes core/native/packaged-renderer checks, but its independent review could not run because the reviewer reached the workspace spend cap. M2 remains incomplete.

## M3 — Local Codex, skills and clarification

- [ ] Complete
- Outcome: explicit Ask/model/reasoning and captured skills return formatted grounded answers; local questions block the originating run until answered or cancelled.
- Areas: Rust `agent`, `workbench/agent_runs`, `files/context_capture`, typed FFI run/question operations and run/capture persistence; native composer/agent settings/question UI.
- Work: typed pinned stdio adapter, immutable selected repository/skill captures, profile validation, conversation binding, current request IDs, cancellation/reaping and unknown startup recovery. Implement read-only Ask first; the global profile is enabled only with M5 source reservation/baseline integration.
- Trace: REQ-004/012/013/015/017/021–023/029/032.
- Verify: real required sandbox profile; duplicate/pasted/replayed @ask remains inert, model/skill change preserves draft, no automatic restart, absent required skill files, context revision mismatch and stale/empty/late question responses.
- Depends: M2 and M0 provider proof. Owner: provider integration owner; typed schema/configuration and runtime policy have one owner.

### M3 conversation integration

- [ ] Wire explicit Ask and follow-up turns into the actual inline and global composers. Return answers, streaming/failure/stop state and clarification questions to the originating thread. Human Message remains available and never invokes an agent.
- [ ] Capture inline anchor/source evidence or permitted global specification context, the originating message versions, model/reasoning and selected resources. Do not fabricate a source anchor for global discussion or broaden context to other projects.
- [ ] Exercise real provider turns in both scopes, including a multi-turn inline conversation while the document stays visible, a global question with no selection, navigation during a run, retries and unavailable-provider behavior. Provider preflight or a human transcript is not acceptance evidence for this task.

## M4 — Exact proposals, source history and recovery

- [ ] Complete
- Outcome: accept independent/coherent proposals, inspect source history and perform checked restores/reversals with exact-byte recovery.
- Areas: Rust domain proposal/group rules, `files/source_changes`, `workbench/review`, `storage/source_history` and typed FFI review operations; native `Features/Review`.
- Trace: REQ-005–010/013/026/031.
- Verify: dependency cycles and overlap, stale evidence, creates/deletes/renames, same-path new identity, encoding/line endings, external edit during apply, per-file/DB crash injection, all-after finalize once, third-state recovery, no-op restore and old-history paging. Compare views never become write authority.
- Depends: M2/M3 contracts. One source integration owner controls journal/schema/apply/restore; no parallel edits to those contracts.

### M4 proposal review in discussions

- [ ] Attach immutable agent proposals to their originating inline/global thread. Show rationale, affected files and exact before/after diff with status; a revised suggestion must retain earlier versions.
- [ ] Provide explicit accept/reject from the discussion workflow, backed by the checked source-application owner. Update the reader only from verified saved bytes. Preserve proposal history and keep thread resolution separate.
- [ ] Demonstrate question → agent proposal → inspect → accept/reject/request revision for both discussion scopes, including stale source between preview and acceptance and persistence failure. A diff-only UI or a proposed patch with no working acceptance does not complete this task.

## M5 — Direct iterations, Keep/Undo and local pilot

- [ ] Complete
- Outcome: broad prompts and Review comments edit canonical specs live, retain known partial outcomes and support manual/Automatic review with checked Undo. Complete the local pilot and scoped deletion/reclamation UI.
- Areas: Rust `workbench/iterations`, file observation/baseline/inverse, iteration/reservation storage and global agent profile; typed FFI lifecycle operations, native Review/Settings and app lifecycle.
- Trace: REQ-007/008/011/014/015/026/028–033/037/038.
- Verify: baseline before writes, folder-granted new files, read-only code/skills, active source reservation, live observed bytes versus provider status, concurrent external changes, Keep without rewrite, checked Undo, Automatic across restart/projects, stopped partial/unknown writes, quitting child cleanup, deletion versus pending recovery/late callbacks.
- Native pilot: run the documented corpus/resource targets and keyboard/VoiceOver/light/dark/narrow/text-size walkthrough on the declared macOS target. Record build and hardware; run the focused Rust core, Swift bridge, process/storage contract and native control interaction checks for this implementation, with CLI commands confirmed against the actual SwiftPM targets. Record any Accessibility permission prerequisite; never label view-model checks as UI interaction evidence.
- Depends: M4. One iteration/source integration owner; no LAN listener, certificate, presence, Windows package or external bridge is introduced. Report passed/deferred checks and demonstrate the resulting workflow before another release is authorized.

### M5 global discussion and iteration integration

- [ ] Add explicit Run iteration in global discussions. Review the instruction, one target specification, current source base and chosen inline/global discussion versions before enabling the write profile; ordinary discussion text cannot start a run.
- [ ] Support a broad prompt alone, selected discussions, or all open discussions of that specification. Preserve the existing latest-agent skip/explicit-continue policy, captured-version limits and later-reply handling.
- [ ] Bind run identity, progress, partial/failure outcomes, verified source diff and Keep/Undo to the originating global thread. Link outcomes back to each captured discussion without resolving it implicitly.
- [ ] Continue the global thread after a result and start a subsequent iteration only through a new explicit request and fresh context/baseline capture.
- [ ] Demonstrate a mixed inline/global captured review, a later reply excluded from the active run, manual Keep/Undo with external-edit conflict, restart during pending review and a second iteration from the same global conversation.

## Completion

- [ ] The five end-to-end workflows in Delivery priority and end-to-end acceptance have actual native/provider/source evidence; no human-only chat or isolated module test substitutes for the complete review workflow.
- [ ] Every v1 requirement has an implemented owning boundary and meaningful applicable evidence; no later-stage feature is claimed complete.
- [ ] Type/contract documentation, naming, isolation and module dependencies satisfy AGENTS.md without line-by-line comment noise.
- [ ] Native build, provider confinement, source recovery and pilot evidence identify their actual toolchain/artifacts. No document lint substitutes for them.
- [ ] User reviews the demonstrated increment; later work remains separately authorized.
