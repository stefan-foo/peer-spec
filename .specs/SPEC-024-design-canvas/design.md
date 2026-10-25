# SPEC-024 design

Status: **Draft for review (2026-10-22), revised after the independent review, revised 2026-10-24 (round 2: the
selection dialog, places, direct edits, results in place, variations, the canvas, Play, arranging and the design
system), again on 2026-10-24/25 (direct edits apply at once as own changes; a limited, clearable local history
on the host), and on 2026-10-25 after the product review (D58–D66: lean scope, deferred standalone export, guests
without direct edits, the Keep/Discard/Try again bar, first use and design surface fit; cut or deferred parts below
are marked in place).** [Requirements](requirements.md)
decide behaviour; this file records where the work lives, the contracts it
changes and the shapes proposed. Facts and sources: [evidence/research.md](evidence/research.md). Decisions with
alternatives: [adrs/](adrs/).

## 1. Visual reference

[design/app-canvas-proposal.html](design/app-canvas-proposal.html) is the current reference for the design bar, the
selection dialog (the comment box with the tool strip at its side), starters, the tray, result bars, variations, the
properties panel, the Version history panel, Tweaks, the canvas with sections, screens, steps and labels, the open-screen focus mode, Play, the
canvas review bar and the Components section. [design/proposal.html](design/proposal.html) stays as the frozen first
reference for density, full screen and the rendered change card; ignore its Use/Move/Draw tools, Comment/Ask/Edit
modes, request bar and the missing split button. Where the round-2 mock differs from D58–D66 (Match, Sketch, Hand,
Overlay, resize handles, the result bar's Undo, Versions in the design bar, the canvas review bar), the decisions win. Controls reuse `desktop/src/components` (`Button`, `MenuButton`,
`SegmentedControl`, `Tooltip`, `Switch`, popovers) and the split-action pattern of `AgentRequestCard.tsx:41-77`; icons
come from the vendored Phosphor set and are recorded in `desktop/DESIGN.md`. Sentence case; arrow cursor on buttons;
disabled control plus tooltip, no hint text.

## 2. Ownership and contracts

| Area | Owner | Location | Change |
|---|---|---|---|
| Document kinds | core | `domain.rs`, `files.rs` | `DocumentKind::Design` for `.html`/`.htm`, `DocumentKind::Canvas` for `.canvas`; `DocumentKind::is_text()` replaces the repeated byte-level `Markdown \| SourceText` gates (§3). |
| Source map | core | new `design/source_map.rs` | HTML tokenizer with byte offsets, element ranges, served copy, custom properties, changed elements, variation markup, component instances (§5, ADR-001). |
| Views and file serving | core | new `design/views.rs` | View registry, file resolution, policy string, trust and guest rules, blocked accounting, chosen variation (§4). |
| Design message protocol | core | new `design_protocol.rs` → generated `renderer/design/protocol.json` | Closed frame↔host message list, limits, `check_design_message` (§6). |
| Element anchors | core | `anchors.rs`, new `anchors/element.rs` | `AnchorKind::Element`, landmarks, scope (element, whole design, region), relocation fallback (§7). |
| Design drafts and requests | core | new `design/requests.rs`, `conversations.rs`, `agent/submission.rs`, `agent/composer`, `storage.rs`, `storage_maintenance.rs` | Durable design drafts with places, `submit_design_request` from the selection dialog's inline draft, posted requests; pictures are message attachments with a `design_pictures` side table (§8, ADR-003, D53). |
| Message actor | core | `conversations/actor.rs`, `collaboration/protocol/events.rs` | New `Actor::PeerSpec` (stored `peer-spec`) for look-again messages; bindings and replication (§10). **Contract change.** |
| Personal preferences | core | `preferences.rs` | The look-again default per person on this device (§10). |
| Agent context and pictures | core | `agent/capture.rs`, `agent/capture/attachments.rs`, `agent/continuity.rs`, `agent/providers/{codex,claude,acp}` | `peerspec_design_request` and `peerspec_design_guide` entries; pictures reach providers as message attachments do, by path where the model takes no images (§9). |
| Look-again pass | core + host | new `design/look_again.rs`, `agent/follow_ups.rs`, `agent/runner.rs`; host `design_capture/` | State, deferred settle, one follow-up turn (§10, ADR-004). |
| Results and variations | core | new `design/results.rs`, `design/variations.rs`, `review/`, `agent/workspace.rs` | Results per open design, Keep and Discard through accept and reject, Try again (reject, then a new turn on the same request), variation check, Keep this through the private copy (§18, §19, ADR-006). |
| Direct edits | core | new `design/edit.rs` | Exact byte edits of an element's text, `style` attribute, token declarations and source range (§25). |
| Own changes and local history | core | new `own_changes.rs`, new `local_history.rs`, `review/persistence.rs` (reservations), `recovery.rs`, `storage_maintenance.rs` | Own changes written through the filesystem-step journal without a proposal, undo and redo, the local history store with retention and clearing, restore (§22, §26, ADR-008, ADR-009). **Contract change** (new `own_change_operations` and `local_history` tables; `source_reservations` may hold an own-change operation). |
| Canvas | core | new `design/canvas.rs`, `design/arrange.rs` | JSON Canvas parse and write, canvas map, arrangement edits as own changes (§20, §22, ADR-007). |
| Design system | core | new `design/system.rs`, the project settings' owning module | The project's design-system specification, components and usage (§23; location open, Q10). |
| Capture | host | new `crates/peer-spec-desktop/src/design_capture/{mod,cef,macos}.rs`, `app_windows.rs` | Region capture of the main window; off-screen render window registered as an application window; canvas picture cache (§11, §20, ADR-002). |
| Design protocol scheme | host | `content/` (new `design.rs`), `lib.rs`, `tauri.conf.json` | `peerspec-design` scheme; window `frame-src`; window `img-src` gains the asset origin for thumbnails and canvas pictures (**window CSP change**). |
| Open in browser | core + host | `references.rs` (checked path), `external_launch.rs` | New `ShellAction::OpenInBrowser(path)` resolving the default web browser per OS (§14). |
| Standalone export | core + host | new `design/standalone.rs`; host save dialog (`rfd`) | **Deferred (D59).** Embedding; `ureq` with `webpki-roots` (D23, D26); licence policy change (§12). Not built in this release. |
| Rendered review data | core | `review/`, `design/source_map.rs` | Proposal views; changed-element offsets; screens of other specifications rendered with a proposal (§23). |
| Collaboration | core | `collaboration/share.rs`, new `collaboration/design_notes.rs`, `collaboration/protocol/{command,hello}.rs`, `collaboration/hosting/authority.rs` | Design request notes beside shared messages, pictures through the attachment path, all behind a new optional `design` capability (§13); the guest `OwnChange` command is cut (D60). **Contract change.** |
| Design UI | desktop | new `desktop/src/features/design/` | `DesignSurface`, `DesignBar`, `DesignButton`, `SizeMenu`, `SelectionDialog` (wraps `CommentComposer`), `ToolStrip`, `Starters`, `Tray`, `PropertiesPanel`, `TextField`, `TweaksPopover`, `VersionHistoryPanel`, `PlaceOverlay`, `ResultBar`, `BlockedRequests`; reader integration in `DocumentReader.tsx`, `ReaderControls.tsx`, `app/DocumentBar.tsx` (§14, §24). |
| Canvas UI | desktop | new `desktop/src/features/design/canvas/` | `CanvasSurface`, `CanvasOverlay` (labels, steps, handles), `ScreenFrame`, `PlayOverlay`, `AddMenu` (§20–§22); canvas results use the shared `ResultBar` with a Before \| After toggle (D63; no `CanvasReviewBar`). |
| Rendered review UI | desktop | `features/review/ChangeCard.tsx`, `FullReviewDialog.tsx`, new `features/design/RenderedReview.tsx` | Rendered display. |
| Probe | renderer assets | new `renderer/design/probe.js` (compiled into the host like the renderer) | Hit testing, boxes, styles, previews while handles and tweaks are dragged, step targets, ready and blocked reports. |
| Docs | — | `docs/features/reader.md`, `discussions.md`, `agent-and-proposals.md`, `collaboration.md`, new `docs/features/design.md`, `README.md`; `scripts/e2e/README.md`; `desktop/DESIGN.md`; `AGENTS.md` (the canonical-files invariant and the repository map, T3.5) | Per increment. |

Dependency direction: `design/*` uses `files`, `anchors`, `storage`, `digest`, `attachments`; `agent/*` and `review/*`
use `design/*` for views, context and checks; `design/results.rs` calls `review` to accept (directly, or through
the refreshed preview when the file changed, D54) and reject;
`design/edit.rs` and `design/arrange.rs` call `own_changes`, which uses the source journal and `local_history`;
`review`'s acceptance appends to `local_history`; `design/*` never calls the agent. The host calls the core for every byte it serves or
stores. Every contract change above is covered by the matching tests (wire shapes, upgrade, protocol) in its task.

## 3. Document kinds

- `DocumentKind::Design` serialises as `"Design"` and `DocumentKind::Canvas` as `"Canvas"` (bindings regenerate).
  `files::kind` maps `html|htm` and `canvas`.
- `DocumentKind::is_text()` returns true for Markdown, SourceText, Design and Canvas and replaces the byte-level gates:
  `reader.rs:459` (`require_text_document`), `lib.rs:606` (`source_snapshot_with_cancellation`),
  `agent/workspace.rs:1161,1217` (derivation), `review.rs:505` (`peer_edit_path`), `references.rs:425` (line numbers
  as of 2026-10-25; T1.1 re-finds them by the `Markdown | SourceText` match). Designs and
  canvases get the null-byte check SourceText gets today (`lib.rs:665`, `reader.rs:518`).
- Gates that accept `Markdown | SourceText` for new-specification creation and specification references keep
  **excluding designs and canvases** and keep their explicit lists: `review/creation.rs:285-287`,
  `agent/new_specification.rs:176`, `spec_references.rs:500` (an exhaustive `match`: `Design` and `Canvas` join the
  `Image | Unsupported => None` arm) and `spec_references.rs:522`. Markdown-only filters stay:
  `agent/new_specification.rs:94`, `spec_references.rs:446,536`, `review/persistence.rs:498` (`after_html`),
  `review/presentation.rs` (`place_inline`).
- `read_document` returns the text for Show source; the reader shows Design with `DesignSurface` and Canvas with
  `CanvasSurface` in Read and `SourceView` in Source. Catalog discovery still requires a Markdown file in the folder.

## 4. Design protocol and views

