# SPEC-024 — Design canvas for HTML documents

Status: **Draft for review (2026-10-22). Not authorized; no code.** Decisions D1–D13 come from the
[proposal](proposal.md) (2026-10-18 and 2026-10-21); D14–D29 were recorded with the user on 2026-10-21/22, D24–D29
after an independent specification review. Design: [design.md](design.md). Tasks: [tasks.md](tasks.md). Decision
records: [adrs/](adrs/). Verified facts and sources: [evidence/research.md](evidence/research.md). The frozen visual
proposal [design/proposal.html](design/proposal.html) is a reference for density and mock details only; it still
shows Comment/Ask/Edit, Move and Draw, and no Open in browser, and this document wins where they differ. The whole
feature is built after SPEC-021 (D13).

## Outcome and scope

An `.html` file in a specification opens rendered and view only, in its own sandboxed frame. **Design** turns on a
design bar (Select, Text, Tweaks, sizes, full screen) and a request bar. You mark elements with numbered notes,
retype text and tune the design's own CSS variables as a preview, then send one request to Chat or to your agent.
The agent receives each mark's place in the source, its path, box, a few computed styles and its accessible name,
the size you were viewing and a screenshot of what you saw. Agent edits go through the agent's private copy and a
proposal as for Markdown; nothing changes until you accept. After an Agent edit the app shows the agent a
screenshot of its result once, so it can fix what looks wrong. Change cards render the design before and after.

In scope: the core (HTML document kind, element anchors, design drafts and requests, image evidence, the design
frame's file serving and message checks, provider image delivery, the look-again pass, standalone export, rendered
review data), the Tauri desktop app (design frame, probe script, document bar, design bar, request bar, sizes, full
screen, capture, change-card and full-review views), the three providers (Codex, Claude Code, ACP), collaboration
messages for design requests and images, docs and e2e scenarios.

Out of scope (D6 and later): Move, Draw, areas, state and theme toggles (dark, hover, reduced motion), direct apply
of text edits without the agent (D1), HTML outside specifications, a design bar as an extension (D2, decided after
increment 1), device bezels, several screens per file, marks added to a reply in an existing thread (a new request
starts a new discussion), designs inside new-specification creation and specification references (both stay
Markdown-only). Swift app and `crates/peer-spec-ffi`: not touched.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-008 | The design frame follows the content-surface model (custom scheme, opaque origin, per-response CSP, no bridge; design §7.3, P5). **Overrides for design frames only (D25):** D24's "scripts stay packaged-only" and D37's acceptance of a passive bridge check; an active hostile-design proof replaces the passive check for this frame (REQ-189.5). D35 (unsandboxed CEF renderers on Windows) is accepted for design scripts as well. D39 (project trust) applies: untrusted projects run no design scripts (D24). D32 bounds the threat model and Open in browser. |
| SPEC-009, SPEC-018 | Roles and the guest message flow apply to design discussions with the same rules as Markdown discussions (D19). The collaboration protocol gains design requests and a guest image upload (major version bump; both sides need this version). |
| SPEC-015, SPEC-020 | Pointer modes Chat (C) and your agent (A) and change cards are reused. A change card for a design gains a rendered display (REQ-186). |
| SPEC-016 | Agent edits use the private copy and byte-derived proposals; designs join the text kinds that derive proposals; a follow-up turn revises the pending proposal as today. |
| SPEC-021, SPEC-023 | Provider status and ACP capabilities; image input is gated per provider (REQ-184). |
| SPEC-022 | Not used now (D2). |

Implemented specifications are not edited; this one wins where it conflicts.

## Decisions

### From the proposal (2026-10-18 and 2026-10-21)

