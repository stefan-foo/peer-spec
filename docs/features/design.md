# Designs

How the app shows an HTML design (`.html` or `.htm`) kept in a specification. A design opens in the reader like any other document; a specification without designs shows no design controls at all, and neither does a Markdown document. The HTML and local assets already live in the specification/project folder; the design menu can reveal the saved file. A PNG export saves the visible design at its current size.

Focused checks: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs design-view design-hostile`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::`.

## View only and design mode

A design opens rendered and view only: you can read and scroll it, and its scripts run when the project is trusted (see below), but you cannot select or edit anything. In the document bar, where Markdown shows the pointer control, a design shows a split button. **Design** enters design mode and the button then reads **Done**; **Esc** does the same when nothing is selected and no popover is open. Its menu holds **Open in browser** and **Version history…**; revealing the file is in the document **…** menu and the source is **Source** in the document **…** menu.

Design mode adds the design bar under the document bar: the **Interact**, **Select** (V) and **Point or area** (A or R) tools at its start, the **Applied** chip after Undo and Redo while your agent's automatically applied change can be reverted, then the size control, full screen and the blocked-requests control. Design mode keeps the panels as you left them: a pinned Discussions panel stays pinned. Only a window too narrow for it floats the panel, as anywhere else; in design mode it then starts below both bars so Done and the size control stay reachable.

Focused check: `node scripts/e2e/run.mjs design-view`.

## Interaction and export

Choose **Interact** in the design bar to click buttons, use inputs and run the design’s own interactions without leaving design mode. Select and Area intercept the pointer only while their tool is on. Scripts still require a trusted project, and the frame’s existing network/navigation rules still apply.

The design bar's **Export** menu (under **More design controls** in a narrow window) holds **PNG…**, **PDF…** and **Print…**.

**PNG…** opens the native Save dialog after taking a picture of the visible design. The picture excludes selection outlines, discussion markers, request controls and result bars. It shows the current viewport and scroll position; it does not stitch a long page. The longest edge is at most 2576 pixels and the PNG is bounded to 32 MiB. Cancelling writes nothing. To access the editable HTML and existing assets, use the reveal entry of the document **…** menu; export does not duplicate the project folder.

**PDF…** saves the whole page, not one viewport, on A4 pages through the native Save dialog (a "PDF document" filter, named after the design). The design's own print styles apply (`@media print`, and an `@page` size wins over A4), and its backgrounds are kept. The design is rendered in an off-screen window of its own, with the same sandbox, policy and scripts as the design view, so nothing of the app (selection, markers, bars) is in it. A page that does not load within 20 seconds, a PDF that takes more than 60 seconds or one larger than 64 MiB is refused with a message. **Print…** opens a window titled "Print ‹file›" showing the design alone, with the web engine's print dialog over it (printers, Save as PDF, and its link to the system dialog); the window closes when the dialog closes. On macOS both entries are disabled ("Not available on macOS yet").

Focused checks: from `desktop/`, `npx vitest run src/features/design/designProbe.test.ts src/features/design/SelectionDialog.test.ts`; from the repository root, host capture rules with `./scripts/test-core.sh -p peer-spec-desktop design_capture` and failure tolerance with `./scripts/test-core.sh -p peer-spec-core a_failed_capture_is_recorded_with_its_reason`. Real-window interaction/export checks require a rebuilt app. PDF and print: `pwsh scripts/test-core.ps1 -p peer-spec-desktop page_export`, `pwsh scripts/test-core.ps1 -p peer-spec-core a_copy_serves_the_same_design`, and `node scripts/e2e/run.mjs page-export` (a tall design exports as a multi-page A4 PDF; Print… opens the print dialog over a window of the design and closes with it).

## Sizes and full screen

The size control offers **Fit width**, named phones, tablets and computer screens, **Custom** (width and height from 200 to 3840 CSS pixels) and **Rotate** (swaps width and height; off for Fit width). The bar shows the current size as width × height with its name. A design larger than the space is scaled down, never cropped, and the scale shows when it is below 100%.

The default size is the width in the design's `<meta name="viewport">` when it names a number of pixels, else the size you last used in that specification, else Fit width. The size you choose is kept per design while the app runs.

