# Reader: native macOS UI/UX reconstruction reference

Purpose: let the React/Tauri desktop app reproduce the macOS Reader closely. Everything is derived from source; nothing here was observed in a running app. The full-window reference showed the toolbar and window chrome. Document typography comes from CSS. Paths are relative to the repo root.

Abbreviations: DV = `macOS/PeerSpecApp/Features/Reader/DocumentViews.swift`, RDR = `.../Reader/RenderedDocumentView.swift`, RF = `.../Reader/ReaderFind.swift`, RAIL = `.../Reader/ReaderDiscussionRail.swift`, OVL = `.../Reader/ReaderDiscussionOverlay.swift`, RMAG = `.../Reader/ReaderMagnification.swift`, RFLOW = `.../Reader/ReaderInlineFlow.swift`, CSS = `renderer/reader.css`, JS = `renderer/renderer.js`, WB = `macOS/PeerSpecApp/Features/Projects/WorkbenchView.swift`, CMD = `macOS/PeerSpecApp/App/PeerSpecCommands.swift`, VM = `macOS/PeerSpecApp/App/WorkbenchViewModel.swift`.

Architecture: the Reader is a native SwiftUI/AppKit frame around a WKWebView that loads the shared renderer (`renderer/index.html`). The renderer draws Markdown HTML (supplied by Rust, sanitized by DOMPurify), Mermaid SVGs and the gutter markers. Native code owns the toolbar, outline, find bar, scroll overview, discussion cards, proposal buttons and diagram controls, and overlays them on the web view at measured positions (RFLOW:12-45, 299-328). A React port can render everything in one DOM, but the visual result should match the layered result described here.

---

## 1. Layout and surrounding chrome

### 1.1 Window structure

| Region | Spec | Source |
|---|---|---|
| Container | `NavigationSplitView`: sidebar (project tree) + detail | WB:14-20 |
| Sidebar width | min 250, ideal 310, max 440 | WB:16 |
| Detail | `WorkbenchDetail` switches between the discussion navigator (full overlay sliding from the trailing edge, 0.22 s ease-in-out, plain opacity under Reduce Motion), project overview, archived-spec notice, or `ReaderDetail` | DV:5-48 |
| Detail top inset | 1 px top padding so the split view does not slide under the titlebar | DV:41-43 |
| Reader pane | `HSplitView`: [document + overlays] then [outline list, optional] on the right | DV:289 |
| Document column | min width 360, fills the rest. When the rail is docked, 254 px trailing padding is reserved and layout priority is raised (no animation, so WebKit lays out once at the final width) | DV:392-397 |
| Outline column | native `List` in `.sidebar` style, min 340, ideal 420, max 600; each row max 2 lines, left indent `(level-1) * 10` pt, tooltip "Source byte N" | DV:406-428 |
| Outline visibility | Hidden by default (`isOutlineVisible = false`, VM:182); shown only when toggled and the document has outline entries. Not remembered per document | DV:406; VM:182 |
| Outline click | Selection is never retained (getter always nil). A click calls `requestOutline`: closes any open discussion UI, switches to Read mode, scrolls the heading to the viewport top (`scrollIntoView block:start`) | DV:407-414; VM:1311-1322; JS:1451-1461 |
| Banners above the split | failure banner, fresh-start archive banner | WB:8-10 |
| Above the document (top safe-area inset) | recovery blocker list (bar background); "This document has changed on disk." + **Reload** button, `callout` font, 8 pt padding, `.bar` material | DV:186-206 |
| Stale-source chip | Top-center: warning triangle + "The source changed after this location was resolved. Open the reference or refresh the discussion attachment again." 10 pt padding, `.regularMaterial`, radius 8, 16 pt outer padding | DV:207-217 |
| Unplaced-suggestion strip | Above the web view in the reader host: one 72 pt row per unplaced proposal (max 216 pt), `.bar` background, "Full review" button | RFLOW:85-98; `.../Reader/ReaderProposalFlow.swift:174-207` |

Read state, wide window, rail collapsed:

```
+------------------------------------------------------------------------------------------+
| Peer Spec | folder > spec > README.md  [sidebar]  ...  [discussions][bell][activity][open v]  |
|                                      [ Read | Source ] [ - 100% + ] [outline]   (>> overflow) |
+---------------+--------------------------------------------------+-----------------------+
| Projects tree | find bar 36 pt (only when open, pushes content)   | Outline 340-600       |
| 250-440       | +--------------------------------------------+ +--+| rows, 10 pt indent    |
|               | | [+] gutter at x=32..58                      | |ov|| per heading level    |
|               | | column max 980, padding-left 64            | |28|| (hidden by default)   |
|               | +--------------------------------------------+ +--+|                       |
+---------------+--------------------------------------------------+-----------------------+
```

### 1.2 Toolbar items (in order)

Source WB:45-99. The screenshot confirms order and look: title/breadcrumb leading, a sidebar-toggle glyph, a vertical separator, discussion bubble, bell, activity (shown with a rounded tinted background when active), Open split button with chevron, Read | Source segmented control, then the system overflow chevron `>>` when narrow (`.specs/SPEC-011-macos-interface-alignment/requirements.md:26`).

