# SPEC-024 — Design canvas for HTML documents

Status: **Implemented 2026-10-26 (Windows; see [evidence/progress.md](evidence/progress.md) for deferred items and
known gaps).** History: **Draft for review (2026-10-22), revised 2026-10-24 (round 2). Authorized for implementation 2026-10-25.** Revised again 2026-10-25 after a
second independent review (D50–D54), and once more on 2026-10-25 after a product review that cut scope and settled
first use (D58–D66; the owner delegated those choices). Decisions D1–D13
come from the [proposal](proposal.md) (2026-10-18 and 2026-10-21); D14–D29 were recorded with the user on
2026-10-21/22, D24–D29 after an independent specification review; D30–D43 on 2026-10-24 from the round-2 proposal
(its questions C1–C6 answered as proposed, except that C2 was revised by D44 and C5's location is open as Q10);
D44–D49 later on 2026-10-24/25 (direct edits apply at once; a limited, clearable local history on the host);
D58–D66 on 2026-10-25 (lean scope, deferred parts, result bar, first use and design surface fit). Design: [design.md](design.md). Tasks: [tasks.md](tasks.md).
Decision records: [adrs/](adrs/). Verified facts and sources: [evidence/research.md](evidence/research.md).

Visual references: [design/app-canvas-proposal.html](design/app-canvas-proposal.html) (round 2, current: the
selection dialog, tool strip, tray, in-place results, the canvas, Play and the Components section) and the frozen
first proposal [design/proposal.html](design/proposal.html) (density and mock details only; it still shows
Comment/Ask/Edit, Move and Draw and no Open in browser). This document wins where either page differs, in particular
where the round-2 mock still shows what D58–D66 cut or changed (Match, Sketch, Hand, Overlay, resize handles, the
result bar's Undo, standalone export, Versions in the design bar). The mock's agent results are simulated. The whole feature is built after SPEC-021 (D13).

## Outcome and scope

An `.html` file in a specification opens rendered and view only, in its own sandboxed frame. **Design mode** turns on
a design bar. You click any part of the design and the app's own comment box opens there, ready to type, with design
tools at its side: say what should change, or use Variations, Component and the rest. Several places, each
with its own words, can go as one request. For people who want to change things themselves, a **properties panel**
edits text, fonts, colours, font sizes, spacing and corners directly; those changes apply at once, without the agent, and
every change (yours, the agent's, a restore) is in the document's **Version history**, where any earlier version can be
previewed and restored (from the Design menu or Ctrl+Shift+H). The agent receives each place's position in the
source, its path, box, a few computed styles, its accessible name, the size you were viewing and a picture of each
screen involved. Agent edits go through the agent's private copy and a proposal as for Markdown; the result then
shows on the design itself, outlined, with Keep, Discard, Try again and Changes (variations flip in place). After an Agent edit the app shows
the agent a picture of its result once, so it can fix what looks wrong. Change cards render the design before and
after.

A **canvas** (`.canvas`, the open JSON Canvas format) arranges many such HTML screens of an application on one board:
sections per flow, screens at device sizes and in states, steps from a button to the screen it opens, and **Play** to
click through a flow. The same selection dialog works across screens. A **Components** section shows the project's
**design system** (tokens and shared components) that every screen uses.

In scope: the core (HTML and canvas document kinds, element anchors, design drafts with places, design
requests, image evidence, the design frame's file serving and message checks, provider image delivery, the look-again
pass, in-place results and variations, direct edits written into the HTML, canvas parsing and arrangement edits,
own edits and per-document history, the design-system link, rendered review data; standalone export is deferred, D59), the Tauri
desktop app (design frames, probe script, document bar, design bar, selection dialog and tool strip, properties
panel, tray, sizes, full screen, capture, canvas surface, Play, result bars, Version history panel, change-card and
full-review views), the three providers (Codex, Claude Code, ACP), collaboration messages for design requests and
images, docs and e2e scenarios.

Out of scope: Save as standalone HTML (deferred, D59); Match, Sketch, the Hand tool, the Overlay review mode, resize
handles and Move up/down, and More ▸ Ask in chat instead (cut, D58); direct edits by guests (D60); Turn into component,
the "Screens using it" change-card tab, Start a design system and Add ▸ Component… (deferred, D61); moving elements by
drag and adding new elements by hand (D45; ask the agent), state and theme toggles
(dark, hover, reduced motion), Version history for documents other than designs and canvases (D47), HTML outside
specifications and the design system, device bezels, several screens
inside one HTML file (a canvas arranges files), pages inside one canvas (D39), canvas node types other than group and
file (shown as a placeholder), places added to a reply in an existing thread (a new request starts a new discussion),
designs inside new-specification creation and specification references (both stay Markdown-only). Swift app and
`crates/peer-spec-ffi`: not touched.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-008 | The design frame follows the content-surface model (custom scheme, opaque origin, per-response CSP, no bridge; design §7.3, P5). **Overrides for design frames only (D25):** D24's "scripts stay packaged-only" and D37's acceptance of a passive bridge check; an active hostile-design proof replaces the passive check for this frame (REQ-189.5). D35 (unsandboxed CEF renderers on Windows) is accepted for design scripts as well. D39 (project trust) applies: untrusted projects run no design scripts (D24). D32 bounds the threat model and Open in browser. |
| SPEC-009, SPEC-018 | Roles and the guest message flow apply to design discussions with the same rules as Markdown discussions (D19). The collaboration protocol gains design requests and a guest image upload as an optional `design` capability, with no major version change (design §13). Guests make no direct edits (D60). |
| SPEC-015, SPEC-020 | The selection dialog **is** the floating comment composer of comment anywhere (SPEC-015 REQ-090.4) with a design tool strip at its side (D30); its To chip carries the Chat and your agent modes (C, A; D11). Change cards are reused; a change card for a design gains a rendered display (REQ-186) and an in-place result (REQ-229). |
| SPEC-016 | Agent edits use the private copy and byte-derived proposals; designs and canvases join the text kinds that derive proposals; a follow-up turn revises the pending proposal as today. Keep in place accepts the proposal; Discard rejects it; Try again resends the request (D35, D63). |
| SPEC-021, SPEC-023 | Provider status and ACP capabilities; image input is gated per provider (REQ-184). |
| SPEC-022 | Not used now (D2). |

Implemented specifications are not edited; this one wins where it conflicts. **Exception to an invariant (D44):**
"canonical specification files change only through reviewed acceptance (or explicit auto-approve)" keeps holding for
every agent change. A person's own direct edits and canvas arrangements in the app are their own authoring, like
editing the file in an editor: they apply at once through the same crash-safe file writing as acceptance, are not
proposals, and are recorded in the device's local history (D48). The repository's `AGENTS.md` invariant gets this
wording when the first own change is implemented.

## Decisions

### From the proposal (2026-10-18 and 2026-10-21)

D1–D13 as recorded in [proposal.md](proposal.md). In short: D1 every request goes to the agent; D2 core parts built
in; D3 named device sizes; D4 network rules (opaque origin, scripts allowed, CDNs cdnjs, jsdelivr and unpkg, Google
Fonts, no API calls, blocked requests listed and passed to the agent); D5 view only by default with the Design split
button; D6 Select, Text, Tweaks first (**revised by D34 and D38**); D7 Open in browser opens the saved file
unsandboxed; D8 what a mark carries; D9 screenshots from design mode's first release, native image input with a
file-path fallback; D10 marks become anchored discussions; D11 Chat and Agent (C, A); D12 the app's one-pass visual
check; D13 after SPEC-021.

### Recorded with the user (2026-10-21/22)

| ID | Decision |
|---|---|
| D14 | (Q6) The look-again pass (D12) is **on by default** for every Agent edit that changes a design; exactly one extra turn; a switch in the request bar turns it off and is remembered per person. The app does not try to tell text-only from layout edits. (Since D31 the switch sits in the tray and in the selection dialog's options.) |
| D15 | (Q7) Each mark also carries a **short fixed list** of computed styles (font size, font weight, colour, background colour, display, width, height, margin, padding, gap) and the element's accessible role and name. Same list every time. |
| D16 | (Q8) **Save as standalone HTML** ships in increment 1 from the Design menu. It downloads only from the D4 allowed hosts, on the user's click. **Deferred by D59.** |
| D17 | **One request is one discussion.** It holds the message, all numbered marks with their notes, the tweaks and the screenshot; it is listed at mark 1's element with "‹n› marks". Any mark's number on the design opens it. A single mark is a discussion on that element. (Since D31 marks are called places and the listing reads "‹n› places".) (Since D44 tweaks and edits are not part of a request.) |
| D18 | A design may load files from the **whole project folder** (not only the specification folder). Anything outside the project, and every network request D4 does not allow, is blocked and listed. |
| D19 | **Guests as for other discussions:** the same role rules as Markdown discussions apply to design discussions; marks and screenshots show for everyone. A guest's screenshot is taken by the guest's app and travels to the host with the message. |
| D20 | **After send, the design shows the saved file again.** Retyped text and tweaks are previews; the screenshot sent with the request is taken with them applied, so the agent and the discussion keep what you previewed. The result appears in the change card (and, since D35, in place on the design). (Since D44 retyped text and tweaks apply to the file at once; only places are sent.) |
| D21 | The screenshot is **always attached** to a design request and shown as a thumbnail in its message; there is no switch. (On a canvas: one picture per screen involved, D39.) |
| D22 | A mark whose element cannot be found after an edit shows its discussion as not attached; you reattach it by clicking an element, as for Markdown. An element made by the design's own script is marked on the nearest element that is in the file, and the mark says so. Tweaks lists the custom properties the design declares on `:root` or `html`. |
| D23 | Dependencies approved 2026-10-22 (exact versions, already in `Cargo.lock`; core `ureq` is not used at runtime while standalone export is deferred, D59): core `ureq =3.4.2` (MIT OR Apache-2.0); desktop on macOS only `objc2 =0.6.4` (MIT), `objc2-web-kit =0.3.2`, `objc2-app-kit =0.3.2` (Zlib OR Apache-2.0 OR MIT), `objc2-foundation =0.3.2`, `block2 =0.6.2` (MIT). Licences recorded in `THIRD_PARTY_NOTICES.md` and `supply-chain/` when added. |
| D24 | In a project **not marked trusted** (SPEC-008 D39), a design renders with **no scripts** (its own and CDN scripts) and a quiet note "Scripts are off until you trust this project" with Trust…. |
| D25 | On Windows, design scripts (including CDN scripts) run in the embedded Chromium **without its process sandbox** until the runtime supports it, as accepted for Markdown (SPEC-008 D35). Increment 1 adds an active test in which a hostile design tries to reach the app and must fail (REQ-189.5). |
| D26 | (Deferred with standalone export, D59.) Standalone downloads check certificates against **Mozilla's list** (`webpki-roots =1.0.9`, already in `Cargo.lock`), shipped in the app; its licence CDLA-Permissive-2.0 is allowed at runtime for that exact crate. Networks that replace certificates make downloads fail; those files stay links. |
| D27 | **Open in browser** uses the default **web browser** (the program set for `https` links), given the saved file; only when none is set does it use the program set for `.html` files. |
| D28 | **A request without marks** is a discussion on the design as a whole ("Whole design"). The message is **optional** when there are marks with notes, text changes or tweaks; the posted message then lists them, numbered, in the user's own words. |
| D29 | **Guests see designs without project files outside the specification folder**: those requests are blocked and listed as "not shared"; their screenshots show what they see. Sharing sends nothing new. |

### Recorded with the user (2026-10-24, round 2)

| ID | Decision |
|---|---|
| D30 | **The selection dialog is the app's comment box.** Clicking an element in design mode opens the floating composer of comment anywhere (SPEC-015 REQ-090.4) under it: the quote line (what you selected), the field, attachments, the To chip and Send. A **tool strip** sits at its side with the design tools. **Typing first** (C1): the field takes the keyboard on every selection, so you click and type in one go; single-key tool shortcuts work after Esc or with nothing selected. While the field is empty it offers a few **starters**, a fixed set per kind of selection (not generated); choosing one fills the field for you to finish. This replaces the request bar with numbered marks and notes below the design. |
| D31 | **Several places, one request.** Another place (tool strip) keeps the current place with its words, outlined on the design, and you select the next place. Kept places wait in a **tray** at the bottom of the design and go as one request, numbered, each with its own words. Enter in the dialog sends the kept places together with the current one; the tray's Send sends the kept places. One request is still one discussion (D17). |
| D32 | **An empty box still sends**: the request asks the agent to polish the selection with the fixed wording "Polish this: keep the content and behaviour, use the design's own tokens". |
| D33 | (C2) ~~Simple edits still go through the agent.~~ **Superseded by D44** (2026-10-24): direct edits apply at once. D1 still holds for everything sent as a request. |
| D34 | **Direct edits in the first selection release:** Text (double-click or the strip), Style, ~~**Resize** by the selection's handles~~ (cut, D58), **Remove** (Delete), as listed in D45 (as trimmed by D58). Tweaks stays as the design-wide control (D22) and, on a canvas, applies to every screen that uses the design system's tokens. This revises D6. (How they apply: D44.) |
| D35 | (C3) **Results are reviewed in place.** When the agent's proposal is ready, the design shows the agent's version outlined, with a small bar: Keep, ~~Undo~~ Discard, Try again (D63) and Changes (the change card). **Keep accepts the whole proposal; Discard (earlier "Undo") rejects it.** When the proposal also changes files other than the screens shown, Keep opens the change card first and says "and ‹n› more files". Change cards stay for the full diff. |
| D36 | (C4) **Variations:** one agent turn writes three alternatives of the selection, marked, in its private copy; the design flips through them (‹ 1 / 3 ›) and **Keep this** keeps one; Peer Spec drops the other two without another turn, then accepts. |
| D37 | **Tool strip actions** (More ▸ Link to screen… starts a step from the selection, as the round handle does, REQ-234): Variations; ~~**Match**~~ (cut, D58); Style; Text; **Component** (edit the shared component, use an existing one here; ~~turn this into one~~ deferred, D61); **More** (add states: empty, loading, error; fill with realistic content; check at other sizes; link to screen; remove; ~~ask in chat instead~~ cut, D58: the To chip covers it); **Another place**. Each sends the words in the field with it, when there are any. |
| D38 | **Area** (drag over any region, even across screens) and ~~**Sketch** (draw what you mean)~~ (Sketch cut, D58; Area stays) ship in the first release (with pictures; across several screens once the canvas lands); both open the same dialog and send a picture with the region. Sketch replaces the deferred Draw (D6). |
| D39 | **App canvas format:** a `.canvas` file in **JSON Canvas 1.0**: `group` nodes are sections, `file` nodes are screens (an HTML file; width and height are the device size in CSS px; `subpath` names the state, read by the screen from its address), `edges` are steps. A `peerspec` key adds which element a step starts from and where Play starts. Other node types show as a placeholder. A specification may hold several canvases; there are no pages inside one. |
| D40 | (C6) **Arranging the canvas is your own edit**: moving and resizing screens, drawing sections and connecting steps are saved at once and are undoable; they change only the canvas file. Everything that changes a screen's HTML goes to the agent. |
| D41 | (C6) **Live screens and pictures:** screens visible at a readable size run live; screens out of view or very small show a picture of their last render. |
| D42 | (C5) **One design system per project**, shared by every specification and canvas: the tokens stylesheet, the shared components and a gallery page with one state per component. A canvas shows it in a **Components** section; Component in the tool strip offers "Edit ‹component› (‹n› screens)", and that change card shows every affected screen. Its files change through reviewed proposals like specification files. Where it lives on disk: Q10. |
| D43 | **Play** clicks through a canvas's steps from its start screen inside the canvas area; clicking anything but a step's element shows the tappable parts. |
| D44 | **Direct edits apply at once**, as Claude Design's do: the app writes the change into the HTML file itself (no agent turn, no review card, no proposal) through its crash-safe file writing, and records it in local history (D48); canvas arrangement (D40) works the same way. They are exact byte edits of the element's text, its `style` attribute, a token's declaration or the element's whole source range (remove, duplicate, move); nothing else in the file is rewritten. Edits are for people who know what they want; the comment box stays the main path. |
| D45 | **The properties panel** (Style in the strip, `Ctrl+\` / `Cmd+\`) holds: text (retyped in place), font family, size, weight, line height, text and background colour, inner and outer spacing, gap, corners, ~~width and height (also by handles)~~ (cut, D58), and the element actions Duplicate (in the panel, no shortcut), Remove (Delete) and ~~Move up or down among its siblings (Alt+arrow keys)~~ (cut, D58). Values offer the design's own tokens first, then any value. Adding elements, moving them freely and adding fonts the design does not load are requests to the agent. |
| D46 | **History, like Miro's version history:** Ctrl+Z and Ctrl+Shift+Z undo and redo your own changes step by step; the **Version history** panel lists the kept versions of the design or canvas, newest first and grouped by time (your edits, each accepted agent change with a link to its discussion, restores), shows any version rendered, and **Restore this version** brings it back as a new change. |
| D47 | Local history is **recorded for every text document** the app changes but **shown for designs and canvases** in this specification; other documents follow in their own specification. |
| D48 | **Local history, like IntelliJ's and VS Code's:** a separate store on this device, not shared and not evidence. It keeps a document's versions from the **last 5 days on which the document changed** and **at most 100 versions per document**, whichever is fewer, within a total storage cap; older versions are dropped. **Clear history** empties it for one document (History panel) or for all (Settings → Storage). Clearing frees the stored copies of those versions unless something else (a proposal, an anchor) still uses them, and never touches discussions, change cards or the files. Agent proposals stay permanent records in their discussions as today. |
| D49 | **Guests have no Version history, Undo or Restore** in a shared specification: history lives on the host's device (D48), only the host can go back in it, and a guest cannot revert the host's files. ~~A guest who may have edits applied can still make direct edits; they reach the host and appear in its History under the guest's name.~~ Guests make no direct edits in this specification (D60). |
| D50 | **Keys that write act only in the app.** Delete, Backspace, Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y (and Ctrl+D and Alt+↑/↓ should they return; they are cut by D58) change files only when the keyboard focus is in the app, never when the design frame forwards them, since a design's own scripts can forge what the frame sends. A hostile design can still mislead what is outlined; that residual risk is accepted under SPEC-008 D32, and every write is undoable and listed in Version history. |
| D51 | **A result and direct edits exclude each other.** While a screen shows an agent's result, direct edits, Tweaks, Undo, Redo and Restore are off on that screen ("Keep or discard the result first"), so the agent's unreviewed content is never written as your own change. |
| D52 | **One request, one specification.** All places of a request are in one specification; places from a screen and from the design system (another specification) cannot be combined ("Send these separately"). Edit component opens its request on the design system's specification. |
| D53 | **Pictures are message attachments.** Request and look-again pictures are stored and delivered with the existing composer attachments (validation, limits, providers, capture copies); the design request adds only which screen and role each picture has. They count toward a message's attachment limit. |
| D54 | **Keep after the file changed.** When a screen's file changed after the agent's proposal was made (for example by your direct edit), Keep opens the change card's refreshed preview to review and accept, as Accept does today; "different places apply together" waits for SPEC-020 D7. |
| D55 | (Q9, answered 2026-10-25) If the T4.1 probe shows Chromium does not paint a hidden or covered window, the look-again pass **waits until the main window is visible** (no app-wide background painting). |
| D56 | (Q10, answered 2026-10-25) The design system is **a specification the person chooses** as the project's design system; other specifications' screens link its files. |
| D57 | (Q11, answered 2026-10-25) Canvas keys are written **sorted** in the first release; no `preserve_order` feature. |

### Recorded after the product review (2026-10-25; the owner delegated these choices)

| ID | Decision |
|---|---|
| D58 | **Lean scope.** Cut: **Match** (D37's strip action); **Sketch** (REQ-236's sketch; Area stays); the **Overlay-with-opacity** review mode (REQ-186; side by side and outlines stay); the **Hand tool** (dragging empty canvas space pans; Space-drag too); More ▸ **Ask in chat instead** (the To chip covers it); **Resize handles and Move up/down** (REQ-180's resize and move, D34's handles; width and height leave the properties panel). Remove and Duplicate stay (Duplicate without the Ctrl+D shortcut; it is in the panel's actions). Text, colour, background, font, size, line height, spacing, corners and Tweaks stay. |
| D59 | **Standalone HTML export deferred** (REQ-177, D16, D26, T1.7 and the `ureq`/`webpki-roots` runtime use): not in this specification's release; Open in browser covers showing a design. IDs are kept and marked deferred. The Design menu holds Open in browser, Version history… (D62) and Show source. |
| D60 | **Guests do not make direct edits** in this specification: they select, comment and ask agents by the Markdown rules; the guest `OwnChange` command (REQ-188.1, design §13, the collaboration part of T6.5, the guest-edit part of SCN-571) is cut. Guests still have no Version history, Undo or Restore (D49). |
| D61 | **Design-system extras deferred:** Turn into component, the "Screens using it" change-card tab (REQ-235.4), Start a design system (REQ-235.5) and Add ▸ Component…. Kept: choosing a specification as the design system (D56), the Components section on a canvas, Component ▸ Edit and Use here, and Tweaks of `tokens.css`. |
| D62 | **Version history stays but leaves the design bar:** it opens from the Design menu ("Version history…") and Ctrl+Shift+H; the design bar holds Undo and Redo only. The panel, Restore, Clear and the Settings › Storage row stay as specified. |
| D63 | **Result bar: Keep · Discard · Try again · Changes.** "Discard" replaces the result bar's "Undo" (it rejects the proposal), so "Undo" only means undoing your own change. **Try again** discards the result and resends the same request (same places, words and action) as a new turn of the same agent context, giving another take. A canvas result (REQ-238) uses the same bar instead of its own Before/After/Discard/Accept bar; Before \| After flipping stays on that bar as a toggle for canvases. |
| D64 | **The mode button is "Design mode"** (and "Done" while on), so it does not repeat the "Design" document tab. |
| D65 | **First use and discovery:** "Design a screen…" (REQ-187) moves from increment 8 to increment 2 (T2.7); the Documents ▾ menu lists designs and canvases in their own "Designs" group; a specification with no design shows "Design a screen…" in its menu, and an empty canvas shows "Add a screen" at its centre; Add on a canvas holds New screen…, Section and Existing HTML file… only (State of selected screen and Variations of selected screen are cut: the strip's Variations and Add states cover them). |
| D66 | **Design surface fit:** entering design mode lets a pinned Discussions panel float (as the existing width-priority rule does) and restores it on Done; the design bar puts the tools at the start (Select, Area, Tweaks, Undo, Redo) and size and full screen at the end; blocked requests show as a quiet shield icon with a count at the end of the bar, with details in its popover; the default size is the design's `<meta name="viewport">` width or the canvas node's size when present, else the size last used in that specification, else Fit width; while a request cooks, a small "cooking" marker shows at place 1 on the design; the frame gets a 1 px edge and the served copy uses thin overlay scrollbars (served copy only, never the file). |
| D67 | **Nothing about design where there is no design.** Most specifications are backend or text-only, so a specification (and a project) without any design or canvas shows no design controls, groups, starters, settings or tools: no Designs group, no Design mode button, no design-system entry, no Version history entry. The one way in is **Design a screen…** as the last item of the specification's ⋯ menu in the navigator. Design controls appear once the specification holds a design or canvas, and only on those documents; "Use as design system" appears only in the menu of a specification that holds designs. |

## Terms

- **Design** — an `.html` or `.htm` file inside a specification (or the design system's gallery, D42). **Design
  frame** — the sandboxed frame that renders it. **Probe** — the small packaged script the app adds to the served copy
  of a design to report clicks, boxes and styles.
- **Canvas** — a `.canvas` file inside a specification (D39). **Screen** — a file node of a canvas, shown as a design
  frame at its size and state. **Section** — a group node. **Step** — an edge, from an element of one screen to
  another screen. **Start** — the screen Play begins with.
- **Selection** — what you clicked or drew: one or more elements (on one or several screens), a whole screen, an
  **area** (a sketch was cut, D58). **Selection dialog** — the comment box opened at the selection, with the **tool strip** at
  its side (D30).
- **Place** — a selection kept for a request, with its words (earlier "mark"). **Direct edit** — a change you make
  yourself in the properties panel or with Tweaks, applied to the file at once (D44). **Tweak** — a new
  value for one of the design's CSS custom properties. **Tray** — the bar listing kept places that wait to be sent.
- **Own change** — a direct edit, a canvas arrangement, an undo, a redo or a restore, written at once and recorded in
  local history (D44). **Local history** — this device's limited, clearable record of document versions (D48).
  **Version history** — the panel that lists a document's versions from local history; **Restore** brings one back as a new
  own change (D46).
- **Design draft** — the unsent places, recipient and size of one person on one design or canvas. **Design
  request** — what one sent message carries: action, places, size, blocked requests and pictures. **Result** — an agent's proposal shown in place on the design (D35); a **variation result** holds three
  alternatives (D36).
- **Look-again pass** — the app's one follow-up turn that shows the agent its result (D12, D14). **View** — one
  registered rendering of a design from one source: the live file, a proposal's before or after, or an agent's
  private copy.
- **Design system** — the project's shared tokens, components and gallery (D42). **Components section** — the
  canvas section that shows it.

## Requirements

### REQ-172: HTML designs as documents

1. A file with the extension `.html` or `.htm` inside a specification SHALL be a document of a new kind, Design,
   listed in the navigator and opened in the reader like other documents. HTML outside specifications SHALL keep
   today's behaviour (the design system's gallery is shown through a canvas, REQ-235).
2. A design SHALL open view only: rendered in the design frame with no tools, its own scripts running (subject to
   D24), scroll and clicks behaving as on a page (with REQ-173.5's link rule).
3. Show source SHALL show the file's text in the existing source view; the Read | Source switch SHALL work as for
   other text documents.
4. A design SHALL be text for the byte-level rules that today accept Markdown or source text: reading, revisions,
   anchors, discussion drafts, proposal derivation and peer edits, including the null-byte check source text gets.
   New-specification creation and specification references SHALL exclude designs. The 2 MiB text limit SHALL apply;
   a larger file SHALL show the existing "too large" state.
5. A design that changes on disk SHALL reload in its frame, keeping the chosen size; places of discussions and of the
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
7. Rendering a design or a canvas SHALL never start an agent, a network request by the app, or a write to the
   project or the app's store; the only write is the picture cache of canvas screens (REQ-232.3), outside both.

### REQ-174: Design button and menu

1. When a design or a canvas is open, the document bar SHALL show a split button where the Markdown pointer control
   sits (left of Read | Source): main action **Design mode** (enters design mode, D64), menu **Open in browser**,
   **Version history…** (D62) and **Show source**; ~~Save as standalone HTML…~~ is deferred (D59). The Markdown pointer
   control SHALL not show for designs and canvases.
2. In design mode the main action SHALL read **Done** and leave design mode; Esc SHALL do the same when nothing is
   selected, no dialog or popover is open, nothing is being edited and full screen is off.
3. Labels SHALL be sentence case; disabled items SHALL say why in their tooltip.

### REQ-175: Sizes and full screen

1. The size control SHALL offer, grouped in one menu: Fit width; the named devices of D3 (re-checked against vendor
   sizes before building); Custom (width and height in CSS pixels, 200–3840); and Rotate (swaps width and height;
   disabled for Fit width). The bar SHALL show the current size as "‹w› × ‹h›" and its name. On a canvas each screen
   has the size its node gives; the size control shows while one screen is open (REQ-232.4).
2. A design larger than the available space SHALL be scaled down to fit, never cropped; the scale SHALL be shown
   when below 100%. The size SHALL be kept per design while the app runs, in view only too. The default size (D66)
   SHALL be the width of the design's `<meta name="viewport">` when it names a number of pixels (the canvas node's size
   for a canvas screen), else the size last used in that specification, else Fit width.
3. Full screen (button; F11 on Windows and Linux, Ctrl+Cmd+F on macOS) SHALL hide the navigator, document bar and
   Discussions panel and keep a small floating bar with the design tools, size and Exit; the tray and dialog stay.
   Esc SHALL leave full screen first.
4. The size control and full screen SHALL be design-bar controls; view only keeps no tools of its own (D5) and shows
   the design at the size last chosen.

### REQ-176: Open in browser

1. Open in browser SHALL open the saved file on disk in the default web browser (D27), so relative files resolve as
   on disk and only accepted content shows (D7). Only the open design's own file SHALL be openable this way.
2. The feature documentation SHALL say that outside the app the design runs without the frame's rules: its scripts
   may call APIs.

### REQ-177: Save as standalone HTML — Deferred (D59)

**Deferred (D59):** not part of this specification's release; the text below is kept for the later specification that
takes it up. Open in browser (REQ-176) covers showing a design outside the app.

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
   Discussions panel begins). Its tools SHALL be at its start: **Select** (V), **Area** (R), **Tweaks**, **Undo** and
   **Redo**, and on a canvas **Add** (REQ-237); ~~Sketch (D), Hand (H) and Versions~~ are not there (D58, D62). Its end
   SHALL hold the size control, full screen and, when there are blocked requests, a quiet shield icon with their count
   whose popover lists the details (REQ-173.5; D66). On a canvas it also holds jump-to-section, zoom, Fit and Play
   (REQ-232, REQ-233). It SHALL fit from the main window's minimum width without horizontal scroll, folding controls
   into a menu before clipping.
2. The **tray** SHALL sit at the bottom of the design or canvas while the design draft has kept places; Ctrl+J
   (Cmd+J) SHALL show or hide it. It lists them as numbered chips (each removable), an optional note
   for the whole request, the look-again switch (your agent only, D14) and **Send to agent**.
3. The design draft (kept places with their words, recipient, size) SHALL be kept per person and
   design or canvas, durably: it survives Done, Esc, switching documents or windows, and restarting the app. Clear
   (tray menu) SHALL discard it after confirmation; sending SHALL empty it.
4. When a design changes on disk, the draft's places on it SHALL relocate to the new revision like discussion
   anchors; a place that cannot be found SHALL show "Not found" in the tray and can be removed or picked again;
   sending SHALL require that no place is "Not found".
5. Design mode SHALL be available to everyone who may start discussions on the specification (owner, and guests by
   the Markdown rules, D19).
6. Entering design mode SHALL let a pinned Discussions panel float, as the reader's existing width-priority rule does,
   and Done SHALL restore it (D66).

### REQ-179: Selection and the selection dialog

1. With Select, hovering SHALL outline the element under the pointer. A click SHALL select the element and open the
   selection dialog (REQ-179.6); Shift-click SHALL add or remove an element, on a canvas also on other screens; the
   dialog's ↑ parent control and `[` / `]` SHALL move a single selection to the parent or first child element; a
   click on empty space SHALL clear the selection. At most 24 places SHALL make up one request.
2. While a tool is active, the design's own pointer and keyboard handlers SHALL not receive the clicks and keys the
   tool uses.
3. Places and the selection SHALL follow their elements across sizes, scrolling and reloads; a place whose element is
   hidden at the current size SHALL not draw, and the tray SHALL say "‹n› not shown at this size".
4. An element that has no place of its own in the file SHALL be selected as its nearest ancestor that has one, and
   the dialog's quote line SHALL say why: "made by the design's script" (created or cloned by script, including
   several elements that carry the same place) or "added by the browser" (implied `html`, `head`, `body`, `tbody`).
   It SHALL keep the element's own path and text (D22). A design built entirely by script (for example React rendered
   in the page) therefore offers its nearest source elements; the feature doc SHALL say so.
5. Each place SHALL carry (D8, D15): its screen (file and, on a canvas, node and state), the element's source range
   and lines in the revision on screen, its path (tag, id and classes from the root), a text excerpt, its box in CSS
   pixels, the viewport size and name, the D15 computed styles, its accessible role and name (computed from the
   element's markup; see design) and its words.
6. The selection dialog SHALL be the comment-anywhere composer (SPEC-015 REQ-090.4) opened under the selection (D30):
   the quote line ("element · ‹screen› › ‹label›", "‹n› elements on ‹m› screens", "screen" or "area"), the
   field with the placeholder "Comment, or ask the agent about this ‹kind›…", attachments, the To chip (Chat or your
   agent and the other recipients the composer offers) and Send. The field SHALL take the keyboard focus on every
   selection made by the person (C1).
7. While the field is empty, the dialog SHALL offer three starters chosen by the kind of selection (a button, a text,
   a container, several elements, a screen, an area); choosing one SHALL put its text in the field without
   sending.
8. The **tool strip** SHALL sit at the dialog's side with the actions D37 lists, as trimmed by D58 and D61, for the
   kind of selection: for elements Variations, Style (the properties panel), Text (single text element), Component
   (Edit, Use here), Another place and More; for a screen
   Open, Variations, Play from here, Another place and More; for an area Variations, Another place and More. (~~Match~~
   and the sketch's ~~Clear drawing~~ are cut, D58.) More holds Add states, Fill with realistic content, Check at other
   sizes, Link to screen and Remove. Disabled actions SHALL say why in their tooltip.
9. Esc in the dialog SHALL close it and clear the selection; an unsent field with text SHALL be kept as the
   selection's words until the draft is sent or cleared (it reopens with the same selection); it SHALL not become a
   kept place in the tray. Single-key tool
   shortcuts SHALL work when the field does not have the focus.

### REQ-180: Direct edits and Tweaks

1. **Text:** double-clicking an element that holds only text in the file, or Text in the strip, SHALL open a field the
   app places over the element with its text; Enter or leaving the field SHALL apply the new text (D44). Markup SHALL
   not be editable; an element holding markup, and `script`, `style`, `title` and `textarea` elements, offer Text
   disabled with "Holds more than text; ask the agent". The text SHALL be written with `&`, `<` and `>` escaped and
   non-breaking spaces as `&nbsp;`.
2. **The properties panel** (Style in the strip, `Ctrl+\` / `Cmd+\`) SHALL show, for the selected elements, the
   properties D45 lists (as trimmed by D58: no width and height) with their computed values. Each value SHALL offer the design's own custom properties of
   that kind first (REQ-180.5), then a free value (colour well and text for colours, number and unit for lengths, the
   families the design declares or loads plus generic families for fonts). Choosing a value SHALL apply it to every
   selected element (D44).
3. ~~**Resize:** a single selected element SHALL show handles on its right edge, bottom edge and corner; dragging SHALL
   preview the new size and apply it on release.~~ **Cut (D58).**
4. **Remove** (Delete or Backspace with no field focused, or More ▸ Remove) and **Duplicate** (the properties panel's
   action; no shortcut, D58) SHALL apply at once. ~~Move up / Move down among the element's siblings (Alt+↑ / Alt+↓)~~
   is cut (D58).
5. **Tweaks** SHALL open a popover listing the custom properties the design declares on `:root` or `html` (D22) with
   their current computed values: colours with a colour well and text field, lengths with a number field and unit,
   others as text; properties declared in a file that cannot be written (REQ-180.7) SHALL be listed read only with
   that reason. A change SHALL preview live while it is being made and apply on release or Enter. On a canvas
   Tweaks SHALL list the properties of the design system's tokens stylesheet (REQ-235) and preview in every screen
   that uses it.
6. Direct edits SHALL be written by the core as exact edits of the revision on screen: an element's text content, a
   declaration in its `style` attribute (added when missing), a token's value in its declaration, or the element's
   whole source range (remove, duplicate); no other byte of the file SHALL change. Values SHALL be written as
   `var(--token)` when a token was chosen.
7. A direct edit SHALL be refused, with the reason shown and nothing written, when: the file changed since it was
   shown ("The design changed; try again", and it reloads); the element is a stand-in (REQ-179.4: "Made by the
   design's script; ask the agent"); the token is declared in a file outside the specification and the design
   system ("Defined outside this specification"); the screen shows
   a result (D51: "Keep or discard the result first"); or the person is a guest (REQ-188.1, D60).
8. Style, Text and Tweaks SHALL be disabled, with the reason in their tooltip, when the design's scripts are off
   (D24); Tweaks SHALL also be disabled when the design declares no custom properties.
9. Keys that write (Delete, Backspace, Undo and Redo) SHALL act only when the keyboard focus is in
   the app; keys forwarded from the design frame SHALL never write (D50). Esc in the dialog returns the focus to the
   app's design surface, not to the frame.

### REQ-181: Design requests

1. A design request SHALL carry an **action**: Describe (the words), Polish (empty field, D32), Variations,
   Component (edit or use; turn into is deferred, D61), Add states, Fill with realistic content or Check at
   other sizes (~~Match~~ is cut, D58); plus the kept places with their words, the current selection as the last place, the optional tray
   note, the recipient from the To chip and, for your agent, the look-again switch (D14).
2. Enter or Send in the dialog, and the strip's actions that send (D37), SHALL take the pictures (REQ-183), then
   create one discussion (D17) whose first message carries the design request, and act as the
   composer does for that recipient: Chat posts; your agent starts a turn (or queues behind a running one). The
   tray's Send to agent SHALL do the same for the kept places with the Describe action. A request on a screen without
   an element SHALL be placed on the whole design (D28). Places from two specifications SHALL not be sent together
   (D52: "Send these separately").
3. The message SHALL be the dialog's words when there is one place; otherwise, and when the words are empty, the
   message SHALL be posted as the numbered list of places with their words, then the tray note (D28); an empty Polish
   request SHALL be posted as D32's wording.
4. After send the design draft SHALL be empty, and the design SHALL show the saved file until a result arrives
   (REQ-229), with a small "cooking" marker at place 1 while the request is cooking (D66). A send that fails SHALL keep the draft. Direct edits are already in the file and need no sending.
5. The agent SHALL receive the design request as context: action, file or canvas, revision, size, each place
   (REQ-179.5) with its words, the blocked requests (REQ-173.5), on a canvas the canvas map
   (REQ-231.5), and the pictures (REQ-184).
6. The discussion SHALL be listed in the Discussions panel at place 1's element with "‹n› places", or as "Whole
   design". A design SHALL show a small marker for each of its discussions at its first place, and the numbered places
   of the open discussion; any number or marker SHALL open its discussion.

### REQ-182: Element anchors

1. A place's position SHALL be an element anchor in the core: the element's start tag as an exact source range and
   quote with context, plus the path, tag, id, classes and a text excerpt as landmarks; "Whole design" anchors the
   document's first start tag with a whole-design scope. An area SHALL be anchored as the whole design of
   each screen it covers, with its region in CSS pixels of that screen. Its evidence SHALL be digested and checked
   like other anchors.
2. After the design changes, an element anchor SHALL relocate by exact quote with context, then by unchanged-region
   mapping, then by landmarks (same tag and id, or same tag, classes and text, or same path and text); otherwise it
   SHALL be unattached. Relocation SHALL never guess between equal candidates.
3. An unattached design discussion SHALL show as not attached and offer reattach by clicking an element, keeping the
   original evidence (append-only, as for Markdown).
4. The element's full source range (start tag to matching end tag, or the start tag alone for void and unclosed
   elements) SHALL be derived in the core from the revision, never taken from the frame.

### REQ-183: Screenshot evidence

1. On send, the app window SHALL capture the visible area of each screen the request's places are on (at most 8,
   in place order) with the numbered places, at the design's CSS size where the platform allows, PNG, with the long
   edge at most 2576 px and at most 3.75 MiB each (so its base64 form stays within 5 MB; JPEG at high quality when
   PNG exceeds it). An area SHALL also be captured as drawn (sketch is cut, D58). The capture SHALL be taken by the host from
   the composited window, never by a script in the frame.
2. Each picture SHALL be stored as an attachment of the posted message (the existing attachment validation and
   limits; pictures count toward the message's attachment limit, and sending is refused with that limit's reason
   when they do not fit), with its role, screen and order recorded beside it (D53).
3. The message SHALL show the images as thumbnails that open full size.
4. If a capture fails, the request SHALL still be sendable; the message and the agent context SHALL say which
   picture is missing and why.

### REQ-184: Images to providers

1. Pictures SHALL reach the agent as the message's attachments do today: copied into the run's capture and given as
   native image input where the provider and the chosen model accept images, else by path. The design request
   context SHALL name each picture with its screen and role.
2. From the user's view every provider SHALL behave the same: same dialog, same thumbnails, same discussion; a model
   without image input gets the paths, and the context says so.
3. Images SHALL be delivered only on the turn they belong to, never repeated by continuity.

### REQ-185: Look-again pass

1. When an agent turn that acted on a design request completes, the request's look-again switch was on, the turn is
   not itself a look-again turn, and the proposal it produced changes a screen of the request or a file such a screen
   loaded when the request was sent, the app SHALL render the agent's copy of each changed screen (at most 4; at most
   3 for a variation result, so that its pictures fit the attachment limit) at its
   size, capture them, post a message from **Peer Spec** in the discussion with the images ("How it looks at ‹w› ×
   ‹h›"), and start exactly one follow-up turn of the same agent conversation asking the agent to compare and fix what
   is wrong. For a variation result the pass shows all three alternatives.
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
   display: Side by side (before and after at the same size, scrolled together) and Source (today's diff); ~~Overlay
   (after over before with an opacity control)~~ is cut (D58). The size SHALL default to the request's size, else the size the design
   was last viewed at, and be changeable.
2. Elements whose source changed SHALL be outlined in the after view; removed elements in the before view.
3. Before and after SHALL render the proposal's recorded bytes for the files it contains and the project's current
   files for the rest, under the design frame's rules.
4. Accept, Reject, per-block decisions and Revert SHALL work as today (per-block in Source).

### REQ-187: Create a design

1. The specification's menu in the navigator SHALL offer **Design a screen…** (built in increment 2, D65), which opens a composer and sends a
   request to your agent that asks
   for a new `.html` design in the specification; the new file SHALL arrive as an added file of an ordinary proposal
   and open rendered in its change card.
2. Every agent turn whose request is on a design or a canvas, that is a look-again turn, or that comes from Design a
   screen or Add (REQ-237) SHALL receive the built-in design guide: self-contained screens with a `<style>` block or
   the design system's tokens stylesheet, custom properties on `:root` for colours and spacing, states read from the
   address's fragment, no API calls (fixtures instead), only the D4 hosts for remote files, the variation markup
   (REQ-230.2), and the canvas format (D39) when a canvas is involved.
3. The Documents ▾ menu SHALL list a specification's designs and canvases in their own **Designs** group, shown
   only when the specification has at least one (D65, D67). A specification without designs SHALL show no design
   control anywhere except **Design a screen…** as the last item of its ⋯ menu in the navigator (D67).
4. A canvas without screens SHALL show **Add a screen** at its centre; it does what Add ▸ New screen… does (REQ-237)
   (D65).

### REQ-188: Shared specifications

1. Design discussions SHALL follow the same role rules as Markdown discussions in shared specifications (D19): who
   may read, start discussions, ask an agent and have edits applied is unchanged. Keep and Discard in place follow the
   rules for Accept and Reject (Discard, Try again). Guests SHALL make no direct edits, Tweaks, canvas
   arrangements or restores in this specification (D60): the controls are disabled with "Not available for guests".
   Guests SHALL have no Version history, Undo, Redo or Restore (D49): the host's local history is the
   only one, and only the host goes back in it.
2. Design requests and their places SHALL travel with the discussion to the host and every member; a guest's
   pictures SHALL be uploaded to the host as objects (verified digest, size and image type) before the message is
   accepted, and replicate like other objects.
3. A look-again pass SHALL run on the device whose agent made the edit.
4. On a guest, files outside the specification folder SHALL not load (D29); they are listed as blocked "not shared".
   A canvas's Components section on a guest SHALL show "Design system not shared" unless the design system is inside
   the shared specification.

### REQ-189: Frame and probe security

1. Every message from a design frame SHALL be accepted only from that frame's window, validated in the core against a
   closed message list with size limits, and SHALL only ever produce view state (hover, picks, boxes, texts, values,
   blocked counts, readiness, step targets). No frame message SHALL start a capture, a request, a navigation of the
   app, a file access or a write; direct edits take their values from the app's own controls, never from the frame.
2. Element positions reported by the frame SHALL be checked by the core against the served revision; an offset that
   is not a start tag of that revision SHALL be refused.
3. Nothing secret SHALL be sent into the frame; the frame SHALL never receive paths outside the project, tokens or
   other documents' content.
4. Views SHALL be registered by the core with unguessable ids and SHALL end when their frame closes; requests for an
   unknown or ended view SHALL be refused. A canvas registers one view per live screen.
5. Before increment 1 is done, an active test SHALL show that a hostile design cannot invoke an app command (through
   `window.ipc`, Tauri globals or the isolation frame), read or script the main frame, navigate the app, open windows
   or reach the network, on Windows (CEF); the result and the frame's renderer-process placement SHALL be recorded.
   A failure blocks shipping scripts in designs (D25).

### REQ-190: Platforms

1. The feature SHALL work in the Tauri app on Windows and Linux (CEF) and SHALL be written for macOS (WebKit) best
   effort; macOS is not validated by this specification. The FFI crate and Swift app SHALL not be changed.
2. Where a platform cannot capture, REQ-183.4 applies and the look-again pass is skipped with the reason.

### REQ-229: Results in place

1. When the proposal from an Agent request on a design is ready (after its look-again pass, if any), each screen the
   proposal changes and that is open SHALL show the agent's version (the proposal's after view) with the changed
   elements outlined, and a small result bar at the request's first place: **Keep**, **Discard**, **Try again** and
   **Changes** (D63).
2. Keep SHALL accept the whole proposal and Discard SHALL reject it, with the same checks, history and recovery as
   Accept and Reject in the change card. When the proposal changes files other than the screens shown, Keep SHALL
   open the change card first, stating "and ‹n› more files" (D35). When a file of the proposal changed after it was
   made, Keep SHALL open the change card's refreshed preview to review and accept (D54). Changes SHALL open the
   change card.
3. While a result is shown, its screens SHALL take no direct edits, Tweaks, Undo, Redo or Restore (D51); selections
   and requests SHALL work. A result whose proposal is decided elsewhere (change card, another device) SHALL leave
   the design and show the file as it now is.
4. The Discussions panel row of the request SHALL show its state: cooking, ready on the design, kept, discarded.
5. Results SHALL survive switching documents and restarting the app (they are proposals); the result bar shows again
   when its screen is open.
6. When the request's edits were applied automatically (auto-approve), there is no result: the screen shows the
   applied file with the changed elements outlined until the next selection, and a bar "Applied by your agent" with
   **Revert** (the existing revert of that proposal) and **Changes**.
7. **Try again** SHALL reject the shown proposal as Discard does and then start a new turn of the same agent context
   that acts on the same request again (same places, words and action, the look-again switch as the request had it),
   so that the agent gives another take; it SHALL post no new message and start no new discussion. It SHALL be offered
   only while the result is pending and no turn of the context runs, and SHALL be refused with the reason otherwise.
   The Discussions row reads cooking again (D63).

### REQ-230: Variations

1. Variations SHALL send a request asking for three alternatives of the selection (with the field's words, when
   there are any).
2. The design guide SHALL tell the agent to write the alternatives into the screen in place of the selected element,
   each in an element carrying `data-ps-variant="1"`, `"2"` and `"3"` inside one wrapper carrying `data-ps-variants`.
   The core SHALL check this markup in the proposal; when it is missing or malformed, the result SHALL show as an
   ordinary result (REQ-229) and say "No variations found".
3. A variation result SHALL show one alternative at a time in place, with ‹ and › to switch (1 / 3), **Keep this**,
   **Discard** and **Try again** (the bar of REQ-229). The served after view SHALL show only the chosen alternative.
4. Keep this SHALL replace the wrapper with the chosen alternative's content in the agent's private copy (removing
   the `data-ps-*` attributes), re-derive the proposal and accept it, without another agent turn (D36).

### REQ-231: Canvas documents

1. A file with the extension `.canvas` inside a specification SHALL be a document of a new kind, Canvas, listed in
   the navigator and opened in the reader. It SHALL be text for the byte-level rules (reading, revisions, proposal
   derivation, peer edits); it SHALL be excluded from new-specification creation and specification references.
2. The core SHALL parse it as JSON Canvas 1.0 (D39): `group` nodes as sections (label, box), `file` nodes as screens
   (file path relative to the specification folder, optional `subpath` starting with `#`, box in CSS px), other node
   types as placeholders, `edges` as steps (from and to node, sides, label). The `peerspec` key SHALL be read at the
   top level (`version`, `start` node id) and on edges (`from`: a CSS selector of the element the step starts from).
   Unknown fields SHALL be kept when the core writes the file.
3. A screen's file SHALL be a design of the same specification or the design system's gallery (REQ-235); any other
   path SHALL show the screen as "File not found" or "Not a design" with its path.
4. A canvas that does not parse SHALL open in Source with the parse error and its position; Design SHALL be disabled
   with that reason.
5. The agent context for a request on a canvas SHALL include a text map of the canvas: sections, screens with file,
   state and size, and steps with their labels and start elements.

### REQ-232: The canvas view

1. A canvas SHALL open view only: sections and screens at their positions and sizes, each screen's label (name,
   state, size; Start on the start screen) above it, and steps as arrows from the start element's box (or the node's
   side when the selector matches nothing, marked "start element not found") to the target screen, with their labels.
2. Moving around SHALL work by dragging empty space (also Space-drag; there is no Hand tool, D58), scrolling with the canvas focused, Ctrl or Cmd with
   the wheel or pinch to zoom (6 %–200 %), the zoom buttons, Fit, and jump-to-section. Labels, arrows and outlines
   SHALL keep their size on screen at every zoom.
3. Screens visible at a readable size SHALL run live (one view each, REQ-189.4); screens out of view or smaller than a
   readable size SHALL show a picture of their last render, kept in the app's cache (D41). A screen with no picture
   yet SHALL show its name and size until it is rendered.
4. Double-clicking a screen, Open in the strip or Enter on a selected screen SHALL open it: the other screens fade, the
   canvas fits that screen, and the design bar shows "‹ Canvas" with the screen's name and file at its start and the
   state and size controls at its end. The same tools and dialog work; Esc or ‹ Canvas returns.
5. All selection, dialog, edit, request and result behaviour (REQ-179–REQ-181, REQ-229, REQ-230) SHALL work on the
   canvas across screens; a request's pictures are per screen (REQ-183).

### REQ-233: Steps and Play

1. Play (button, P) SHALL show the canvas's start screen (else the first screen) at the largest size that fits,
   inside the canvas area on a dark background, with the flow's screens named above it, Restart and Close.
2. Clicking an element that a step starts from SHALL show the step's target screen; clicking elsewhere SHALL briefly
   outline every element of the shown screen that starts a step. Play from here (strip) SHALL start at the selected
   screen. Esc or Close SHALL leave Play.
3. Play SHALL use the screens' live views and their states; nothing is written.

### REQ-234: Arranging the canvas

1. With Select, dragging a screen by its label SHALL move it; dragging its bottom-right label handle SHALL resize it;
   Add ▸ Section SHALL draw a section; dragging the round handle at the right of a selected element to a screen SHALL
   add a step from that element (selector: its `id`, else its `data-id`, else a structural selector the core derives
   from the source map, marked as fragile).
2. Each finished gesture SHALL be saved to the canvas file at once as the person's own change (D40, REQ-239). Only
   the canvas file SHALL change.
3. When the canvas file changed on disk since it was shown, the gesture SHALL be refused with "The canvas changed;
   try again" and the canvas SHALL reload. While an agent proposal that changes the canvas file is pending, arranging
   SHALL be off ("Keep or discard the agent's change first"), since writing the canvas back rewrites the whole file.
4. A new section SHALL be written before every other node (JSON Canvas draws the first node at the bottom); a new
   screen or step SHALL be written after the existing ones.

### REQ-235: Design system and the Components section

1. A project SHALL have at most one design system (D42): a tokens stylesheet, a components script and a gallery
   design with one state per component (fragment `#‹component›`). Where it lives is settled by Q10.
2. A canvas SHALL show the design system as a **Components** section when its screens link the tokens stylesheet or
   the components script: one frame per gallery state, labelled with the component's name and "used on ‹n› screens"
   (screens of the open specification's canvases that use it).
3. Component in the tool strip SHALL offer **Edit ‹component› (‹n› screens)** for an element that is an instance of a
   shared component (its tag is a custom element the components script defines) and **Use ‹component› here**. Edit
   selects the component in the Components section and opens the dialog there, as a request on the design system's
   specification (D52). ~~**Turn into component…**~~ (two requests, one on the design system and one on the screen)
   is **deferred (D61)**.
4. **Deferred (D61).** ~~A request on the design system SHALL be a discussion where the design system's files can be
   proposed; its change card SHALL render every screen of the open specification's canvases that uses the changed
   component, before and after.~~ (A request on the design system is still such a discussion; only the "Screens using
   it" rendered tab is deferred.)
5. **Deferred (D61).** ~~**Start a design system** SHALL ask your agent to create the design system from the project's
   existing frontend files or, without any, from the screens of the open canvas.~~

### REQ-236: Area and Sketch (Sketch cut, D58)

1. **Area** SHALL let you drag a rectangle over any part of a design or canvas, also across screens; releasing SHALL
   select the area and open the dialog. The area keeps its region per screen it covers (REQ-182.1).
2. ~~**Sketch** SHALL let you draw freehand strokes over the design or canvas; releasing SHALL select the sketch and
   open the dialog with the placeholder "What does the drawing mean?". The strokes SHALL be part of the pictures sent
   (REQ-183.1) and their bounding region per screen SHALL be recorded.~~ **Cut (D58).**
3. Areas SHALL never be drawn into the frame; the host draws them above it.

### REQ-237: Add on the canvas

1. Add (canvas bar) SHALL offer **New screen…**, **Section** and **Existing HTML file…** (D65). ~~State of selected
   screen…, Variations of selected screen~~ are cut (the strip's Variations and Add states cover them) and
   ~~Component…~~ is deferred (D61).
2. New screen SHALL send a request to your agent (with the dialog's words) whose
   proposal adds the HTML files and the canvas nodes; the new screens SHALL appear in the result as added
   (outlined dashed) next to the selected screen or in the selected section.
3. **Deferred (D61).** ~~Component… SHALL open the dialog for a request on the design system's specification that adds
   a component (D52).~~
4. Section and Existing HTML file SHALL be arrangement edits (REQ-234).

### REQ-238: Reviewing a proposal on the canvas

1. A proposal that changes screens or the canvas file SHALL, while its canvas is open, outline changed screens with
   "Changed" and added screens dashed with "New", and show the result bar of REQ-229 (**Keep**, **Discard**, **Try
   again**, **Changes**; the same decisions as the change card) with a **Before | After** toggle (D63). There is no
   separate review bar.
2. Before and After SHALL switch the shown screens, steps and texts between the proposal's two sides.

### REQ-239: Own changes

1. Every direct edit (REQ-180), tweak, arrangement edit (REQ-234), undo, redo and restore (REQ-240) SHALL be written
   to the file at once through the same crash-safe file writing and recovery as an accepted proposal, and recorded as
   one local history entry (D48) with the person, the time, a short summary and the file's before and after. It SHALL
   not create a proposal, a change card or a discussion message. A gesture SHALL produce one own change (a drag, a
   value chosen, a text field left, a section moved with its screens).
2. **Undo** (Ctrl+Z / Cmd+Z) and **Redo** (Ctrl+Shift+Z / Cmd+Shift+Z; also Ctrl+Y on Windows and Linux) SHALL work
   on the person's undo stack of the open design or canvas, with no text field focused and the focus in the app
   (D50). The stack holds the person's own changes made from that document, including writes they caused in other
   files (a canvas Tweak writes the design system's `tokens.css`), and restores; Undo reverts the newest change on it
   that is not undone, a further Undo the one before; Redo re-applies the newest undone change; any new own change
   clears what can be redone. Undo and Redo are recorded in Version history but are not themselves on the stack. They
   SHALL be disabled with "Changed since; use Version history" when the file is no longer at the revision the change
   left it at, and with "No longer in history" when its entry was dropped or cleared.
3. An agent proposal for a file changed by an own change after the proposal was made SHALL be accepted only through
   its refreshed preview (D54); a held review decision's Ctrl+Z (today's reader behaviour) SHALL take precedence over
   Undo of own changes.
4. A failed write (file changed, disk error, recovery needed) SHALL leave the file and local history unchanged and
   show the reason; an interrupted write SHALL offer the same recovery as a proposal, and its entry SHALL exist only
   when the write completed.
5. Local history SHALL record: own changes; accepted agent proposals however accepted (Accept, per-block, Keep,
   auto-approve, queued applications); reverts; and peer publications accepted on the host.

### REQ-240: Version history and local history

1. The **Version history** panel (**Version history…** in the Design menu, or Ctrl+Shift+H / Cmd+Shift+H, D62; named
   apart from the agent's Edit history) SHALL list the kept versions of the open design
   or canvas, newest first: own changes, accepted agent changes (with a link to their discussion) and restores, each
   with who, when and a short summary ("Text ‹old› → ‹new›", "fill → --accent", "Moved 3 screens"). Consecutive own
   changes of one person within 10 minutes SHALL be grouped and expandable. The before state of the oldest kept entry
   SHALL be listed as the oldest version ("Oldest kept version").
2. Selecting a version SHALL show the document as it was at that version, rendered with the design frame's rules
   (other files as they are now), read only, with "Viewing ‹time›", **Restore this version** and **Back to current**.
3. **Restore this version** SHALL write that version's bytes as a new own change (REQ-239). It SHALL be refused, with
   the reason, under the conditions of REQ-180.7, and discussions on the file SHALL relocate as after any change.
4. Local history SHALL record every own change and every accepted agent change of a text document in the app
   (D47), on this device only. It SHALL keep, per document, the entries of the last 5 local calendar days on which
   that document changed and at most 100 entries, dropping the oldest first, and SHALL keep the stored copies it
   references within a total cap (design §26), dropping the oldest entries across documents first; a dropped or
   cleared entry's stored copies SHALL be freed unless something else still uses them. Edits made outside the app SHALL show
   as a jump between versions, not as entries.
5. **Clear history…** in the Version history panel's menu SHALL, after confirmation, remove all entries of that document;
   Settings → Storage SHALL show local history's size and offer **Clear history…** for all documents. Clearing SHALL
   not change files, discussions, change cards or proposals, and SHALL make Undo and Redo unavailable for the cleared
   entries.
6. Local history SHALL never be shared, replicated or sent to an agent. On a guest's replica no Version history, Undo, Redo or
   Restore SHALL be offered and no local history SHALL be recorded for the shared specification (D49).

## Scenarios

| ID | Scenario |
|---|---|
| SCN-462 | `designs/checkout.html` in a trusted project opens rendered; its script runs; Design mode is the split button's main action; the Markdown pointer control is absent. |
| SCN-463 | A design loads a Google Font and a script from cdnjs (both load when online) and calls `fetch("https://api.example.com")` (blocked); in design mode the blocked-requests shield at the end of the design bar shows 1 and its popover lists it. |
| SCN-464 | A design links `../../brand/tokens.css` inside the project (loads), a file above the project (blocked) and `.git/config` (blocked); all refusals are listed. |
| SCN-465 | `location.href = "other.html"` in the design's script leaves the design shown (not committed, or reloaded) and lists the attempt; clicking `<a href="other.html">` opens that design in the reader. |
| SCN-466 | Size menu: iPhone 16 393 × 852, Rotate gives 852 × 393, Custom 1000 × 700, Fit width; a 1920 × 1080 size in a narrow window is scaled and the scale shows. |
| SCN-467 | Full screen hides navigator, bars and Discussions; Esc leaves full screen, a second Esc leaves design mode. |
| SCN-468 | Open in browser starts the default web browser with the saved file (not the `.html` editor association). |
| SCN-469 | **Deferred (D59).** Save as standalone HTML embeds a project stylesheet, an image and a font; the saved file renders offline with the same look; an unreachable remote file stays a link and the result says so. |
| SCN-470 | Select a button: the comment box opens under it with "element · Checkout › Button “Pay”", the field has the focus and three starters; typing and Another place keeps it as place 1; two more elements become places 2 and 3; `[` moves the current selection to its parent; removing place 1 in the tray renumbers to 1–2. |
| SCN-471 | Places follow their elements from 1440 × 900 to 393 × 852; a place on an element hidden on mobile reports "1 not shown at this size". |
| SCN-472 | Selecting an element created by the design's script, and one on a template clone, selects their nearest source element and the quote line says "made by the design's script". |
| SCN-473 | Text: double-clicking "Pay €128.40" and typing "Place order", then Enter, changes only that element's text in the file; Ctrl+Z restores "Pay €128.40" and Ctrl+Shift+Z brings "Place order" back. |
| SCN-474 | Tweaks lists `--accent`, `--radius`, `--gap`; changing `--radius` to 12px updates the design while dragging and writes `--radius: 12px` on release; the properties panel on a button offers the design's colour tokens first and choosing `--accent` adds `background: var(--accent)` to its `style` attribute; a design without custom properties shows Tweaks disabled with its reason. |
| SCN-475 | Done with two kept places and words, open another document, quit and restart, return: the places and words are still in the tray. |
| SCN-476 | Request to your agent with three places: one discussion "3 places" at place 1's element; the message shows the picture thumbnail; fake-codex receives the design request context and a `localImage` input. |
| SCN-477 | With the To chip on Chat, one place and words post a discussion on that element and start no turn. |
| SCN-478 | Claude Code receives the picture as a base64 image block; an ACP agent without the image capability receives only the path in the context. |
| SCN-479 | Look-again: after the agent's edit, a "Peer Spec" message "How it looks at 393 × 852" with the image appears and one follow-up turn runs; it revises the same change card; no second pass follows. |
| SCN-480 | Look-again switched off: no message, no extra turn; the switch is still off after restart. |
| SCN-481 | Look-again capture times out: "Couldn't look at the result: …" appears and no turn starts. |
| SCN-482 | The agent renames the selected element's class; the discussion stays attached through the landmark; after the element is deleted it shows not attached, and clicking another element reattaches it. |
| SCN-483 | Change card of a design proposal: Rendered side by side at 393 × 852 with the changed button outlined; Source shows the diff; Reject leaves the file unchanged; Accept applies it. |
| SCN-484 | Design a screen: the agent's new `designs/settings.html` arrives as an added file in a change card, renders there, and opens rendered after acceptance. |
| SCN-485 | A guest selects an element and sends with the To chip on Chat; the host sees the discussion with the places and the guest's picture; role rules match Markdown discussions. |
| SCN-486 | A frame script posts a forged pick with an offset that is not a start tag: the core refuses it and nothing is selected. |
| SCN-487 | Screenshot capture fails: the request is sent, the message says "No picture of ‹screen›: ‹reason›" and the agent context says the same. |
| SCN-488 | In a project not marked trusted, a design renders without its scripts and shows "Scripts are off until you trust this project"; after Trust… it reloads with scripts. |
| SCN-489 | A hostile design tries `window.ipc.postMessage`, `window.__TAURI_INTERNALS__`, `parent.document`, `top.location`, `window.open` and `fetch`; every attempt fails and the app receives no command. |
| SCN-490 | A screen selected with no element and sent with the words "darker overall" is posted as "Whole design". |
| SCN-491 | A guest opens a design that links `../../brand/tokens.css`; it is listed as blocked "not shared". |
| SCN-547 | Sending with an empty field on a selected card posts "Polish this: keep the content and behaviour, use the design's own tokens" with the card as place 1. |
| SCN-548 | Choosing the starter "Make it the main action" on a button fills the field with that text and sends nothing; editing it and pressing Enter sends. |
| SCN-549 | Shift-click selects a stat on Bike details and a row on Ride complete; the quote line reads "2 elements on 2 screens"; the request has two places and two pictures. |
| SCN-550 | ~~Resize: dragging a selected button's right handle from 346 to 300 px writes `width: 300px` into its `style` attribute on release; Undo removes it.~~ **Cut (D58).** |
| SCN-551 | Remove and Duplicate: Delete removes a selected card from the file; the properties panel's Duplicate on another card inserts a copy after it (there is no Ctrl+D, and no Move, D58); each is one own change in Version history. |
| SCN-552 | Result in place: the agent's proposal changes the selected stat; the screen shows the after view with the stat outlined and Keep, Discard, Try again, Changes; Keep accepts and the file changes; on another request Discard rejects and the file stays. |
| SCN-553 | Keep on a result whose proposal also changes `requirements.md` opens the change card first with "and 1 more file". |
| SCN-554 | Variations on a button: the result flips ‹ 1 / 3 › in place; Keep this on 2 accepts a proposal that contains only alternative 2 without `data-ps-*` attributes, and no agent turn runs. |
| SCN-555 | A variations proposal without `data-ps-variant` markup shows as an ordinary result with "No variations found". |
| SCN-556 | ~~Match: with a button selected, Match, then a click on another button, sends "Make Button “Reserve” look like Button “End ride”" with both elements' styles in the context.~~ **Cut (D58).** |
| SCN-557 | `app.canvas` with two sections, six screens (one with `subpath` `#payment-failed`) and five steps opens view only; labels and arrows keep their size from 10 % to 150 % zoom; the screen in the failed state shows its error sheet. |
| SCN-558 | A canvas with an unknown node type shows a placeholder; one that does not parse opens in Source with the error and Design disabled. |
| SCN-559 | Out-of-view screens show pictures and in-view screens run live (one registered view each); scrolling a screen into view switches it to live. |
| SCN-560 | Double-clicking Unlock opens it: the other screens fade, the bar shows "‹ Canvas", Unlock and its size; a request made there is on `screens/unlock.html`; Esc returns to the canvas. |
| SCN-561 | Play starts on the Start screen; clicking the bike card shows Bike details; clicking empty space outlines the tappable elements; Restart returns to the start. |
| SCN-562 | Dragging a screen by its label saves the canvas at once as the person's edit; Ctrl+Z reverts it; a canvas changed on disk refuses the gesture with "The canvas changed; try again". |
| SCN-563 | Dragging the round handle of a selected button with an `id` to another screen adds a step with `"peerspec": {"from": "#id"}` and draws it. |
| SCN-564 | The Components section shows the design system's Button and Tokens frames; Component ▸ Edit t-button (5 screens) on a screen's button selects the gallery's button and opens the request on the design system's specification. (The change card rendering the five screens before and after is deferred, D61.) |
| SCN-565 | Area over parts of two screens opens the dialog "area · Bike details, Unlock" and sends a request with pictures that show the region drawn. (Sketch is cut, D58.) |
| SCN-566 | Add ▸ New screen with "a paused ride screen" next to Riding: the result adds `screens/paused.html` and a canvas node, shown dashed as New; the result bar's Before | After toggle switches the shown screens. |
| SCN-567 | A direct edit on an element made by the design's script is refused with "Made by the design's script; ask the agent"; a text edit after the file changed on disk is refused with "The design changed; try again" and the design reloads. |
| SCN-568 | While the agent works on a request about a card's title, the person changes the card's colour directly; Keep on the agent's later result opens the change card's refreshed preview, and accepting it keeps both changes (D54). |
| SCN-569 | Version history of a design after two own edits, one accepted agent change and an undo lists them newest first with who and what; the agent change links to its discussion; consecutive own edits are grouped. |
| SCN-570 | Selecting an older version in Version history shows it read only with "Viewing ‹time›"; Restore this version writes it as a new change; the newer versions are still listed; Back to current returns. |
| SCN-571 | A guest sees the properties panel, Tweaks, canvas arrangement and Restore disabled with "Not available for guests" (D60) and no Version history, Undo or Redo; a guest who may start discussions still selects, comments and asks agents. (The guest direct edit that reached the host's Version history is cut, D60.) |
| SCN-572 | A design changed on 7 different days keeps only the entries of the last 5 of those days; a design with 120 own edits in one day keeps the newest 100; Undo on a dropped entry says "No longer in history". |
| SCN-573 | Clear history… on a design empties its Version history after confirmation; its discussions and change cards are unchanged; Settings → Storage shows local history's size and Clear history… empties it for all documents. |
| SCN-574 | While Unlock shows an agent's result, the properties panel, Tweaks, Undo and Restore are disabled with "Keep or discard the result first"; after Keep they work again. |
| SCN-575 | A design's script posts a forged `key` message for Delete and for Ctrl+Z while a card is selected: nothing is written and Version history is unchanged; Delete pressed in the app removes the card. |
| SCN-576 | Shift-click a screen's button and the Components section's button, then Send: the request is refused with "Send these separately"; Component ▸ Edit opens a request on the design system's specification. |
| SCN-577 | After a direct edit of a card's colour, Keep on the agent's pending result for that screen opens the change card's refreshed preview; accepting it there applies the agent's change with the colour kept. |
| SCN-578 | Undo stack: change a text, then a colour, then Ctrl+Z twice (both undone, newest first), Ctrl+Shift+Z once (text back), then a new edit: Redo is disabled. A canvas Tweak of `--radius` is undone from the canvas and `tokens.css` returns to its value. |
| SCN-579 | Opening a design with scripts and a canvas of six screens while a design draft exists writes nothing to the project or the store (store revision and files unchanged), starts no agent and makes no network request by the app; only the picture cache gains files. |
| SCN-580 | A guest who may not start discussions sees Design disabled with the reason; a guest who may enters design mode, selects an element and sends a request to Chat. |
| SCN-581 | The app closes while a look-again check is pending; on the next start the discussion shows "Couldn't look at the result: Peer Spec closed before it could look" and no look-again turn runs. |
| SCN-582 | A shown result's proposal is rejected in its change card: the result bar leaves the design, the file shows as it is and the Discussions row reads discarded; another request's result survives a restart and its bar shows again when its screen opens. |
| SCN-583 | A direct edit whose write fails (debug-only disk error) leaves the file and Version history unchanged and shows the reason; a write interrupted between its steps (debug-only stop) offers recovery on the next start, and its entry is listed only after Complete. |
| SCN-584 | With auto-approve on, a request's edits are applied at once: the screen shows "Applied by your agent" with Revert and Changes; Revert restores the file and Version history lists both changes. |
| SCN-585 | Try again: on a shown result, Try again rejects the proposal, the screen shows the saved file with the "cooking" marker at place 1 and the Discussions row reads cooking; the agent's new turn (same places, words and action, in the same context and discussion) produces another proposal that shows as a new result with Keep, Discard, Try again and Changes; no extra message was posted. |
| SCN-586 | First use: a specification with no design lists a "Designs" group with "Design a screen…" in the Documents ▾ menu; sending it adds a `.html` file through an ordinary proposal, and after Keep the Designs group lists the file; a canvas without screens shows "Add a screen" at its centre. |
| SCN-587 | Design surface fit: Design mode (button) floats a pinned Discussions panel and Done restores it; the bar shows Select, Area, Tweaks, Undo, Redo at its start and size, full screen and the blocked-requests shield with its count at its end; a design with `<meta name="viewport" content="width=393">` opens at 393 px wide, one without it at the size last used in that specification, else Fit width; the frame has a 1 px edge and thin overlay scrollbars and the file on disk is unchanged; while a request cooks the "cooking" marker shows at place 1; Version history… is in the Design menu and opens with Ctrl+Shift+H. |

Next free IDs after this specification: REQ-241, SCN-588.

## Open questions

None. Q9, Q10 and Q11 were answered on 2026-10-25 (D55–D57).