D1–D13 as recorded in [proposal.md](proposal.md). In short: D1 every request goes to the agent; D2 core parts built
in; D3 named device sizes; D4 network rules (opaque origin, scripts allowed, CDNs cdnjs, jsdelivr and unpkg, Google
Fonts, no API calls, blocked requests listed and passed to the agent); D5 view only by default with the Design split
button; D6 Select, Text, Tweaks first; D7 Open in browser opens the saved file unsandboxed; D8 what a mark carries;
D9 screenshots from design mode's first release, native image input with a file-path fallback; D10 marks become
anchored discussions; D11 Chat and Agent (C, A); D12 the app's one-pass visual check; D13 after SPEC-021.

### Recorded with the user (2026-10-21/22)

| ID | Decision |
|---|---|
| D14 | (Q6) The look-again pass (D12) is **on by default** for every Agent edit that changes a design; exactly one extra turn; a switch in the request bar turns it off and is remembered per person. The app does not try to tell text-only from layout edits. |
| D15 | (Q7) Each mark also carries a **short fixed list** of computed styles (font size, font weight, colour, background colour, display, width, height, margin, padding, gap) and the element's accessible role and name. Same list every time. |
| D16 | (Q8) **Save as standalone HTML** ships in increment 1 from the Design menu. It downloads only from the D4 allowed hosts, on the user's click. |
| D17 | **One request is one discussion.** It holds the message, all numbered marks with their notes, the tweaks and the screenshot; it is listed at mark 1's element with "‹n› marks". Any mark's number on the design opens it. A single mark is a discussion on that element. |
| D18 | A design may load files from the **whole project folder** (not only the specification folder). Anything outside the project, and every network request D4 does not allow, is blocked and listed. |
| D19 | **Guests as for other discussions:** the same role rules as Markdown discussions apply to design discussions; marks and screenshots show for everyone. A guest's screenshot is taken by the guest's app and travels to the host with the message. |
| D20 | **After send, the design shows the saved file again.** Retyped text and tweaks are previews; the screenshot sent with the request is taken with them applied, so the agent and the discussion keep what you previewed. The result appears in the change card. |
| D21 | The screenshot is **always attached** to a design request and shown as a thumbnail in its message; there is no switch. |
| D22 | A mark whose element cannot be found after an edit shows its discussion as not attached; you reattach it by clicking an element, as for Markdown. An element made by the design's own script is marked on the nearest element that is in the file, and the mark says so. Tweaks lists the custom properties the design declares on `:root` or `html`. |
| D23 | Dependencies approved 2026-10-22 (exact versions, already in `Cargo.lock`): core `ureq =3.4.2` (MIT OR Apache-2.0); desktop on macOS only `objc2 =0.6.4` (MIT), `objc2-web-kit =0.3.2`, `objc2-app-kit =0.3.2` (Zlib OR Apache-2.0 OR MIT), `objc2-foundation =0.3.2`, `block2 =0.6.2` (MIT). Licences recorded in `THIRD_PARTY_NOTICES.md` and `supply-chain/` when added. |
| D24 | In a project **not marked trusted** (SPEC-008 D39), a design renders with **no scripts** (its own and CDN scripts) and a quiet note "Scripts are off until you trust this project" with Trust…. |
| D25 | On Windows, design scripts (including CDN scripts) run in the embedded Chromium **without its process sandbox** until the runtime supports it, as accepted for Markdown (SPEC-008 D35). Increment 1 adds an active test in which a hostile design tries to reach the app and must fail (REQ-189.5). |
| D26 | Standalone downloads check certificates against **Mozilla's list** (`webpki-roots =1.0.9`, already in `Cargo.lock`), shipped in the app; its licence CDLA-Permissive-2.0 is allowed at runtime for that exact crate. Networks that replace certificates make downloads fail; those files stay links. |
| D27 | **Open in browser** uses the default **web browser** (the program set for `https` links), given the saved file; only when none is set does it use the program set for `.html` files. |
| D28 | **A request without marks** is a discussion on the design as a whole ("Whole design"). The message is **optional** when there are marks with notes, text changes or tweaks; the posted message then lists them, numbered, in the user's own words. |
| D29 | **Guests see designs without project files outside the specification folder**: those requests are blocked and listed as "not shared"; their screenshots show what they see. Sharing sends nothing new. |

