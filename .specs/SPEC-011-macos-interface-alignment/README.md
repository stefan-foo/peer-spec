# macOS interface alignment

Status (2026-10-16): **Proposed, not authorized, not started.** No toolbar, menu-bar, Settings or announcement change from this specification exists in the code. The Swift macOS app is no longer the delivery focus (the Tauri desktop app, SPEC-008, is), so the requirements are scoped to an app that is only maintained. Before any work starts they need re-scoping for the Tauri desktop app (macOS conventions map to each OS's conventions there) and the user's explicit go-ahead.

The user confirmed the four areas on 2026-10-04 (toolbar, menu bar, Settings navigation, VoiceOver error announcements). Originally numbered SPEC-005; renumbered SPEC-011 on 2026-10-05 so it is delivered after SPEC-008.

- [Requirements](requirements.md): observable outcomes and acceptance criteria.

`design.md` and `tasks.md` are absent on purpose: no approach was approved. Direction recommended in the removed 2026-10-04 design proposals, for reference when the specification is revived:

- Toolbar: group workspace actions (discussions, notifications, activity) apart from reader controls (Read/Source, zoom, outline); fold the three zoom buttons into one percentage menu; keep discussions and Read/Source reachable at the minimum window width, and let secondary controls overflow.
- Menu bar: expose every toolbar action through menu items that call the same operation; do not add shortcuts.
- Settings: a native single-selection sidebar list, keeping section order, drafts and save behavior.
- Announcements: announce a newly visible failure once per occurrence with medium priority, never replay retained or hidden failures, keep the visual notice unchanged.

The existing error-presentation baseline is described in [docs/features](../../docs/features/README.md). This change would not alter Rust domain behavior, persistence, provider permissions or source-authority contracts.
