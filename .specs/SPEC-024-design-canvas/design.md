# SPEC-024 design

Status: **Draft for review (2026-10-22), revised after the independent review.** [Requirements](requirements.md)
decide behaviour; this file records where the work lives, the contracts it changes and the shapes proposed. Facts and
sources: [evidence/research.md](evidence/research.md). Decisions with alternatives: [adrs/](adrs/).

## 1. Visual reference

[design/proposal.html](design/proposal.html) for density, the design bar, marks, request bar, full screen and the
rendered change card. Ignore its Use/Move/Draw tools, Comment/Ask/Edit modes and the missing split button. Controls
reuse `desktop/src/components` (`Button`, `MenuButton`, `SegmentedControl`, `Tooltip`, `Switch`, popovers) and the
split-action pattern of `AgentRequestCard.tsx:41-77`; icons come from the vendored Phosphor set and are recorded in
`desktop/DESIGN.md`. Sentence case; arrow cursor on buttons; disabled control plus tooltip, no hint text.

## 2. Ownership and contracts

| Area | Owner | Location | Change |
|---|---|---|---|
| Document kind | core | `domain.rs`, `files.rs` | `DocumentKind::Design` for `.html`/`.htm`; `DocumentKind::is_text()` replaces the repeated byte-level `Markdown \| SourceText` gates (§3). |
| Source map | core | new `design/source_map.rs` | HTML tokenizer with byte offsets, element ranges, served copy, custom properties, changed elements (§5, ADR-001). |
| Views and file serving | core | new `design/views.rs` | View registry, file resolution, policy string, trust and guest rules, blocked accounting (§4). |
| Design message protocol | core | new `design_protocol.rs` → generated `renderer/design/protocol.json` | Closed frame↔host message list, limits, `check_design_message` (§6). |
| Element anchors | core | `anchors.rs`, new `anchors/element.rs` | `AnchorKind::Element`, landmarks and scope, relocation fallback (§7). |
| Design drafts and requests | core | new `design/requests.rs`, `conversations.rs`, `agent/submission.rs`, `storage.rs`, `storage_maintenance.rs` | Durable design drafts, `submit_design_request`, posted requests and images (§8). |
| Message actor | core | `conversations/actor.rs`, `collaboration/protocol/events.rs` | New `Actor::PeerSpec` (stored `peer-spec`) for look-again messages; bindings and replication (§10). **Contract change.** |
| Settings file | core | the settings file's owning module (`settings.toml`) | New `[design]` section with `look_again` (§10). **Format change**; no migration (the app has no users). |
| Shared encoding | core | new `encoding.rs` from `collaboration/invitation.rs:184-197,383` | One base64 codec with standard and URL alphabets; the invitation code moves to it. |
| Agent context and images | core | `agent/capture.rs`, `agent/continuity.rs`, `agent/providers/{codex,claude,acp}` | `peerspec_design_request` and `peerspec_design_guide` entries; images in the capture; native image input (§9). |
| Look-again pass | core + host | new `design/look_again.rs`, `agent/follow_ups.rs`, `agent/runner.rs`; host `design_capture/` | State, deferred settle, one follow-up turn (§10, ADR-004). |
| Capture | host | new `crates/peer-spec-desktop/src/design_capture/{mod,cef,macos}.rs`, `app_windows.rs` | Region capture of the main window; off-screen render window registered as an application window (§11, ADR-002). |
| Design protocol scheme | host | `content/` (new `design.rs`), `lib.rs`, `tauri.conf.json` | `peerspec-design` scheme; window `frame-src`; window `img-src` gains the asset origin for thumbnails (**window CSP change**). |
| Open in browser | core + host | `references.rs` (checked path), `external_launch.rs` | New `ShellAction::OpenInBrowser(path)` resolving the default web browser per OS (§14). |
| Standalone export | core + host | new `design/standalone.rs`; host save dialog (`rfd`) | Embedding; `ureq` with `webpki-roots` (D23, D26); licence policy change (§12). |
| Rendered review data | core | `review/`, `design/source_map.rs` | Proposal views; changed-element offsets. |
| Collaboration | core | `collaboration/share.rs`, `collaboration/protocol/{command,replication,frame,hello}.rs`, `collaboration/hosting/authority.rs` | Shared design requests, guest image upload, disclosed images, `PROTOCOL_MAJOR` 2 (§13). **Contract change.** |
| Design UI | desktop | new `desktop/src/features/design/` | `DesignSurface`, `DesignBar`, `RequestBar`, `DesignButton`, `SizeMenu`, `TweaksPopover`, `MarkOverlay`, `BlockedRequests`; reader integration in `DocumentReader.tsx`, `ReaderControls.tsx`, `app/DocumentBar.tsx`. |
| Rendered review UI | desktop | `features/review/ChangeCard.tsx`, `FullReviewDialog.tsx`, new `features/design/RenderedReview.tsx` | Rendered display. |
| Probe | renderer assets | new `renderer/design/probe.js` (compiled into the host like the renderer) | Hit testing, boxes, styles, previews, ready and blocked reports. |
| Docs | — | `docs/features/reader.md`, `discussions.md`, `agent-and-proposals.md`, `collaboration.md`, `README.md`; `scripts/e2e/README.md`; `desktop/DESIGN.md` | Per increment. |