| # | Placement | Control | Label / tooltip | Notes |
|---|---|---|---|---|
| 1 | `.navigation` | `WorkbenchTitle` | tooltip and VoiceOver label "Peer Spec, <repo>, <spec>, <document>" | see 1.3 |
| 2 | `.automatic` | flexible spacer | | |
| 3 | `.primaryAction` | Button, `bubble.left.and.bubble.right`, label "Discussions" | help "Browse global and inline discussions" or "Hide discussions (Escape)"; a11y value Shown/Hidden; accent tint while shown | disabled with no spec (WB:54-63) |
| 4 | | `AgentNotificationBell` | | outside Reader scope |
| 5 | | `EditingActivityButton` | | outside Reader scope |
| 6 | | `ExternalFileOpenButton` | label "Open"; help "Open in <app>" or "Open in the default application / browser" | split button, see 1.4 |
| 7 | | Segmented `Picker` "Presentation": Read, Source | width 150; disabled without a snapshot or when the file is source-text only; mode remembered per document, in memory | WB:77-88; VM:269, 834-838 |
| 8 | | `ReaderZoomControls` | see section 5 | `.../Reader/ReaderZoomControls.swift:8-34` |
| 9 | | Button `list.bullet.indent`, label "Outline" | help "Show outline" / "Hide outline"; disabled when the outline is empty | WB:90-97 |
| 10 | contextual `.navigation` group | Button `text.bubble` "Discuss Selection" (or "Reattach Here") plus text button "Cancel Reattachment" | help "Discuss selected text or diagram" / "Reattach this discussion to the selection"; appears only with a text or diagram selection or a pending reattachment | DV:242-271 |

The Touch Bar mirrors the zoom group (`macOS/PeerSpecApp/App/PeerSpecApp.swift:37`).

### 1.3 Breadcrumb / title (toolbar leading)

WB:102-176. `HStack(spacing 7)`, font `.subheadline`:

| Part | Style |
|---|---|
| "Peer Spec" | `.headline`, fixed size (never truncates) |
| Divider | 14 pt tall, 2 pt horizontal padding; shown only when any level exists |
| Repository | SF `folder` (tertiary) + label (secondary, 1 line, middle truncation) |
| Separator | SF `chevron.right`, `.caption2` semibold, tertiary, hidden from accessibility |
| Specification | SF `doc` (tertiary) + title (secondary, middle truncation) |
| Document | SF `doc.text` (tertiary) + title, medium weight, primary colour, layout priority 1 (truncates last) |

The breadcrumb is not interactive; it only has a tooltip.

### 1.4 Open split button

`.../Reader/ExternalFileOpenButton.swift:35-77`. SwiftUI `Menu` with `primaryAction`. Main part opens the file in the stored preferred application (default app when none). The chevron opens: "Open in browser" (HTML) or "Open in default application"; "Use default application" (reader only); divider; installed editors with their real app icon (IntelliJ IDEA, VS Code, Cursor, Sublime Text, TextEdit, plus apps registered for the file type); "Other application…" (open panel titled "Choose an application", prompt "Choose"); divider; "Reveal in Finder" (SF `folder`). The label icon is the chosen app's 16x16 icon, or SF `arrow.up.forward.app` for default. In the reader, choosing a menu item only saves the preference; on the unsupported-file screen it launches once. Disabled while preferences load or save. Failures raise the alert "Unable to open file" (lines 97-98).

---

## 2. Document typography and spacing (rendered content)

Values from `renderer/reader.css` unless noted. Anything not listed falls back to WebKit's user-agent stylesheet (default margins, heading scale), which a browser-based port gets automatically.

### 2.1 Base

| Property | Value | Source |
|---|---|---|
| `color-scheme` | `light dark`; follows macOS appearance via `prefers-color-scheme` | CSS:2 |
| Body font | `font: -apple-system-body` (system UI font, SF Pro, body text style, 13 px on macOS) | CSS:3 |
| Line height | 1.55 | CSS:4 |
| Wrapping | `overflow-wrap: break-word` | CSS:5 |
| Text colour | `CanvasText` | CSS:15 |
| Background | `Canvas`; native sets the web view `drawsBackground=false` (window colour may show during load) | CSS:16; RDR:343 |
| Document column | `#document`: `width: min(100%, 980px)`, centered, `min-height: 100vh`, `padding: 28px clamp(24px, 5vw, 64px) 80px`, then `padding-left: 64px` override (fixed gutter for markers) | CSS:19-27 |
| Effective text width | about `min(980, viewport) - 64 - clamp(24, 5vw, 64)`, up to about 852 px | derived |
| Focused-discussion bottom space | While a thread is focused, `padding-bottom: 100vh` so the card can scroll into view; it shrinks only as the user scrolls out of it | JS:1268-1283 |

### 2.2 Elements

| Element | Rule |
|---|---|
| h1-h6 | `line-height 1.22`, `scroll-margin-top 24px`; UA sizes (h1 2em, h2 1.5em, h3 1.17em, h4 1em, h5 0.83em, h6 0.67em, bold) and UA margins |
| h1, h2 | `padding-bottom 0.25em`, `border-bottom 1px` `CanvasText` at 18% |
| p, lists | UA defaults (1em block margins, 40 px list indent) |
| a | `color: LinkText` (system link blue, adapts to dark), `text-decoration-thickness: from-font`; no hover rule. Document links and anchors are intercepted natively; external `http(s)` links do nothing and show "External links are unavailable in the local reader." |
| blockquote | `margin-inline 0`, `padding 0.25em 1em`, colour `CanvasText` at 72%, `border-inline-start 3px` `CanvasText` at 28% |
| table | `display:block`, `max-width 100%`, `margin-block 1em`, `overflow-x:auto`, collapsed borders. `th, td`: `padding 0.45em 0.7em`, 1 px border `CanvasText` 24%, `text-align:start`. `th` background `CanvasText` 7% over `Canvas`. No zebra, no sticky header |
| pre | `max-width 100%`, `padding 14px`, `overflow:auto`, 1 px border `CanvasText` 14%, radius 7, background `CanvasText` 6% over `Canvas`; font `ui-monospace, SFMono-Regular, Menlo, monospace` |
| inline code | `padding 0.12em 0.32em`, radius 4, background `CanvasText` 7%; same mono stack |
| img | `display:block`, `max-width:100%`, `height:auto`, `margin-block 1em`; source is a revision-bound asset URL (broken-image state if it changed on disk) |
| hr, strong, em, del, task lists | not styled; browser defaults |
| Selection colour | not customised (WebKit default: system accent, grey when unfocused). In a port use `::selection` with the system accent |
| Cursors | default; `text` on diagram text; `grab`/`grabbing` on a pannable diagram |