**Scheme.** `peerspec-design`, served as `http://peerspec-design.localhost` on CEF and `peerspec-design://localhost`
on macOS. Added to `frame-src` in `tauri.conf.json` (`csp` and `devCsp`). Answers application windows only
(`app_windows::is_application_window`, which also admits the capture window, §11).

**Views.** The core registers a view and returns an unguessable 128-bit id:

```rust
/// One rendering of a design. Ends when its frame closes (`end_design_view`) or the app stops.
pub enum DesignViewSource {
    /// The file on disk at `expected_revision`; a reload registers a new view.
    Live { expected_revision: String },
    ProposalBefore { proposal_id: String },
    /// `variant` (1–3) serves a variation result with only that alternative (§19).
    ProposalAfter { proposal_id: String, variant: Option<u8> },
    /// The agent's private copy of a run's context (look-again pass only).
    AgentCopy { run_id: String, variant: Option<u8> },
    /// A version kept in local history (§26): the entry's after bytes, or its before bytes for the oldest version.
    HistoryVersion { entry_id: i64, side: HistorySide },
}
/// `specification_id` and `relative_path` name the design; for the design system's gallery shown on another
/// specification's canvas they name the design-system specification (§23).
pub struct DesignViewRequest { pub specification_id: String, pub relative_path: String, pub source: DesignViewSource }
pub struct DesignView {
    pub view_id: String,
    pub url: String,
    pub revision: String,
    /// False in a project not marked trusted (D24): the policy has `script-src 'none'` and the probe is not injected.
    pub scripts: bool,
    pub tweakable: Vec<CustomProperty>,
}
```

The frame URL is `/<view_id>/<project-relative path of the design>`; a canvas screen's state is appended by the
interface as the fragment (`#payment-failed`), which the design reads from `location.hash` (REQ-187.2). Relative
references resolve inside the `/<view_id>/` prefix; the protocol strips it, normalises the rest as a project-relative
path (no `..` above the root, no absolute or drive paths, no backslashes, length ≤ 4096), refuses names
`files::skipped` skips in any segment, and resolves bytes:

| Source | Design file | Other files |
|---|---|---|
| Live | Read from disk; refused if its digest is not `expected_revision`. | Read from disk under the project root (verified read, no link following, ≤ 20 MiB). On a guest: under the replica's specification folder only (D29), else refused as "not shared". |
| ProposalBefore/After | The proposal's recorded object for that side when the proposal contains the design, else Live (a screen that uses a changed design-system file, §23). | The proposal's object when the proposal contains the file, else Live. |
| AgentCopy | The run's private copy (`agent-workspaces/<context>/specification/`). | The copy when inside the specification folder, else Live. |
| HistoryVersion | The entry's stored bytes for that side; refused when removed. | Live. |