Dependency direction: `design/*` uses `files`, `anchors`, `storage`, `digest`, `encoding`; `agent/*` and `review/*`
use `design/*`; `design/*` never calls the agent. The host calls the core for every byte it serves or stores. Every
contract change above is covered by the matching tests (wire shapes, upgrade, protocol) in its task.

## 3. Document kind

- `DocumentKind::Design` serialises as `"Design"` (bindings regenerate). `files::kind` maps `html|htm`.
- `DocumentKind::is_text()` returns true for Markdown, SourceText and Design and replaces the byte-level gates:
  `reader.rs:457` (`require_text_document`), `lib.rs:643` (`source_snapshot_with_cancellation`),
  `agent/workspace.rs:1127,1183` (derivation), `review.rs:527` (`peer_edit_path`), `references.rs:423`. Designs get the
  null-byte check SourceText gets today (`lib.rs:665`, `reader.rs:518`).
- Gates that accept `Markdown | SourceText` for new-specification creation and specification references keep
  **excluding designs** and keep their explicit lists: `review/creation.rs:285-287`, `agent/new_specification.rs:176`,
  `spec_references.rs:500` (an exhaustive `match`: `Design` joins the `Image | Unsupported => None` arm) and
  `spec_references.rs:522`. Markdown-only filters stay: `agent/new_specification.rs:94`, `spec_references.rs:446,536`,
  `review/persistence.rs:498` (`after_html`), `review/presentation.rs` (`place_inline`).
- `read_document` returns the text for Show source; the reader shows Design with `DesignSurface` in Read and
  `SourceView` in Source. Catalog discovery still requires a Markdown file in the folder.

## 4. Design protocol and views

**Scheme.** `peerspec-design`, served as `http://peerspec-design.localhost` on CEF and `peerspec-design://localhost`
on macOS. Added to `frame-src` in `tauri.conf.json` (`csp` and `devCsp`). Answers application windows only
(`app_windows::is_application_window`, which also admits the look-again capture window, §11).

**Views.** The core registers a view and returns an unguessable 128-bit id:

