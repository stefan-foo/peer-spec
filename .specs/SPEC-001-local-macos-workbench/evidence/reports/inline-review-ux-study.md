# In-document review and native Mac controls

Date: 2026-09-14. Research and interaction study; production in-document integration is not complete.

## Corrected product intent

The user rejected the source-attached popover, including the later repositioning refinements. “Inline” means in the document's scroll flow. A left-gutter discussion icon expands/collapses the thread below its verified passage/block. Suggested removals and additions appear at the changed document passage, with small nearby Accept, Reject and Refine actions. Collapsing a discussion does not hide pending source changes. No floating dialog is required for this workflow.

The existing buttons/pickers use SwiftUI/AppKit, but the dense nested cards, fixed small dimensions, multiple embedded scroll areas and competing toolbars make the result feel unlike a normal Mac document UI. Native API use alone does not establish good native interaction or appearance.

## References and applicable patterns

- [GitLab: Suggest changes](https://docs.gitlab.com/user/project/merge_requests/reviews/suggestions/) puts comment entry on the line gutter, supports selected source ranges, and places apply actions with the suggested content. Use its source-adjacent review structure. Peer Spec retains its own explicit proposal rejection and separate resolution semantics; GitLab's automatic resolution/commit behavior is not copied.
- [GitLab: Comments and threads](https://docs.gitlab.com/user/discussions/) retains collapsed resolved threads and supports reopening/replies. Use progressive disclosure and a compact attributed thread below the source.
- [VS Code: Merge conflicts](https://code.visualstudio.com/docs/sourcecontrol/merge-conflicts) places CodeLens acceptance/comparison actions above each changed section. Use compact local actions with visible before/after context. This does not mean a proposal is a Git merge conflict, or that Peer Spec should expose Git conflict jargon.
- [Apple: Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons) describes standard Mac push/image buttons, familiar symbols, coherent control sizing and spacing. Use native buttons/menus and semantic appearance; avoid manually painted button backgrounds, per-button heights and decorative icon-plus-text duplication. Apple describes the component's built-in interaction, accessibility and appearance states in its [structured documentation](https://developer.apple.com/tutorials/data/design/human-interface-guidelines/buttons.json).
- [Apple: Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers) describes a transient supplemental presentation. It does not supply the document-flow review behavior requested here.

These references support familiar interaction patterns, not a claim that copying any one product proves usability.

## Proposed composition

1. One document scroll surface. Preserve normal headings, paragraphs and diagrams; remove the fixed floating review panel from the primary inline route.
2. Left gutter: a small native discussion symbol identifies an existing thread and toggles its expansion. Its accessible label names expand/collapse. Adding a thread remains available from a source selection.
3. Changed passage: unified removals/additions, tied to exact before-source spans. Keep an unambiguous sign plus semantic red/green shading. Expose exact source for formatting-only or structural Markdown changes instead of pretending a rendered preview captures every byte.
4. Local action row: small native Accept, Reject and Refine controls immediately above the change. Accept targets the displayed immutable group/base. If the change belongs to a multi-file or multi-hunk group, show that scope and let the user inspect every linked change. Do not imply independent single-line acceptance while the core currently applies one coherent group.
5. Discussion: expands below its source, pushing later document content down. Compact author/reply rows and one native reply field; Resolve/Reopen remains a small visible native button; source metadata and history use a standard menu/disclosure only when needed. The gutter icon alone controls collapse, with no duplicate collapse action or menu of repeated controls. No repeated source quote, surrounding dialog title, nested suggestion card or draft-saving status.
6. Comment first: the composer only posts human comments. Ask agent and Request edit are separate actions on the posted discussion. Ask requests an answer; Request edit requests a checked proposal. Both leave commenting and navigation available. Refine expands/focuses the comment field and retains the exact selected proposal identity; posting guidance does not launch an agent. A subsequent Request edit captures that predecessor. Normal typing saves quietly. Accepted source and discussion resolution remain separate.
7. Pending source changes remain visible when the thread is collapsed. Applying/rejecting changes returns that region to ordinary document content with a small retained outcome; the thread stays accessible in the gutter.

## Native interaction study

`evidence/prototypes/InlineReviewStudy.swift` is an isolated SwiftUI app built with `scripts/build-inline-review-study.sh`. It uses actual system buttons, SF Symbols, a native multiline field and one continuous ScrollView. It demonstrates gutter expansion, diff visibility independently of the thread, small decision actions, post-first comments and separate sample Answer/Edit requests. The sample request retains its original posted-comment count while further comments remain possible; Stop ends only that local sample request. It uses sample content and does not open project files, apply real proposals, persist drafts or invoke Codex. It is not a replacement build or evidence of the production Rust/WebKit integration.

Validation: the standalone Swift 6 build and ad-hoc signature verification passed. Actual native controls confirmed that collapsing the gutter thread leaves the pending diff visible; Refine expands the thread and focuses its reply field; the initial discussion menu used the standard Mac presentation. The subsequent user refinement removes that redundant menu entirely and exposes a small labeled Resolve/Reopen button. The updated post-first layout was visually inspected. Posting a third sample comment did not create a request; Request edit then captured three posted comments. A fourth comment was posted while the sample request stayed pending with its original count. The composer remained enabled and no save-status label appeared. These checks validate the study only.

## Posted-discussion action contract

Freeze the displayed conversation revision, triggering posted human comment, action intent, selected refinement proposal and run UUID synchronously when the user clicks an action. Do not refresh the revision after configuration awaits or during an uncertain retry. Rust validates and captures these values. Later comments remain newer work; retries must match the original action identity. Answer-only runs reject proposal output; Request edit may publish a checked proposal or explicitly finish with no suggestions. The UI associates the outcome with the specific run, rather than treating an earlier latest proposal as this request's result.

The additive API preserves historical Ask captures and wrappers, which could return optional proposals. Explicit actions use fresh provider threads with captured discussion context; previous provider-private history cannot silently supplement the selected input. Native posting state is separate from action admission/progress. Capture currently copies source while holding the shared core lock, so responsiveness during preparation remains a known implementation gap; asynchronous FFI alone does not resolve it. A later durable lightweight admission and off-lock source capture change needs explicit interruption/recovery validation.

## Production implementation boundary

The existing WKWebView retains Markdown/Mermaid rendering, sanitization, assets and source maps. Introduce inert document-flow slots at verified block boundaries and a clipped sibling layer of native hosted views for composers and decision controls. Native fitting heights reserve actual space in the renderer; renderer viewport geometry positions the native views. Geometry remains presentation only and cannot supply anchor or source authority.

A native overlay without reserved slots would overlap later paragraphs. Replacing the renderer with a native list of independently rendered Markdown blocks would duplicate parsing/source-map/asset/diagram behavior and is not recommended.

Required work:

- `RenderedDocumentView.swift`: replace the inline popover route with a composite native reader/overlay host and explicit slot lifecycle.
- `renderer.js` / `reader.css`: source-block grouping, gutter/slot presentation and bounded geometry/height exchange. A pending diff is separate from an expanded discussion slot.
- `DocumentViews.swift` / `ReaderDiscussions.swift`: expand/collapse state, verified block association, reading/focus retention, generation changes.
- `ConversationViews.swift` / review views: embedded presentation without dialog chrome; preserve shared draft/run/review owners.
- Proposal decorations: map exact before-source hunks to the current verified document revision; do not position edits solely at the original discussion anchor when they modify another passage. Cross-file groups stay visibly grouped.

Dynamic native heights, feedback-loop prevention, CSS zoom versus native points, multiple threads on one block, offscreen lifetime/focus and stale revision removal require native regression checks. JSON/YAML and raw-source views need a corresponding native text-flow solution; silently switching them to an unavailable rendered mode is not acceptable. The interaction study does not prove those properties.

## Direct discussion actions — 2026-09-14 follow-up

Removed the study's duplicate collapse/resolve overflow menu. The gutter icon is its sole disclosure control; Resolve/Reopen is a small labeled native button in the study and in the application's shared standard/inline discussion headers. Existing proposal Accept/Reject/Refine controls already remain directly accessible; historical versions stay secondary. Native Accessibility interaction verified Resolve changes to Reopen, gutter collapse leaves pending source changes visible, and reopening restores the discussion state. The study and signed application build passed (`.build/direct-discussion-study-build.log`, `.build/direct-discussion-controls-build.log`). Production state/persistence behavior was not changed; no new core tests were needed for this presentation-only adjustment.
