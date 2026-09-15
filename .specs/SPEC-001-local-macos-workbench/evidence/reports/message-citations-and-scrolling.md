# Message citations and native discussion scrolling

Date: 2026-09-15. Scope: the user's file/line navigation request and subsequent compact-controls/scrolling correction.

## Delivered behavior

- Rust message formatting links plain, inline-code and Markdown-destination file citations. Code fences and raw HTML remain inert. Existing stored messages are formatted on read; no message/database migration is needed.
- Click-time Rust resolution prefers an exact path in the originating specification, then the repository. A unique nested specification basename is accepted; ambiguous basenames require qualification. Explicitly opened specification roots retain their inventory authority even beneath a repository-excluded ancestor. Missing lines, path escapes, symlinks, excluded descendants, binary text and cancellation are checked.
- Registered supported specification documents open in native source mode with a revision-bound line selection. Repeated clicks reveal again; stale displayed bytes refresh before reveal. Code uses the saved external application. VS Code and IntelliJ carry line numbers; other applications open the file.
- The mode menu contains only Note, Ask and Agent text, uses small native controls and has no forced minimum width. Send retains its icon and accessible action name.
- Native transcript scrolling receives vertical wheels over message bodies. WebKit retains horizontal content scrolling and ordinary document scrolling. Loaded message web views stay mounted, retaining measured heights instead of being recycled during scrolling.

## Validation

- Complete offline Apple Silicon app build, regenerated UniFFI bindings, Rust formatting and local ad-hoc signature verification pass. Output: `.build/Peer Spec.app`.
- Targeted Rust suites: 13 conversation tests, 3 reader-selection tests and 3 citation tests pass. The citation suite was rerun after adding explicit-root and origin-precedence regressions.
- `scripts/test-native-conversations.sh` passes, including `NATIVE_MESSAGE_REFERENCE_NAVIGATION=PASS` (repeated reveal, exact source selection, stale displayed file refresh and editor URL punctuation) and `NATIVE_MESSAGE_SCROLL_ROUTING=PASS` (vertical native versus horizontal/document routing).
- The packaged WebKit message-only probe passes with `RENDERER_MESSAGE_TYPOGRAPHY=PASS` and `RENDERER_MESSAGE_REFERENCE_LINK=PASS`. It clicks a sanitized absolute-path citation and checks the resulting path/line while ordinary external links remain inert. Run the compiled renderer driver with `--renderer-directory` and `--messages-only` to isolate this check.
- Native walkthrough: an isolated application containing ten long messages was scrolled at the middle of message text. The outer scrollbar moved from 0 to 0.108835, then 0.435339, back to 0.217670, then 0.272087. Message accessibility identities remained mounted across those scrolls, with no blank message surfaces in the captured states. The mode menu showed text-only choices; Ask and Choose model had matching compact heights. This is bounded native interaction evidence, not a frame-time benchmark or proof for every trackpad/momentum pattern.
- In the same production-view fixture, clicking `README.md:3` closed the discussion browser and opened the specification's Source view at the selected third line. This caught and drove the explicit-root/origin-precedence regression fix; the fixture lives under `.build` inside a larger repository.

## Remaining limits

- The full `scripts/test-native-reader.sh` run fails in its existing inline-slot document-flow geometry assertion before reaching message checks. It is not reported as passing. The message-only probe runs independently; broader inline-layout acceptance remains open.
- Launch URLs are tested; an installed external editor's final caret position was not exercised. Protocol references: [VS Code URL handling](https://code.visualstudio.com/docs/configure/command-line#_opening-vs-code-with-urls) and [JetBrains source-location URLs](https://youtrack.jetbrains.com/articles/SUPPORT-A-2159/How-to-open-a-source-file-with-line-and-column-specified-from-an-URL).
- Citations identify current saved files, not verified historical evidence. Bare code filenames outside the current specification require a qualified path. Loaded web views consume resources while their transcript is open; very large accumulated histories have not been performance-benchmarked.