```rust
/// One rendering of a design. Ends when its frame closes (`end_design_view`) or the app stops.
pub enum DesignViewSource {
    /// The file on disk at `expected_revision`; a reload registers a new view.
    Live { expected_revision: String },
    ProposalBefore { proposal_id: String },
    ProposalAfter { proposal_id: String },
    /// The agent's private copy of a run's context (look-again pass only).
    AgentCopy { run_id: String },
}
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

The frame URL is `/<view_id>/<project-relative path of the design>`. Relative references resolve inside the
`/<view_id>/` prefix; the protocol strips it, normalises the rest as a project-relative path (no `..` above the
root, no absolute or drive paths, no backslashes, length ≤ 4096), refuses names `files::skipped` skips in any
segment, and resolves bytes:

| Source | Design file | Other files |
|---|---|---|
| Live | Read from disk; refused if its digest is not `expected_revision`. | Read from disk under the project root (verified read, no link following, ≤ 20 MiB). On a guest: under the replica's specification folder only (D29), else refused as "not shared". |
| ProposalBefore/After | The proposal's recorded object for that side. | The proposal's object when the proposal contains the file, else Live. |
| AgentCopy | The run's private copy (`agent-workspaces/<context>/specification/`). | The copy when inside the specification folder, else Live. |

**Navigation (REQ-173.4).** Iframes are blocked by `frame-src 'none'` and connections by `connect-src 'none'`, so a
request for an HTML path other than the view's design can only be a navigation of the frame. The protocol answers
any request for a path ending in `.html` or `.htm` other than the design, and any request whose `Sec-Fetch-Dest` is
`document` or `iframe` other than the design, with **204 No Content**, which Chromium and WebKit do not commit as a
navigation; T1.3 verifies this on CEF. As a backstop that needs no timer (timers are throttled in hidden and
off-screen frames), the interface counts the iframe element's `load` events, which fire in the parent for every
committed navigation, also cross-origin: a `load` that the interface did not start (by registering or reloading the
view) means the frame left its design, so the interface re-registers the view, reloads the design and lists
"Navigation blocked". Every refusal is counted on the view with path and reason; CSP violations are reported by the
probe (§6). Both lists are capped at 50 entries per view.

**Untrusted projects (D24).** The frame's sandbox attribute is empty (no `allow-scripts`), so neither the design nor
any page it navigates to runs script, and no probe is injected. Links are not intercepted: a link to another design
gets 204 and does nothing, any other navigation is undone by the `load` backstop above and listed. The note "Scripts
are off until you trust this project" says links and tools need trust.

**Served copy.** The design file is served transformed (ADR-001): each start tag gains `data-ps-at="<byte offset>"`
(offset of its `<` in the original bytes), and `<script src="/<view_id>/__peerspec/probe.js"></script>` is inserted
as the first node of `<head>` (or before the first element if there is none), so it runs before the design's
scripts. The file on disk is never changed. Open in browser and Save as standalone use the original bytes.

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
`allow-scripts` and the probe is not injected: the design is shown statically with no marks, Select, Text or Tweaks (the design bar's tools are disabled with "Scripts
are off until you trust this project"; sizes and full screen still work). `'unsafe-eval'` lets in-browser compilers
that mocks use (Babel standalone, Tailwind's play script from jsdelivr) work (D25 accepts the risk). The frame
element is `<iframe sandbox="allow-scripts" referrerpolicy="no-referrer">`.

## 5. Source map (core)

`design/source_map.rs` tokenizes the bytes (UTF-8, ≤ 2 MiB) following the HTML tokenizer states the map needs: data,
tag open/name/attributes with quoted and unquoted values, comments, `<!DOCTYPE>`, CDATA in SVG/MathML, raw text
(`script`, `style`, `xmp`, `iframe`, `noembed`, `noframes`, `noscript`), escapable raw text (`textarea`, `title`) and
`plaintext`. Per start tag it records the offset, end of the start tag, tag name, `id`, classes, whether void or
self-closing, and the matching end tag found with a name stack (an end tag closes the nearest open element of that
name; unmatched elements end where their parent ends). It does not build the browser's tree; the browser's own tree
carries the offsets (ADR-001).

Outputs: `element_at(offset) -> Option<SourceElement>` (refuses non-start-tag offsets, REQ-189.2); lines for a range;
the served copy; `custom_properties()` (declarations of `--*` in rules whose selector is exactly `:root` or `html` in
inline `<style>` blocks and in project stylesheets linked by `<link rel=stylesheet>`, first 64); and
`changed_elements(before, after) -> {before: Vec<offset>, after: Vec<offset>}` (innermost elements whose full range
intersects a changed region of the existing `similar` line diff, capped at 200).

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
| `pick` | offset, place reason (`Own`, `ScriptMade`, `BrowserAdded`), own path (≤ 32 steps), text excerpt (≤ 200 chars), box, styles (D15 list), role, name (≤ 200 chars) |
| `boxes` | up to 24 `{mark, offset, box, visible}` after resize, scroll or mutation |
| `textEdited` | offset, old text, new text (≤ 4 KiB each) |
| `properties` | computed values of the listed custom properties |
| `blocked` | up to 50 `{kind, url (≤ 2048), directive}` from `securitypolicyviolation` |
| `link` | target URL (≤ 2048), kind (`fragment`, `design`, `other`) |
| `scroll` | x, y (review scroll sync) |
| `key` | Esc, F6, F11 and primary-modifier combinations always (as the renderer forwards Esc, F6 and shortcuts today, `renderer/hosts/tauri.js:430-457`); `s`, `t`, `c`, `a`, `[`, `]`, `Delete`, `Backspace` only while a tool is active |

| Host → frame | Payload |
|---|---|
| `setTool` | none, select, text |
| `setMarks` | up to 24 offsets (for boxes; numbers are drawn by the host) |
| `applyTweaks` | name → value (≤ 64) |
| `revertPreviews` | — |
| `outline` | changed offsets (review) |
| `scrollTo` | x, y |
| `measure` | request a `ready`/`boxes` report |

Accessible role and name are computed by the probe from markup: explicit `role`, else the implicit role of the tag
(button, link with `href`, heading level, textbox, checkbox, img, list, listitem, navigation, main, …); name from
`aria-labelledby`, `aria-label`, `alt`, associated `<label>`, `title`, then trimmed text content. It is an
approximation, labelled `computed_by: "Peer Spec"` in the agent context.

Marks and discussion markers are drawn by the interface in an overlay above the frame (`MarkOverlay`), positioned from
`boxes` and the frame's scale, so the window capture includes them and the frame cannot draw fake numbers into the
app. Discussion markers for designs come from the design discussions' anchors (resolved by the core), not from the
renderer's span-based pins and tether (`discussionPins.ts`, `anchoredSpans.ts`), which stay Markdown-only; the
Discussions panel's ordering uses each discussion's first-mark offset.

## 7. Element anchors

```rust
pub enum AnchorKind { Passage, WholeDiagram, Element }

