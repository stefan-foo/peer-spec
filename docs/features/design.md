# Designs

How the app shows an HTML design (`.html` or `.htm`) kept in a specification. A design opens in the reader like any other document; a specification without designs shows no design controls at all, and neither does a Markdown document. The HTML and local assets already live in the specification/project folder; the design menu can reveal the saved file. A PNG export saves the visible design at its current size.

Focused checks: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs design-view design-hostile`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::`.

## View only and design mode

A design opens rendered and view only: you can read and scroll it, and its scripts run when the project is trusted (see below), but you cannot select or edit anything. In the document bar, where Markdown shows the pointer control, a design shows a split button. **Design** enters design mode and the button then reads **Done**; **Esc** does the same when nothing is selected and no popover is open. Its menu holds **Open in browser**, **Export** (**PNG…**, **PDF…** and **Print…**) and **Version history…**; revealing the file is in the document **…** menu and the source is **Source** in the document **…** menu.

Design mode adds the design bar under the document bar: the tools **Interact** and **Point** (V; A and R choose it too) as one group at its start (the tool that is on is raised; each names itself and its key in its tooltip), a separator, then Tweaks, Undo and Redo, the **Applied** chip after them while your agent's automatically applied change can be reverted, then the size control, full screen and, only while something was blocked, the blocked-requests control. Export is in the Design menu and in full screen in the floating bar's **…** menu. Discussions floats under both bars in Design mode. Opening the list or a thread keeps the preview at its current size. Drag the move button to either side, or activate it to swap sides. The side stays selected while the window is open. **Done** restores the normal layout.

Focused check: `node scripts/e2e/run.mjs design-view`.

## Interaction and export

Choose **Interact** in the design bar to click buttons, use inputs and run the design’s own interactions without leaving design mode. Point intercepts the pointer only while it is on. Scripts still require a trusted project, and the frame’s existing network/navigation rules still apply.

Click a link to another saved HTML file in the same specification to open it in the reader. This works in Read and with **Interact** in Design mode. Following a link in Design mode keeps Interact on. A link such as `receipt.html#paid` opens the receipt at the named fragment. A link to a missing file or a file outside the specification leaves the current document open.

Focused check: `node scripts/e2e/run.mjs design-navigation`.

The **Export** submenu of the Design menu in the document bar (in full screen, of the **…** menu of the floating bar) holds **PNG…**, **PDF…** and **Print…**.

**PNG…** opens the native Save dialog after taking a picture of the visible design. The picture excludes selection outlines, discussion markers, request controls and result bars. It shows the current viewport and scroll position; it does not stitch a long page. The longest edge is at most 2576 pixels and the PNG is bounded to 32 MiB. Cancelling writes nothing. To access the editable HTML and existing assets, use the reveal entry of the document **…** menu; export does not duplicate the project folder.

**PDF…** saves the whole page, not one viewport, on A4 pages through the native Save dialog (a "PDF document" filter, named after the design). The design's own print styles apply (`@media print`, and an `@page` size wins over A4), and its backgrounds are kept. The design is rendered in an off-screen window of its own, with the same sandbox, policy and scripts as the design view, so nothing of the app (selection, markers, bars) is in it. A page that does not load within 20 seconds, a PDF that takes more than 60 seconds or one larger than 64 MiB is refused with a message. **Print…** opens a window titled "Print ‹file›" showing the design alone, with the web engine's print dialog over it (printers, Save as PDF, and its link to the system dialog); the window closes when the dialog closes. On macOS both entries are disabled ("Not available on macOS yet").

Focused checks: from `desktop/`, `npx vitest run src/features/design/designProbe.test.ts src/features/design/SelectionDialog.test.ts`; from the repository root, host capture rules with `./scripts/test-core.sh -p peer-spec-desktop design_capture` and failure tolerance with `./scripts/test-core.sh -p peer-spec-core a_failed_capture_is_recorded_with_its_reason`. Real-window interaction/export checks require a rebuilt app. PDF and print: `pwsh scripts/test-core.ps1 -p peer-spec-desktop page_export`, `pwsh scripts/test-core.ps1 -p peer-spec-core a_copy_serves_the_same_design`, and `node scripts/e2e/run.mjs page-export` (a tall design exports as a multi-page A4 PDF; Print… opens the print dialog over a window of the design and closes with it).