**Full screen** (the bar's button; F11 on Windows and Linux, Ctrl+Cmd+F on macOS) hides the navigator, the document bar and the Discussions panel and keeps a small floating bar with the size control and **Exit**. **Esc** leaves full screen first, then design mode.

Focused check: `node scripts/e2e/run.mjs design-view`.

## Open in browser

**Open in browser** (in the design's menu) opens the saved design file from disk in your default web browser, the program set for `https` links, so relative files load as they do on disk and only accepted content shows. Only when no browser is set does it use the program set for `.html` files. The core opens only a design of the shown specification. **Outside the app the design runs without the design frame's rules: its scripts run and may call APIs and other sites.** The browser starts outside the application's kill-on-close job on Windows, so quitting Peer Spec does not close it.

Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --test references -- browser` and `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib -- external_launch`.

## Network rules and blocked requests

A design runs in a sandboxed frame with no access to the app, its commands or your files. It may load files inside the project folder (never `.git`, `.build`, `.peer-spec`, `node_modules` and the like), scripts and styles from `cdnjs.cloudflare.com`, `cdn.jsdelivr.net` and `unpkg.com`, styles from Google Fonts and fonts from `fonts.gstatic.com`, and `data:` and `blob:` images. It cannot make connections (`fetch`, XHR, WebSocket), open frames or pop-ups, submit forms or navigate away: an attempt to leave keeps the design shown.

The shield control in the design bar counts the requests refused in this view. Open it for the list (kind, URL and reason); the list goes to the agent with your next design request. Links do not navigate the frame: `#id` scrolls, a link to another design in the specification opens it, and any other link shows its target in a small popover with **Open in browser** (http and https only).

Focused checks: `node scripts/e2e/run.mjs design-view design-hostile`.

## Untrusted projects

In a project you have not marked trusted, no design script runs and links do nothing. The design bar says so in a note with **Trust…**. Trusting the project runs the scripts of its designs in the same frame rules.

Focused check: `node scripts/e2e/run.mjs design-view`.

## The served copy

The app shows a transformed copy of the design: each start tag gains a `data-ps-at` attribute with its byte offset in your file, a small script that reports clicks to the app is added to `<head>`, and thin overlay scrollbars are drawn in the frame. A design script that serialises the page's DOM sees these attributes, and a design built entirely by script has no offsets for the elements it creates. The file on disk is never changed.

Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::`.

## Selecting and requests

In design mode **Select** is on: the pointer outlines the element under it, and a click selects it and opens its request under it, with the field focused. The header of the dialog ends with the parent and child controls (**[** and **]**), a **…** menu and the close control; the menu holds **Variations** (see [Variations](#variations)), **Another place**, **Component** when the project has a design system, **Add states**, **Fill with realistic content** and **Check at other sizes**, then the direct edits **Style**, **Text** and **Remove**, which act without opening an agent dialogue. Closing the selection keeps the words you did not send, and selecting the element again opens its request with them. The request composer is the comment box of comment anywhere: a quote line (the element, then the design: "Button “Pay” · select.html", with "made by the design’s script" or "added by the browser" when the clicked element has no place of its own and its nearest source element was selected), the field with the keyboard, attachments, the To chip (Chat or your agent) and Send, wide enough that the send pill names **Your agent** or **Chat** (the dialog shrinks with a narrow window). While the field is empty, three starters for the kind of element show inside it, one per line under its placeholder, in the placeholder’s muted colour; a click on one puts its words in the field with the caret at the end and sends nothing, and **Down** then **Enter** does the same from the keyboard (**Up** steps back). Typing anything hides them as it hides a placeholder, and clearing the field shows them again; a click on the field’s empty space still focuses it, and a long starter wraps within the dialog. **Enter** sends; an empty field sent to your agent asks it to polish the selection. **Another place** in the menu keeps the selection with its words as a numbered place and lets you select the next element; **Shift-click** does the same with the next click, or takes a kept place out again. Kept places wait in the **tray** at the bottom of the design (**Ctrl+J** shows or hides it): numbered chips (each removable; a place the design no longer has reads "Not found" and must be removed before sending), a note for the whole request, **Clear…** (after confirmation) and **Send to agent**. A place the design does not draw at the shown size counts as "‹n› not shown at this size". Places from two specifications are refused with "Send these separately". **Ctrl+A** (**Cmd+A** on macOS) with the focus on the design selects nothing, and **Esc** also clears any text that is selected in the window.

The request becomes one discussion, listed in the Discussions panel with "‹n› places". The design draws the open discussion’s numbers and a small marker for each other discussion; a number or marker opens its discussion. **Esc** closes the dialog first and keeps unsent words with the element, also across your own direct edits of the design; the kept places and their words survive **Done**, another document and a restart. A discussion whose element is gone shows as unattached; **Reattach** then waits for a click on an element. **Select parent** and **Select child** in the selection header, or **`[`** and **`]`**, move to the parent and first child of the selected element (the nearest element with a place of its own), with the focus in the application or inside the design; a design built entirely by script offers its nearest source elements. **Alt-click** selects the parent container; repeated Alt-clicks inside it climb through its ancestors. While the request field has the focus, its keys type into it: **[**, **]**, V, A, R and Delete act on the design once the focus leaves the field, and **Esc** in the field closes the selection.

**F6** with the focus inside the design moves it to the next region like anywhere else. A request with no element (the whole screen) reads "Whole design" in the Discussions panel; see [Discussions](discussions.md#design-discussions).

Focused checks: `node scripts/e2e/run.mjs design-select design-request design-send-separately`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design_protocol design::views`.

## Points and areas

**Point or area** (A or R) points at the design without the design seeing it: a click drops a numbered pin, a drag draws a box (an area). Each pin and box adds a place, so several can be pointed at in a row; the earlier ones wait in the tray as numbered chips ("Point", "Area"), as with **Another place**. A pin's request reads "Point on ‹the element under it›"; a click on the page's background drops no pin. The agent receives, for each point, the point in the page's CSS pixels, the viewport's size and the element under it (its path and text, and its box), and for each point and area a close-up picture: the request's picture cropped to the area with 16 CSS pixels around it, or to 48 CSS pixels around the point (at most eight pictures per request, the screen's first). A point is anchored to the element under it with its coordinates; it is drawn again only at the size it was pointed at.

Dragging a box works as follows; the design does not see the drag. Releasing selects the area, drawn with a dashed edge above the design (never into it), and opens its request: "Area · select.html", with the area’s three starters inside the empty field and a **…** menu with **Variations**, **Another place**, **Add states**, **Fill with realistic content** and **Check at other sizes** (Style, Text and Remove edit elements only). Holding **Shift** while you release keeps the open selection as a place first, as Shift-click does. The request's picture shows the area as drawn. An area is anchored to the whole design with its region, so it stays attached when the design changes; it is drawn again only at the size it was drawn at, and counts as "not shown at this size" otherwise.

Focused checks: `node scripts/e2e/run.mjs design-area design-select`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests anchors:: design_protocol`; from `desktop/`, `npx vitest run src/features/design`.

## Pictures

When you send a design request, Peer Spec takes a picture of each screen the request's places are on and attaches it to the message, after your own attachments. The dialog, the tray and the text field are hidden during the capture, and the floating Discussions panel is left out. The transcript shows each picture as a tile titled "Picture of ‹screen›".

- At most 8 pictures per request. Each is at most 3.75 MiB and its longest edge at most 2576 px, scaled down when larger. A PNG is kept when it fits; otherwise it is a JPEG at high quality.
- A screen that could not be captured does not stop the request. The bubble shows "No picture of ‹screen›: ‹reason›", and the agent is told the reason.
- The agent gets each picture once, with the turn that sends it. Later turns do not repeat it. How the picture reaches the model depends on the provider (see [Design requests reach the agent](agent-and-proposals.md#design-requests-reach-the-agent)).
- An area's picture shows the area as drawn.
- macOS: pictures use a WebKit snapshot of the app’s own design view. They follow the same scaling and attachment limits as other platforms. No whole-desktop capture or Screen Recording permission is needed; the app and design requests also remain usable when a capture fails. Off-screen Look again remains unavailable on macOS.

Focused checks: `node scripts/e2e/run.mjs design-screenshot`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests attachments::`; host capture rules with `pwsh scripts/test-core.ps1 -p peer-spec-desktop -- design_capture`.

## Look again

When your agent changes a screen of a design request (or a file the screen loaded when you sent it), Peer Spec looks at the result once before you review it: it renders the agent's copy of each changed screen at the request's size, posts a message from **Peer Spec** with the pictures ("How it looks at ‹w› × ‹h›"), and starts one more turn of the same agent so it can compare and fix what is wrong. That turn revises the same change card (a new one if you decided the first meanwhile) and never triggers another look. Queued follow-ups of the discussion wait until it is done.

- The switch is on by default. Turn it off in the tray (**Look again**) or in the selection dialog's model menu (**Look again at the result**); both show only when the request goes to your agent. The choice is remembered on this device for your next requests; a request already sent keeps its own.
- The rendering happens in an off-screen window, also while the main window is minimised or covered. If opening that window moves the focus, Peer Spec gives it back to the window you were in at once. At most 4 screens are looked at.
- When it cannot look (the design did not finish loading in time, the capture failed, more than 4 checks waiting, or 30 seconds passed), the discussion says "Couldn't look at the result: ‹reason›" and no extra turn starts. Stopping the run cancels it, and a look that was pending when the app closed is reported on the next start with "Peer Spec closed before it could look".
- Peer Spec's messages read "Peer Spec" in a quieter style, with the pictures as tiles; they cannot be edited and stay on this device.
- macOS: looking again is not available yet; the discussion says so and no extra turn starts.

Focused checks: `node scripts/e2e/run.mjs design-look-again` (runs with production painting; keep the display awake); `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::look_again design::views`; `pwsh scripts/test-core.ps1 -p peer-spec-desktop -- design_capture app_windows`.

## Results in place

While your agent works on a design request, a small **Cooking** marker shows at its first place and its Discussions row reads Cooking. When its change is ready (after the look again, if on), the design shows the agent's version with the changed elements outlined and a bar at the first place: **Keep** accepts the whole change, **Discard** rejects it, **Try again** discards it and lets the agent act on the same request again (no new message) and **Changes** opens the discussion's change card. Keep and Try again are off while the agent still cooks the request. The row then reads Ready, and Kept or Discarded once decided.

- When the change also touches other files, Keep reads **Keep…** and opens the review page first ("Keep the design and ‹n› more files"); when the file changed since, it opens the refreshed change ("Keep the refreshed change"). Accept there keeps it.
- One result shows per screen, the newest; the bar's menu lists the others and opens their change cards. A result decided anywhere (its card, another window) leaves the screen at once; a pending result shows again after a restart.
- While a result shows, direct edits, Tweaks, Undo, Redo and Restore are off with "Keep or discard the result first". Places you select then are on the agent's version.
- At **Edit automatically** and **Full access** your agent edits the design in place, so the design shows the result as soon as the turn ends and no bar floats over it: the design bar shows a compact **Applied** chip while the turn's change can be undone. Its popover has **Undo** (the turn's whole change; when you edited one of its files since, it asks **Keep mine** or **Restore**) and **Changes**, and outlines the changed elements while it is open. The change card keeps Undo and Review too. Your own edits and Tweaks keep working; a change you make while the agent's turn runs counts as part of that turn.