/// Landmarks that identify an element when its start tag's text moved or changed (D22).
pub struct ElementLandmarks {
    /// `Element` for a marked element; `WholeDesign` for a request without marks (D28), anchored on the first start tag.
    pub scope: ElementScope,
    pub tag: String,               // lowercase
    pub id: Option<String>,
    pub classes: Vec<String>,      // ≤ 16
    pub path: Vec<String>,         // "tag#id.class" steps from the root, ≤ 32
    pub text_excerpt: String,      // ≤ 200 chars, whitespace collapsed
    /// Set when the marked element has no place of its own; this anchor is its nearest source element.
    pub stand_in: Option<StandIn>,
}
pub enum ElementScope { Element, WholeDesign }
pub struct StandIn { pub reason: StandInReason, pub path: Vec<String>, pub text_excerpt: String }
pub enum StandInReason { ScriptMade, BrowserAdded }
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
  start tag of the new revision. Bounded at 4096 elements and 50 ms like `anchors/edited.rs`.
- The full element range for the agent (REQ-182.4) comes from `source_map` at the attached revision.

## 8. Design drafts, requests and images

Inline discussion drafts are transient until their text is non-empty and are deleted when it is cleared
(`discussions.rs:139-200`, `conversations.rs:805-813`); a design draft must outlive both (REQ-178.3). So design
drafts are their own durable record, and a sent request is attached to the posted **message**, not to a draft.

**Schema.** One upgrade appended to `UPGRADES` (schema 37 at the time of writing; the next free number when built),
new tables only, no rebuild, following the existing tables' conventions (no `STRICT`, no `ON DELETE CASCADE`;
deletion is explicit in the owning code). Older builds refuse the upgraded store (`SCHEMA_VERSION` rule); no data is
converted.

