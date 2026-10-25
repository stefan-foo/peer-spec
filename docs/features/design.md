# Designs

How the app shows an HTML design (`.html` or `.htm`) kept in a specification. A design opens in the reader like any other document; a specification without designs shows no design controls at all, and neither does a Markdown document. Standalone export is not built.

Focused checks: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs design-view design-hostile`; core rules with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::`.

## View only and design mode

A design opens rendered and view only: you can read and scroll it, and its scripts run when the project is trusted (see below), but you cannot select or edit anything. In the document bar, where Markdown shows the pointer control, a design shows a split button. **Design mode** enters design mode and the button then reads **Done**; **Esc** does the same when nothing is selected and no popover is open. Its menu holds **Open in browser**, **Version history…** and **Show source**.

Design mode adds the design bar under the document bar: the size control, full screen and the blocked-requests control. A pinned Discussions panel floats while you are in design mode, starting below both bars so Done and the size control stay reachable, and is pinned again after **Done**. Outside design mode a narrow window floats the panel as before.

Focused check: `node scripts/e2e/run.mjs design-view`.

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

## Design a screen

A specification with no design shows no design control. The one way in is **Design a screen…**, the last item of the specification's ⋯ menu in the navigator. It selects the specification and opens a new discussion in the Discussions panel, titled "Design a screen", whose field reads "Describe the screen". Send it to your agent like any request: the turn carries the built-in design guide (self-contained screens, colours and spacing as custom properties, states from the address's fragment, no API calls, the allowed hosts), and no design request, because nothing is selected yet.

The new `.html` arrives as an added file of an ordinary proposal in the discussion's change card, and you accept or reject it like any other change. After Accept it opens as a design. From then on the **Documents** pop-up lists the specification's designs in their own **Designs** group; a specification without designs has no such group.

Focused checks: `node scripts/e2e/run.mjs design-create`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests agent::capture`.

## Storage

Design requests are stored in schema 41; a build older than that cannot open the upgraded store.