## Sizes and full screen

The size control offers **Fit width**, named phones, tablets and computer screens, **Custom** (width and height from 200 to 3840 CSS pixels) and **Rotate** (swaps width and height; off for Fit width). The bar shows the current size as width × height with its name. A design larger than the space is scaled down, never cropped, and the scale shows when it is below 100%.

The default size is the width in the design's `<meta name="viewport">` when it names a number of pixels, else the size you last used in that specification, else Fit width. The size you choose is kept per design while the app runs.

**Full screen** (the bar's button; F11 on Windows and Linux, Ctrl+Cmd+F on macOS) hides the navigator, the document bar and the Discussions panel and keeps a small floating bar with the size control and **Exit**. **Esc** leaves full screen first, then design mode.

Focused check: `node scripts/e2e/run.mjs design-view`.

## Open in browser

**Open in browser** (in the design's menu) opens the saved design file from disk in your default web browser, the program set for `https` links, so relative files load as they do on disk and only accepted content shows. Only when no browser is set does it use the program set for `.html` files. The core opens only a design of the shown specification. **Outside the app the design runs without the design frame's rules: its scripts run and may call APIs and other sites.** The browser starts outside the application's kill-on-close job on Windows, so quitting PeerSpec does not close it.

Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --test references -- browser` and `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib -- external_launch`.

## Network rules and blocked requests

A design runs in a sandboxed frame with no access to the app, its commands or your files. It may load files inside the project folder (never `.git`, `.build`, `.peer-spec`, `node_modules` and the like), scripts and styles from `cdnjs.cloudflare.com`, `cdn.jsdelivr.net` and `unpkg.com`, styles from Google Fonts and fonts from `fonts.gstatic.com`, and `data:` and `blob:` images. It cannot make connections (`fetch`, XHR, WebSocket), open frames or pop-ups, submit forms or navigate away: an attempt to leave keeps the design shown.

The shield control in the design bar counts the requests refused in this view. Open it for the list (kind, URL and reason); the list goes to the agent with your next design request. Links do not navigate the frame: `#id` scrolls, a link to another design in the specification opens it, and any other link shows its target in a small popover with **Open in browser** (http and https only).

Focused checks: `node scripts/e2e/run.mjs design-view design-hostile`.

## Untrusted projects

In a project you have not marked trusted, no design script runs and links do nothing. The design bar says so with a **Trust project…** button, whose tooltip gives the reason. Trusting the project runs the scripts of its designs in the same frame rules.

Focused check: `node scripts/e2e/run.mjs design-view`.

## The served copy

The app shows a transformed copy of the design: each start tag gains a `data-ps-at` attribute with its byte offset in your file, a small script that reports clicks to the app is added to `<head>`, and thin overlay scrollbars are drawn in the frame. A design script that serialises the page's DOM sees these attributes, and a design built entirely by script has no offsets for the elements it creates. The file on disk is never changed.

Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::`.

## Selecting and requests

In design mode **Point** is on: the pointer outlines the element under it and, dashed with a small label ("table · Plans", "form · Sign in", "ul · 5 items"), its nearest component, and a click points at the element and opens its request under it, with the field focused. You point where you are looking and say what you mean in words; the agent decides from them whether you mean the element, its row, column or siblings, or the whole component (see [What the agent gets](#what-the-agent-gets)). The header of the dialog is the quote line, a **…** menu and the close control; the menu holds **Variations** (see [Variations](#variations)), **Another place**, **Component** when the project has a design system, **Add states**, **Fill with realistic content** and **Check at other sizes**, then the direct edits **Style**, **Text** and **Remove**, which act without opening an agent dialogue, and, for an element, **Select parent** (**[**) and **Select child** (**]**), which move the selection along the element tree. Closing the selection keeps the words you did not send, and selecting the element again opens its request with them. The request composer is the comment box of comment anywhere: a quote line (the element, then the design: "Button “Pay” · select.html", with "made by the design’s script" or "added by the browser" when the clicked element has no place of its own and its nearest source element was selected), the field with the keyboard, attachments, the To chip (Chat or your agent) and Send, wide enough that the send pill names **Your agent** or **Chat** (the dialog shrinks with a narrow window). The empty field reads “Comment”. **Enter** sends; an empty field sent to your agent asks it to polish the selection. **Another place** in the menu keeps the selection with its words as a numbered place and lets you select the next element; **Shift-click** does the same with the next click, or takes a kept place out again. Kept places wait in the **tray** at the bottom of the design (**Ctrl+J** shows or hides it): numbered chips (each removable; a place the design no longer has reads "Not found" and must be removed before sending), a **Note** for the whole request, **Clear…** (after confirmation) and **Send to agent**. A place the design does not draw at the shown size counts as "‹n› not shown at this size". Places from two specifications are refused with "Send these separately". **Ctrl+A** (**Cmd+A** on macOS) with the focus on the design selects nothing, and **Esc** also clears any text that is selected in the window.

The request becomes one discussion, listed in the Discussions panel with "‹n› places". The design draws only the open discussion’s numbers, without outlining the commented elements or leaving blue dots for other discussions. Posted areas remain in the request evidence rather than outlining a historical viewport. A number opens its discussion; other discussions remain available in the panel. **Esc** closes the dialog first and keeps unsent words with the element, also across your own direct edits of the design; the kept places and their words survive **Done**, another document and a restart. **Done** hides draft and pointer marks without deleting that evidence. A discussion whose element is gone shows as unattached; **Reattach** then waits for a click on an element. **Select parent** and **Select child** in the selection header, or **`[`** and **`]`**, move to the parent and first child of the selected element (the nearest element with a place of its own), with the focus in the application or inside the design; a design built entirely by script offers its nearest source elements. **Alt-click** points at the nearest component itself; repeated Alt-clicks inside it climb to the next component, then through its ancestors. While the request field has the focus, its keys type into it: **[**, **]**, V, A, R and Delete act on the design once the focus leaves the field, and **Esc** in the field closes the selection.

**F6** with the focus inside the design moves it to the next region like anywhere else. A request with no element (the whole screen) reads "Whole design" in the Discussions panel; see [Discussions](discussions.md#design-discussions).

Focused checks: `node scripts/e2e/run.mjs design-select design-request design-send-separately`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design_protocol design::views`.

## Areas and components

### What the agent gets

The nearest component is found in the shown page, from the pointed element up to (not including) `html`, `body` and `main`: cells, rows and list items are passed over; the first table, form, list, fieldset, figure, dialog, custom element (a tag with a hyphen) or element with such an ARIA role (grid, list, toolbar, menu, tablist, …) is the component at any size; otherwise the search stops before an element that covers more than 60 % of the viewport, and below that the first sectioning or landmark element (section, article, aside, header, footer, nav, details, region or group role) or a container that repeats the structure the element is in (at least two children, and at least half of them, with the same tag and classes, such as a row of buttons or a grid of cards) is the component. Without one, the component is the largest element passed below the cutoff, or none.

For a pointed element the agent receives the element as before (its path, text, box, styles, role and name, and its byte range and lines in the file), the component (its tag, role, name or first heading, number of children or rows, box, and its whole byte range and lines in the file), where the element sits in it (for a table cell its row, column and the row and column headers; otherwise which child of the component holds it), and a close-up picture of the whole component with 16 CSS pixels around it. A component made by the design's script has the range of its nearest ancestor in the file, and the context says so. The agent's guide says the pointed element marks where you are looking, not the limit of the change: from your words it decides whether to change the element, its row, column or siblings, or the whole component, and keeps everything else as it is. Each area gets a close-up cropped to it with 16 CSS pixels around (at most eight pictures per request, the screen's first). Points kept by earlier versions of PeerSpec stay in their drafts and requests with their pins and close-ups.

With Point, a drag of at least 4 CSS pixels draws a box (an area) instead of pointing; the design does not see the drag. Each box adds a place, so several can be drawn in a row; the earlier ones wait in the tray as numbered chips. Releasing selects the area, drawn with a dashed edge above the design (never into it), and opens its request: "Area · select.html", with a **…** menu with **Variations**, **Another place**, **Add states**, **Fill with realistic content** and **Check at other sizes** (Style, Text and Remove edit elements only). Holding **Shift** while you release keeps the open selection as a place first, as Shift-click does. The request's picture shows the area as drawn. An area is anchored to the whole design with its region, so it stays attached when the design changes; it is drawn again only at the size it was drawn at, and counts as "not shown at this size" otherwise.

Focused checks: `node scripts/e2e/run.mjs design-area design-select`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests anchors:: design_protocol`; from `desktop/`, `npx vitest run src/features/design`.

## Pictures

When you send a design request, PeerSpec takes a picture of each screen the request's places are on and attaches it to the message, after your own attachments. The dialog, the tray and the text field are hidden during the capture, and the floating Discussions panel is left out. The transcript shows each picture as a tile titled "Picture of ‹screen›". The agent gets a reference and requests the picture with `look_at_request_picture` if it needs to see it. A live screenshot of the app requires a separate agent request and approval.

Scrolling the HTML document closes an open area selection and keeps its draft. A posted area remains in the request and its saved picture.

On Windows and Linux, screen pictures and close-ups come from one snapshot of the current window.
Sending keeps the window, navigator, design size and loaded page in place while the pictures are cropped.

- At most 8 pictures per request. Each is at most 3.75 MiB and its longest edge at most 2576 px, scaled down when larger. A PNG is kept when it fits; otherwise it is a JPEG at high quality.
- A missing picture does not stop the request. The bubble shows "No picture of ‹screen›" for a missing screen picture or "No close-up of place ‹number› on ‹screen›" for a missing close-up. The bubble and agent context both include the reason.
- Generated pictures are listed with the request, so the agent can choose whether to open them; they are not automatically sent as image input. Later turns do not repeat the list. Images you explicitly attach still reach the model as images (see [Design requests reach the agent](agent-and-proposals.md#design-requests-reach-the-agent)).
- An area's picture shows the area as drawn.
- macOS: pictures use a WebKit snapshot of the app’s own design view. They follow the same scaling and attachment limits as other platforms. No whole-desktop capture or Screen Recording permission is needed; the app and design requests also remain usable when a capture fails. The agent's off-screen look at its result remains unavailable on macOS.

Focused checks: `node scripts/e2e/run.mjs design-screenshot`; core delivery with `pwsh scripts/test-core.ps1 -p peer-spec-core design_pictures` and `pwsh scripts/test-core.ps1 -p peer-spec-core a_design_picture`; host capture rules with `pwsh scripts/test-core.ps1 -p peer-spec-desktop -- design_capture` and viewport-change handling with `node --test scripts/test-design-capture.mjs`.

## The agent looks at its result

Your agent can look at a screen of its own working copy while it works (SPEC-035 D7). It has a `look_at_design` tool from PeerSpec's own tool server: it names a screen of the specification (a design `.html` file in its copy) and may give a width and height between 200 and 2576 pixels. Without them the screen is shown at the size of the design request, or else 1280 pixels wide at 16:10. PeerSpec renders that screen of the agent's copy in an off-screen window, also while the main window is minimised or covered, and the tool returns the picture with "‹screen› at ‹w› × ‹h›". This fresh render differs from the saved request picture, which preserves the page state when you sent the request. The agent decides whether either view is useful; no visual inspection is required by the design guide.

- `look_at_request_picture` uses the picture's attachment ID from the design request. It returns the saved screen or close-up exactly as captured when you sent the request. It cannot retrieve images from a different request or substitute a new render for a missing picture.
- A returned picture is kept as evidence of the run. Once the turn has settled, the successful call's work step shows a small thumbnail of that image. Clicking it opens the full picture. While the turn runs, the row shows without the thumbnail.
- When the screen cannot be shown (not a design of its copy, the design did not finish loading, the capture failed, 30 seconds passed), the agent gets a tool error "Couldn't show ‹screen›: ‹reason›" and goes on. Stopping the turn or closing the app ends a pending look.
- macOS: the off-screen rendering is not available yet; the tool answers with an error.

Focused checks: `node scripts/e2e/run.mjs design-look`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::look agent::tools design::views`; `pwsh scripts/test-core.ps1 -p peer-spec-desktop -- design_capture app_windows`.

## Results in place

While your agent works on a design request, its Discussions row reads **Cooking**; no cooking label covers the design. When its change is ready, the design shows the agent's version with the changed elements outlined and a bar at the first place: **Keep** accepts the whole change and **Discard** rejects it; its **…** menu holds **Try again**, which discards the result and lets the agent act on the same request again (no new message), **Changes**, which opens the discussion's change card, and the older pending results of the screen (“‹n› more results”). Keep and Try again are off while the agent still cooks the request. The row then reads Ready, and Kept or Discarded once decided.

**Hide preview** in the bar's **…** menu removes that result from the current design or canvas view. You can still decide it from its discussion. Reopening the document can show the pending preview again. If results fail to load, the saved design and the read error are shown.

Focused checks for preview dismissal and missing retained live revisions are `node scripts/e2e/run.mjs design-result` and `pwsh scripts/test-core.ps1 -p peer-spec-core cooking_places_use_current_source`.

- When the change also touches other files, Keep reads **Keep…** and opens the review page first ("Keep the design and ‹n› more files"); when the file changed since, it opens the refreshed change ("Keep the refreshed change"). Accept there keeps it.
- One result shows per screen, the newest; the bar's menu lists the others and opens their change cards. A result decided anywhere (its card, another window) leaves the screen at once; a pending result shows again after a restart.
- While a result shows, direct edits, Tweaks, Undo, Redo and Restore are off with "Keep or discard the result first". Places you select then are on the agent's version.
- When your agent edits a local design in place, the design bar shows a compact **Applied** chip while the turn's change can be undone. Its popover has **Undo** (the turn's whole change; when you or another agent may have edited one of its files since, it asks whether to keep or restore it) and **Changes**, and outlines the changed elements while it is open. The change card keeps Undo and Review too. Your own edits and Tweaks keep working; a change you make while the agent's turn runs counts as part of that turn.

Focused checks: `node scripts/e2e/run.mjs design-result`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::results`.

## Variations

**Variations** in the selection dialog's **…** menu asks your agent for three alternatives of one place, with the field's words when you wrote any. It is off with "Variations work on one place at a time" when the request holds several places, and the core refuses such a request too. The guide asks for three alternatives that diverge with intent: the first refines the current direction, the second changes the structure (layout or hierarchy), the third takes a bolder direction; words that name what should vary (layout, colour, type, copy) decide what varies. Each alternative keeps the ids and classes the page's scripts and canvas steps use, and its own extra styles stay inside it. The agent writes them into its copy of the screen in place of the selection, in a wrapper marked `data-ps-variants` with each alternative marked `data-ps-variant="1"`, `"2"` and `"3"`; the design guide tells it so.

The result then shows one alternative at a time in place. The result bar starts with **‹ 1 / 3 ›** to flip between them (← and → on the flip buttons, or Alt+← and Alt+→ while the focus is in the app and no selection is open; the frame shows only the chosen one, without the markers), followed by **Keep this** and **Discard** and the **…** menu with **Try again** and **Changes**. Keep this keeps the alternative shown: PeerSpec rewrites the agent's copy to that alternative without the wrapper and markers, makes the change again from it and accepts it, with no further agent turn. When the change also touches other files, or a file changed since, the change card opens for review first. Keep this is off while the agent still cooks the request. Auto-accept never applies a Variations result, and accepting it from its change card is refused with "Choose one alternative with Keep this", so the three alternatives never land in the design together. If the agent wrote no valid variation markup, the result is an ordinary one and its bar says "No variations found".

Focused checks: `node scripts/e2e/run.mjs design-variations`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::variations design::results design::views`.

## Options in a design discussion

When you ask your agent for an open-ended change of a place ("redesign this button", "give me options for the header"), it can answer with 2 to 4 options as cards instead of editing (see [Options in answers](discussions.md#options-in-answers-desktop)); for a precise request ("make it blue") it edits directly. The design guide tells it so; nothing forces either. The agent writes each option's preview as the HTML that would replace the place, with its own styles in a `<style>` inside it when it needs them. PeerSpec shows that preview in the design's context: the frame holds the design's stylesheets (its inline `<style>` elements and the local stylesheets it links, read as its design view serves them), the classes of its `html` and `body`, and the fragment at the width of the request's first place (its measured box, else the request's size). The preview keeps that natural size with a small margin and is scaled down to fit the card, never up; light or dark comes from the design's own styles. Wide places get one card per row. The frame stays `sandbox=""` (no scripts, no network), so fonts and images the stylesheets link do not load; the design's scripts and markup are never carried. Stylesheets larger than 64 KiB in total are left out whole, and the previews then show at the place's size without them. A running answer's cards show plain previews until the answer is posted.

Arrow keys move between the cards, Home and End go to the first and last, and Enter or Space chooses. Choosing a card sends "Option 2 — Pill" with the option's HTML in a fenced `html` block as your next message, so the agent applies exactly that option at the place under the discussion's access, as any other request.

Focused checks: `node scripts/e2e/run.mjs design-options`; `pwsh scripts/test-core.ps1 -p peer-spec-core option_previews`, `pwsh scripts/test-core.ps1 -p peer-spec-core options_block`, `pwsh scripts/test-core.ps1 -p peer-spec-core a_design_discussions_option_previews_show_in_the_designs_context` and `pwsh scripts/test-core.ps1 -p peer-spec-core an_open_ended_request_may_be_answered_with_options`.

## More actions

The other requests of the selection dialog's **…** menu are less frequent. They send at once, with the field's words after their own wording when you wrote any:

- **Add states** ("Add the empty, loading and error states"): the agent adds the states the screen does not show yet, each opened from its address's fragment (`#empty`, `#loading`, `#error`); on a canvas it also adds each state as a screen of the same file.
- **Fill with realistic content** ("Fill this with realistic content"): placeholder text and repeated items at the selection become plausible fixture content, with long and short cases.
- **Check at other sizes** ("Check this at other sizes"): besides the request's size the agent checks a small phone (360 × 780), a tablet (820 × 1180) and a desktop (1440 × 900) and fixes what breaks. A look at the result (`look_at_design`) is at the size the agent asks for.
- **Link to screen…** is for canvases: a step line follows the pointer from the selected element, and a click on another screen adds the step from that element (a click elsewhere or Esc cancels). It shows only on a canvas.
**Remove** is a direct action in the selection dialog's **…** menu. It takes the element out of the file, as the Delete key does; its selection and outlines go with it.

Focused checks: after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs design-actions canvas-select`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests design::guide design::request_context`.

## Direct edits

In design mode you can change a design yourself. The selection dialog's **…** menu has **Style**, which opens the properties panel (Ctrl+\, Cmd+\ on macOS), and **Text**, which edits the selected element's words in place (Enter or leaving the field applies, Esc cancels). The panel shows the selected elements' computed values in four sections: Text (font, size, weight, line height, colour), Fill (background), Layout (padding, margin, gap) and Corners (radius), and applies a value to every selected element at once. A value previews in the design while you step or pick it and is written when you finish. The colour picker preserves existing opacity in Properties and Tweaks. To change opacity, enter a CSS colour value with the desired alpha. Where the design declares custom properties of the right kind (`--*` in a top-level `:root` or `html` rule), a row's token menu chooses one and writes `var(--name)`; a row with no matching token shows **None**. **Duplicate** and **Remove** (also the Delete key) work on a single selected element. **Tweaks** in the design bar lists the design's custom properties (colours and lengths) so one change restyles everything that uses it; a token declared outside the specification is read only.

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

The turn receives PeerSpec's built-in design guide across providers: self-contained HTML screens, shared tokens, fragment-addressed states, fixture data, the sandbox's restrictions, and the canvas format with a complete example. Asked for options or directions of a screen (`/design Three directions for the onboarding screen`), the agent writes each direction as its own screen in a labelled canvas section, so you can compare them side by side, Play them and continue with one. The guide also asks for a clear hierarchy, readable contrast, realistic content and no generic template look, and keeps the specification's design document listing the screens, states, tokens and flow, so a later implementation turn can build the app from it. For a flow, multiple screens or states, the guide asks the agent to create or update a `.canvas` board with actual HTML file nodes, labelled transitions, clickable elements and a start screen for Play. Canvas file paths are relative to the specification folder, even when the canvas itself is in a subfolder. A screen's error or empty state can appear beside its default state using the same HTML file and a different fragment.

The files arrive together as an ordinary proposal for review. Accept the change, then open its canvas from **Documents** to view the whole flow, select places across screens, arrange it or use **Play**. The agent is asked to link its canvas and screens in its reply. The specification menu no longer has a separate **Design a screen…** action or a special design discussion mode. A specification without designs still has no design-mode controls.

Focused checks: `./scripts/test-core.sh -p peer-spec-core --lib -- design:: agent::capture agent::steering agent::project_run_tests` (Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design:: agent::capture agent::steering agent::project_run_tests`); from `desktop/`, `npm run typecheck` and `npx vitest run src/features/composer`; on Windows after rebuilding, `node scripts/e2e/run.mjs design-create canvas-add project-design`.

## Canvases

A `.canvas` file (JSON Canvas 1.0) in a specification shows its screens side by side: sections, screens at their positions and sizes, each with its name, state and size above it (**Start** on the start screen), and steps as arrows with their labels. The **Documents** pop-up lists canvases in the **Designs** group. A canvas opens in Read; **Source** shows its file.

Drag anywhere on the canvas (or hold Space and drag) to move around, scroll with the wheel or the arrow keys, and zoom with Ctrl+wheel (Cmd on macOS), a pinch, + and −, Ctrl++ and Ctrl+− or the canvas bar, from 6 % to 200 %. The bar's zoom menu and **Fit** (Shift+1) show the whole canvas (Fit is in the zoom menu only); **Sections** jumps to a section and shows only while the canvas has sections. Labels and arrows keep their size at every zoom.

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

The agent's result shows on the canvas with the same bar as on a design (**Keep** and **Discard**, with **Try again** and **Changes** in its **…** menu), headed by **Before | After**. After (the default) shows the canvas as the result leaves it: changed screens from the agent's version, outlined "Changed", and new screens outlined dashed "New". Before shows the saved canvas. A result that changes only a file the screens load (a shared stylesheet such as `tokens.css`, a script or an SVG image) marks those screens Changed. When the agent's canvas does not parse, After says "Your agent's canvas can't be shown" with the reason and Keep opens the change card first. Nothing is written until Keep, which keeps the whole change, so the new screen stays on the canvas. While a result changes the canvas file, Section, Existing HTML file… and the other arrangements wait ("Keep or discard the result first"). A request sent from the canvas keeps its **Cooking** status in Discussions until its result arrives.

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

A guest's request travels to the host with its places and pictures: each picture is uploaded to the host first, and the host checks its digest, size and image type before it accepts the message; when the host did not receive a picture or refuses it, the message is refused with the reason and can be sent again. Everyone who joined then sees the request's places and pictures. A member whose PeerSpec does not know design requests (no `design` handshake) sees the plain message with its pictures and cannot send one to such a host.

Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration:: design::`; after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs people-design`.

## Storage

Design requests are stored from schema 42, own changes and local history from schema 43 and the project's design
system from schema 44; a build older than that cannot open the upgraded store.
