# Text selection and copy — 2026-10-02

Diagram activation no longer clears text selections. Failed Mermaid errors and source can be copied independently of discussion anchoring. SVG labels admit text selection at fitted and enlarged scales while background dragging retains panning. Native workbench content, settings, shared conversation editors, separately hosted transcript rows, proposal reviews and help explanations enable text selection. Help no longer closes just because the pointer leaves its info button.

## Validation

- Full offline Apple Silicon app build passed, including Rust formatting, generated bindings, Swift release compilation and ad-hoc signing verification. The installed Cargo executable was supplied explicitly because Cargo was absent from the shell PATH.
- `scripts/test-native-reader.sh` passed. The new real-WebKit regression covers paragraphs, list items, table cells, code, malformed and unsupported Mermaid error/source selections, repeated clicks, whole-diagram anchors, nested repair-key routing, fitted/enlarged SVG labels, formatted messages and native Copy into the pasteboard. It restores the previous pasteboard contents. Existing discussion placement/creation, refresh, appearance, edge scrolling and message rendering checks passed.
- `scripts/test-diagram-zoom.sh` passed, covering zoom geometry, background panning, interrupted drags, appearance and generation changes.
- `scripts/test-native-transcript.sh` passed without `--ask`: mounted renderer retention, scroll restoration, explicit navigation, toolbar alignment, catalog/find behavior, discussion resizing, Escape/draft preservation and first human-message submission.
- `git diff --check` passed.

## Actual rebuilt app walkthrough

A separately identified copy of the final build used disposable state and a specification under `.build/text-selection-ui`. The normal workbench window and toolbar displayed paragraphs, lists, a table, code, a failed Mermaid source block and a successful diagram. Selecting failed-diagram source retained the highlighted text; Edit → Copy followed by native-field Paste reproduced the selected `A-->` line. Native Settings explanatory text accepted a visible selection. No source repair or model turn was started.

The help explanation appeared in the actual Settings accessibility tree and remained present after moving to its text, then dismissed with Escape. The app screenshot captures the parent window without the popover panel. Copying selected help text was not verified by this walkthrough. Real pointer selection of SVG labels and detached proposal-review selection were not separately exercised; SVG selection/pan routing and the shared native transcript behavior were covered by their automated checks.

The change adds no dependencies and changes no source, persistence, provider, security or FFI contracts. Unrelated working-tree changes were retained.