```sql
-- Unsent work: one per person (this device) and design.
CREATE TABLE design_drafts (
  id TEXT PRIMARY KEY,
  specification_id TEXT NOT NULL,
  relative_path TEXT NOT NULL,
  revision INTEGER NOT NULL,          -- bumped by every save and image attach; idempotency key
  source_revision TEXT NOT NULL,      -- the design revision the marks' anchors hold
  body TEXT NOT NULL,                 -- the message, may be empty (D28)
  preferences TEXT NOT NULL,          -- JSON ComposerPreferences: to, model, automatically_apply_edits
  visibility TEXT NOT NULL CHECK (visibility IN ('everyone', 'only_me')),
  viewport_width INTEGER NOT NULL, viewport_height INTEGER NOT NULL, size_name TEXT,
  tweaks TEXT NOT NULL, blocked TEXT NOT NULL, loaded_paths TEXT NOT NULL,
  look_again INTEGER NOT NULL CHECK (look_again IN (0, 1)),
  UNIQUE (specification_id, relative_path)
);
-- Sent requests: one per posted message.
CREATE TABLE design_requests (
  message_id TEXT PRIMARY KEY,
  relative_path TEXT NOT NULL, source_revision TEXT NOT NULL,
  viewport_width INTEGER NOT NULL, viewport_height INTEGER NOT NULL, size_name TEXT,
  tweaks TEXT NOT NULL,          -- JSON [{name, before, after}], ≤ 64
  blocked TEXT NOT NULL,         -- JSON [{kind, url, reason}], ≤ 50
  loaded_paths TEXT NOT NULL,    -- JSON [project-relative path], ≤ 256 (REQ-185.1)
  look_again INTEGER NOT NULL CHECK (look_again IN (0, 1)),
  no_screenshot_reason TEXT
);
-- Marks of a draft (owner_kind 'Draft', owner_id design_drafts.id) or of a sent request ('Message', message_id).
CREATE TABLE design_marks (
  owner_kind TEXT NOT NULL CHECK (owner_kind IN ('Draft', 'Message')),
  owner_id TEXT NOT NULL,
  number INTEGER NOT NULL CHECK (number BETWEEN 1 AND 24),
  kind TEXT NOT NULL CHECK (kind IN ('Select', 'Text')),
  evidence TEXT NOT NULL,        -- SourceAnchor JSON, kind Element
  evidence_digest TEXT NOT NULL,
  note TEXT NOT NULL,            -- ≤ 4 KiB
  details TEXT NOT NULL,         -- JSON {box, viewport, styles, role, name, old_text?, new_text?, not_found?}
  PRIMARY KEY (owner_kind, owner_id, number)
);
CREATE TABLE evidence_images (
  owner_kind TEXT NOT NULL CHECK (owner_kind IN ('Draft', 'Message')),
  owner_id TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('Request', 'LookAgain')),
  object_digest TEXT NOT NULL,
  mime_type TEXT NOT NULL CHECK (mime_type IN ('image/png', 'image/jpeg')),
  width INTEGER NOT NULL, height INTEGER NOT NULL,
  PRIMARY KEY (owner_kind, owner_id, role)
);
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

- **Commands.** `open_design_draft(specification_id, relative_path) -> DesignDraft` (creates an empty draft lazily);
  `save_design_draft(draft_id, expected_revision, DesignDraftInput) -> DesignDraft` (whole value: body, recipient,
  size, marks, tweaks, blocked list, loaded paths, switch; each mark's offset must be a start tag of
  `source_revision`; bumps `revision`); `relocate_design_draft(draft_id, expected_revision, new_source_revision)`
  (relocates marks with §7, flags `not_found`, bumps `revision`); `clear_design_draft(draft_id, expected_revision)`.
- **Images.** The host's capture command calls `attach_design_draft_image(draft_id, expected_revision, bytes)` in
  process (bytes never cross JSON IPC). The core checks the PNG/JPEG signature, dimensions and size (≤ 3.75 MiB),
  installs the object, replaces the draft's `Request` image (idempotent on retry), bumps `revision`, and returns the
  new revision and the image digest. A capture failure is recorded with `set_design_draft_screenshot_failure(draft_id,
  expected_revision, reason)`.
- **Send.** `submit_design_request(DesignSubmitRequest { draft_id, draft_revision, submission_id, content_digest, to,
  answer_only, choice, refinement_id })` carries the same fields as `SubmitRequest` (`agent/submission.rs:64-76`)
  with the design draft in place of the discussion draft, and mirrors its identity rules (`agent/submission.rs:5-14`):
  the interface chooses `submission_id` and an opaque `content_digest` (it computes it over the design draft revision
  and the returned image digest); the same identity and digest return the stored receipt. In one writer transaction
  it **materialises an ordinary inline discussion draft** and then submits it through the existing path:
  1. insert the `drafts` row (inline, the design draft's `visibility` and `preferences`) and its `draft_versions` row
     with the body — the user's message, or the numbered list of notes, text changes and tweaks when it is empty
     (D28), so `valid_text` holds;
  2. insert `discussion_anchors` for that draft with mark 1's evidence, or a `WholeDesign` anchor when there are no
     marks (same columns and digest as `start_inline_discussion_draft` writes);
  3. call the shared `commit_submission` (the internal of `submit_and_act`): `post_submission` creates the
     conversation, `conversation_anchors` and the `submissions` row, then `act` runs for the recipient;
  4. with the new `message_id`, move marks and the image to `owner_kind = 'Message'`, write `design_requests`, delete
     the design draft.
  `SubmitRequest` and `submit_and_act` are unchanged; the materialised draft becomes the discussion's reply draft
  as after any first message (`clear_taken_draft`).
- **Maintenance.** `REFERENCE_QUERIES` gains `evidence_images.object_digest` and the retained source objects of
  `design_marks.evidence`. Deleting a discussion deletes its messages' `design_requests`, `design_marks`,
  `evidence_images` and `design_checks` rows in the same transaction.
- **Reading.** `evidence_image(message_id, role)` verifies the digest and size (separate from `retained_source`'s 2 MiB
  text cap). The asset protocol gains `/evidence/<message_id>/<role>`, answered only for messages of a specification
  open in the requesting window.

## 9. Agent context and images

- `agent/capture.rs` `Manifest` gains `design_request: Option<DesignRequestContext>` and `images: Vec<CapturedImage>`
  for the message being acted on (or the look-again message). Images are copied to `capture/images/<role>.<ext>`
  (frozen with the capture).
- Untrusted context entry `peerspec_design_request` (JSON):

```json
{ "file": "designs/checkout.html", "revision": "9f2c…", "viewport": {"width": 393, "height": 852, "name": "iPhone 16"},
  "marks": [{ "number": 1, "kind": "Select", "note": "full width on mobile",
              "element": {"tag": "button", "path": ["html","body","main","div.m-grid","aside.summary","button.m-pay"],
                          "text": "Pay €128.40", "stand_in": null},
              "source": {"bytes": [3412, 3507], "lines": [88, 90]},
              "box": {"x": 22, "y": 610, "width": 346, "height": 40},
              "styles": {"font-size": "15px", "font-weight": "600", "color": "rgb(255, 255, 255)"},
              "accessibility": {"role": "button", "name": "Pay €128.40", "computed_by": "Peer Spec"} }],
  "tweaks": [{"name": "--radius", "from": "8px", "to": "12px"}],
  "blocked_requests": [{"kind": "connect", "url": "https://api.example.com/cart", "reason": "connect-src"}],
  "images": [{"path": "<absolute capture path>/images/request.png", "shows": "viewport with numbered marks and previews"}],
  "no_screenshot_reason": null }
