# macOS interface alignment

Status: **Requirements and design proposals awaiting review. Planning only.**

The user confirmed all four areas on 2026-10-04: toolbar, menu bar, Settings navigation and VoiceOver error announcements. Originally numbered SPEC-005; renumbered SPEC-011 on 2026-10-05 by the user so that it is delivered after SPEC-008 (Tauri desktop). When implemented, it lands in both the native app and the Tauri app (macOS conventions map to each OS's conventions in Tauri).

- [Requirements](requirements.md): observable outcomes and acceptance criteria.
- [Design proposals](design-proposals.md): repository evidence, recommended approaches, alternatives and verification scope.
- [Toolbar proposal](proposals/toolbar.svg): normal and narrow schematic layouts.
- [Settings proposal](proposals/settings.svg): native-sidebar schematic layout.

The drawings are planning illustrations, not screenshots or native validation evidence. Existing [error presentation evidence](../SPEC-001-local-macos-workbench/evidence/reports/error-presentation.md) describes the implemented baseline.

## Review sequence

1. Review and approve requirements.
2. Record the selected approaches in `design.md` and obtain design approval.
3. Create `tasks.md` from the approved requirements and design; preserve implementation and verification dependencies.
4. Start implementation only when separately authorized.

`design.md` and `tasks.md` are deliberately absent while those approval gates remain pending. The requested proposals are available now; they do not represent approved decisions. No new architecture ADR is proposed because these are presentation changes within existing native ownership.

This change extends SPEC-001's native interaction requirements. It does not alter the parallel Electron delivery plan, Rust domain behavior, persistence, provider permissions or source-authority contracts.
