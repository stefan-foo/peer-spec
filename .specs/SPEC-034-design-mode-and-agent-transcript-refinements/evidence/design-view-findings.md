# Design view: where the reported issues live (code reading, 2026-11-02)

These findings come from reading the code. Nothing was reproduced in the running app.

## T3 — "Applied by your agent" bar

- The bar is `AppliedBar` in `desktop/src/features/design/ResultBar.tsx:236-263`, styled by `.design-result-bar` in `ResultBar.css:6-21`.
  - It has no close button and no timeout.
  - The style has no `user-select: none`, so its text can be selected.
- `DesignResultLayer.tsx:195` mounts it. Data comes from core `applied_candidates` (`design/results.rs:792-808`): the newest accepted proposal whose integration receipt is unsatisfied and that has not been reverted.
- The only way to dismiss it is in `useShownResult` (`DesignResultLayer.tsx:33-52`): a new selection adds the bar to a `dismissed` set.
  - That set is React state, so the bar comes back on reload or reopen.
  - A selection is only possible in design mode with Select or Area on. In view-only mode, or with Interact on, nothing can dismiss the bar.

## T4 — whole-document selection

- Probable cause is Ctrl+A on the app document after `focusApp` focuses `.design-surface`. This is inferred, not reproduced.
  - `inTextField` is false there, so nothing intercepts Ctrl+A.
  - No code calls `getSelection().removeAllRanges()`.
- With Select on, `renderer/design/probe.js` cancels pointer events in the frame (`preventDefault` and `stopImmediatePropagation`), so clicking in the frame cannot clear a selection.
- Escape only cancels the pick (`DesignSurface.tsx:455-462`); it does not touch the text selection.
- `[` and Alt-click climb to ancestors, so a full-page wrapper can be picked. That looks like "everything selected", but it is an element pick, not a text selection.

## T6 — selection dialog (`SelectionDialog.tsx`)

- The compact toolbar holds Discuss… (`:442`, agent icon and text), Variations, Style, Text, Remove and Another place.
- Discuss is closed by default: `requestChoice` starts `null` (`:159-160`).
- With the composer open, `ToolStrip.tsx` holds Polish/Describe (agent icon), Variations, Another place, Component and More.
- No icon-only AI button exists. The agent icon is on Discuss… and on Polish/Describe.
- `CanvasSurface.tsx` and `SelectionDialog.test.ts` also use the dialog.

## T7 — the "A" mode on Mermaid

- `A` is the Your agent pointer mode (`reader/commentTarget.ts:52-54`, `renderer.js:1785-2090`).
- A diagram is targeted whole (`selectDiagram`, `renderer.js:2729`). No click point or dragged region is captured.
- The design view already has Select (an element with bounds) and Area (R, a dragged `Region`; `DesignPlaceTarget::Area` in `design/requests.rs:244-257`).
- A click without a drag in Area only clears the selection (`AreaLayer.tsx:81`).
- Point targets need a new target variant, or a small region, and the probe must report `clientX/Y`.

## T8 — menus

- Design split button (`DesignButton.tsx`):
  - The main button reads "Design mode" or "Done".
  - Its menu holds Open in browser, Reveal design file, Version history… and Show source.
- The document "…" menu (`app/ViewMenu.tsx`) holds Read, Source, zoom, Find, Open in editor and "Reveal in Explorer" (`theme/platform.ts:104`).
- Duplicates:
  - Reveal design file does the same as Reveal in Explorer.
  - Show source repeats the Read|Source control.
- The e2e test `scripts/e2e/scenarios/design-view.scenario.mjs:306-314` asserts the exact labels, and `docs/features/design.md` lists the menu.

## T9 — print and PDF

- Nothing exists today. The only export is Export PNG… (`commands/design.rs:37`, `design_capture/cef.rs`, `Page.captureScreenshot`), limited to one viewport.
- `tauri-runtime-cef =3.0.0-alpha.5` offers:
  - `Webview::print()`, which would print the whole app webview, not the design frame.
  - `Engine::call`, which could send `Page.printToPDF`. Untested.
- A PDF needs:
  - A command beside `export_design_picture`.
  - An off-screen capture webview loading the design view URL, as `design_capture/look_again.rs` does.
  - `Page.printToPDF`.
  - An `rfd` Save dialog with a PDF filter.
- macOS (WebKit) has no path today.
