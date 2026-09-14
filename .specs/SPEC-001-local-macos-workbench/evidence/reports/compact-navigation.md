# Compact navigation and discussion gutter — 2026-09-14

File/project opening and specification creation move from repeated reader-toolbar icons to native menus. The sidebar has one Projects header with search, overflow and add controls; expanded search remains above the results. Existing project identity, naming, creation, refresh and closure behavior stays with the window model. The shared application commands are also used by the isolated UI fixture.

Discussion markers use 18px symbols in 26px rounded targets, replacing the nested relative sizing that reduced the comment symbol to roughly 8px. A plain plus and rounded speech bubble use semantic foreground/background colors, focus outlines and a distinct selected state. The reader reserves enough left gutter for adjacent start/open actions. Hidden markers remain non-displayed. Source anchors and checked discussion callbacks are unchanged.

The existing real WebKit reader regression passes against the updated renderer (`.build/compact-navigation-reader.log`): selection, focused placement, inline slots, discussion creation and appearance retention. The signed release build and isolated fixture build pass (`.build/compact-navigation-build.log`, `.build/compact-navigation-final-fixture-build.log`). No dependency, Rust, FFI or persistence change is part of this increment.

Native UI verification confirmed File → Open Folder enters the existing named-project setup, sidebar overflow exposes Open/Add Specification with appropriate disabled state, and the repeated toolbar actions are absent. Search stays above empty results and preserves the open document. Light and dark walkthroughs showed the larger plus/comment icons and selected state; gutter actions opened and collapsed discussions.

The walkthrough exposed clipped native composers. `ReaderInlineFlow.swift` now preserves intrinsic vertical sizing instead of adding an infinite-height wrapper, and does not unhide a control before its renderer slot can contain its measured height. A standalone fitting-size probe did not reproduce the visual failure by itself; the decisive verification was the fresh native fixture: paragraph and diagram composers displayed fully, accepted typing, and a paragraph comment posted successfully. The final fixture retains that local test comment and an unsent diagram draft.

No live agent was requested. The initial UI automation attachment was unusually slow; subsequent native interactions completed normally. This is a bounded navigation/gutter increment, not completion of all V1 acceptance work.