### 2.3 Code highlighting

Only fenced `swift` blocks are highlighted (`JS highlightSwift`, bundled `vendor/highlight.swift.bundle.js`). Dark uses the packaged highlight.js dark theme with base `#e8e8e8` (CSS:287-292). Light palette (CSS:105-123):

| Token | Light colour |
|---|---|
| base | `#24292f` |
| keyword, type, template-tag | `#a62632` |
| title, function, class | `#6f42a1` |
| attr, attribute, literal, meta, number, operator, variable, selectors | `#005cc5` |
| string, regexp | `#032f62` |
| built_in, symbol | `#9a4700` |
| comment, code, formula | `#57606a` |
| name, quote, selector-tag/pseudo | `#116329` |
| section | `#0550ae` |
| bullet | `#735c0f` |
| addition | `#116329` on `#dafbe1` |
| deletion | `#82071e` on `#ffebe9` |

Other languages render as plain monospace. No line numbers, copy button, language label or wrapping (horizontal scroll).

### 2.4 Notice blocks

`aside[role=note]`, `.diagram-error`, `.diagram-limit` (CSS:151-182): `margin-block 1em`, `padding 0.75em 1em`, radius 6, border = warning accent at 24% over Canvas, background `CanvasText` 3.5%. Accents: warning `#875e29` light / `#d9b06e` dark; error `#9e403d` light / `#e0918c` dark. Title row: 16 px filled-circle "!" icon + semibold title ("Diagram unavailable", "Diagram preview limited"); body `margin 0.4em 0 0.75em`. `prefers-contrast: more` switches borders to the full accent. The error notice has a 30x30 "Fix diagram with agent" button (aria-label), top-right 0.5em inset, radius 7, blurred translucent background, wrench icon 18 px stroke 1.7, revealed on hover or focus with a 120 ms opacity fade (none under Reduce Motion) (CSS:184-221; JS:193-231).

### 2.5 Light / dark

All colours are system keywords (`Canvas`, `CanvasText`, `LinkText`) plus `color-mix` tints, so the page flips with the OS. Mermaid is re-rendered when appearance changes (JS:233-262, 1463-1467). Light: `theme: base`, background `#ffffff`, primary `#e7f0ff`, text `#111827`, border `#2563eb`, lines `#111827`, font `-apple-system, BlinkMacSystemFont, sans-serif`. Dark: Mermaid `theme: dark` (JS:117-132).

---

## 3. Mermaid diagrams and diagram zoom

| Aspect | Behaviour | Source |
|---|---|---|
| Container | `.mermaid-diagram`: `max-width 100%`, `margin-block 1em`, `padding 12px`, 1 px border `CanvasText` 16%, radius 7, background `Canvas`; `role=img`, `aria-label="Mermaid diagram"` | CSS:224-233; JS:279-283 |
| Limits | first 20 diagrams rendered, others replaced by the "Diagram preview limited" notice; 100,000 characters max per diagram; `securityLevel: strict`, `htmlLabels: false`; `%%{init}%%` directives refused | `renderer/protocol.json:7-10`; JS:12, 117-132 |
| Viewport | `.diagram-viewport`: width 100%, height `clamp(96, natural height scaled to width, 480)` px, overflow hidden, text selectable only inside SVG text | `renderer/diagram-viewport.js:76`; CSS:240-246 |
| Initial scale | "Fit": scale 1 against a base size that fits width and height, never upscaling beyond natural size | diagram-viewport.js:82-86 |
| Zoom range | min 1 (fit), max 8 | `protocol.json:8,22` |
| Pan | only when scale > 1 (`grab` / `grabbing`); wheel pans when zoomed, ctrl/meta+wheel is left to zoom | diagram-viewport.js:121-130; CSS:247-248 |
| Pinch | A pinch beginning over a diagram zooms only that diagram, anchored at the gesture point; elsewhere it zooms the document | RMAG:107-175 |
| Native HUD | `NSVisualEffectView` (`.hudWindow` material, within-window), radius 5, 70x22 pt, 4 pt from the diagram's top-right; three 20x20 small inline image buttons: `minus` "Zoom out diagram", `arrow.counterclockwise` "Fit diagram", `plus` "Zoom in diagram"; step x1.2 centred; group labelled "Diagram zoom controls"; hidden when the visible diagram is smaller than 78x30 | RMAG:257-276, 323-371 |
| Command coalescing | rapid zoom clicks multiply; Fit drops queued zooms for that diagram | RMAG:190-221 |
| Selection | A plain click selects the diagram for discussion: 2 px `LinkText` outline, 2 px offset; focusable (`tabindex 0`), Enter/Space also select; drag or double-click selects text instead | CSS:250-254; JS:1143-1176 |
| Failure | Error notice "Mermaid could not render this diagram: <message>" with the agent-repair button | JS:300-320 |

---

## 4. Find

Command-F is focus-aware (RF:10-23; CMD:23-33; `docs/features/reader.md` "Find, selection scrolling and copy").