Focused checks: `node scripts/e2e/run.mjs design-result`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::results`.

## Variations

**Variations** in the selection dialog's **…** menu asks your agent for three alternatives of one place, with the field's words when you wrote any. It is off with "Variations work on one place at a time" when the request holds several places, and the core refuses such a request too. The guide asks for three alternatives that diverge with intent: the first refines the current direction, the second changes the structure (layout or hierarchy), the third takes a bolder direction; words that name what should vary (layout, colour, type, copy) decide what varies. Each alternative keeps the ids and classes the page's scripts and canvas steps use, and its own extra styles stay inside it. The agent writes them into its copy of the screen in place of the selection, in a wrapper marked `data-ps-variants` with each alternative marked `data-ps-variant="1"`, `"2"` and `"3"`; the design guide tells it so. When look again is on, Peer Spec pictures each alternative, so the agent compares all three.

The result then shows one alternative at a time in place. The result bar starts with **‹ 1 / 3 ›** to flip between them (← and → on the flip buttons, or Alt+← and Alt+→ while the focus is in the app and no selection is open; the frame shows only the chosen one, without the markers), followed by **Keep this**, **Discard**, **Try again** and **Changes**. Keep this keeps the alternative shown: Peer Spec rewrites the agent's copy to that alternative without the wrapper and markers, makes the change again from it and accepts it, with no further agent turn. When the change also touches other files, or a file changed since, the change card opens for review first. Keep this is off while the agent still cooks the request. Auto-accept never applies a Variations result, and accepting it from its change card is refused with "Choose one alternative with Keep this", so the three alternatives never land in the design together. If the agent wrote no valid variation markup, the result is an ordinary one and its bar says "No variations found".

Focused checks: `node scripts/e2e/run.mjs design-variations`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::variations design::results design::look_again design::views`.