**Navigation (REQ-173.4).** Iframes are blocked by `frame-src 'none'` and connections by `connect-src 'none'`, so a
request for an HTML path other than the view's design can only be a navigation of the frame. The protocol answers
any request for a path ending in `.html` or `.htm` other than the design, and any request whose `Sec-Fetch-Dest` is
`document` or `iframe` other than the design, with **204 No Content**, which Chromium and WebKit do not commit as a
navigation; T1.3 verifies this on CEF. As a backstop that needs no timer (timers are throttled in hidden and
off-screen frames), the interface counts the iframe element's `load` events, which fire in the parent for every
committed navigation, also cross-origin: a `load` that the interface did not start (by registering or reloading the
view, or changing a screen's state fragment) means the frame left its design, so the interface re-registers the view,
reloads the design and lists "Navigation blocked". Every refusal is counted on the view with path and reason; CSP
violations are reported by the probe (§6). Both lists are capped at 50 entries per view.

**Untrusted projects (D24).** The frame's sandbox attribute is empty (no `allow-scripts`), so neither the design nor
any page it navigates to runs script, and no probe is injected. Links are not intercepted: a link to another design
gets 204 and does nothing, any other navigation is undone by the `load` backstop above and listed. The note "Scripts
are off until you trust this project" says links and tools need trust. A canvas still shows its screens statically;
steps start from the node's side (no selector boxes) and Play is disabled with the same reason.

**Served copy.** The design file is served transformed (ADR-001): each start tag gains `data-ps-at="<byte offset>"`
(offset of its `<` in the original bytes), and `<script src="/<view_id>/__peerspec/probe.js"></script>` is inserted
as the first node of `<head>` (or before the first element if there is none), so it runs before the design's
scripts. For a variation view the wrapper is replaced by the chosen alternative's element (its own offsets kept). The
file on disk is never changed. Open in browser uses the original bytes (so would Save as standalone, deferred, D59). The served copy also carries a style rule that draws thin overlay scrollbars in the frame (D66); the file on disk never gets it.

**Policy** (per response; `<design>` is the engine's explicit design origin, since `'self'` differs for opaque frames):

```
default-src 'none';
script-src <design> 'unsafe-inline' 'unsafe-eval' https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com;
style-src <design> 'unsafe-inline' https://fonts.googleapis.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com;
font-src <design> data: https://fonts.gstatic.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com;
img-src <design> data: blob:; media-src <design> data: blob:;
connect-src 'none'; frame-src 'none'; worker-src 'none'; manifest-src 'none';
form-action 'none'; base-uri 'none'
```

For an untrusted project (D24) `script-src 'none'` replaces the script line, the frame's sandbox drops
`allow-scripts` and the probe is not injected: the design is shown statically with no places or selection tools (the
design bar's tools are disabled with "Scripts are off until you trust this project"; sizes, full screen and canvas
navigation still work). `'unsafe-eval'` lets in-browser compilers that mocks use (Babel standalone, Tailwind's play
script from jsdelivr) work (D25 accepts the risk). The frame element is `<iframe sandbox="allow-scripts"
referrerpolicy="no-referrer">`.

## 5. Source map (core)

`design/source_map.rs` tokenizes the bytes (UTF-8, ≤ 2 MiB) following the HTML tokenizer states the map needs: data,
tag open/name/attributes with quoted and unquoted values, comments, `<!DOCTYPE>`, CDATA in SVG/MathML, raw text
(`script`, `style`, `xmp`, `iframe`, `noembed`, `noframes`, `noscript`), escapable raw text (`textarea`, `title`) and
`plaintext`. Per start tag it records the offset, end of the start tag, tag name, attributes (`id`, classes, `data-*`
it needs), whether void or self-closing, and the matching end tag found with a name stack (an end tag closes the
nearest open element of that name; unmatched elements end where their parent ends). It does not build the browser's
tree; the browser's own tree carries the offsets (ADR-001).

Outputs: `element_at(offset) -> Option<SourceElement>` (refuses non-start-tag offsets, REQ-189.2); lines for a range;
the served copy; `custom_properties()` (declarations of `--*` in rules whose selector is exactly `:root` or `html` in
inline `<style>` blocks and in project stylesheets linked by `<link rel=stylesheet>`, first 64, each with a kind:
colour, length or other, used by Style's groups, §24); `changed_elements(before, after) -> {before: Vec<offset>, after:
Vec<offset>}` (innermost elements whose full range intersects a changed region of the existing `similar` line diff,
capped at 200); `variants()` (the wrapper with `data-ps-variants` and its three `data-ps-variant` children, §19);
`custom_element_tags()` (tags containing `-` used in the file, for component usage, §23); and
`structural_selector(offset)` (an `:nth-of-type` path from the nearest ancestor with an `id`, for step selectors,
§22); and `declared_viewport_width()` (the number of pixels in `<meta name="viewport" content="width=…">` when it is a
plain number, else none; `device-width` and the like give none; D66).

Which elements have a place of their own (REQ-179.4): the probe reports `data-ps-at` of the clicked element and
whether that offset appears on more than one element in the document (a clone). An element without the attribute, or
sharing it with another element, is reported with its nearest ancestor that carries a unique offset and a reason:
`ScriptMade` (created or cloned by script) or `BrowserAdded` (an implied `html`, `head`, `body` or `tbody` element:
tag in that set and no attribute).

## 6. Probe and design message protocol

`renderer/design/probe.js` (plain script, no dependencies) is served at `__peerspec/probe.js` of every view with
scripts. It captures `postMessage`, `getComputedStyle` and `addEventListener` at start. Messages use the renderer's
envelope (`peerSpecProtocol:1`, kinds `message|ready|result|violation`) with a separate closed list defined in
`crates/peer-spec-core/src/design_protocol.rs` and generated into `renderer/design/protocol.json` (same generation
pattern as `renderer_protocol.rs`; `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1`). The interface accepts a message only when
`event.source` is that frame's window and passes it to `check_design_message` before acting.

| Frame → host | Payload (bounded) |
|---|---|
| `ready` | view id, document size, `fontsReady` |
| `hover` | offset or null, box |
| `pick` | offset, place reason (`Own`, `ScriptMade`, `BrowserAdded`), own path (≤ 32 steps), text excerpt (≤ 200 chars), box, styles (D15 list plus the D45 properties), role, name (≤ 200 chars), `shift` |
| `boxes` | up to 24 `{place, offset, box, visible}` after window resize, scroll or mutation |
| `properties` | computed values of the listed custom properties |
| `stepBoxes` | up to 64 `{step, box \| null}` for the step selectors last set |
| `stepClicked` | step id (Play) |
| `missed` | — (Play: a click on nothing that starts a step) |
| `blocked` | up to 50 `{kind, url (≤ 2048), directive}` from `securitypolicyviolation` |
| `link` | target URL (≤ 2048), kind (`fragment`, `design`, `other`) |
| `scroll` | x, y (review scroll sync) |
| `key` | Esc, F6, F11 and primary-modifier combinations that do not write (as the renderer forwards Esc, F6 and shortcuts today, `renderer/hosts/tauri.js:430-457`; this includes `Ctrl+\` and Ctrl+Shift+H); `v`, `r`, `p`, `[`, `]` and `Enter` only while a tool is active (`d` and `h` went with Sketch and Hand, D58). Keys that write (Delete, Backspace, Ctrl/Cmd+D, Alt+↑/↓, Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z, Ctrl+Y) are dropped by `check_design_message` (D50). |

| Host → frame | Payload |
|---|---|
| `setTool` | `none` (view only), `select`, `play`, `inert` (Area, and while the app's text field covers an element: the host's overlay takes the pointer above the frame; Sketch and Hand are cut, D58) |
| `setPlaces` | up to 24 offsets (for boxes; numbers and outlines are drawn by the host) |
| `preview` | while a slider or colour value is being changed (resize handles are cut, D58): up to 24 `{offset, style {property → value}}`; cleared by `revertPreviews` or replaced by the reload after the own change is written |
| `applyTweaks` | name → value (≤ 64), live while a tweak is being changed |
| `revertPreviews` | — |
| `setSteps` | up to 64 `{step, selector (≤ 512)}` |
| `outline` | offsets (review, results, Play's tappable elements) |
| `scrollTo` | x, y |
| `measure` | request a `ready`/`boxes`/`stepBoxes` report |

Accessible role and name are computed by the probe from markup: explicit `role`, else the implicit role of the tag
(button, link with `href`, heading level, textbox, checkbox, img, list, listitem, navigation, main, …); name from
`aria-labelledby`, `aria-label`, `alt`, associated `<label>`, `title`, then trimmed text content. It is an
approximation, labelled `computed_by: "Peer Spec"` in the agent context.

**Focus (D50).** After a `pick` the interface moves the keyboard focus to `DesignSurface` (the parent document's
`focus()` takes it from the frame), so keys pressed after selecting reach the app, where the write keys act; a design
cannot make the app write by sending keys. A hostile design can still mislead what is outlined (its `pick` names an
offset it chooses); that residual risk is accepted under SPEC-008 D32, and each write is undoable and listed in
Version history.

Places, the selection, areas, discussion markers, the "cooking" marker at place 1 (D66) and result outlines are drawn by the
interface in an overlay above the frame (`PlaceOverlay`), positioned from `boxes` and the frame's scale, so the window
capture includes them and the frame cannot draw fake numbers into the app. Discussion markers for designs come from
the design discussions' anchors (resolved by the core), not from the renderer's span-based pins and tether
(`discussionPins.ts`, `anchoredSpans.ts`), which stay Markdown-only; the Discussions panel's ordering uses each
discussion's first-place offset.

## 7. Element anchors

```rust
pub enum AnchorKind { Passage, WholeDiagram, Element }

/// Landmarks that identify an element when its start tag's text moved or changed (D22).
pub struct ElementLandmarks {
    /// `Element` for a selected element; `WholeDesign` for a request without an element (D28) and for areas
    /// (sketches are cut, D58), anchored on the first start tag.
    pub scope: ElementScope,
    pub tag: String,               // lowercase
    pub id: Option<String>,
    pub classes: Vec<String>,      // ≤ 16
    pub path: Vec<String>,         // "tag#id.class" steps from the root, ≤ 32
    pub text_excerpt: String,      // ≤ 200 chars, whitespace collapsed
    /// Set when the selected element has no place of its own; this anchor is its nearest source element.
    pub stand_in: Option<StandIn>,
    /// The region of an area on this screen, in CSS px of the viewport it was drawn at.
    pub region: Option<Region>,
}
pub enum ElementScope { Element, WholeDesign }
pub struct StandIn { pub reason: StandInReason, pub path: Vec<String>, pub text_excerpt: String }
pub enum StandInReason { ScriptMade, BrowserAdded }
pub struct Region { pub x: f64, pub y: f64, pub width: f64, pub height: f64, pub viewport_width: u32, pub viewport_height: u32 }
```

- `SourceAnchor` gains `element: Option<ElementLandmarks>` (`#[serde(default, skip_serializing_if = …)]`), required
  exactly when `kind == Element`. `range` and `selected_source` are the **start tag** (`<button class="m-pay">`), so
  `resolve_current` and `relocation::locate` work unchanged for the exact-quote and unchanged-region steps.
- `capture` for `Element` checks that the range is exactly a start tag of the revision (`source_map::element_at`) and
  that the landmarks match it; `evidence_digest` adds the landmarks for `Element` (the match on `AnchorKind` is
  exhaustive). `digest_version` stays 2: existing rows are unchanged.
- New `anchors/element.rs::locate` runs when no exact quote is found: candidates are start tags with the same tag and
  id (unique → attached), else same tag, same class set and same text excerpt (unique → attached), else same path and
  text (unique → attached); several candidates or none → `Unattached`. `WholeDesign` anchors relocate to the first
  start tag of the new revision and keep their region. Bounded at 4096 elements and 50 ms like `anchors/edited.rs`.
- The full element range for the agent (REQ-182.4) comes from `source_map` at the attached revision.
- A discussion on a canvas is anchored on place 1's screen (a design); the request records the canvas path (§8).

## 8. Design drafts, requests and pictures

Inline discussion drafts are transient until their text is non-empty and are deleted when it is cleared
(`discussions.rs:139-200`, `conversations.rs:805-813`); a design draft must outlive both (REQ-178.3). So design
drafts are their own durable record, and a sent request is attached to the posted **message**, not to a draft. The
selection dialog keeps using the comment composer's inline draft for the words being typed (§24, ADR-003).

**Schema.** One upgrade appended to `UPGRADES` (schema 40 at the time of writing; the next free number when built),
new tables only, no rebuild, following the existing tables' conventions (no `STRICT`, no `ON DELETE CASCADE`;
deletion is explicit in the owning code, or by trigger as `attachments.rs` does). Increment 3 adds a second upgrade
(T3.1): the `own_change_operations` and `local_history` tables and the `source_reservations` rebuild of §22, which
copies existing rows unchanged. Older builds refuse the upgraded store (`SCHEMA_VERSION` rule).

```sql
-- Unsent work: one per person (this device) and design or canvas.
CREATE TABLE design_drafts (
  id TEXT PRIMARY KEY,
  specification_id TEXT NOT NULL,
  relative_path TEXT NOT NULL,        -- the design or the canvas
  revision INTEGER NOT NULL,          -- bumped by every save; idempotency key
  body TEXT NOT NULL,                 -- the tray's note for the whole request, may be empty
  preferences TEXT NOT NULL,          -- JSON ComposerPreferences: to, model, automatically_apply_edits
  visibility TEXT NOT NULL CHECK (visibility IN ('everyone', 'only_me')),
  viewport_width INTEGER NOT NULL, viewport_height INTEGER NOT NULL, size_name TEXT,
  look_again INTEGER NOT NULL CHECK (look_again IN (0, 1)),
  UNIQUE (specification_id, relative_path)
);
-- Sent requests: one per posted message.
CREATE TABLE design_requests (
  message_id TEXT PRIMARY KEY,
  relative_path TEXT NOT NULL,        -- place 1's design
  canvas_path TEXT,                   -- set when sent from a canvas
  action TEXT NOT NULL CHECK (action IN ('Describe', 'Polish', 'Variations', 'ComponentEdit',
    'ComponentUse', 'AddStates', 'FillContent', 'CheckSizes', 'NewScreen')),
  -- Cut or deferred actions (Match, ComponentCreate, StateOfScreen, VariationsOfScreen, StartDesignSystem; D58, D61,
  -- D65) are not in the list; bringing one back needs a schema upgrade that widens it.
  action_detail TEXT,                 -- JSON: the component name for ComponentEdit and ComponentUse
  viewport_width INTEGER NOT NULL, viewport_height INTEGER NOT NULL, size_name TEXT,
  blocked TEXT NOT NULL,         -- JSON [{kind, url, reason}], ≤ 50, from the core's view registry at send
  loaded_paths TEXT NOT NULL,    -- JSON [project-relative path], ≤ 256 (REQ-185.1), from the view registry at send
  look_again INTEGER NOT NULL CHECK (look_again IN (0, 1))
);
-- Places of a draft (owner_kind 'Draft', owner_id design_drafts.id) or of a sent request ('Message', message_id).
CREATE TABLE design_places (
  owner_kind TEXT NOT NULL CHECK (owner_kind IN ('Draft', 'Message')),
  owner_id TEXT NOT NULL,
  number INTEGER NOT NULL CHECK (number BETWEEN 1 AND 24),
  kind TEXT NOT NULL CHECK (kind IN ('Element', 'Screen', 'Area')),  -- 'Sketch' cut, D58
  specification_id TEXT NOT NULL, -- the screen's specification; one per request at send (D52)
  screen_path TEXT NOT NULL,     -- the design, relative to that specification's folder
  screen_node TEXT,              -- the canvas node id, when on a canvas
  source_revision TEXT NOT NULL, -- the design revision the anchor holds
  evidence TEXT NOT NULL,        -- SourceAnchor JSON, kind Element
  evidence_digest TEXT NOT NULL,
  words TEXT NOT NULL,           -- ≤ 4 KiB
  details TEXT NOT NULL,         -- JSON {box, viewport, styles, role, name, not_found?}
  PRIMARY KEY (owner_kind, owner_id, number)
);
-- The screen and role of each picture of a design message; the picture itself is one of the message's
-- attachments (attachments.rs, D53). No foreign key to the attachment link, so deletion order does not matter.
CREATE TABLE design_pictures (
  message_id TEXT NOT NULL,
  ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 1 AND 10),
  role TEXT NOT NULL CHECK (role IN ('Request', 'LookAgain')),
  screen_path TEXT NOT NULL,
  variant INTEGER CHECK (variant BETWEEN 1 AND 3),
  attachment_ordinal INTEGER,    -- the message_attachments ordinal; NULL with no_picture_reason when capture failed
  no_picture_reason TEXT,
  CHECK ((attachment_ordinal IS NULL) = (no_picture_reason IS NOT NULL)),
  PRIMARY KEY (message_id, ordinal)
);
CREATE TRIGGER design_pictures_deleted BEFORE DELETE ON messages BEGIN
  DELETE FROM design_pictures WHERE message_id = OLD.id;
END;
-- Look-again state per run: the checked run ('Check') and the turn it started ('Turn').
CREATE TABLE design_checks (
  run_id TEXT PRIMARY KEY,
  message_id TEXT NOT NULL,      -- the design request's message
  kind TEXT NOT NULL CHECK (kind IN ('Check', 'Turn')),
  state TEXT NOT NULL CHECK (state IN ('Pending', 'Posted', 'Skipped', 'Started')),
  reason TEXT,
  posted_message_id TEXT
);
```

- **Commands.** `open_design_draft(specification_id, relative_path) -> Option<DesignDraft>` only reads (opening a
  design writes nothing); `save_design_draft(specification_id, relative_path, expected_revision: Option<i64>,
  DesignDraftInput) -> DesignDraft` creates the row on its first save and then replaces the whole value (tray note,
  recipient, size, places with words, switch; each element place's offset must be a start tag of its
  `source_revision`; bumps `revision`); `relocate_design_draft(draft_id, expected_revision, screen_path,
  new_source_revision)` (relocates that screen's places with §7, flags `not_found`, bumps `revision`);
  `clear_design_draft(draft_id, expected_revision)` deletes the row.
- **Pictures (D53).** The interface sends through the host command `send_design_request(window, DesignSubmitRequest,
  clips)`: the host captures the screens (§11) and calls the core's `submit_design_request` in process with
  `pictures: Vec<CapturedPicture { screen_path, variant, result: Captured(bytes) | Failed(reason) }>`, so bytes never
  cross JSON IPC. A retry with the same submission identity returns the stored receipt and drops its pictures.
- **Send.** `submit_design_request(DesignSubmitRequest { draft_id, draft_revision, discussion_draft_id,
  current_place, action, action_detail, submission_id, content_digest, to, answer_only, choice, refinement_id })`
  carries the same fields as `SubmitRequest` (`agent/submission.rs:64-76`) with the design draft added, and mirrors
  its identity rules (`agent/submission.rs:5-14`): the interface chooses `submission_id` and an opaque
  `content_digest` (computed over the design draft revision, the dialog's draft revision and the action); the same
  identity and digest return the stored receipt. Places from more than one specification are refused with
  `MixedSpecifications` ("Send these separately", D52) before anything is written. `discussion_draft_id` is the selection
  dialog's inline draft when its field has text (it exists then, as in comment anywhere); `current_place` is the
  selection open in the dialog, appended as the last place with the dialog's words. In one writer transaction:
  1. take the dialog's inline draft, or **materialise** one (inline, the design draft's `visibility` and
     `preferences`) when the field is empty;
  2. set its body to the message REQ-181.3 defines (the words with one place; else the numbered list of places with
     their words, then the tray note; D32's wording for an empty Polish) and its
     `discussion_anchors` to place 1's evidence, or a `WholeDesign` anchor when there is no element (same columns and
     digest as `start_inline_discussion_draft` writes), so `valid_text` holds;
  3. call the shared `commit_submission` (the internal of `submit_and_act`): `post_submission` creates the
     conversation, `conversation_anchors` and the `submissions` row, then `act` runs for the recipient;
  4. with the new `message_id`: run each captured picture through `attachments::inspect` (signature, size,
     dimensions; name `screen-‹n›.png`), install its object, `record` it and `append` it to the message after the
     dialog's own attachments; when the pictures do not fit the message's attachment limits (10, 32 MiB) the whole
     transaction is refused with that limit's reason and nothing is posted; write a `design_pictures` row per
     picture (failed captures with their reason); move places to `owner_kind = 'Message'`; write `design_requests`
     with the blocked list and loaded paths the view registry holds for the draft's registered views (§4); delete
     the design draft.
  `SubmitRequest` and `submit_and_act` are unchanged; the taken draft becomes the discussion's reply draft as after
  any first message (`clear_taken_draft`). Attachments added in the dialog travel with the taken draft as today.
- **Composer state.** `composer_state` for an inline draft that the interface opened as a selection dialog (it passes
  the design draft id) reports Send as enabled when the field is empty and a selection is open (Polish, D32) or the
  design draft has places; Send stays disabled for the reasons it has today (no recipient, provider
  unavailable). The interface adds no validation of its own.
- **Maintenance.** `REFERENCE_QUERIES` gains the retained source objects of `design_places.evidence`; pictures are
  attachments, already referenced through `REFERENCED_ATTACHMENTS`. Deleting a discussion deletes its messages'
  `design_requests`, `design_places` and `design_checks` rows in the same transaction; `design_pictures` and the
  attachment links go with the messages by trigger.
- **Reading.** Pictures are read and shown as the message's attachments are (`referenced_attachment`); the
  transcript names each with its screen from `design_pictures`.

## 9. Agent context and pictures

- `agent/capture.rs` `Manifest` gains `design_request: Option<DesignRequestContext>` for the message being acted on
  (or the look-again message). Its pictures are message attachments, so the capture already copies them
  (`agent/capture/attachments.rs`) and freezes them with the capture.
- Untrusted context entry `peerspec_design_request` (JSON):

```json
{ "action": "Describe", "canvas": "app.canvas", "viewport": {"width": 393, "height": 852, "name": "iPhone 16"},
  "places": [{ "number": 1, "kind": "Element", "words": "make the price the hero",
              "screen": {"file": "screens/details.html", "node": "details", "state": null, "revision": "9f2c…"},
              "element": {"tag": "div", "path": ["html","body","main","div.stats","div.stat"],
                          "text": "€0.20 / min", "stand_in": null},
              "source": {"bytes": [3412, 3507], "lines": [88, 90]},
              "box": {"x": 22, "y": 410, "width": 108, "height": 64},
              "styles": {"font-size": "15px", "font-weight": "600", "color": "rgb(17, 24, 39)"},
              "accessibility": {"role": "generic", "name": "€0.20 / min", "computed_by": "Peer Spec"} }],
  "note": "",
  "canvas_map": "Sections: Rent a bike (map, details, unlock, …). Steps: map › “Bike card” → details …",
  "blocked_requests": [{"kind": "connect", "url": "https://api.example.com/cart", "reason": "connect-src"}],
  "images": [{"path": "<absolute path of the attachment's capture copy>", "screen": "screens/details.html",
              "shows": "the screen with numbered places and previews", "given_as_image": true}],
  "missing_pictures": [] }
```

  It is delivered with the turn of the message it belongs to and tracked in `Delivered` like `inline_digest`, so it is
  not repeated on later turns.
- Application entry `peerspec_design_guide`: built-in text (REQ-187.2), delivered on turns acting on a design request,
  on look-again turns and on Design a screen and Add; not a user prompt template. It includes the action's
  instruction (Polish's wording, the variation markup, Component's "edit the shared
  component, not the screen"; Match is cut, D58).
- Providers: the existing attachment delivery (`image_inputs`; Codex `localImage` where the model's input modalities
  list `image`, `codex/policy.rs:49`; Claude Code base64 image blocks, `claude/turn.rs:335`; ACP image blocks when
  `promptCapabilities.image`, `acp/client.rs:57,221`, `acp/turn.rs:233`). Today a turn with images for a model whose
  image input is not `Supported` is refused (`acp/turn.rs:233`). For a design request's pictures, and only those,
  the capture marks them `design_picture`: where the model's image input is not `Supported` they are left out of the
  native input and only named by path with `given_as_image: false` (REQ-184.2); the person's own attachments keep
  today's rule.
- The interface does not change by model (REQ-184.2). Each picture entry says what it shows, so a text-only model can
  say it cannot see it.

## 10. Look-again pass

```
Run completes: runner.rs execute → finish (proposal derived) → reconciliation
  └─ design/look_again.rs::on_run_completed(run)                        [core, writer]
       eligible = the run acted on a design request message with look_again = 1
                  AND design_checks has no 'Turn' row for this run (not itself a look-again turn)
                  AND the run's derived proposal changes a place's screen or a path in loaded_paths
       eligible → insert design_checks(run, 'Check', 'Pending');
                  emit DesignCheckRequested{run_id, screens (≤ 4, with state and size), variants}
  └─ agent.rs calls settle_follow_ups(run_id, …) as today; it returns early while a 'Check' row of that context is
     Pending, and admission of new turns in that context is held (no blocking wait in the worker; see below)
  └─ host design_capture::look_again(notice)                            [host]
       per screen (and per variant 1–3 for a variation result): register AgentCopy view → capture window at size
       → wait for probe ready + fontsReady (≤ 15 s) → capture
       → core attach_look_again_pictures(run_id, pictures) | skip_look_again(run_id, reason)
  └─ core, writer:
       pictures → post Actor::PeerSpec message "How it looks at ‹w› × ‹h›" with the pictures as its attachments
               (≤ 10; design_pictures role LookAgain),
               state Posted; start_look_again_turn: one turn of the same agent context acting on that message;
               insert design_checks(new run, 'Turn', 'Started')
       skip  → post Actor::PeerSpec "Couldn't look at the result: ‹reason›", state Skipped, no turn
       then settle_follow_ups(run_id, …) runs again and posts queued follow-ups as today
```

- **Actor.** `Actor::PeerSpec` (stored `peer-spec`) is added to `conversations/actor.rs` and to the collaboration
  event actor; it is never `is_own_human_message`, so it cannot be edited; the interface renders it as "Peer Spec"
  with the app icon. Bindings regenerate; wire shapes are pinned in tests.
- **Proposal.** The look-again turn runs in the same agent context, so its edits revise the pending proposal as every
  follow-up does (SPEC-016 ADR-001). If the user decided that proposal meanwhile (or auto-accept applied it), the
  context's copy is rebased as today and the look-again turn's edits form a new proposal. Eligibility uses the run's
  own derived proposal, not the copy's state at a later time. The result in place (§18) waits for the pass: it shows
  when no `Check` row of the request is Pending and no look-again turn of it runs.
- **Timeouts and cancellation.** The core owns them: 30 s from the notice for all screens; a missing host answer
  becomes Skipped "No window could render it"; a full capture queue (4) becomes Skipped "Busy"; stopping the run or the
  context's agent cancels a Pending check (Skipped "Stopped").
- **Restart.** Start-up recovery turns `Pending` rows into `Skipped` "Peer Spec closed before it could look" and posts
  that message (REQ-185.4). `Turn` rows survive, so a look-again turn never triggers a pass after a restart.
- **Admission while a check is pending.** A Pending `Check` row holds the agent context: the admission check that
  starts a follow-up or a submission's turn at once when "the worker is settled and no turn runs"
  (`follow_ups.rs:626-645`, and the acting path of `submit_and_act`/`submit_design_request`) also requires that no
  `Check` row of that context is Pending; otherwise the follow-up or request queues as behind a running turn. The
  look-again turn does not go through the human follow-up queue (`settle_follow_ups`, `follow_ups.rs:694`):
  `start_look_again_turn(run_id)` starts a turn of the
  context with the Peer Spec message as the acted message, through the same run start as `act` (verified in T5.3).
- **Preference.** The look-again default is a personal preference on this device in `preferences.rs`
  (`design_look_again`, default on, beside `agent_edit_preferences`), written when the tray's or dialog's switch
  changes and read when a design draft is created; it is not shown on the Settings page. Each design draft and sent
  request carries its own value. (`ComposerPreferences` is per draft or conversation, so it is not the home for a
  per-person default.)

## 11. Capture (host)

`design_capture/mod.rs` exposes three operations; all are host-internal and never reachable from a frame:

- `capture_design_request(window, clips)` (called by `send_design_request`, §8): the interface passes, per screen of the
  request (≤ 8, in place order), the frame's rectangle in the main window (CSS px) and the frame's scale. CEF:
  `Page.captureScreenshot { format: "png", clip: {x, y, width, height, scale: 1 / frameScale}, fromSurface: true }`
  through `send_dev_tools_message` with an id from `allocate_devtools_message_id`, matching `MethodResult` (bounded 5
  s each); decode the base64 result; size policy: long edge ≤ 2576 px via `scale`, > 3.75 MiB → `format: "jpeg",
  quality: 90`; the bytes go to `submit_design_request` (§8). The overlay (places, area) lies above the frame in
  the window, so the clip includes it. A screen that is not live at send time (a canvas picture, §20) is rendered and
  captured through the capture window below, with its places drawn by the capture page's overlay. macOS:
  `WKWebView.takeSnapshot` with `WKSnapshotConfiguration.rect` and `snapshotWidth`, PNG via `NSBitmapImageRep` (D23
  crates).
- `look_again(notice)`: creates a non-focused, undecorated window off-screen (no taskbar entry), registered in
  `app_windows` as an application window of kind `DesignCapture` (so the design and asset protocols answer it), loads
  the packaged capture page that embeds the AgentCopy view in a design frame, sets `Emulation.setDeviceMetricsOverride
  {width, height, deviceScaleFactor: 1, mobile: width < 768}`, accepts the probe's `ready` through the same
  `check_design_message` path, captures, closes the window. One at a time; queue of 4.
- `picture_screen(view, size) -> cache path`: the same capture window route for the canvas picture cache (§20), at a
  low priority behind request and look-again captures; never stored as evidence.

**Probe T4.1 decides the off-screen route** (research §2): (a) off-screen window as above; (b) if (a) does not paint
while the main window is covered or minimised, an off-screen design frame inside the main window; (c) otherwise Q9.
The e2e build always runs with `--disable-backgrounding-occluded-windows`, `--disable-renderer-backgrounding` and
native occlusion off (`web_engine.rs:226-240`, `scripts/e2e/app.mjs:265-269`), which would hide the production
behaviour. A debug-only environment variable `PEER_SPEC_E2E_PRODUCTION_PAINTING=1` keeps the DevTools port but drops
those switches; T4.1 and the T5.4 minimised-window check run with it. The switches are process-wide command-line
options, so Q9 cannot enable them per capture. The result is recorded in `evidence/t4.1-capture-probe.md` before T4.3.

## 12. Standalone export — deferred (D59)

**Deferred (D59):** nothing in this section is built in this specification's release (T1.7 is deferred, the `ureq`
and `webpki-roots` runtime use and the licence policy change wait, the Design menu has no such item). The section is
kept as the starting point for the specification that takes it up; Open in browser (§14) covers showing a design.

`design/standalone.rs::build(specification, path, revision, fetch, cancellation) -> Result<StandaloneHtml, …>`:

- Reads the design once (the revision on screen) and parses it with `source_map`; replaces `<link rel=stylesheet
  href>` with `<style>`, `<script src>` with inline scripts (order kept; `defer` scripts move to the end of `<body>`,
  `async` keeps its place), `src`/`href`/`srcset` of images, icons and media and CSS `url()`/`@import` with `data:`
  URLs. Inline scripts containing `</script` are escaped as `<\/script`.
- Local files: REQ-173.3 scope, via the Live view resolution. Remote files: `https` on the D4 hosts only, fetched with
  `ureq =3.4.2` using rustls with the core's `ring` provider and `webpki-roots =1.0.9` (D26); `default-features =
  false` with only the TLS and gzip features (no cookies, no SOCKS, no proxy credentials), checked with `cargo tree -e
  features -p peer-spec-core`. Timeout 20 s per file, ≤ 10 MiB per file, ≤ 40 MiB total, ≤ 5 redirects on allowed
  hosts, ≤ 200 files. Google Fonts CSS is requested with a browser user agent so it returns WOFF2 URLs; its font
  files are embedded.
- Licence policy (D26): `webpki-roots@1.0.9` moves from the build-only exception to an exact runtime exception for
  CDLA-Permissive-2.0 in `deny.toml` and `supply-chain/policy.toml`; `THIRD_PARTY_NOTICES.md` gains its licence text;
  `python scripts/dependency-gate.py` passes.
- `fetch` is a parameter (a function), so tests use local fixtures without a network.
- The host asks for the target with the `rfd` save dialog, writes to a temporary file beside it and renames (no
  partial file), and returns `{embedded, left_as_links: [{url, reason}]}` for the result notice. Runs on the
  background lane as a cancellable operation.

## 13. Collaboration

- **Capability, not a major version.** Design sharing is a new optional hello capability `design` (`hello.rs`
  capabilities, as `attachments` is today); `PROTOCOL_MAJOR` stays 1. Peers without it see design messages as plain
  messages with their attachments and cannot send design requests; a design discussion is fully shared
  only between peers that both name it.
- **Design notes.** Following `collaboration/attachment_notes.rs`, a new `design_notes.rs` sends a non-durable note
  beside a replicated design message: the request's fields, places (each with its anchor evidence text, as
  `SharedAnchor` does) and `design_pictures` rows. The shared message records stay as they are (`deny_unknown_fields`
  unchanged). Messages from `Actor::PeerSpec` replicate like agent messages.
- **Pictures.** They are message attachments, so they travel as attachments do between peers: disclosed to guests
  with their discussions and uploaded by a guest through the attachment path. Guests are refused attachments today
  (`attachments.rs:580-605`, `JoinedSharedDiscussion`); T4.6 enables guest attachment upload for design pictures
  only (signature, size and digest checked by the host before the command that references them is accepted).
- Roles: unchanged from Markdown discussions (`conversations/visibility.rs`, `hosting/authority.rs` matrix): who may
  start discussions may send design requests; asking an agent and applying edits follow the same rules; Keep and Discard
  follow Accept and Reject (Discard, Try again). **Guests make no direct edits, Tweaks, canvas arrangements or
  restores in this specification (D60):** the interface disables those controls on a guest with "Not available for
  guests", and no `OwnChange` command exists; a person who wants a direct edit makes it on the host. Local history is
  never replicated and nothing is recorded for a guest's replica; guests get no Version history, Undo, Redo or
  Restore (D49).
- Guests render with the replica's specification folder only (D29); refusals read "not shared". The Components
  section shows "Design system not shared" unless the design system is the shared specification itself.

## 14. Desktop

- `DocumentReader.tsx` routes `Design` to `DesignSurface` and `Canvas` to `CanvasSurface` (Read) or `SourceView`
  (Source). `ReaderControls` `presentationOf("Design" | "Canvas")` disables the Markdown pointer (`canPoint` false) and
  exposes design state (mode, tool, size, full screen).
- `DesignButton` takes the pointer control's slot in `DocumentBar` (`commentControl`, left of Read | Source):
  `Button` (Design mode / Done, D64) + `MenuButton` (Open in browser, Version history…, Show source; Save as
  standalone HTML… is deferred, D59).
- `DesignSurface`: opens the design draft, registers a view (`register_design_view`), renders `<iframe
  sandbox="allow-scripts">` inside a scaled box, `PlaceOverlay` (selection, kept places, the open discussion's
  numbers, markers for the design's other discussions, areas, result outlines, the "cooking" marker), the
  design bar (`DesignBar`: Select, Area, Tweaks, Undo, Redo at the start; `SizeMenu`, full screen and `BlockedRequests`,
  a shield icon with a count and a popover, at the end; D66), the `SelectionDialog`
  (§24), the `PropertiesPanel` and `TextField` (§25), the `VersionHistoryPanel` (§26), the `Tray` and `ResultBar` (§18). On a document change notice it registers a new view and calls `relocate_design_draft`.
- `Tray`: numbered chips for places (removable), the note field, the look-again `Switch` (your agent only), Clear
  (menu, confirmation) and Send to agent. Send: `save_design_draft` → `send_design_request` (capture, then
  `submit_design_request`, §8).
- New app commands in `appCommands.ts` and `menu.rs`: `toggle_design_tray` (Ctrl/Cmd+J), `toggle_design_full_screen`
  (F11; Ctrl+Cmd+F on macOS, which also enters the window's native full screen), `design_play` (P, canvas only),
  `design_properties` (`Ctrl+\` / `Cmd+\`) and `version_history` (Ctrl/Cmd+Shift+H).
- **Document keys.** Undo (Ctrl/Cmd+Z), Redo (Ctrl/Cmd+Shift+Z; also Ctrl+Y on Windows and Linux), V, R, P, [, ],
  Delete and Backspace are document keys handled in `DocumentReader` while the focus is in the
  app and not in a text field, never menu accelerators: the Edit menu's predefined Undo (`menu.rs:247`) stays the
  text fields' undo. Precedence in `DocumentReader`'s key handler: a held review decision's Ctrl+Z (today's
  `DocumentReader.tsx:875`) first; then, in design mode, the design keys (they win over the review keys `[`, `]`,
  `r`, which act outside design mode); then the rest. Keys forwarded from the frame never reach the write keys (§6,
  D50).
- **Undo stack.** Per open design or canvas and person, the interface keeps the ids of the own changes made from it
  (including writes in other files it caused, such as a canvas Tweak of `tokens.css`) and of restores, newest last,
  with a cursor. Undo calls `undo_own_change(entry_id)` for the newest entry before the cursor; Redo calls
  `redo_own_change(entry_id)` for the entry after it; a new own change drops the entries after the cursor. Undo and
  Redo entries are recorded in local history but are not pushed. The stack lives with the open document's
  interface state (it survives switching documents in the session, not a restart). Worked case (SCN-578): text,
  colour, Undo, Undo, Redo → the text is back, the colour is not; a new edit → Redo is disabled.
- **Design surface fit (D64, D66).** Entering design mode floats a pinned Discussions panel through the reader's
  existing width-priority rule and Done restores it; the default size comes from `declared_viewport_width()` (§5) or
  the canvas node's size, else the size last used in that specification (kept by the interface per specification with
  the reader's other view state), else Fit width; the frame has a 1 px edge in the semantic border colour; a
  "cooking" marker shows at place 1 while the request's Discussions row reads cooking (§18).
- **First use (D65).** `Design a screen…` is an item of the specification's menu in the navigator (T2.7). The
  Documents ▾ menu lists designs and canvases in their own "Designs" group; a specification with none shows the group
  with `Design a screen…` as its only item. An empty canvas shows `Add a screen` at its centre (New screen…, §22).
- Thumbnails: the message's attachments show as they do today; for a design message the transcript labels each
  picture with its screen (and variant) from `design_pictures`. The window CSP `img-src` gains the asset origins
  (`http://peerspec-asset.localhost`, `peerspec-asset://localhost`) for canvas pictures (§20).
- Open in browser: host command `open_design_in_browser(specification_id, relative_path)`; the core checks the path is
  a design of that specification and returns its absolute path. `ShellAction::OpenInBrowser { file }` carries only that
  checked path; the out-of-job helper re-checks it and **resolves the default web browser itself** (it never trusts a
  program path from its command line, as `external_launch.rs:211-223` re-checks today). Resolution lives in the
  platform modules (the core's `platform` on Windows and Linux, the host on macOS): Windows:
  `AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_COMMAND, "https", "open")` and substitution of `%1` (and `%*`
  where present) with the file URL, so the browser's registered command line is used (adds the `Win32_UI_Shell`
  feature to the core's existing `windows-sys =0.61.2`; no new crate); macOS: `NSWorkspace
  URLForApplicationToOpenURL` for an `https` URL and open the file with that application (D23 crates); Linux:
  `xdg-settings get default-web-browser` and its desktop entry's `Exec`. When no command is registered (for example a
  handler registered only through `DelegateExecute`) or none is set, it falls back to the `.html` association
  (`ShellAction::Open`) (D27).
- New host commands (registered in `commands/names.rs`, `lib.rs`, `capabilities/main.json`): `register_design_view`,
  `end_design_view`, `check_design_message`, `open_design_draft`, `save_design_draft`, `relocate_design_draft`,
  `clear_design_draft`, `send_design_request`, `open_design_in_browser`, `clear_local_history`,
  `design_review_views`, `design_results`, `retry_design_request`, `keep_design_variation`, `apply_design_edit`,
  `open_canvas`, `arrange_canvas`, `undo_own_change`, `redo_own_change`, `version_history`, `restore_version`,
  `canvas_picture`, `design_system`. Wrappers in `desktop/src/ipc/design.ts`.

## 15. Security of the frame and probe

Threat model (SPEC-008 D32, D39; this specification's D24, D25): the design is a file of the user's project and runs
arbitrary script, including scripts from public CDNs that serve any npm or GitHub content. Goals: the design cannot
reach the app's commands, other files' contents, the user's other documents or the network beyond D4; it can at worst
show wrong pixels in its own frame and send wrong view-state messages.

- **Overrides recorded.** SPEC-008 D24 keeps content-frame scripts packaged-only and D37 accepted a passive bridge
  check. For design frames only, this specification runs non-packaged scripts (D25) and therefore replaces the passive
  check with an active hostile-design test (REQ-189.5, T1.4): from a design, call `window.ipc.postMessage` with forged
  invoke payloads, look for `__TAURI_INTERNALS__`/`__TAURI__`, post to the isolation frame's origin, access
  `parent`/`top` documents, set `top.location`, `window.open`, submit a form and `fetch`; all must fail and the host
  must log no command. The test also records whether the design frame runs in its own renderer process on CEF 152.
- **Unsandboxed renderer (D35).** On Windows a renderer exploit in a design would run without Chromium's sandbox; this
  is the accepted alpha risk, now with untrusted script as input. Untrusted projects run no script (D24).
- **No bridge**: opaque origin, no `allow-same-origin`, CSP with no connections; the probe's messages go only to the
  interface, which validates in the core (REQ-189.1).
- **Forgery**: a design can call the probe's message path or post its own messages. The interface trusts nothing from
  the frame: offsets are checked against the revision, sizes are bounded, numbers and outlines are drawn by the host,
  captures, sends, Keep, Discard, Try again, Keep this, Play's screen changes outside the canvas, direct edits, arrangement edits
  and restores start only from host UI events, with values from host controls (the text of a text edit is typed in
  the app's own field over the element, never read from the frame). A forged `stepClicked` can only show another screen of the same canvas in Play.
- **Data in**: the frame receives only its own view's files, place offsets, preview and tweak values, step selectors
  and outline offsets.
- **File reach**: files under the project root except skipped names (D18), no link following, digest-checked for the
  design itself; other documents cannot load as documents; views end with their frame.
- **Network**: `connect-src 'none'` and no forms or frames stop data reads and posts. Script, style and font requests
  to the allowed CDN hosts and Google Fonts are still requests with URLs the design chooses, so a design can signal
  to those hosts (for example encode data in a path); images go only to the design origin, `data:` and `blob:`. This
  residual channel is D4's accepted cost.
- **Several frames**: each canvas screen is its own opaque frame with its own view id; frames cannot reach each other
  (opaque origins) and the interface routes messages by `event.source`.
- Open in browser (and the standalone file, once built; deferred, D59) runs without these rules (D7), as documented.

## 16. Limits

| Item | Limit |
|---|---|
| Design or canvas file | 2 MiB (text limit) |
| Served file | 20 MiB (asset limit) |
| Places per request | 24 |
| Elements per direct edit | 24 |
| Words per place, tray note, text edit | 4 KiB |
| Tweaks | 64 |
| Blocked list per view | 50 |
| Pictures | ≤ 2576 px long edge, ≤ 3.75 MiB, PNG or JPEG; ≤ 8 screens per request, ≤ 4 screens per look-again (≤ 3 screens × 3 variants for variations); with the dialog's attachments at most 10 per message and 32 MiB (attachment limits, D53) |
| Standalone (deferred, D59) | 200 files, 10 MiB each, 40 MiB total, 20 s per file, 5 redirects |
| Look-again | one pass per request, 30 s overall, 4 queued captures |
| Canvas | 200 nodes, 400 edges; live screens at once 12 (the rest pictures); zoom 6 %–200 % |
| Picture cache | 256 MiB per app data directory, oldest first |
| Local history | per document the last 5 days with changes and at most 100 versions; 256 MiB per device; grouping window 10 minutes |

## 17. Risks

- CEF capture behaviour (opaque iframe pixels, covered window, off-screen window) and 204 handling of navigations are
  unverified until T1.3 and T4.1; Q9 waits on T4.1.
- `data-ps-at` attributes are visible to design scripts that serialise the DOM; designs rendered entirely by script
  get places on their nearest source element only (ADR-001).
- Element relocation by landmarks can leave places unattached after big rewrites; this is the safe outcome
  (REQ-182.2).
- Agents may edit CSS in a linked file; the look-again check covers loaded paths and rendered review shows the result,
  but per-element outlines cover only the design file's markup.
- The D3 device sizes come from third-party tables; re-check before T1.5.
- Provider image limits are partly undocumented (Codex); T4.1 records what the installed programs accept.
- e2e checks of CDN and Google Fonts loading need a network; they are reported as skipped when offline, and the
  policy string is covered by host tests.
- Twelve live CEF frames on a canvas cost memory and CPU; the live limit and the readable-size rule (§20) bound it;
  T6.3 measures memory with 12 live screens and records it.
- Agents may ignore the variation markup; the result then degrades to an ordinary result (REQ-230.2).
- Canvas files written back by the core sort keys (Q11) and use two-space indentation, which reorders files made by
  other tools on first save.
- The design system's location (Q10) decides whether a design-system edit reaches other specifications' screens
  through the project folder (D18); on guests it is "not shared".
- Direct edits add inline `style` declarations, which accumulate; the guide tells agents they may move them into the
  design's classes when they edit that element, and a request ("Tidy up the styles") does it on purpose.
- Local history drops versions by its limits (§26), so a version older than 5 changed days or 100 entries is gone;
  this is the user's choice (D48). Git and agent proposals stay the long-term record.
- A design's script can choose what a click selects (D50); the write keys need the app's focus, and every write is in
  Version history and undoable.

## 18. Results in place

- `design/results.rs::design_results(specification_id, relative_path) -> Vec<DesignResult>` lists, for a design (or
  each screen of a canvas), the pending proposals of design-request discussions of that specification whose entries
  change the screen's file, newest first, excluding those whose request has a Pending look-again check or running
  look-again turn. Each result carries the proposal id, the request's message id and first place, the changed
  element offsets (`changed_elements`, after side), whether it is a variation result (§19), the paths shown and
  `other_files` (entries that are not shown screens). On a canvas the same bar serves the changed or added screens,
  with a Before \| After toggle that switches the shown screens, steps and texts between the proposal's two sides
  (REQ-238, D63); there is no separate canvas review bar.
- The interface registers a `ProposalAfter` view for each shown screen of the newest result and draws its outlines
  and `ResultBar` (Keep, Discard, Try again, Changes; D63) at place 1. Only one result per screen shows at a time; the result bar's menu lists older pending
  results ("‹n› more results") and opens their change cards.
- **Keep** calls the existing accept command for the whole proposal (same checks, journal, history and recovery);
  when `other_files` is not empty the interface opens the change card first with "and ‹n› more files" and Keep there
  is the card's Accept. When a file of the proposal changed after it was made (`accept_review` refuses it today,
  `review.rs:1256`), Keep opens the change card's refreshed, relocated preview and accepts through
  `accept_reviewed_proposal` (`review.rs:162`) as the card does (D54). **Discard** calls the existing reject command.
  **Try again** (`retry_design_request(message_id)`, D63) rejects the pending proposal in the same way and then starts
  a turn of the same agent context acting on the same request message again (its stored places, words and action; the
  request's look-again value), through the run start that `act` uses; it posts no message, is refused while a turn of
  the context runs or a look-again check is pending, and leaves the discussion's Discussions row at `cooking`.
  **Changes** opens the change card.
- **While a result shows (D51)** the interface disables the properties panel, Text, Tweaks, Undo, Redo and Restore on
  that screen with "Keep or discard the result first", and `own_changes` refuses a write to a file with a pending result
  shown on this device's open design (`ResultShown`), so a stale panel cannot write.
- **Auto-approve.** When the request's edits were applied automatically there is no pending proposal; the screen
  shows the applied file with the changed elements outlined until the next selection and the bar "Applied by your
  agent" with Revert (the existing revert of the applied proposal) and Changes (REQ-229.6).
- The core's change feed already reports proposal decisions; a decided result leaves the screen on the next notice
  and the screen re-registers its Live view. A proposal revised by a follow-up turn (same id, new version) refreshes
  the after view.
- Discussions panel state per request (REQ-229.4): `cooking` while a turn of its context acting on it runs or a
  look-again pass is pending; `ready` when a result exists; `kept` / `discarded` from the proposal's final status. It
  is derived, not stored. While it reads `cooking` a small "cooking" marker shows on the design at place 1 (D66).

## 19. Variations

- The guide asks for the markup of REQ-230.2. `design/variations.rs::check(after_bytes) -> VariationShape` uses
  `source_map::variants()`: exactly one wrapper element with `data-ps-variants`, whose element children are exactly
  three elements with `data-ps-variant` 1, 2 and 3 (any order). Anything else is `NotVariations` and the result is
  ordinary with "No variations found".
- Views: `ProposalAfter { variant: Some(n) }` serves the after bytes with the wrapper element replaced by alternative
  `n` (served copy only). The result bar switches `variant` by registering the next view (registration is cheap and
  views end with their frame).
- `keep_design_variation(proposal_id, proposal_version, variant)`: refused while a turn of the context runs ("The
  agent is still cooking"). In the mutation lane: read the private copy's file, check its bytes are the proposal's
  after object for that file, replace the wrapper with alternative `n`'s **content** in the copy (removing its
  `data-ps-variant` attribute and the wrapper), re-derive the pending proposal through the existing derivation
  (`agent/workspace.rs`; a new proposal version, same identity rules), then accept it. Whether the accept needs the
  change card follows §18 (other files). No agent turn runs (D36).
- The look-again pass of a variation result captures each alternative (§10), so the agent compares all three.

## 20. Canvas

- **Parsing.** `design/canvas.rs` parses with `serde_json` into typed values: `Canvas { nodes, edges, peerspec:
  Option<CanvasMeta>, extra }`, `Node { id, kind (group | file | other), x, y, width, height, label, file, subpath,
  color, extra }`, `Edge { id, from_node, from_side, to_node, to_side, label, peerspec: Option<EdgeMeta>, extra }`;
  `extra` is a `#[serde(flatten)] Map<String, Value>` on each value so unknown fields survive a write (REQ-231.2).
  Positions are integers in the JSON Canvas convention; non-integer numbers are accepted and rounded on write. Node
  ids are unique; edges to unknown nodes are reported and drawn as "missing screen". Limits from §16.
- **Writing.** Pretty JSON with two-space indentation and a final newline; key order follows `serde_json`'s map
  (sorted, Q11). Only `design/arrange.rs` writes canvases (§22); agents write them as any text file. A new section
  is inserted before every other node (JSON Canvas draws nodes in array order, first at the bottom); new screens and
  steps are appended. File nodes use paths relative to the canvas's specification folder; Obsidian resolves them
  from the vault root, so a canvas opened in Obsidian shows its screens only when the vault is that folder (ADR-007).
- **Opening.** `open_canvas(specification_id, relative_path) -> CanvasDocument`: the parsed canvas with each file node
  resolved to `{kind: Design | DesignSystemGallery | NotFound | NotADesign, revision}` (REQ-231.3), the start node, and
  the design system's Components section when its screens link the system (§23). A parse error returns the error and
  its line and column; the reader opens Source.
- **Canvas map** for the agent (REQ-231.5): one text block listing sections with their screens (file, state, size),
  then steps (`from-screen › “start element” → to-screen: label`), at most 8 KiB, truncated with a count.
- **Surface.** `CanvasSurface` positions screens in a stage transformed by `translate` and `scale`; each live screen is
  a `ScreenFrame` (an iframe at its node size, scaled with the stage). `CanvasOverlay` is an SVG and HTML layer outside
  the scaled stage that draws labels, steps, outlines, handles and section titles at constant screen size by mapping
  stage coordinates through the transform (REQ-232.2). Step paths start at the start element's box from
  `stepBoxes`, else the node's side, and end at the target node's side, routed as one cubic curve.
- **Live screens and pictures (D41).** A screen is live when its on-screen width is at least 160 px and it intersects
  the viewport with a margin of one viewport; at most 12 live screens at once, nearest the viewport centre first.
  Others show `canvas_picture(view source, size)`, a PNG in the app's cache directory
  (`cache/design-pictures/<digest of path, revision, state, size>.png`) served through the asset protocol; when absent,
  the host renders it in the background (§11) and the screen shows its name and size meanwhile. Pictures are a cache:
  never evidence, never synced, evicted oldest first above 256 MiB.
- **Open screen.** Focus mode (REQ-232.4) is interface state: the stage fits the node, other screens get 25 % opacity
  and no pointer input, and the design bar shows "‹ Canvas", the screen's name and file, a state menu (states the
  canvas names for that file, plus "Default") and the size control, which changes the node's size only after an
  explicit "Save size to canvas" (an arrangement edit).

## 21. Play

- `PlayOverlay` covers the canvas area with a dark backdrop and shows one live `ScreenFrame` at the largest scale that
  fits, with the flow's screens named above it (the section of the current screen), Restart and Close.
- The interface sends `setTool play` and `setSteps` with the steps leaving the shown screen. The probe reports
  `stepClicked` (the click hit an element matching a step's selector, or inside it) or `missed`; on `missed` the
  interface sends `outline` with the offsets of the step elements for 600 ms (no animation under Reduce Motion).
- A step without `peerspec.from` cannot be clicked; Play lists it under the frame as "‹label› →" buttons so every
  step stays reachable.
- Nothing is written; Play ends with Esc or Close and restores the canvas transform.

## 22. Own changes and arranging the canvas

- **Writing (D40, D44, ADR-008).** Direct edits (§25), tweaks, arrangement edits, undo, redo and restores are
  **own changes**: `own_changes.rs::write_own_change(specification_id, relative_path, expected_revision, after_bytes,
  OwnChangeRecord { kind, summary, undoes })` runs in the mutation lane with the person taken from the core's
  identity (the host's own person; guests make no own changes, D60), never from the interface. It refuses when the
  file is not at `expected_revision` (`DocumentChanged`), when a result of that file shows (`ResultShown`, D51) or
  when the file is outside the person's specification (`OutsideSpecification`). It installs the after object, and in
  one writer transaction inserts an `own_change_operations` row (state `preparing`, the journal naming the before and
  after objects) and takes the specification's reservation; then writes the file through the filesystem-step journal
  that acceptance uses (staging in `.peer-spec/<operation>/`, verified replace); then, in one transaction, appends
  the local history entry (§26), releases the reservation and **deletes** the operation row. No proposal, message or
  change card is created.
- **Operations and reservations.** Acceptance's `source_operations` row names a proposal
  (`proposal_id NOT NULL`, `review/persistence.rs:30-38`) and is kept as evidence; own changes do not touch it. They
  use their own table, like `creation_operations`:

```sql
CREATE TABLE own_change_operations (
  id TEXT PRIMARY KEY,
  specification_id TEXT NOT NULL REFERENCES specifications(id),
  relative_path TEXT NOT NULL,
  person_id TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('preparing', 'interrupted')),
  record TEXT NOT NULL,          -- JSON OwnChangeRecord, appended as the history entry on completion
  journal TEXT NOT NULL,         -- filesystem steps, as source_operations.journal
  diagnostic TEXT
);
```

  The row exists only while the write runs or waits for recovery, so no settled row keeps object digests (local
  history's clearing and limits can free them, §26). `source_reservations` is rebuilt with `operation_id` nullable
  and a new `own_change_operation_id REFERENCES own_change_operations(id)`, `CHECK ((operation_id IS NULL) <>
  (own_change_operation_id IS NULL))`, so a proposal acceptance and an own change never run on one specification at
  once; existing rows copy unchanged. Recovery (`recovery.rs`) marks an unfinished row `interrupted` at start-up and
  offers the recovery blocker's Complete (finish the steps, append the entry), Revert and Abandon (no entry); each
  deletes the row. T3.1 checks that the journal steps for own changes name only the two objects.
- **Undo and redo.** `undo_own_change(entry_id)` checks the entry is the person's own change (or restore) of that
  file, not undone, and that the file is at its after digest, then writes its before bytes as an own change of kind
  `Undo` with `undoes = entry_id`; `redo_own_change(entry_id)` writes the after bytes of an undone entry as kind
  `Redo`. Refused with "Changed since; use Version history" or, when the entry was dropped or cleared, "No longer in
  history". The stack itself is the interface's (§14). Guests are refused (D49).
- `design/arrange.rs::arrange_canvas(specification_id, relative_path, expected_revision, ArrangeEdit) ->
  OwnChangeReceipt` with `ArrangeEdit = MoveNode { id, x, y } | ResizeNode { id, width, height } | AddSection {
  label, x, y, width, height } | AddScreen { file, subpath, x, y, width, height } | AddStep { from_node, to_node,
  selector, fragile } | RemoveNode { id } | RemoveStep { id } | SetStart { node } | Batch(Vec<ArrangeEdit>)` (≤ 200
  entries). It reads the canvas at `expected_revision` (else `CanvasChanged`), applies the edit to the parsed value,
  serialises the canvas (§20) and writes it with `write_own_change` (§22). While an agent proposal that changes the
  canvas file is pending, `arrange_canvas` is refused (`ProposalPending`: "Keep or discard the agent's change first"),
  since a write-back rewrites the whole file.
- **Step selectors.** `AddStep` takes the selector from the element's source: `#id` when it has an `id`, else
  `[data-id="…"]`, else `structural_selector(offset)` marked `fragile` (stored as `"peerspec": {"from": "…",
  "fragile": true}`); the step label says "start element may move" while fragile.
- **Gestures.** Moves and resizes are saved on pointer release, not during the drag; a section drag moves the screens
  inside it in one `Batch`.
- Agents changing a canvas go through their proposals as for any file; the canvas result bar (REQ-238) uses the
  proposal's two sides with `open_canvas` on each.

## 23. Design system

- **Location (Q10, proposed).** The project names one specification as its design system (`design_system =
  "<specification id>"` in the project's settings, stored with the project's other settings; T7.1 settles the exact
  home and the setting's UI: "Use as design system" in the menu of a specification that holds designs, D67). Its folder holds `tokens.css`,
  `components.js` (custom elements) and `gallery.html` (one state per component, fragment `#‹component›`). Screens of
  other specifications link them through relative project paths (D18). Requests on the design system are discussions
  of that specification, so its agents edit its own private copy (SPEC-016 unchanged).
- `design/system.rs::design_system(project) -> Option<DesignSystem>`: the specification, its three files' revisions,
  the components (names from `customElements.define("‹tag›"` calls found by a bounded text scan of `components.js`,
  each with its gallery fragment when the gallery has an element with that `id`) and the tokens (custom properties of
  `tokens.css`).
- **Usage.** For a canvas, `open_canvas` adds per component the screens of the open specification's canvases whose
  source uses its tag (`source_map::custom_element_tags`), and marks the Components section present when any screen
  links `tokens.css` or `components.js`.
- **Components section.** Interface-only grouping placed after the canvas's own sections (not written to the
  canvas): one `ScreenFrame` per component, the gallery at its fragment, label "‹component› · used on ‹n› screens";
  a Tokens frame shows the tokens as swatches and samples (rendered by the interface from the tokens list, not a
  design frame).
- **Component actions.** One request belongs to one specification (D52). Edit selects the component's frame and
  opens the dialog there (a request on the design system's specification, its gallery, action `ComponentEdit`); Use
  here is a request on the screen (`ComponentUse`). **Deferred (D61):** Turn into component (two requests, first
  `ComponentCreate` on the design system, then `ComponentUse` on the screen once the first is kept, since the agent
  cannot edit another specification's files) and Add ▸ Component… (a `ComponentCreate` request on the design system);
  neither action is in the schema list of §8.
- **Review across specifications — deferred (D61).** The change card of a design-system proposal adds a "Screens using it" Rendered
  tab: for each screen of the open specification's canvases that uses a changed component or links a changed file,
  `ProposalBefore`/`ProposalAfter` views of that screen (the design file is Live, the design-system files come from
  the proposal, §4).
- **Start a design system — deferred (D61).** A request (action `StartDesignSystem`) to a new specification created by the existing
  new-specification flow; the guide asks the agent to extract tokens and components from the project's frontend files
  or from the open canvas's screens. After acceptance the person chooses "Use as design system".
- **Tweaks on a canvas** list `tokens.css`'s properties and preview them in every live screen that links it.

## 24. The selection dialog

- `SelectionDialog` wraps the existing `CommentComposer` (SPEC-015) rather than copying it: the composer gains an
  optional `aside` slot (the `ToolStrip`, laid out to its right inside one dialog surface, 420 + 140 px; below the
  composer when the frame is narrower than 600 px) and an optional `design` prop `{draftId, selection}` that the
  composer passes to `composer_state` and to its submission. With `design`, Send calls `submit_design_request`
  instead of `submit_and_act`; everything else (To chip, model choice, attachments, Escape cancels, `ComposerSession`
  owning the text) is the composer's own.
- The inline draft is created by `beginInlineDraft` on the selection's anchor when the person starts typing (as in
  comment anywhere), so an empty dialog leaves no draft. **Another place** moves the field's text into the design
  draft as the place's words (`save_design_draft`), clears the field (the transient inline draft is deleted as today)
  and keeps the place outlined; a reopened place loads its words back into the field.
- **Focus (C1).** The field takes the focus when the dialog opens from a person's click or Area; tool keys
  work after Esc or with the focus outside the field. Enter sends, Shift+Enter is a new line (the composer's rule).
- **Starters.** `Starters` shows three buttons under the field while it is empty, from a fixed table per selection
  kind in the interface (presentation text only; the request carries the words, not a starter id).
- **Tool strip.** `ToolStrip` lists the actions of REQ-179.8 as a vertical toolbar (`role="toolbar"`,
  `aria-orientation="vertical"`, arrow-key navigation). Style opens the `PropertiesPanel` (§25); Text opens the
  `TextField`; More opens a menu (Add states, Fill with realistic content, Check at other sizes, Link to screen, Remove; Match
  and Ask in chat instead are cut, D58).
- **Placement.** Under the selection's box, inside the visible design area, flipping above when there is no room; on
  a canvas it follows the selection through pans and zooms and hides while the selection is out of view.

## 25. Direct edits

- **Panel.** `PropertiesPanel` docks at the right edge of the design area (280 px; over the design below 900 px
  window width), opened by Style or `Ctrl+\` / `Cmd+\`, and follows the selection. Sections: Text (font family, size,
  weight, line height, colour), Fill (background), Layout (padding, margin, gap; width and height left the panel, D58),
  Corners; and the actions Duplicate (no shortcut) and Remove (Move up and Move down are cut, D58). Token choices come from `custom_properties()` by kind and name
  (colour tokens; lengths named like `--text-*`/`--font-size-*` for sizes, `--radius*`/`--corner*` for corners,
  `--space*`/`--gap*`/`--pad*` for spacing; `--font*` for families) and appear first; font families also list the
  `font-family` values the design's stylesheets declare and `@font-face`/Google Fonts families it loads, then the
  generic families. A mixed value across several elements shows "Mixed".
- **Text.** `TextField` is an app input placed over the element's box (font size scaled), filled with the element's
  source text; Enter or blur applies, Esc cancels. The element must be text-only in the file (`source_map`: no child
  tags between its start and end tag) and not a raw-text or escapable raw-text element (`script`, `style`, `title`,
  `textarea`); character references are decoded for editing and the result is written with `&`, `<` and `>` escaped
  and U+00A0 as `&nbsp;`.
- **Unwritable tokens.** Tweaks and the panel list a token declared outside the specification and the design system
  read only, with "Defined outside this specification".
- **Core.** `design/edit.rs::apply_design_edit(specification_id, relative_path, expected_revision, DesignEdit) ->
  OwnChangeReceipt` with `DesignEdit = Text { offset, text } | Style { offsets, property, value } | Remove { offset }
  | Duplicate { offset } | Token { name, value }` (`Size` and `Move` are cut, D58):
  - `offset`s must be start tags of `expected_revision` (`element_at`) and not stand-ins; properties are from the
    D45 list; values are a `var(--token)` of a declared property or a CSS value of at most 200 characters without
    `;`, `{`, `}`, `<` or `\`. A value may contain only the quote character the `style` attribute is not delimited
    with (a font family with spaces is written in that quote: `font-family: 'Inter Tight'` inside `style="…"`); an
    unquoted attribute is rewritten double-quoted.
  - `Style` parses the `style` attribute's declarations (a small tokenizer for `prop: value;`), replace or
    append the property, and rewrite only the attribute's value (adding `style="…"` after the tag name when missing).
  - `Remove` deletes the element's full range and, when the range is alone on its lines, those lines' indentation and
    line break; `Duplicate` inserts a copy of the full range after it with the same indentation.
  - `Token` replaces the value of `--name:` in its declaring rule: the design's inline `<style>`, a stylesheet inside
    the specification, or the design system's `tokens.css` (then the own change is in the design-system
    specification); elsewhere `TokenOutside`.
  - The result is written with `write_own_change` (summary from the edit: "Text “Pay €128.40” → “Place order”",
    "background → --accent", "Removed Card “Lime”"). The interface reloads the view from the change notice.
- **Previews.** Sliders and Tweaks preview through the probe's `preview`/`applyTweaks` while being changed and write on
  release; a refused write reverts the preview and shows the reason.

## 26. Local history and Version history

Modelled on IntelliJ's and VS Code's local history (research §7): a store on this device, separate from the evidence
the app keeps permanently, limited and clearable.

```sql
CREATE TABLE local_history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  specification_id TEXT NOT NULL,
  relative_path TEXT NOT NULL,
  recorded_at TEXT NOT NULL,          -- UTC, RFC 3339
  local_day TEXT NOT NULL,            -- the device's local date when recorded, for the 5-day rule
  kind TEXT NOT NULL CHECK (kind IN ('OwnChange', 'Undo', 'Redo', 'Restore', 'AgentChange')),
  person_id TEXT,                     -- own changes (the host's person; guests make none, D60)
  proposal_id TEXT, conversation_id TEXT,   -- AgentChange: the accepted proposal and its discussion
  summary TEXT NOT NULL,              -- ≤ 200 chars
  before_digest TEXT,                 -- NULL when the file was added
  after_digest TEXT,                  -- NULL when the file was deleted
  undoes INTEGER                      -- Undo/Redo: the entry it inverts
);
CREATE INDEX local_history_document ON local_history (specification_id, relative_path, id);
```

- **Recording.** `own_changes` appends own-change entries (§22). Every acceptance of an agent proposal appends one
  `AgentChange` entry per changed text file in the transaction that completes it: Accept, per-block accepts, Keep,
  auto-approve and queued applications all end in `review`'s completion, which calls `local_history`; reverts of an
  applied proposal and peer publications accepted on the host are recorded the same way (REQ-239.5). A rename records
  the new path with the old path in the summary. Nothing is recorded for a specification shared to this device as a
  guest (D49).
- **Retention (D48).** After each append, for that document: keep the entries whose `local_day` is among the 5 most
  recent distinct `local_day`s of the document, and at most the newest 100; delete the rest. Store-wide, keep the sum
  of the distinct objects referenced by local history and by nothing else within **256 MiB**, deleting the oldest
  entries across documents first. Storage maintenance runs the same rules at start-up. Objects referenced by local
  history join `REFERENCE_QUERIES`; once an entry is gone its objects are swept unless a proposal, anchor, attachment
  or capture still uses them (own changes keep no other reference, §22).
- **Clearing.** `clear_local_history(Scope::Document { specification_id, relative_path } | Scope::All)` deletes the
  entries in one transaction and returns the size it frees; maintenance sweeps the objects. What remains after a
  clear: the file itself, accepted proposals and their objects (evidence), discussions and change cards; the undo
  stacks of open documents become disabled ("No longer in history"). Settings → Storage gains a
  "Local history" row with its size and **Clear history…** (confirmation), next to the existing categories.
- **Reading.** `version_history(specification_id, relative_path) -> VersionHistory`: the kept entries newest first
  (kind, person or agent and model from the proposal, discussion id, time, summary, whether both objects are still
  stored) and the oldest kept version (the oldest entry's before side). Grouping (REQ-240.1) is presentation: the
  interface groups consecutive own changes of one person within 10 minutes.
- **Preview.** Selecting a version registers a `HistoryVersion` view (§4); a canvas version opens `open_canvas` on
  those bytes in a read-only `CanvasSurface` with live screens.
- **Restore.** `restore_version(specification_id, relative_path, entry_id, side, expected_revision)` reads that
  version's bytes and writes them with `write_own_change` (kind `Restore`, summary "Restored ‹time›"). Refused when
  the bytes are missing or the file changed.
- `VersionHistoryPanel` ("Version history", opened by **Version history…** in the Design menu or Ctrl/Cmd+Shift+H, D62;
  named apart from the agent's Edit history) docks where the properties panel does (they share the slot); its ⋯ menu holds Clear history…; in a
  version view the design bar shows "Viewing ‹time›", Restore this version and Back to current, and the selection
  tools are disabled. Restore is disabled while the screen shows a result (D51). On a guest's replica Version history…,
  Undo and Redo are not shown.
- Local history is generic over text documents (D47); only designs and canvases show the panel in this
  specification.

## Changes from the first draft (2026-10-22)

The request bar, numbered marks with notes and the Select/Text tools are replaced by the selection dialog, places,
the tray and direct edits (§8, §14, §24); the Draw deferral is replaced by Area and Sketch; results show in place
(§18, §19); canvases, Play, arranging and the design system are added (§20–§23). The core contracts of the first draft
(views, policy, source map, anchors, look-again, collaboration) are kept and extended; pictures became message
attachments and collaboration a capability (second review, D50–D54). Direct edits write the file at once without the agent (§25), and every own change and accepted agent change is
kept in a limited, clearable local history on the host (§22, §26).

On 2026-10-25 a product review (D58–D66) cut Match, Sketch, Hand, the Overlay review mode, resize handles, Move
up/down and Ask in chat instead (§6, §8, §24, §25), deferred standalone export (§12) and the design-system extras
(§23), removed guests' direct edits and the `OwnChange` command (§13, §22), changed the result bar to Keep, Discard,
Try again and Changes with canvas results on the same bar (§18), moved Version history into the Design menu (§14,
§26), moved Design a screen… to increment 2 and added the design surface fit rules (§14).