| Aspect | Spec |
|---|---|
| Routing | focused discussion transcript, else the visible document, else (project tree focus) catalog search. Ctrl-F always targets the visible discussion; Option-Cmd-F always opens catalog search |
| Read-mode bar (`ReaderFindBar`) | 36 pt tall strip at the top of the reader host, below the unplaced-proposals strip; it pushes the web view down (not an overlay). Horizontal stack, spacing 8, insets 4/12/4/12 (RF:55-60; RFLOW:38-45) |
| Contents, left to right | search field (placeholder "Find in document", stretches), status text (small system font; "No matches" or empty), three `.accessoryBarAction` image-only buttons: `chevron.up` "Previous match", `chevron.down` "Next match", `xmark` "Close find"; tooltips equal labels (RF:61-83) |
| Behaviour | WebKit `find`: case-insensitive, wraps, debounced 100 ms after typing, Return = next, Cmd-G next, Shift-Cmd-G previous, Escape closes and returns focus to the document (RF:93-124). No match counter, no whole-word or regex |
| Source mode | standard AppKit find bar with incremental search (DV:830-831) |
| Discussion transcript | separate find; match drawn with CSS custom highlight `::highlight(discussion-find)` background `#ffd65a`, text `#151515` (`renderer/discussion-find.js:34`) |

---

## 5. Zoom

| Aspect | Spec | Source |
|---|---|---|
| Model | page magnification of the web view (not font-size). One value for all documents in the window; default 1; held in the view model with no persistence in the Reader code | VM:179, 844-847 |
| Range | 0.5 to 4.0 | VM:846; RMAG:163 |
| Step | multiply/divide by 1.2 | CMD:49-54; ReaderZoomControls.swift |
| Shortcuts | Cmd-+, Cmd--, Cmd-0 (menu "Reader"); trackpad pinch | CMD:41-58 |
| Toolbar | `ControlGroup`, three icon-only buttons: `minus.magnifyingglass` (help "Zoom Out (⌘−)", disabled at 0.5), centre button showing `N%` in monospaced digits (help "Actual Size (⌘0)", a11y label "Actual Size", value "N%"), `plus.magnifyingglass` (help "Zoom In (⌘+)", disabled at 4). Whole group disabled when no document; id `reader-zoom` | ReaderZoomControls.swift:8-34 |
| Applies to | rendered document (web magnification), source view (13 pt monospaced x zoom), raster image viewer (image size x zoom) | DV:170, 370, 760-761 |
| Native chrome | discussion cards and overlay controls do not scale with document zoom (sized in points and repositioned from CSS-pixel measurements) | RFLOW:111, 295-297, 310 |

---

## 6. Inline discussion affordances

### 6.1 Gutter (drawn by the renderer)

Both buttons are absolutely positioned in the document's left padding. X = `padding-left - 32` = 32 px. Y = the block's top edge (`rect.top - rootRect.top`) (JS `positionDiscussionMarkers` 1001-1021; `positionDiscussionCreationControls`).