## Options in a design discussion

When you ask your agent for an open-ended change of a place ("redesign this button", "give me options for the header"), it can answer with 2 to 4 options as cards instead of editing (see [Options in answers](discussions.md#options-in-answers-desktop)); for a precise request ("make it blue") it edits directly. The design guide tells it so; nothing forces either. The agent writes each option's preview as the HTML that would replace the place, with its own styles in a `<style>` inside it when it needs them. Peer Spec shows that preview in the design's context: the frame holds the design's stylesheets (its inline `<style>` elements and the local stylesheets it links, read as its design view serves them), the classes of its `html` and `body`, and the fragment at the width of the request's first place (its measured box, else the request's size). The preview keeps that natural size with a small margin and is scaled down to fit the card, never up; light or dark comes from the design's own styles. Wide places get one card per row. The frame stays `sandbox=""` (no scripts, no network), so fonts and images the stylesheets link do not load; the design's scripts and markup are never carried. Stylesheets larger than 64 KiB in total are left out whole, and the previews then show at the place's size without them. A running answer's cards show plain previews until the answer is posted.

Arrow keys move between the cards, Home and End go to the first and last, and Enter or Space chooses. Choosing a card sends "Option 2 — Pill" with the option's HTML in a fenced `html` block as your next message, so the agent applies exactly that option at the place under the discussion's access, as any other request.

Focused checks: `node scripts/e2e/run.mjs design-options`; `pwsh scripts/test-core.ps1 -p peer-spec-core option_previews`, `pwsh scripts/test-core.ps1 -p peer-spec-core options_block`, `pwsh scripts/test-core.ps1 -p peer-spec-core a_design_discussions_option_previews_show_in_the_designs_context` and `pwsh scripts/test-core.ps1 -p peer-spec-core an_open_ended_request_may_be_answered_with_options`.

## More actions

The other requests of the selection dialog's **…** menu are less frequent. They send at once, with the field's words after their own wording when you wrote any:

- **Add states** ("Add the empty, loading and error states"): the agent adds the states the screen does not show yet, each opened from its address's fragment (`#empty`, `#loading`, `#error`); on a canvas it also adds each state as a screen of the same file.
- **Fill with realistic content** ("Fill this with realistic content"): placeholder text and repeated items at the selection become plausible fixture content, with long and short cases.
- **Check at other sizes** ("Check this at other sizes"): besides the request's size the agent checks a small phone (360 × 780), a tablet (820 × 1180) and a desktop (1440 × 900) and fixes what breaks. Look again still pictures the request's size only.
- **Link to screen…** is for canvases: a step line follows the pointer from the selected element, and a click on another screen adds the step from that element (a click elsewhere or Esc cancels). It shows only on a canvas.
**Remove** is a direct action in the selection dialog's **…** menu. It takes the element out of the file, as the Delete key does; its selection and outlines go with it.

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs design-actions canvas-select`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests design::guide design::request_context`.

## Direct edits

In design mode you can change a design yourself. The selection dialog's **…** menu has **Style**, which opens the properties panel (Ctrl+\, Cmd+\ on macOS), and **Text**, which edits the selected element's words in place (Enter or leaving the field applies, Esc cancels). The panel shows the selected elements' computed values in four sections: Text (font, size, weight, line height, colour), Fill (background), Layout (padding, margin, gap) and Corners (radius), and applies a value to every selected element at once. A value previews in the design while you step or pick it and is written when you finish. Where the design declares custom properties of the right kind (`--*` in a top-level `:root` or `html` rule), a row's token menu chooses one and writes `var(--name)`; a row with no matching token shows **None**. **Duplicate** and **Remove** (also the Delete key) work on a single selected element. **Tweaks** in the design bar lists the design's custom properties (colours and lengths) so one change restyles everything that uses it; a token declared outside the specification is read only.

Your own changes are not proposals: each is written to the file at once, as a splice of the saved source, and kept in [local history](#version-history). A change is refused, with the reason in a notice, when the file changed since the design was drawn, when the element is a stand-in (made by the design's script or added by the browser), or when a value is not a plain value. **Text** is refused on an element that holds more than text. Style, Text and Tweaks are off while the project is untrusted (scripts are off), and a specification shared with you as a guest makes no direct edits.

The design keeps its scroll position when it reloads after your change, a Tweak, Undo, a flipped variation or a result; another design opens at its top.

**Undo** and **Redo** in the design bar (Ctrl+Z and Ctrl+Shift+Z, Cmd on macOS; also Ctrl+Y on Windows and Linux) step through your own changes made from this design while the app runs. Each acts on one local history entry and is refused, and stays disabled with the reason, when the file no longer matches what that change left or the entry left local history. A guest has no Undo or Redo.

Focused checks: `node scripts/e2e/run.mjs design-edit`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::edit design::custom_properties own_changes`; `npx vitest run src/features/design` from `desktop/`.

## Version history

**Version history…** in the design's menu (or Ctrl+Shift+H, Cmd+Shift+H on macOS) opens a panel at the right of the design, left of the Discussions panel when that floats; the same command closes it. It lists the versions of this design kept on this device, newest first and sectioned by day: your own changes, accepted agent changes (with a **Discussion** link) and restores, each with who, when and a short summary. Consecutive changes of yours within 10 minutes fold into one row that expands. The last row is the **Oldest kept version**. The design bar has no history button, and a document that is not a design, or a specification shared with you as a guest, offers none.

Choosing a version shows the design as it was, read only, with its other files as they are now. A bar under the design bar reads "Viewing ‹time›" with **Back to current** and **Restore this version**; the selection tools are off meanwhile. Restore writes that version as a new change, so the newer versions stay in the list. A version whose stored copy is gone is disabled.

The panel's ⋯ menu holds **Clear history…**, which asks first and then removes this design's versions on this device; the file, its discussions and change cards stay. Settings → Storage and diagnostics → **Local history** shows what local history takes and has **Clear history…** for every document. History is never shared, and keeps per document the last 5 days with changes and at most 100 versions, and 256 MiB in all (older versions go first).

Focused checks: `node scripts/e2e/run.mjs design-history`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::views own_changes local_history`; `npx vitest run src/features/design/versionHistoryModel.test.ts` from `desktop/`.

## Design screens and flows from chat

Type **`/design`** at the start of a specification chat message, or choose it from the **/** command list. For example: `/design Show the checkout flow, including payment failure and retry`. The command selects your agent with editing enabled and stays visible in the draft and posted message. It works in a new discussion, an existing discussion and the specification's start composer. A `/design` message sent while an agent works waits as a follow-up for the next turn: it cannot steer the running turn, since its guide needs a new turn. It needs a turn that may edit; an `/ask` turn gets no design guide.

In a project chat (Home's start composer or a project page), `/design` creates a specification together with its designs: for example `/design A checkout flow with payment failure and retry`. The agent writes a new specification folder under one of the project's specification roots, laid out like the project's other specifications (at least requirements and a design document), and puts the screens and canvas in that folder's `designs/`. Name an existing specification in the message to design for it instead. Project chats write directly, so the new specification appears in the navigator without a change card; open its canvas from **Documents**.

The turn receives Peer Spec's built-in design guide across providers: self-contained HTML screens, shared tokens, fragment-addressed states, fixture data, the sandbox's restrictions, and the canvas format with a complete example. Asked for options or directions of a screen (`/design Three directions for the onboarding screen`), the agent writes each direction as its own screen in a labelled canvas section, so you can compare them side by side, Play them and continue with one. The guide also asks for a clear hierarchy, readable contrast, realistic content and no generic template look, and keeps the specification's design document listing the screens, states, tokens and flow, so a later implementation turn can build the app from it. For a flow, multiple screens or states, the guide asks the agent to create or update a `.canvas` board with actual HTML file nodes, labelled transitions, clickable elements and a start screen for Play. Canvas file paths are relative to the specification folder, even when the canvas itself is in a subfolder. A screen's error or empty state can appear beside its default state using the same HTML file and a different fragment.

The files arrive together as an ordinary proposal for review. Accept the change, then open its canvas from **Documents** to view the whole flow, select places across screens, arrange it or use **Play**. The agent is asked to link its canvas and screens in its reply. The specification menu no longer has a separate **Design a screen…** action or a special design discussion mode. A specification without designs still has no design-mode controls.

Focused checks: `./scripts/test-core.sh -p peer-spec-core --lib -- design:: agent::capture agent::steering agent::project_run_tests` (Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design:: agent::capture agent::steering agent::project_run_tests`); from `desktop/`, `npm run typecheck` and `npx vitest run src/features/composer`; on Windows after rebuilding, `node scripts/e2e/run.mjs design-create canvas-add project-design`.

## Canvases

A `.canvas` file (JSON Canvas 1.0) in a specification shows its screens side by side: sections, screens at their positions and sizes, each with its name, state and size above it (**Start** on the start screen), and steps as arrows with their labels. The **Documents** pop-up lists canvases in the **Designs** group. A canvas opens in Read; **Source** shows its file.

Drag anywhere on the canvas (or hold Space and drag) to move around, scroll with the wheel or the arrow keys, and zoom with Ctrl+wheel (Cmd on macOS), a pinch, + and −, Ctrl++ and Ctrl+− or the canvas bar, from 6 % to 200 %. The bar's zoom menu and **Fit** (Shift+1) show the whole canvas; **Sections** jumps to a section. Labels and arrows keep their size at every zoom.

Screens near the view at a readable size run live, at most 12 at a time; the others show a picture of their last render, kept in the app's cache (256 MiB, least recently used go first; never shared). A picture is taken again when the screen's file or a local file it links changes (stylesheets, scripts, images, the design system's tokens and components; up to 64 per screen), not for what a stylesheet imports or a script fetches. A screen not rendered yet shows its box until it is. A step starts at its start element (`peerspec.from`), or at the screen's side marked "Start element not found" when nothing matches. A screen whose file is missing or not a design shows "File not found" or "Not a design", and another node type a placeholder. A canvas that does not parse opens in Source with the error and its line and column; Read then shows the problem with **Open as source**. Viewing a canvas writes nothing but the picture cache.

**Play** (canvas bar, or P with the canvas focused) shows the start screen (else the first screen) on a dark background at the largest size that fits, never above its own size, live at its state. Click an element a step starts from to go to the step's target. Any other click reaches the design, so its tabs, toggles and menus work, and briefly outlines the elements that start a step; a link to another design of the specification goes to the canvas screen that shows that file (and state). Steps without an element to click (none named, not found on the screen, or not drawn) are buttons under the screen. The bar names the screens of the shown screen's section in reading order, row by row (click one to go there), with **Back**, **Restart** (back to the screen Play started on) and **Close**. **Play from here** in a screen's context menu starts at that screen. Esc or Close leaves Play. The canvas behind Play takes no keys or focus meanwhile. Play needs a trusted project (scripts on) and writes nothing; while it shows, no other screen runs live.

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs canvas-view canvas-play`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design_protocol design::pictures`.

### Selecting across screens

**Select** (V) and **Area** (R) at the start of the canvas bar work on the live screens of the canvas's own specification. With Select on, click an element in a screen to open the selection dialog under it; Shift-click elements on other screens to add them to the same request (the tray lists the places, numbered). Click a screen's name above it to select the whole screen ("Whole design · ‹screen›"). With Area on, drag across one or several screens: each screen gets its own region. **Variations** on a canvas varies a whole screen only (select it by its name, or **Variations…** in the screen's context menu; an element or area reads "Open the design file for Variations"): the agent writes three new screens, `‹name›-v1.html` to `-v3.html`, in a section "Variations of ‹screen›" beside it, and the result shows them as New; keep the result and remove the directions you do not want. The quote line names the screen ("Heading “Sign in” · sign-in"), or, for places on several screens, "2 elements on 2 screens" or "Area · sign-in, verify". The request carries one picture per screen (at most 8) with its places drawn, and the agent context names each place's screen and the canvas. While Select is on, clicks in the screens pick places rather than step start elements; turn it off to arrange.

Double-click a screen (or its name, or press Enter on a selected screen, or **Open** in its context menu) to open it; two quick drags that move the canvas do not count as a double click: the other screens fade, and the bar shows **‹ Canvas**, the screen's name and file, Select and Area, its state menu and the size control. A size other than the node's shows **Save size to canvas** (an arrangement). Esc or ‹ Canvas returns to the canvas as it was. Style, Text and properties are not offered on a canvas screen; open its design file for them. An agent's result that changes the canvas's screens shows on the canvas (see [Adding to a canvas](#adding-to-a-canvas)).

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs canvas-select`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests design::canvas`.

### Arranging a canvas

Arranging changes only the canvas file and is saved at once as your own change, with no agent turn or change card. Click a screen's name above it, or a section's title, to select it (Shift adds or removes); drag it to move the selection. A section takes the screens and other nodes lying wholly inside it along. The square handle at the corner of a single selected screen or section resizes it. Moves and resizes are saved when you let go.

A selected screen shows a round handle at its right: drag it onto another screen to add a step. While a selected screen runs live (at a readable size, in a trusted project), click an element in it first and the handle moves to that element, so the step starts there: the canvas names it by its `id`, else its `data-id`, else by its place in the page, and a step started that way reads "Start element may move". Right-click a step (or double-click it) for **Edit label…** and **Remove step**, a screen for **Play from here**, **Variations…**, **Set as start** and **Remove from canvas**, and a section (or double-click its title) for **Rename section…** and **Remove section**. Delete or Backspace removes the selection and Esc clears it; dragging empty space still moves the view.

**Undo** and **Redo** in the canvas bar (Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y; Cmd+Z and Cmd+Shift+Z on macOS) walk back and forth through your arrangements and canvas Tweaks. **Version history…** in the bar's ⋯ menu (or Ctrl+Shift+H) lists the canvas's kept versions; choosing one asks "Restore the version from ‹time›?" with **Restore this version**, which writes it as a new change (a canvas version is not drawn before you restore it). When the canvas changed on disk since it was shown, a gesture is refused with "The canvas changed; try again" and the canvas is read again; while an agent's proposal that changes the canvas waits for review, arranging is refused with "Keep or discard the agent's change first". In a specification shared with you as a guest, the labels say "Not available for guests" and there is no Undo, Redo or Version history.

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs canvas-arrange`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::arrange design::canvas own_changes`.

### Adding to a canvas

**Add** in the canvas bar holds:

- **New screen…** opens a normal discussion with `/design` and the canvas target prefilled, sent to your agent. Its turn names the canvas and the selected screen or section the new screen goes beside, and asks the agent to write the new `.html` and add its node to the canvas.
- **Section** adds an empty section ("Section ‹n›"), large enough for a screen of the canvas's size, in free space, at the middle of the view when that is free, else right of everything.
- **Existing HTML file…** lists the specification's designs not on the canvas yet and adds the chosen one as a screen next to the selected screen, inside the selected section (which grows to hold it), or in free space.

Section and Existing HTML file… are arrangements (your own change, with Undo). An empty canvas shows **Add a screen** at its centre, which is New screen…. A guest cannot ask for a new screen ("Not available for guests").

The agent's result shows on the canvas with the same bar as on a design (**Keep**, **Discard**, **Try again**, **Changes**), headed by **Before | After**. After (the default) shows the canvas as the result leaves it: changed screens from the agent's version, outlined "Changed", and new screens outlined dashed "New". Before shows the saved canvas. A result that changes only a file the screens load (a shared stylesheet such as `tokens.css`, a script or an SVG image) marks those screens Changed. When the agent's canvas does not parse, After says "Your agent's canvas can't be shown" with the reason and Keep opens the change card first. Nothing is written until Keep, which keeps the whole change, so the new screen stays on the canvas. While a result changes the canvas file, Section, Existing HTML file… and the other arrangements wait ("Keep or discard the result first"). A request sent from the canvas shows **Cooking** at the top of the canvas until its result arrives.

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs canvas-add`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::results design::canvas design::requests`.

## Design system

A project can name one specification as its **design system**: the specification holds `tokens.css` (custom properties on `:root`), `components.js` (custom elements registered with `customElements.define("‹name›", …)`) and `gallery.html` (each component once, as the element whose `id` is its name). **Use as design system** in the ⋯ menu of the selected specification sets it (offered only for a specification with designs); **Stop using as design system** in the design system's own menu clears it. Without a design system nothing of this shows.

Screens of other specifications link the files by relative path (for example `../../ds/tokens.css`). A canvas whose screens link them shows a **Components** section after its own nodes (it is the app's, never written to the canvas): one live frame per component at its gallery state, labelled "used on ‹n› screens" (screens of the specification's canvases whose source uses it), and a **Tokens** frame with each token's swatch or length. **Sections** jumps to it, and **Edit ‹component›…** in a component frame's context menu opens it for editing. A guest whose screens link a design system outside the shared specification sees "Design system not shared".

- **Tweaks** in the canvas bar lists the design system's tokens. A change previews in every live screen and is written to `tokens.css` as your own change of the design system's specification on release or Enter; the canvas's screens then run again with the new value.
- **Component** in the selection dialog's **…** menu offers **Edit ‹component›** on an element that is a shared component and **Use ‹component› here** for each component. Edit opens the design system's gallery in design mode with the component selected; what you send there is a request on the design system's specification. Use here sends a request on the screen at once, with the field's words if any. A request holds places of one specification only ("Send these separately").

Not built yet: Turn into component, the "Screens using it" tab of a design-system change card, Start a design system and Add ▸ Component… (D61).

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs design-system`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::system design::requests::tests::component_actions`.

## Shared specifications

In a specification shared with you, designs follow the discussion roles: a Commenter or Editor enters **Design mode**, selects and sends design requests to Chat or to an agent as on their own device; a Viewer sees **Design mode** disabled ("Viewers read discussions"). A guest makes no direct edits: Tweaks and the properties panel are disabled with "Not available for guests", and there is no Undo, Redo or Version history. Files outside the shared specification folder do not load on a guest and are listed as blocked "not shared".

A guest's request travels to the host with its places and pictures: each picture is uploaded to the host first, and the host checks its digest, size and image type before it accepts the message; when the host did not receive a picture or refuses it, the message is refused with the reason and can be sent again. Everyone who joined then sees the request's places and pictures. A member whose Peer Spec does not know design requests (no `design` handshake) sees the plain message with its pictures and cannot send one to such a host.

Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration:: design::`; after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs people-design`.

## Storage

Design requests are stored from schema 42, own changes and local history from schema 43 and the project's design
system from schema 44; a build older than that cannot open the upgraded store.
