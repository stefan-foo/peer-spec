# On-demand unresolved comment refinement — 2026-09-16

## Implemented workflow

In a global discussion, select **Agent** and ask to review unresolved comments/notes and refine the specification. Rust freezes the target specification's unresolved posted discussions at admission. A small application-context instruction points Codex to a read-only index and separate discussion files. Other discussion bodies are not injected into turn input or additionalContext; existing current-thread continuity remains intact. Each subsequent action supplies a fresh locator, including resumed sessions.

The lookup includes inline/global conversations, current posted message versions and attribution, resolution versions, original anchors and the latest explicit reattachment. Anchors remain historical evidence rather than an inferred current source mapping. Resolved/deleted discussions, foreign specifications and unposted drafts are excluded. Later replies and corrections do not change the admitted snapshot. Making a lookup available does not mark other-thread messages as delivered into their own agent context or disable correction controls.

Agent can propose one coherent group of replacements across existing supported specification files. Ask remains answer-only. Source remains unchanged until explicit Accept; lookup and acceptance never implicitly resolve discussions. Direct-write iterations, Keep/Undo and file creation/deletion/rename are outside this increment.

## Ownership and compatibility

- `agent/review_comments.rs` owns bounded review snapshots, indexed export and lookup instructions; `agent/capture.rs` freezes/publishes them through the existing admission and private capture lifecycle.
- The index digest is retained in the capture manifest, and each index entry retains its discussion-file digest. Files use the existing exclusive, read-only, synchronized capture writer.
- Optional fields preserve decoding of older captures/admissions. No database migration, FFI contract change, provider tool/schema change, listener, new dependency or additional source permission is introduced.
- Limits are 100 discussions, 2,000 messages and 8 MiB serialized discussion data. Exceeding a limit publishes an explicit unavailable index and no partial discussion files, while allowing unrelated conversation. Storage errors still fail capture visibly.
- Deletion previews count immutable cross-thread review admissions and reject stale confirmation tokens when retained evidence changes. Deletion preserves those captures.

## Verification

- Core library suite: 83 passed, 5 intentionally ignored. Subsequent focused coverage additions and deletion changes passed six comment-lookup tests and three existing deletion tests.
- Conversation integration suite: 14 passed.
- Comment regressions cover scope isolation, resolved/deleted/draft exclusion, historical anchors, late replies, fresh resumed-turn locators, no eager body injection, old-admission decoding, exact index/file digests, read-only file modes, discussion/message/byte bounds, editable later versions and retained deletion evidence.
- Real Codex acceptance test `real_global_refinement_reads_unresolved_comments_on_demand`: passed with `gpt-5.6-sol`, low reasoning, in a disposable specification. The instruction named no requested content changes; an unresolved inline comment requested a Markdown colour change and an unresolved global note requested a YAML boolean change. Codex returned exactly those two replacements. A conflicting resolved note and unposted draft were excluded. A new reply posted after admission did not change the proposal. Canonical bytes stayed unchanged until Accept, then matched both proposed files exactly. Discussions remained unresolved and the later reply survived.
- Complete offline Apple Silicon build, generated Swift bridge, packaged resources and local ad-hoc signature verification: passed.
- Native conversation driver against the rebuilt bridge: passed autosave/submission/restart, correction history, discussion deletion, inline navigation, notification routing, native scroll routing and question liveness checks.
- Formatting and diff-whitespace checks: passed.

## Validation limits

The real model test exercises production core admission, provider context, proposal publication and checked acceptance; it is not a physical mouse/keyboard walkthrough of the new wording. Lookup is model-directed file reading, not a mandatory retrieval gate or a measured per-file read receipt. The prompt instructs the agent to retrieve only when asked, but cannot guarantee every future model's instruction adherence. There is no live mutation of an already admitted snapshot. Concurrent changes elsewhere in the checkout were preserved.