```

  It is delivered with the turn of the message it belongs to and tracked in `Delivered` like `inline_digest`, so it is
  not repeated on later turns.
- Application entry `peerspec_design_guide`: built-in text (REQ-187.2), delivered on turns acting on a design request,
  on look-again turns and on Design a screen; not a user prompt template.
- Providers (gates from research §1):
  - Codex: append `{"type":"localImage","path":…}` items to `turn/start` input when the program's schema lists
    `localImage`; extend the `prompt_protocol.rs` schema check, cached with the provider cache.
  - Claude Code: add `{"type":"image","source":{"type":"base64","media_type":…,"data":…}}` blocks before the text block
    in `claude/turn.rs` user lines (`encoding::base64`).
  - ACP: parse `agentCapabilities.promptCapabilities.image` at `initialize` (`acp/client.rs`), keep it on the client,
    and add `{"type":"image","data":…,"mimeType":…}` blocks when true.
  - All: the context names the path, so a provider without native input can read the file with its own tools.
- Models without vision cannot use the image; the interface does not change (REQ-184.3). The image entry says what it
  shows so a text-only model can say it cannot see it.

## 10. Look-again pass

```
Run completes: runner.rs execute → finish (proposal derived) → reconciliation
  └─ design/look_again.rs::on_run_completed(run)                        [core, writer]
       eligible = the run acted on a design request message with look_again = 1
                  AND design_checks has no 'Turn' row for this run (not itself a look-again turn)
                  AND the run's derived proposal changes the design or a path in loaded_paths
       eligible → insert design_checks(run, 'Check', 'Pending'); emit DesignCheckRequested{run_id, view, size}
  └─ agent.rs calls settle_follow_ups(run_id, …) as today; it returns early while a 'Check' row of that context is
     Pending, and admission of new turns in that context is held (no blocking wait in the worker; see below)
  └─ host design_capture::look_again(notice)                            [host]
       register AgentCopy view → capture window at size → wait for probe ready + fontsReady (≤ 15 s)
       → capture → core attach_look_again_image(run_id, bytes) | skip_look_again(run_id, reason)
  └─ core, writer:
       image → post Actor::PeerSpec message "How it looks at ‹w› × ‹h›" with the image (role LookAgain),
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
  own derived proposal, not the copy's state at a later time.
- **Timeouts and cancellation.** The core owns them: 30 s from the notice; a missing host answer becomes Skipped
  "No window could render it"; a full capture queue (4) becomes Skipped "Busy"; stopping the run or the context's
  agent cancels a Pending check (Skipped "Stopped").
- **Restart.** Start-up recovery turns `Pending` rows into `Skipped` "Peer Spec closed before it could look" and posts
  that message (REQ-185.4). `Turn` rows survive, so a look-again turn never triggers a pass after a restart.
