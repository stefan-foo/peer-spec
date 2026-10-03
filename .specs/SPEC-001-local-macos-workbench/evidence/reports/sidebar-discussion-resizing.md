# Sidebar discussion resizing — 2026-10-02

The floating discussion opened from the inline-chat sidebar now has native left-edge, bottom-edge and bottom-left corner resize grips, plus arrow-key and accessibility increment/decrement actions. The window retains its preferred size across discussion/document navigation. Rendering bounds it beside the visible list and within the reader. Explicit height changes allocate space to the retained transcript; the existing outer scroll surface keeps long questions/errors reachable. Shared drafts, document geometry and provider/persistence contracts remain intact.

Validation:

- Complete offline app build and ad-hoc signing passed. A separate `.build/Peer Spec Resize.app` output avoided concurrent replacement of the ordinary app bundle.
- Focused mounted checks passed: width/height changes, transcript height growth, retained size and draft, unchanged reader width/position, maximum/minimum size bounds, and compact docked-card bounds.
- The rebuilt production controls were inspected in the existing Discussion Controls fixture with the actual toolbar/window configuration. Mouse corner dragging, arrow keys, accessibility resizing, switching discussions with an unsent draft, compact floating layout, restored list access after closing, and compact docked layout worked visibly. Header actions and composer remained accessible.
- `git diff --check` passed.

Concurrent Find/catalog/editor changes initially interrupted compilation, and shared app-bundle replacement interrupted fixture linking. Validation therefore used a disposable snapshot of the current native sources and isolated app/library paths, with the unchanged native test script workflow. AppKit registration required running the mounted checks outside the filesystem sandbox. The focused mode is available as `scripts/test-native-reader-rail.sh --resize-only`.

The broader rail suite did not pass in this run: a scroll-position wait timed out before the resize checks. Its scrolling failure was not changed as part of this increment. Long live-provider questions/errors, light appearance and the OS Reduce Motion setting were not separately exercised. No agent turn, new dependency, commit or push was performed.