| Affordance | Spec |
|---|---|
| Start-discussion control ("+") | 26x26 button, radius 7, transparent; 16x16 SVG plus (`M3.5 8h9` and `M8 3.5v9`, stroke 1.8, round caps); `opacity:0` until the block is hovered or has focus inside; hovering the control keeps it visible; a 4 px travel corridor lets the pointer cross the gap; tooltip and aria-label "Start discussion on block"; `aria-describedby` hidden text "Source block: <first 160 chars>" (or "Mermaid diagram"); focus-visible 2 px `LinkText` outline. Exists only when creation is enabled for the generation. A click posts `startDiscussion` for the whole block (a diagram counts as one block) |
| Block granularity | table (whole), diagram or notice, `pre`, `li`, then `p/h1-h6/blockquote`. Table cells are not separate blocks (JS `discussionCreationBlock`) |
| Existing-thread marker | same 26x26 geometry; speech-bubble outline icon (16x16 path, stroke 1.8, round joins); colour `CanvasText` 72% over Canvas; hover: `LinkText` glyph on `LinkText` 12% fill. When several threads share a block, a count badge: top -4, right -5, min width 14, padding 2/3, radius 8, background `LinkText`, text `Canvas`, `600 10px system-ui`, tabular digits, 2 px `Canvas` ring. aria-label and title: "Expand inline discussion" / "Collapse inline discussion" / "Open N discussions on this passage" (JS:905-995; CSS:287-325) |
| Collision rule | when the start control would overlap an existing marker, it moves just below it (`marker.bottom + 4`) |
| Focused thread | marker: `LinkText` fill, `Canvas` glyph, `LinkText` border, 2 px halo (`LinkText` 25%), `aria-current=true`. Source block: 2 px outline `LinkText` 72%, offset 3, radius 4, background `LinkText` 9% (CSS:365-377) |
| Commenting on text | selecting text raises the toolbar "Discuss Selection" (1.2 #10). Edge drag auto-scroll: zone `min(48 px, viewport/4)`, speed `240 + 720*d^2` px/s, accelerating to 1.8x over 1.5 s (JS:1199-1260) |
| Selection geometry | reported as normalized viewport rectangles so a card can anchor to it (JS:1027-1056) |

### 6.2 Slots (inline native hosts, proposal diffs)

| Concept | Spec | Source |
|---|---|---|
| Inline slot | `<section class="peer-spec-inline-slot">` inserted after a source block (inside the `li` for list items); `display:flow-root`, width 100%, no margin or padding. "Native" slots get an explicit CSS height and `pointer-events:none`; the native view is positioned over them from reported rectangles. "Markup" slots hold sanitized display-only HTML (proposal diffs) | CSS:349-362; JS:590-668 |
| Limits | max 128 slots, height max 10,000, markup max 1,000,000 chars | `protocol.json:13-15` |
| Proposal diff | `.peer-spec-proposal-diff`: mono `0.9em/1.5`, 1 px border `CanvasText` 16%, radius 6, `margin-block 8px 0`, horizontal scroll. Rows: flex, `white-space:pre`. Line-number gutter: two columns of 3ch, right-aligned, 65% opacity, unselectable. Sign column 1.5em centred. Removed rows `#b42332` 15% tint, added rows `#176b35` 15% tint (dark `#ff8a8a` / `#79d99b`). Line-ending marker italic 65% | CSS:391-410 |
| Action bar per changed block (native) | caption "Suggestion" (secondary) + icon button `arrow.up.left.and.arrow.down.right` ("Review all changed files"); trailing: spinner while deciding, bordered "Reject" (`xmark`), bordered "Accept all", prominent "Accept" (`checkmark`); all `.small`, 8 pt vertical padding; below: resolution action, source notice, warning and failure notices. Disabled while a decision runs or a source operation blocks decisions | `ReaderProposalFlow.swift:128-172` |
| Out-of-date / unplaceable | "The displayed document is out of date. Reload it to place this suggestion inline."; other reasons name the cause beside **Full review** | `docs/features/reader.md` |

### 6.3 Thread card (floating, anchored to the block)

OVL:7-179.

| Aspect | Spec |
|---|---|
| Position | directly below the source block: `y = block.bottom + 8`, `x = block.left`. Clipped (hidden), not clamped, when leaving the viewport, so it stays attached |
| Width | initial `min(blockWidth, max(420, blockWidth*2/3))`, bounded by space to the right minus 8; user-resizable via a 12 px right-edge grip (2 pt round 20 pt line, left-right cursor, arrows move 20) |
| Height | measured from content; initial guess 150 |
| Surface | window background, radius 12 (continuous), 1 px `separatorColor` at 70%, shadow black 14%, radius 9, offset y -2 |
| Open animation | 0.12 s ease-out drop from y -8, plus 0.10 s opacity fade; none under Reduce Motion |
| On open | page scrolls once so the full card is visible, preferring the composer at the bottom when taller than the viewport, margin 8 (JS:1128-1146) |
| Wheel | wheel over the chrome does not leak to the document; the transcript scrolls itself |
| Fallback | `NSPopover`, 440 wide, 360-720 tall, behaviour `applicationDefined` (not dismissed by scroll or zoom), preferred edge toward the reader interior (DV:229-241; RDR:184-243) |

Card content `InlineDiscussionPopover` (DV:458-526): header row (small controls, 10/7 padding, 2.5% primary tint) with close button, optional caption (e.g. "Line 12" or "Lines 12–18"), spacer, Resolve/Reopen icon (`checkmark.circle` / `arrow.uturn.backward`, borderless), delete (`trash`, destructive), window menu; optional tab row; divider; the shared conversation editor (inline presentation, no per-message actions), 10 pt padding.

Block tabs (DV:529-747): one tab per thread on the same block. Label is the title (or "New discussion"), 1 line, max width 150, `.caption`, padding 9/5, radius 7; selected = accent 18% fill plus 70% accent stroke, else primary 5.5%; unread = 7 px accent dot; queue badge. Trailing small bordered "+" ("New discussion on this block"). Two saved layouts: "Scroll with arrows" (horizontal scroll; `chevron.left`/`chevron.right` 24 px buttons appear only on overflow, 0.18 s scroll) and "Wrap into rows" (flow layout, spacing 5, max 112 pt tall, vertical scroll). a11y label "<title>, discussion i of n[, Queued, position p][, Unread]".

---

## 7. Overview rail (scroll overview and thread list)

RAIL:58-259 and `.../Reader/ReaderScrollOverview.swift`. It replaces the web view's scrollbar (the renderer hides it: `html.reader-overview-scrolling { scrollbar-width:none }`, CSS:412-413).

### 7.1 The overview column

| Aspect | Spec |
|---|---|
| Container | 28 pt wide, pinned to the reader's trailing edge, 4 pt trailing inset, 12 pt top/bottom inset, `.regularMaterial`, radius 8, 1 px stroke primary 8%, 5 pt vertical padding, topmost layer (RAIL:126-130, 170-171) |
| Toggle | 28x28 borderless button: `text.bubble` when collapsed, `sidebar.right` when expanded; tooltip "Show inline chats (N)" / "Collapse inline chats"; a11y "Show inline chats, N discussions"; id `toggle-inline-chat-rail`; disabled while preferences load or save. Collapsing also closes any open thread |
| Track | small, legacy-style vertical scroller 14 pt wide, right-aligned: knob = visible fraction of document; page click = 0.9 viewport; line = 0.09; wheel over the track scrolls the document (ReaderScrollOverview.swift:110-178). Hidden until the document is measured and when it fits entirely. a11y "Document scroll position" |
| Marks | for each unresolved, verified inline thread: a capsule 8 pt wide (hit area 14 x max(16, height)) spanning its proportional extent (min 4 pt). Marks within 2 pt merge into one capsule listing all threads in its tooltip; width never encodes count. Colour accent for the open thread, secondary otherwise. Tooltip ends "Click to open. Double-click or Shift-click to show in document." (RAIL:390-441) |
| Footer | unresolved count, `.caption2` secondary |
| Interaction | single click opens the floating thread without moving the document; double-click or Shift-click also scrolls to the passage; clicking the open thread again closes it (draft preserved) |

### 7.2 Thread list

| Aspect | Spec |
|---|---|
| Frame | width 220, left of the overview with 34 pt trailing padding. Floating: top padding 12, radius 12, `.regularMaterial`, 1 px primary 12% stroke, shadow black 10%, radius 8, y 3. Docked: full-height 254 pt column with a leading divider, square corners, no shadow, window-background fill |
| Visibility | a floating list hides at window width below 800 while a thread is open; a docked list always stays (RAIL:81) |
| Header (12 pt padding) | menu `Picker` "Filter inline chats": All / Unresolved / Resolved (small, 100 wide, default All, remembered per window); count (caption, secondary); pin button (`pin` / `pin.fill`, secondary / accent; tooltip "Dock inline chats" / "Float inline chats"; a11y value Docked/Floating) |
| Rows | `LazyVStack` spacing 4, padding 6. Title (max 2 lines, "Untitled discussion" fallback) over caption "Line 12 · Open" or "Lines 12–18 · Resolved"; trailing queue badge, 16 pt spinner while the agent runs ("Codex is working"), 6 px accent dot when unread. Row padding 8, radius 7, selected = accent 14% fill |
| Empty | "No inline chats in this document" or "No unresolved inline chats" (callout, secondary) |
| Pagination | small "More discussions" button when more exist |
| Transition | 0.18 s ease-in-out slide + fade from the trailing edge; docking animates 0.18 s |

### 7.3 Floating conversation card (rail)

`ReaderRailConversation` (RAIL:330-387). Width = stored size or 440 (bounded by available space), placed left of the list (`trailing padding listWidth + 42`), top 12. Height `min(600, content)` unless the user resized. Radius 12, window background, `separatorColor` stroke, shadow black 16%, radius 12, y 4. A linear indeterminate progress bar appears on top while an agent run is active ("Agent response in progress"). Three resize grips (`.../Reader/ReaderRailResizeGrip.swift`): left edge (10 wide, 20 pt vertical line), bottom edge (10 tall), bottom-left corner (16x16, two diagonal strokes); minimum 420x320 (or the available size if smaller); arrow keys move 20; each is an `AXSplitter` labelled "Discussion width / height / size", tooltip "Drag to resize discussion". Slide-in from the trailing edge. Escape closes the open thread first, then collapses the list (RAIL:143-146).

---

## 8. Empty, loading, error and special states

| State | UI | Source |
|---|---|---|
| Loading files | centered `ProgressView("Loading files…")` | DV:137-138 |
| Loading document | `ProgressView("Loading document…")` | DV:145-146 |
| No supported documents | icon `doc`, "No Supported Documents", "<spec title> has no supported files." | DV:139-144 |
| Nothing selected | icon `doc.text.magnifyingglass`, "Choose a Document", "Select a supported file to read its saved content." | DV:178-183 |
| Document failed | icon `exclamationmark.triangle`, "Document unavailable", path (headline, selectable), inline error notice, prominent "Open in browser" or "Open in native app" | DV:147-159 |
| Unsupported file | icon `doc`, title = file name, "Peer Spec can’t preview this file.", prominent Open button | DV:160-168 |
| Archived spec | icon `archivebox`, "Archived Specification", explanation + selectable path; buttons "View Discussions" (prominent), "Locate…", "Review Specification Locations…" | DV:92-117 |
| Project selected | inset list: Project (Folder, Specifications count); Specification Locations (folder rows with `folder`, `pause.circle` "Automatic discovery is off", "Configure Locations…" / "Edit Locations…" small bordered); recovery blockers; "Needs attention" warnings | DV:51-89 |
| Changed on disk | banner with **Reload** (see 1.1). The check compares only the saved file revision | DV:194-204; `docs/features/reader.md` |
| Image changed on disk | image shows as unavailable (asset URL bound to the render revision) plus the Reload banner | `docs/features/reader.md` |
| Raster document | scroll view (both axes) on text background, 16 pt padding, high-quality interpolation, scaled by zoom. Undecodable: icon `photo.badge.exclamationmark`, "Image Unavailable" | DV:750-773 |
| Renderer missing | icon `doc.richtext`, "Renderer Unavailable", points to the Source tab | RDR:87-93 |
| Renderer failure | top chip (10 pt padding, `.regularMaterial`, radius 8) with warning triangle + message, id `renderer-error`. Messages include "The document could not be rendered: …", "The outline location is unavailable: …", "External links are unavailable in the local reader.", "The local reader does not open new web windows." | RDR:78-85, 928-967, 1316-1330 |
| Rendering in progress | the previous document stays visible until all bounded Mermaid work completes (no spinner) | JS:392-394 |
| Link outside inventory | alert "Linked document unavailable: The linked path is not in this specification’s approved document inventory: <path>" | VM:1324-1333 |
| Stale outline target | alert "Outline location unavailable" | VM:1311-1317 |

---

## 9. Citations, links and reference opening

| Item | Behaviour | Source |
|---|---|---|
| Document link | Rust emits reference attributes; the renderer maps them to `peerspec-document:///<path>#<fragment>`; native intercepts, checks the path against the specification's document inventory, selects that document, then scrolls to the fragment heading | `renderer/hosts/webkit.js:46-51`; RDR:947-955; VM:1324-1341 |
| Heading anchors | grammar from `protocol.json` `references.anchor` (offset anchor or slug anchor); Rust validates before scrolling; `scrollIntoView({block:"start"})` with heading `scroll-margin-top: 24px` | JS:30-40, 1451-1461 |
| Citation link (path + line) | `peerspec-document:///citation/<path>#L<line>` | webkit.js:52 |
| Message reference | Resolved in core. For a spec file: select the document, reload if its revision differs, switch to Source mode, select the exact byte range, scroll to it, focus the text view and flash the native find indicator, close the discussions overlay. For an external path: open in the preferred editor at that line | VM:1347-1370; DV:883-897 |
| Images | `peerspec-asset://<spec id>/<path>?revision=<sha-256>` served by core | webkit.js:46; `.../Reader/ReaderAssetRequest.swift` |
| External http(s) | blocked by navigation policy with the chip above | RDR:957-959 |
| CSP | `default-src 'none'`; scripts and styles only from the bundle; images only `peerspec-asset:` | `renderer/index.html:6` |

---

## 10. Reading position

| Aspect | Spec | Source |
|---|---|---|
| Granularity | per document and per mode (Read vs Source), keyed by (spec id, relative path, mode), kept in memory for the window lifetime; not persisted across launches in this code | VM:269-270, 849-855 |
| Capture | web scroll offset reported continuously; captured again at teardown | RDR:409-412; DV:305-310 |
| First render | `peerSpecRender(markup, generation, markers, preservePosition, savedPosition)` restores the saved (x, y) | RDR:1061-1070 |
| Refresh of the same document (after reload or external edit) | content-aware: finds a visible unchanged block (by sanitized-HTML key, unique in the document) and re-aligns it to the same viewport offset; falls back to a preceding block, then raw (x, y); skipped if the markup is identical | JS:344-373, 395-396 |
| Mode switch | each mode keeps its own position | VM:849-855 |
| Navigation | reader re-created per document (`.id(key)`); drafts and positions survive; opening a thread does not move the document, only an explicit reveal does | DV:430; `docs/features/reader.md` |

---

## 11. Source mode

`SourceDocumentView` (DV:776-1172): read-only `NSTextView` (TextKit 1), monospaced system font at `NSFont.systemFontSize x zoom` (13 pt at 100%), `textColor` on `textBackgroundColor`, 14x14 inset, no wrapping with a horizontal scroller (the vertical scroller is replaced by the overview when present), selection preserved, smart quotes and dashes off, incremental native find bar, pinch scales the font. Discussions attach to byte ranges: a selection plus the toolbar "Discuss Selection" starts one; the thread shows as a popover anchored to the selected range (440 wide, 360-720 tall); overview marks are measured from text layout. No gutter markers and no line numbers in Source mode.

---

## 12. Keyboard shortcuts (Reader-relevant)

CMD:7-72 unless noted.

| Shortcut | Action |
|---|---|
| Cmd-F | Find (document, discussion or project search by focus) |
| Ctrl-F | Find in discussion |
| Cmd-G / Shift-Cmd-G | Find next / previous |
| Option-Cmd-F | Search projects and specifications |
| Escape | Close find bar; close focused thread; collapse the overview list; hide the discussions overlay |
| Cmd-1 / Cmd-2 | Read / Source |
| Cmd-+ / Cmd-- / Cmd-0 | Zoom in / out / actual size |
| Option-Cmd-L | Toggle outline |
| Cmd-R | Refresh project (reloads the open document) |
| Cmd-O / Shift-Cmd-O | Open specification / open folder |
| Arrow keys on a focused resize grip | Resize discussion by 20 pt |
| Enter / Space on a focused diagram | Select diagram for discussion |
| Tab | gutter buttons are real `<button>`s; focus reveals the "+" |

---

## 13. Accessibility

| Area | Spec |
|---|---|
| Landmarks | `<main id="document" aria-live="polite">` (`renderer/index.html:14`) |
| Toolbar | every icon button has a label and `.help` tooltip; segmented picker id `reader-mode`; outline list labelled "Document Outline"; zoom group `reader-zoom`, value read as a percentage |
| Gutter | start control has `aria-label`, `aria-describedby` hidden text of the block, visible focus ring; marker has `aria-label`, `aria-current` when focused; count badge `aria-hidden` |
| Overview | scroller label "Document scroll position"; marks labelled "Lines X–Y, N inline discussion(s)" with custom action "Show in document"; rows are buttons with a composed description; toggle labelled with the count |
| Tabs | position, count, unread and queued state in the label; selected trait |
| Resize grips | `AXSplitter` role, labelled, increment/decrement actions (+/-20) |
| Diagram | `role=img` container; HUD group and buttons labelled |
| Motion | Reduce Motion disables the card drop and fade, rail slide (falls back to opacity), tab scroll animation, repair-button fade, discussions overlay slide |
| Contrast | `prefers-contrast: more` strengthens notice borders |
| Announcements | failure notices announced once per occurrence (SPEC-011 requirements) |

---

## 14. Animations (summary)

| Element | Timing |
|---|---|
| Discussions overlay in/out | 0.22 s ease-in-out, from the trailing edge (opacity only under Reduce Motion) |
| Rail list and card show, dock/float | 0.18 s ease-in-out (card select 0.18 s ease-out), slide + fade |
| Floating card appear | 0.12 s ease-out translateY -8 to 0, 0.10 s opacity 0 to 1 |
| Tab arrow scroll | 0.18 s ease-in-out |
| Repair-diagram button | 120 ms opacity ease-in-out |
| Document zoom | immediate native magnification (pinch is live) |
| Scroll from overview | immediate, no smooth scrolling |
| Outline and reveal scroll | `scrollIntoView` default (instant) |
| Selection auto-scroll | per frame, accelerating |

---

## 15. Icon inventory

SF Symbol to nearest equivalents. Phosphor (MIT) at `regular` (use `light` for a thinner look); Lucide (ISC) current names. SF Symbols render around 1.3-1.5 px strokes at 13-16 pt, so use Lucide `strokeWidth` about 1.5.

| SF Symbol | Where / meaning | Phosphor | Lucide |
|---|---|---|---|
| `folder` | breadcrumb repo; locations; Reveal in Finder | `folder` | `folder` |
| `doc` | breadcrumb spec; unsupported file; no documents | `file` | `file` |
| `doc.text` | breadcrumb document | `file-text` | `file-text` |
| `doc.text.magnifyingglass` | Choose a Document empty state | `file-magnifying-glass` | `file-search` |
| `chevron.right` | breadcrumb separator | `caret-right` | `chevron-right` |
| `bubble.left.and.bubble.right` | toolbar Discussions | `chats` | `messages-square` |
| `text.bubble` | Discuss Selection; collapsed rail toggle | `chat-text` | `message-square-text` |
| `sidebar.right` | expanded rail toggle | `sidebar-simple` (mirrored) | `panel-right` |
| `list.bullet.indent` | toolbar Outline | `list-bullets` | `list-tree` |
| `minus.magnifyingglass` | Zoom out | `magnifying-glass-minus` | `zoom-out` |
| `plus.magnifyingglass` | Zoom in | `magnifying-glass-plus` | `zoom-in` |
| `arrow.up.forward.app` | Open in default app | `arrow-square-out` | `external-link` |
| `chevron.up` / `chevron.down` | Find previous / next | `caret-up` / `caret-down` | `chevron-up` / `chevron-down` |
| `xmark` | Close find; Reject | `x` | `x` |
| `chevron.left` / `chevron.right` | Scroll tabs | `caret-left` / `caret-right` | `chevron-left` / `chevron-right` |
| `plus` | New thread on block; diagram zoom in | `plus` | `plus` |
| `minus` | Diagram zoom out | `minus` | `minus` |
| `arrow.counterclockwise` | Fit diagram | `arrow-counter-clockwise` | `rotate-ccw` (or `scan`) |
| `pin` / `pin.fill` | Dock rail off / on | `push-pin` (regular / fill) | `pin` (fill via CSS) |
| `checkmark.circle` | Resolve discussion | `check-circle` | `circle-check` |
| `arrow.uturn.backward` | Reopen discussion | `arrow-u-up-left` | `undo-2` |
| `checkmark` | Accept block | `check` | `check` |
| `trash` | Delete discussion | `trash` | `trash-2` |
| `arrow.up.left.and.arrow.down.right` | Full review | `arrows-out` | `maximize-2` |
| `exclamationmark.triangle` (+ `.fill`) | Document unavailable; renderer error; stale source | `warning` | `triangle-alert` |
| `archivebox` | Archived specification | `archive` | `archive` |
| `pause.circle` | Automatic discovery off | `pause-circle` | `circle-pause` |
| `doc.richtext` | Renderer unavailable | `article` | `file-type` |
| `photo.badge.exclamationmark` | Image unavailable | `image-broken` | `image-off` |
| renderer SVG: rounded speech bubble (16 px) | gutter marker | `chat-centered` | `message-square` |
| renderer SVG: plus (16 px) | gutter start control | `plus` | `plus` |
| renderer SVG: wrench (24 px viewBox) | Fix diagram with agent | `wrench` | `wrench` |
| renderer SVG: filled circle with "!" | diagram notice title | `warning-circle` (fill) | `circle-alert` |
| `bell` (toolbar, outside Reader) | notifications | `bell` | `bell` |

---

## 16. Reconstruction checklist for React/Tauri

1. Keep three layers: the scrolling document, absolutely positioned gutter buttons at `left = 32px` aligned to block tops, and an overlay layer for discussion cards, the overview column and the diagram HUD.
2. Reproduce the 980 px column with 64 px left padding, the 13 px system font at 1.55 line height and the browser heading scale first; most of the native feel is low-contrast `color-mix` tints against canvas.
3. Reuse `renderer/` as is where possible. Only `renderer/hosts/webkit.js` is macOS-specific; a Tauri host must provide `window.peerSpecHost.post/assetURL/documentURL/citationURL` and `window.peerSpecProtocol` (see the header comment of `webkit.js`).
4. Implement zoom as page-level scaling (0.5 to 4, step 1.2) while keeping overlays unscaled.
5. The overview replaces the scrollbar: a custom 28 px column with thumb, tinted marks and an unresolved count; hide the document's native scrollbar.

---

## 17. UX improvement opportunities (suggestions only, not current behaviour)

None of these exist in the macOS app today.

| # | Observation in the native app | Suggestion |
|---|---|---|
| 1 | Find shows only "No matches"; no count or highlight-all | Show "3 of 12" and highlight all matches (CSS Highlight API) |
| 2 | Breadcrumb is not clickable | Make repo and spec segments navigable; add copy-path |
| 3 | Outline has no current-section marker and does not follow scrolling | Scroll-spy the active heading; collapse by level; filter box for long outlines |
| 4 | Outline minimum width is 340 pt, wide for a heading list | Default 220-300 px with a resizable divider |
| 5 | Reading position and zoom are in-memory only | Persist per document across launches (keyed by revision) |
| 6 | Zoom is global; the percentage button only resets | Optional per-document zoom, Ctrl/Cmd-wheel zoom, slider popover |
| 7 | The gutter "+" is invisible until hover: low discoverability, absent on touch | One-time hint, faint dot on focus, long-press on touch |
| 8 | Commented passages have no persistent highlight besides the marker | Optional subtle left rule or underline on commented blocks; dim resolved ones |
| 9 | Merged overview marks hide the thread count | Count badge on merged marks and hover preview of the title |
| 10 | External links are blocked with an error chip | Open in the default browser after confirmation, or show the URL in a tooltip |
| 11 | Code blocks lack language label and copy button; only Swift is highlighted | Add copy button, language tag, broader highlighting (new dependency needs approval per AGENTS.md) |
| 12 | Tables have no sticky header or row hover | Sticky header for long tables, optional hover row |
| 13 | Diagram HUD is tiny (20 pt buttons in a 70x22 pt bar) | Larger hit targets (28-32 px), keyboard +/-/0 when a diagram is focused, expand-to-fullscreen |
| 14 | Starting a discussion is mouse-centric | Keyboard command to comment on the selection or focused block |
| 15 | Loading shows only a bare progress view, and Mermaid re-render has no indicator | Skeleton lines while loading, subtle top progress bar during diagram rendering |
| 16 | The find bar pushes the document down (layout shift) | Float it top-right over the content, preserving reading position |
| 17 | Materials and soft shadows are macOS-specific | On Windows and Linux use solid surface tokens with a 1 px border and lighter shadows |
| 18 | Read/Source is a text-only segmented control | Icon + text segments; show the mode in the title bar when narrow |
| 19 | Light code palette is hand-tuned while dark is the packaged default | Define both as tokens, test AA contrast, support high-contrast |
| 20 | Fixed 64 px left gutter at every width wastes space on narrow readers | Collapse the gutter to an overlay marker below about 600 px |