- **Admission while a check is pending.** A Pending `Check` row holds the agent context: the admission check that
  starts a follow-up or a submission's turn at once when "the worker is settled and no turn runs"
  (`follow_ups.rs:626-645`, and the acting path of `submit_and_act`/`submit_design_request`) also requires that no
  `Check` row of that context is Pending; otherwise the follow-up or request queues as behind a running turn. The
  look-again turn does not go through the human follow-up queue: `start_look_again_turn(run_id)` starts a turn of the
  context with the Peer Spec message as the acted message, through the same run start as `act` (verified in T5.3).
- **Preference.** The look-again default is remembered per person on this device in the settings file, in a new
  `[design]` section (`look_again = true`), written when the request bar's switch changes and read when a design draft
  is created; it is not shown on the Settings page. Each design draft and sent request carries its own value.
  (`ComposerPreferences` is per draft or conversation, so it is not the home for a per-person default.)

## 11. Capture (host)

`design_capture/mod.rs` exposes two operations; both are host-internal and never reachable from a frame:

- `capture_design_request(window, draft_id, expected_revision, clip)`: the interface passes the frame's rectangle in
  the main window (CSS px) and the design's scale. CEF: `Page.captureScreenshot { format: "png", clip: {x, y, width,
  height, scale: 1 / designScale}, fromSurface: true }` through `send_dev_tools_message` with an id from
  `allocate_devtools_message_id`, matching `MethodResult` (bounded 5 s); decode with `encoding::base64`; size policy:
  long edge ≤ 2576 px via `scale`, > 3.75 MiB → `format: "jpeg", quality: 90`; then `attach_design_draft_image`.
  macOS: `WKWebView.takeSnapshot` with `WKSnapshotConfiguration.rect` and `snapshotWidth`, PNG via `NSBitmapImageRep`
  (D23 crates).
- `look_again(notice)`: creates a non-focused, undecorated window off-screen (no taskbar entry), registered in
  `app_windows` as an application window of kind `DesignCapture` (so the design and asset protocols answer it), loads
  the packaged capture page that embeds the AgentCopy view in a design frame, sets `Emulation.setDeviceMetricsOverride
  {width, height, deviceScaleFactor: 1, mobile: width < 768}`, accepts the probe's `ready` through the same
  `check_design_message` path, captures, closes the window. One at a time; queue of 4.

**Probe T4.1 decides the off-screen route** (research §2): (a) off-screen window as above; (b) if (a) does not paint
while the main window is covered or minimised, an off-screen design frame inside the main window; (c) otherwise Q9.
The e2e build always runs with `--disable-backgrounding-occluded-windows`, `--disable-renderer-backgrounding` and
native occlusion off (`web_engine.rs:226-240`, `scripts/e2e/app.mjs:265-269`), which would hide the production
behaviour. A debug-only environment variable `PEER_SPEC_E2E_PRODUCTION_PAINTING=1` keeps the DevTools port but drops
those switches; T4.1 and the T5.4 minimised-window check run with it. The switches are process-wide command-line
options, so Q9 cannot enable them per capture. The result is recorded in `evidence/t4.1-capture-probe.md` before T4.3.

## 12. Standalone export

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

- Shared discussion records (`collaboration/share.rs`) gain `design: Option<SharedDesignRequest>` on the first message:
  the request's fields, marks (each with its anchor evidence text, as `SharedAnchor` does) and image references
  `{digest, mime_type, width, height, role}`. Messages from `Actor::PeerSpec` replicate like agent messages.
  `deny_unknown_fields` stays; `PROTOCOL_MAJOR` (`hello.rs:21`) becomes 2 so mismatched builds refuse each other at
  hello.
- Host to guests: evidence images are added to the disclosed object set (`hosting/authority.rs`) for disclosed
  discussions and served over the existing object path.
- Guest to host: the guest opens an Objects-path connection to the host and sends a new `ObjectOffer {digest, size,
  mime_type}` followed by `ObjectChunk`s (existing chunk format, ≤ 3.75 MiB). `frame.rs` admits `ObjectOffer` and
  guest-sent chunks on that path. The host verifies digest, size and image signature, installs the object, and only
  then accepts a command that references it; a command referencing an unknown digest is refused with a typed error
  and retried by the guest after uploading.
- Roles: unchanged from Markdown discussions (`conversations/visibility.rs`, `hosting/authority.rs` matrix): who may
  start discussions may send design requests; asking an agent and applying edits follow the same rules.
- Guests render with the replica's specification folder only (D29); refusals read "not shared".

## 14. Desktop

- `DocumentReader.tsx` routes `Design` to `DesignSurface` (Read) or `SourceView` (Source). `ReaderControls`
  `presentationOf("Design")` disables the Markdown pointer (`canPoint` false) and exposes design state (mode, tool,
  size, full screen).
- `DesignButton` takes the pointer control's slot in `DocumentBar` (`commentControl`, left of Read | Source):
  `Button` (Design / Done) + `MenuButton` (Open in browser, Save as standalone HTML…, Show source).
- `DesignSurface`: opens the design draft, registers a view (`register_design_view`), renders `<iframe
  sandbox="allow-scripts">` inside a scaled box, `MarkOverlay` (draft marks, the open discussion's numbers, markers for
  the design's other discussions), the design bar (`DesignBar`, `SizeMenu`, `TweaksPopover`, `BlockedRequests`) and
  `RequestBar`. On a document change notice it registers a new view and calls `relocate_design_draft`.
- `RequestBar` reuses `Composer` (`presentation="inline"`) for the message and recipient, plus the mark list (with
  "Not found" marks), tweak list, look-again `Switch` (your agent only) and Clear. Send: `save_design_draft` →
  `capture_design_request` → `submit_design_request` → `revertPreviews`.
- New app commands in `appCommands.ts` and `menu.rs`: `toggle_request_bar` (Ctrl/Cmd+J), `toggle_design_full_screen`
  (F11; Ctrl+Cmd+F on macOS). Tool keys S, T, C, A, [ and ] are document keys in `DocumentReader`; keys from the frame
  arrive through the probe's `key` message (§6).
- Thumbnails: a transcript slot under the message (`review/transcriptSlots.ts`) showing an `<img>` from the asset
  protocol's evidence path; the window CSP `img-src` gains the asset origins (`http://peerspec-asset.localhost`,
  `peerspec-asset://localhost`). Activation opens the image full size in a dialog.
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
  `clear_design_draft`, `capture_design_request`, `submit_design_request`, `open_design_in_browser`,
  `save_design_standalone`, `design_review_views`. Wrappers in `desktop/src/ipc/design.ts`.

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
  captures and sends start only from host UI events.
