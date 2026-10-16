# SPEC-001 delivery increments

Status (2026-10-16): **M0–M4 delivered in substance; M5 not delivered; the native macOS app is frozen.** This file was condensed on 2026-10-16: the per-task execution logs, review notes and dated refinement lists for the Swift app were removed because the code, [docs/features](../../docs/features/README.md) and the newer specifications are the record. Inputs: [requirements](requirements.md), [design](design.md), [project engineering rules](../../AGENTS.md). Further work on these areas belongs to [SPEC-008](../SPEC-008-tauri-desktop/tasks.md) (interface), [SPEC-014](../SPEC-014-chat-first-discussions/tasks.md) and SPEC-020 (discussions), [SPEC-016](../SPEC-016-agent-workspace/tasks.md) (agent edits) and [SPEC-002](../SPEC-002-agent-editing-coordination/tasks.md) (editing coordination).

| Increment | Outcome | Trace | State |
|---|---|---|---|
| M0 — Prove the architecture | Native tree and rendering, storage and source-recovery primitives, both Codex execution profiles proved on macOS. Summary: [evidence/README.md](evidence/README.md). | REQ-002/007/014/017/021–023/032/037/038 | Done 2026-09 |
| M1 — Projects, discovery and reading | Open/add projects, automatic discovery of `.specs` and `specs`, filtered tree, reading a document; project rename and remove. | REQ-001/002/007/014/016/017/028/035–038 | Delivered in the core and both interfaces |
| M2 — Durable conversations | Inline and global discussions share durable drafts, versioned replies, resolve/reopen and formatted messages. | REQ-003/004/009/010/013/016/025/031/032 | Delivered; the model is now chat-first (SPEC-014, SPEC-020) |
| M3 — Local Codex, skills and clarification | Explicit Ask with model, reasoning and captured skills; clarification questions block the originating run. | REQ-004/012/013/015/017/021–023/029/032 | Delivered |
| M4 — Exact proposals, history and recovery | Accept independent or coherent proposals, source history, checked restore, exact-byte crash recovery. | REQ-005–010/013/026/031 | Delivered; proposal production is now SPEC-016 |
| M5 — Direct iterations, Keep/Undo and local pilot | Global-discussion iterations editing canonical files with Keep/Undo and a native pilot. | REQ-007/008/011/014/015/026/028–033/037/038 | **Not delivered.** REQ-011 and REQ-033 are replaced by SPEC-016; the pilot (REQ-038.2) was never run |

## Open items carried forward

- REQ-038.2 native pilot walkthrough (keyboard, VoiceOver, light/dark, text size) on the declared macOS target: not done, and not planned for the unmaintained Swift app.
- Provisional performance targets in [design.md](design.md) (100-project catalog, filtering below 100 ms, idle CPU): never measured.
- Unfinished SPEC-001 behavior stays unfinished and is not claimed by SPEC-008 (SPEC-008 REQ-046.3).