## Terms

- **Design** — an `.html` or `.htm` file inside a specification. **Design frame** — the sandboxed frame that renders
  it. **Probe** — the small packaged script the app adds to the served copy of a design to report clicks, boxes and
  styles. **Mark** — a numbered reference to one element with a note (Select) or a text change (Text).
  **Tweak** — a previewed new value for one of the design's CSS custom properties. **Design draft** — the unsent
  marks, tweaks, message, mode and size of one person on one design. **Design request** — what one sent message
  carries: marks, tweaks, size, blocked requests and screenshot. **Look-again pass** — the app's one follow-up turn
  that shows the agent its result (D12, D14). **View** — one registered rendering of a design from one source: the
  live file, a proposal's before or after, or an agent's private copy.

## Requirements

### REQ-172: HTML designs as documents

1. A file with the extension `.html` or `.htm` inside a specification SHALL be a document of a new kind, Design,
   listed in the navigator and opened in the reader like other documents. HTML outside specifications SHALL keep
   today's behaviour.
2. A design SHALL open view only: rendered in the design frame with no tools, its own scripts running (subject to
   D24), scroll and clicks behaving as on a page (with REQ-173.5's link rule).
3. Show source SHALL show the file's text in the existing source view; the Read | Source switch SHALL work as for
   other text documents.
4. A design SHALL be text for the byte-level rules that today accept Markdown or source text: reading, revisions,
   anchors, discussion drafts, proposal derivation and peer edits, including the null-byte check source text gets.
   New-specification creation and specification references SHALL exclude designs. The 2 MiB text limit SHALL apply;
   a larger file SHALL show the existing "too large" state.
5. A design that changes on disk SHALL reload in its frame, keeping the chosen size; marks of discussions and of the
   open design draft SHALL re-resolve against the new revision (REQ-182, REQ-178.4).

### REQ-173: Design frame and network rules

1. The design frame SHALL have an opaque origin (sandbox with scripts only: no same-origin, top navigation,
   pop-ups, forms or modals) and SHALL be served by its own protocol with a per-response policy; it SHALL have no
   access to the app's commands, files or the Tauri bridge. In a project not marked trusted no script SHALL run
   (D24).
2. The policy SHALL allow: the design's inline scripts, `eval`, and scripts from the design protocol,
   `https://cdnjs.cloudflare.com`, `https://cdn.jsdelivr.net` and `https://unpkg.com`; styles inline, from the design
   protocol, those three hosts and `https://fonts.googleapis.com`; fonts from the design protocol, `data:`, those three
   hosts and `https://fonts.gstatic.com`; images and media from the design protocol, `data:` and `blob:`. It SHALL
   block every connection (`fetch`, XHR, WebSocket, EventSource, beacons), frames, workers, form submission and
   `<base>` (D4).
3. The protocol SHALL serve files inside the project folder only (D18), excluding the names the inventory skips
   (`.git`, `.build`, `.peer-spec`, `node_modules` and the like); on a guest, only files inside the specification
   folder (D29). Files are read without following links and checked against the identity read; a path outside these,
   a missing file and a file above the asset limit SHALL be refused.
4. A navigation of the frame to anything but its design SHALL not leave the design: the protocol SHALL answer it so
   that the navigation does not commit where the engine allows, and otherwise the app SHALL notice the lost probe and
   reload the design; either way the attempt SHALL be listed as blocked.
5. Requests the policy or the protocol refuses SHALL be counted per view and listed (kind, URL, reason) from a quiet
   "‹n› requests blocked" control in the design bar; the list SHALL go to the agent with the next design request
   (D4). Nothing else in the frame SHALL be reported to the app.
6. A link click SHALL not navigate the frame: a link to `#id` scrolls; a relative link to another `.html` file in the
   same specification opens that design in the reader; any other link shows its target in a small popover with Open
   in browser (http and https only, through the existing external-link check). In a project not marked trusted,
   links do nothing beyond REQ-173.4 (no script can intercept them), and the scripts-off note says so.
7. Rendering a design SHALL never start an agent, a network request by the app, or a write.

### REQ-174: Design button and menu

1. When a design is open, the document bar SHALL show a split button where the Markdown pointer control sits (left
   of Read | Source): main action **Design** (enters design mode), menu **Open in browser**, **Save as standalone
   HTML…**, **Show source**. The Markdown pointer control SHALL not show for designs.
2. In design mode the main action SHALL read **Done** and leave design mode; Esc SHALL do the same when no tool is
   active, nothing is being edited and full screen is off.
3. Labels SHALL be sentence case; disabled items SHALL say why in their tooltip.

### REQ-175: Sizes and full screen

1. The size control SHALL offer, grouped in one menu: Fit width; the named devices of D3 (re-checked against vendor
   sizes before building); Custom (width and height in CSS pixels, 200–3840); and Rotate (swaps width and height;
   disabled for Fit width). The bar SHALL show the current size as "‹w› × ‹h›" and its name.
2. A design larger than the available space SHALL be scaled down to fit, never cropped; the scale SHALL be shown
   when below 100%. The size SHALL be kept per design while the app runs, in view only too; the default is Fit width.
3. Full screen (button; F11 on Windows and Linux, Ctrl+Cmd+F on macOS) SHALL hide the navigator, document bar and
   Discussions panel and keep a small floating bar with the design tools, size and Exit; the request bar stays.
   Esc SHALL leave full screen first.
4. The size control and full screen SHALL be design-bar controls; view only keeps no tools of its own (D5) and shows
   the design at the size last chosen.

### REQ-176: Open in browser

1. Open in browser SHALL open the saved file on disk in the default web browser (D27), so relative files resolve as
   on disk and only accepted content shows (D7). Only the open design's own file SHALL be openable this way.
2. The feature documentation SHALL say that outside the app the design runs without the frame's rules: its scripts
   may call APIs.

### REQ-177: Save as standalone HTML

1. Save as standalone HTML… SHALL ask for a location with the system save dialog (default name
   `‹name›-standalone.html`) and write one file in which the design's local stylesheets, scripts, images and fonts
   (REQ-173.3 scope) and the remote files from the D4 allowed hosts are embedded (`<style>`, inline `<script>`,
   `data:` URLs, including `url()` in stylesheets and Google Fonts' font files).
2. The app SHALL download only `https` URLs on the allowed hosts, only on this action, verifying certificates against
   D26's list, with a timeout per file and limits per file and in total; redirects SHALL stay on allowed hosts.
3. A file that cannot be embedded SHALL keep its original reference, and the result SHALL say how many were left as
   links and why. A failure to write SHALL leave no partial file at the chosen path. The action SHALL be cancellable.
4. The saved design's bytes SHALL be the revision on screen; a change on disk during the export SHALL not mix
   revisions (the export uses the bytes it read first).

### REQ-178: Design mode and design drafts

1. Design mode SHALL add a design bar under the document bar, in the reader column only (it ends where a pinned
   Discussions panel begins): Select (S), Text (T), Tweaks, the size control, full screen, and the blocked-requests
   control when there are any. It SHALL fit from the main window's minimum width without horizontal scroll, folding
   controls into a menu before clipping.
2. The request bar SHALL sit at the bottom of the design, toggled by its control and Ctrl+J (Cmd+J), shown whenever
   the design draft has marks or tweaks, and usable with none (D28).
3. The design draft (marks, notes, tweaks, message, request mode, size) SHALL be kept per person and design, durably:
   it survives Done, Esc, switching documents or windows, and restarting the app. Clear SHALL discard it after
   confirmation; sending SHALL empty it.
4. When the design changes on disk, the draft's marks SHALL relocate to the new revision like discussion anchors;
   a mark that cannot be found SHALL show "Not found" in the request bar and can be removed or picked again; sending
   SHALL require that no mark is "Not found".
5. Design mode SHALL be available to everyone who may start discussions on the specification (owner, and guests by
   the Markdown rules, D19).

### REQ-179: Select and marks

1. With Select, hovering SHALL outline the element under the pointer; a click SHALL add a numbered mark (1, 2, …,
   at most 24 per request) and focus its note; clicking a marked element SHALL select its mark; `[` and `]` SHALL move
   the selected mark to the parent or first child element; Delete or Backspace outside a note SHALL remove it, and
   the numbers SHALL close up.
2. While Select or Text is active, the design's own pointer and keyboard handlers SHALL not receive the clicks and
   keys the tool uses.
3. Marks SHALL follow their elements across sizes, scrolling and reloads; a mark whose element is hidden at the
   current size SHALL not draw, and the request bar SHALL say "‹n› not shown at this size".
4. An element that has no place of its own in the file SHALL be marked on its nearest ancestor that has one, and the
   mark SHALL say why: "made by the design's script" (created or cloned by script, including several elements that
   carry the same place) or "added by the browser" (implied `html`, `head`, `body`, `tbody`). It SHALL keep the
   element's own path and text (D22). A design built entirely by script (for example React rendered in the page)
   therefore marks its nearest source element; the feature doc SHALL say so.
5. Each mark SHALL carry (D8, D15): the element's source range and lines in the revision on screen, its path (tag, id
   and classes from the root), a text excerpt, its box in CSS pixels, the viewport size and name, the D15 computed
   styles, its accessible role and name (computed from the element's markup; see design), and the note.

### REQ-180: Text and Tweaks

1. With Text, clicking an element that holds text SHALL let you retype its text in place; leaving it SHALL add or
   update a Text mark with the old and new text. Only that element's text changes in the preview; markup SHALL not be
   editable.
2. Tweaks SHALL open a popover listing the custom properties the design declares on `:root` or `html` (D22) with
   their current computed values: colours with a colour well and text field, lengths with a number field and unit,
   others as text. A change SHALL apply live to the preview and be recorded as "‹name› ‹old› → ‹new›"; Reset SHALL
   restore one or all.
3. Tweaks SHALL be disabled, with the reason in its tooltip, when the design declares none or its scripts are off
   (D24).
4. Text changes and tweaks SHALL be previews only; the file SHALL not change (D1).

### REQ-181: Design requests

1. The request bar SHALL hold the numbered marks with their notes (matching the numbers on the design), the tweaks,
   one message, the request mode Chat or your agent (C and A start Select in that mode, as the Markdown pointer does;
   D11) and, for your agent, the look-again switch (D14).
2. Send SHALL take the screenshot (REQ-183) with the previews applied, then create one discussion (D17) whose first
   message carries the design request, and act as the composer does for that recipient: Chat posts; your agent
   starts a turn (or queues behind a running one). A request without marks SHALL be placed on the whole design (D28).
3. The message SHALL be optional when the request has a note, a text change or a tweak; an empty message SHALL be
   posted as the numbered list of notes, text changes and tweaks (D28). With nothing at all, Send SHALL be disabled.
4. After send the design draft SHALL be empty, and the design SHALL show the saved file again (D20). A send that fails
   SHALL keep the draft and the previews.
5. The agent SHALL receive the design request as context: file, revision, size, each mark (REQ-179.5), each tweak, the
   blocked requests (REQ-173.5) and the screenshot (REQ-184).
6. The discussion SHALL be listed in the Discussions panel at mark 1's element with "‹n› marks", or as "Whole design".
   A design SHALL show a small marker for each of its discussions at its first mark, and the numbered marks of the
   open discussion; any number or marker SHALL open its discussion.

### REQ-182: Element anchors

1. A mark's place SHALL be an element anchor in the core: the element's start tag as an exact source range and quote
   with context, plus the path, tag, id, classes and a text excerpt as landmarks; "Whole design" anchors the
   document's first start tag with a whole-design scope. Its evidence SHALL be digested and checked like other
   anchors.
2. After the design changes, an element anchor SHALL relocate by exact quote with context, then by unchanged-region
   mapping, then by landmarks (same tag and id, or same tag, classes and text, or same path and text); otherwise it
   SHALL be unattached. Relocation SHALL never guess between equal candidates.
3. An unattached design discussion SHALL show as not attached and offer reattach by clicking an element, keeping the
   original evidence (append-only, as for Markdown).
4. The element's full source range (start tag to matching end tag, or the start tag alone for void and unclosed
   elements) SHALL be derived in the core from the revision, never taken from the frame.

### REQ-183: Screenshot evidence

1. On send, the app window SHALL capture the design frame's visible area with the numbered marks, at the design's CSS
   size where the platform allows, PNG, with the long edge at most 2576 px and at most 3.75 MiB (so its base64 form
   stays within 5 MB; JPEG at high quality when PNG exceeds it). The capture SHALL be taken by the host from the
   composited window, never by a script in the frame.
2. The image SHALL be stored once as an immutable object, attached to the message as evidence with its size and role,
   and kept by storage maintenance while referenced.
3. The message SHALL show the image as a thumbnail that opens it full size.
4. If capture fails, the request SHALL still be sendable; the message and the agent context SHALL say that no
   screenshot was attached and why.

### REQ-184: Images to providers

1. Each image of the message being acted on SHALL be copied into the run's capture folder before the turn starts and
   named there by absolute path in the design request context, for every provider.
2. The image SHALL also be given as native image input where the provider supports it: Codex when the installed
   program's schema lists `localImage`; Claude Code as base64 image blocks; ACP agents that report the `image` prompt
   capability. Others get the path only.
3. From the user's view every provider SHALL behave the same: same request bar, same thumbnail, same discussion.
4. Images SHALL be delivered only on the turn they belong to, never repeated by continuity.

### REQ-185: Look-again pass

1. When an agent turn that acted on a design request completes, the request's look-again switch was on, the turn is
   not itself a look-again turn, and the proposal it produced changes the design or a file the design loaded when the
   request was sent, the app SHALL render the agent's copy at the request's size, capture it, post a message from
   **Peer Spec** in the discussion with the image ("How it looks at ‹w› × ‹h›"), and start exactly one follow-up turn
   of the same agent conversation asking the agent to compare and fix what is wrong.
2. The look-again turn SHALL revise the pending proposal as any follow-up turn does (SPEC-016); if that proposal was
   decided meanwhile, its edits SHALL arrive as a new proposal. The look-again turn SHALL not trigger another pass,
   also after a restart. It SHALL run before queued follow-ups of that discussion.
3. Rendering SHALL wait for the design's load and fonts as reported by the probe, bounded; a failure, timeout or busy
   capture queue SHALL post "Couldn't look at the result: ‹reason›" without a turn. Stopping the run SHALL cancel the
   pass.
4. A pass pending when the app closes SHALL be recorded as skipped with the reason on next start; it SHALL not run
   later.
5. The switch SHALL be remembered per person (default on, D14).
6. Messages from Peer Spec SHALL be shown as "Peer Spec", never as a person or an agent, and SHALL not be editable.

### REQ-186: Rendered review

1. A change card and the full review of a proposal that changes a design SHALL offer **Rendered** next to the text
   display: Side by side (before and after at the same size, scrolled together), Overlay (after over before with an
   opacity control) and Source (today's diff). The size SHALL default to the request's size, else the size the design
   was last viewed at, and be changeable.
2. Elements whose source changed SHALL be outlined in the after view; removed elements in the before view.
3. Before and after SHALL render the proposal's recorded bytes for the files it contains and the project's current
   files for the rest, under the design frame's rules.
4. Accept, Reject, per-block decisions and Revert SHALL work as today (per-block in Source).

### REQ-187: Create a design

1. The composer SHALL offer **Design a screen** (in its actions menu), which sends a request to your agent that asks
   for a new `.html` design in the specification; the new file SHALL arrive as an added file of an ordinary proposal
   and open rendered in its change card.
2. Every agent turn whose request is on a design, that is a look-again turn, or that comes from Design a screen SHALL
   receive the built-in design guide: one self-contained file with a `<style>` block, custom properties on `:root` for
   colours and spacing, no API calls (fixtures instead), only the D4 hosts for remote files.

### REQ-188: Shared specifications

1. Design discussions SHALL follow the same role rules as Markdown discussions in shared specifications (D19): who
   may read, start discussions, ask an agent and have edits applied is unchanged.
2. Design requests and their marks SHALL travel with the discussion to the host and every member; a guest's
   screenshot SHALL be uploaded to the host as an object (verified digest, size and image type) before the message is
   accepted, and replicate like other objects.
3. A look-again pass SHALL run on the device whose agent made the edit.
4. On a guest, files outside the specification folder SHALL not load (D29); they are listed as blocked "not shared".

### REQ-189: Frame and probe security

1. Every message from a design frame SHALL be accepted only from that frame's window, validated in the core against a
   closed message list with size limits, and SHALL only ever produce view state (hover, marks, boxes, texts, values,
   blocked counts, readiness). No frame message SHALL start a capture, a request, a navigation of the app or a file
   access.
2. Element places reported by the frame SHALL be checked by the core against the served revision; an offset that is
   not a start tag of that revision SHALL be refused.
3. Nothing secret SHALL be sent into the frame; the frame SHALL never receive paths outside the project, tokens or
   other documents' content.
4. Views SHALL be registered by the core with unguessable ids and SHALL end when their frame closes; requests for an
   unknown or ended view SHALL be refused.
5. Before increment 1 is done, an active test SHALL show that a hostile design cannot invoke an app command (through
   `window.ipc`, Tauri globals or the isolation frame), read or script the main frame, navigate the app, open windows
   or reach the network, on Windows (CEF); the result and the frame's renderer-process placement SHALL be recorded.
   A failure blocks shipping scripts in designs (D25).

### REQ-190: Platforms

1. The feature SHALL work in the Tauri app on Windows and Linux (CEF) and SHALL be written for macOS (WebKit) best
   effort; macOS is not validated by this specification. The FFI crate and Swift app SHALL not be changed.
2. Where a platform cannot capture, REQ-183.4 applies and the look-again pass is skipped with the reason.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-462 | `designs/checkout.html` in a trusted project opens rendered; its script runs; Design is the split button's main action; the Markdown pointer control is absent. |
| SCN-463 | A design loads a Google Font and a script from cdnjs (both load when online) and calls `fetch("https://api.example.com")` (blocked); in design mode "1 request blocked" lists it. |
| SCN-464 | A design links `../../brand/tokens.css` inside the project (loads), a file above the project (blocked) and `.git/config` (blocked); all refusals are listed. |
| SCN-465 | `location.href = "other.html"` in the design's script leaves the design shown (not committed, or reloaded) and lists the attempt; clicking `<a href="other.html">` opens that design in the reader. |
| SCN-466 | Size menu: iPhone 16 393 × 852, Rotate gives 852 × 393, Custom 1000 × 700, Fit width; a 1920 × 1080 size in a narrow window is scaled and the scale shows. |
| SCN-467 | Full screen hides navigator, bars and Discussions; Esc leaves full screen, a second Esc leaves design mode. |
| SCN-468 | Open in browser starts the default web browser with the saved file (not the `.html` editor association). |
| SCN-469 | Save as standalone HTML embeds a project stylesheet, an image and a font; the saved file renders offline with the same look; an unreachable remote file stays a link and the result says so. |
| SCN-470 | Select: three clicks add marks 1–3 with notes; `[` moves mark 2 to its parent; Delete removes mark 1 and the numbers become 1–2. |
| SCN-471 | Marks follow their elements from 1440 × 900 to 393 × 852; a mark on an element hidden on mobile reports "1 not shown at this size". |
| SCN-472 | A mark on an element created by the design's script, and one on a template clone, are placed on their nearest source element and say "made by the design's script". |
| SCN-473 | Text: retyping "Pay €128.40" as "Place order" adds a Text mark with old and new text; the file is unchanged. |
| SCN-474 | Tweaks lists `--accent`, `--radius`, `--gap`; changing `--radius` to 12px updates the preview; a design without custom properties shows Tweaks disabled with its reason. |
| SCN-475 | Done with two marks and a message, open another document, quit and restart, return: the marks, notes and message are still there. |
| SCN-476 | Request to your agent with three marks and one tweak: one discussion "3 marks" at mark 1's element; the message shows the screenshot thumbnail with the previews applied; the design shows the saved file again; fake-codex receives the design request context and a `localImage` input. |
| SCN-477 | Chat request with one mark posts a discussion on that element and starts no turn. |
| SCN-478 | Claude Code receives the screenshot as a base64 image block; an ACP agent without the image capability receives only the path in the context. |
| SCN-479 | Look-again: after the agent's edit, a "Peer Spec" message "How it looks at 393 × 852" with the image appears and one follow-up turn runs; it revises the same change card; no second pass follows. |
| SCN-480 | Look-again switched off: no message, no extra turn; the switch is still off after restart. |
| SCN-481 | Look-again capture times out: "Couldn't look at the result: …" appears and no turn starts. |
| SCN-482 | The agent renames the marked element's class; the discussion stays attached through the landmark; after the element is deleted it shows not attached, and clicking another element reattaches it. |
| SCN-483 | Change card of a design proposal: Rendered side by side at 393 × 852 with the changed button outlined; Overlay; Source shows the diff; Reject leaves the file unchanged; Accept applies it. |
| SCN-484 | Design a screen: the agent's new `designs/settings.html` arrives as an added file in a change card, renders there, and opens rendered after acceptance. |
| SCN-485 | A guest marks an element and sends Chat; the host sees the discussion with the marks and the guest's screenshot; role rules match Markdown discussions. |
| SCN-486 | A frame script posts a forged mark with an offset that is not a start tag: the core refuses it and no mark appears. |
| SCN-487 | Screenshot capture fails: the request is sent, the message says "No screenshot: ‹reason›" and the agent context says the same. |
| SCN-488 | In a project not marked trusted, a design renders without its scripts and shows "Scripts are off until you trust this project"; after Trust… it reloads with scripts. |
| SCN-489 | A hostile design tries `window.ipc.postMessage`, `window.__TAURI_INTERNALS__`, `parent.document`, `top.location`, `window.open` and `fetch`; every attempt fails and the app receives no command. |
| SCN-490 | A request with only a tweak and no message is posted as "Whole design" with the message "1. --radius 8px → 12px". |
| SCN-491 | A guest opens a design that links `../../brand/tokens.css`; it is listed as blocked "not shared". |

Next free IDs after this specification: REQ-191, SCN-492.

## Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q9 | After the T4.1 probe, only if Chromium does not paint an off-screen or covered window in production: keep Chromium painting background windows for the whole app (the two process-wide switches the e2e build uses, some battery cost), or let the look-again pass wait until the main window is visible? | Decide after the probe, with its measurements. |

Q1–Q8 are answered (D1–D4, D13–D16).
