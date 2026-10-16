# Implementation Tasks — SPEC-015 Desktop app redesign (V1)

## Status

**Implemented and merged to main (2026-10-11 to 2026-10-16); condensed and checked against the code on 2026-10-16.**
The checkboxes and per-pass narratives that stood here were stale and were replaced by the table below; the passes are
in `git log --grep "SPEC-015"`. Inputs: [requirements](requirements.md), [design](design.md),
[proposal](../../desktop/design/v1-redesign/proposal.md), [prototype](../../desktop/design/v1-redesign/index.html).
Known gaps and what was not re-verified: [evidence/README.md](evidence/README.md).

Task outcome was judged from the code in `desktop/src` and `crates/peer-spec-core` and from the e2e scenarios in
`scripts/e2e/scenarios/`; individual tasks were not re-run.

| Task | Requirements | Outcome |
|---|---|---|
| T1 Tokens, type and contrast | 097.1–3 | Done. |
| T2 Layout preferences | 086.5, 087.5, 094.3 | Done (`PresentationPreferences` fields, file-backed; widths clamped by the core). |
| T3 FLIP panel motion | 097.4 | Done (`desktop/src/app/panelMotion.ts`). |
| T4 Discussions state split and anchors read | 098.1–2 | Done. |
| T5 Navigator rows, menu, collapse all | 087 | Done. |
| T6 Unpinned navigator and width priority | 086.2–3 | Done (scenario `navigator`). |
| T7 Title bar, switcher, document bar | 088 | Done (`TitleBar`, `SpecificationSwitcher`, `DocumentBar`; scenario `toolbar`). |
| T8 Discussions panel | 086.1, 086.4, 089 | Done; the Document/Discussions switch and the inline card are retired (scenario `discussions-panel`). |
| T9 Comment anywhere | 090 | Done (renderer targeting, floating composer, pins; scenario `comment-anywhere`). SPEC-020 later removed the **E** key. |
| T10 Agent status and work steps | 091 | Done: provider-reported work steps (`run_work_steps`, `conversation_work_steps`), reply and live work lines, inline numbered questions. Core hot-path cleanup: turn-owned coalesced evidence, batched reads, lean specification marks. |
| T11 Review triage keys | 092 | Done (J/K, A/R, floating review pill, undo toast). |
| T12 Context meter | 095 | Done with SPEC-012 (scenario `usage`). |
| T13 Sharing interface | 093 | Done in the title bar and share dialogs (`features/collaboration`); the contributor auto-accept part (Q3, gate G2) is **not built**. |
| T14 Settings page | 094 | Done (full-window page, Reading, Agent with the Models table and `ModelDefault` inheritance, Edits including One session; scenarios `settings-page`, `settings`). |
| T15 Home and project page | 096 | Done (`features/home`, scenario `home`). |
| T16 Overview track | 097.5 | Done (`ReaderOverview.tsx`). |
| T17 Documentation | n/a | `docs/features/*` and `desktop/DESIGN.md` carry the behaviour. |
| T18 One session mode | 099 | Done by reusing `SingleWorker` with origin routing (scenario `one-session`). SPEC-020 Q1 proposes retiring or reducing Agent modes; not decided. |

## Gates

- G1 requirements review: closed in practice (the user directed implementation from 2026-10-11).
- G2 SPEC-009 amendment for contributor auto-accept (Q3): **open**, blocks only that part of T13.
- G3 SPEC-009 P0–P6 before T13: delivered (SPEC-009 shipped LAN collaboration).

## Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| Focused core tests | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Renderer protocol regeneration | `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol` |
| End-to-end on the real window | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>` |