- **Data in**: the frame receives only its own view's files, mark offsets, tweak values and outline offsets.
- **File reach**: files under the project root except skipped names (D18), no link following, digest-checked for the
  design itself; other documents cannot load as documents; views end with their frame.
- **Network**: `connect-src 'none'` and no forms or frames stop data reads and posts. Script, style and font requests
  to the allowed CDN hosts and Google Fonts are still requests with URLs the design chooses, so a design can signal
  to those hosts (for example encode data in a path); images go only to the design origin, `data:` and `blob:`. This
  residual channel is D4's accepted cost.
- Open in browser and the standalone file run without these rules (D7), as documented.

## 16. Limits

| Item | Limit |
|---|---|
| Design file | 2 MiB (text limit) |
| Served file | 20 MiB (asset limit) |
| Marks per request | 24 |
| Note | 4 KiB |
| Tweaks | 64 |
| Blocked list per view | 50 |
| Screenshot | ≤ 2576 px long edge, ≤ 3.75 MiB, PNG or JPEG, one per role per message |
| Standalone | 200 files, 10 MiB each, 40 MiB total, 20 s per file, 5 redirects |
| Look-again | one pass per request, 30 s overall, 4 queued captures |

## 17. Risks

- CEF capture behaviour (opaque iframe pixels, covered window, off-screen window) and 204 handling of navigations are
  unverified until T1.3 and T4.1; Q9 waits on T4.1.
- `data-ps-at` attributes are visible to design scripts that serialise the DOM; designs rendered entirely by script
  get marks on their nearest source element only (ADR-001).
- Element relocation by landmarks can leave marks unattached after big rewrites; this is the safe outcome
  (REQ-182.2).
- Agents may edit CSS in a linked file; the look-again check covers loaded paths and rendered review shows the result,
  but per-element outlines cover only the design file's markup.
- The D3 device sizes come from third-party tables; re-check before T1.4.
- Provider image limits are partly undocumented (Codex); T4.1 records what the installed programs accept.
- e2e checks of CDN and Google Fonts loading need a network; they are reported as skipped when offline, and the
  policy string is covered by host tests.
