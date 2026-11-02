# T9 probe: PDF and print (2026-11-02, Windows 11, CEF 152, debug build)

## Page.printToPDF

Probed over the e2e harness's DevTools connection on the debug app's own page (the same CEF
DevTools agent the host reaches in process with `send_dev_tools_message`; the in-process path is
then exercised by the `page-export` scenario).

| Case | Result |
|---|---|
| A4 (`paperWidth` 8.27, `paperHeight` 11.69), `printBackground`, `preferCSSPageSize` | `%PDF-`, MediaBox 595.92 × 841.92 pt (A4) |
| 300-row page with `@media print { .screen { display: none } }` | 9 pages; the screen-only heading is absent, the print rule applies |
| 400-row page | 14 pages, 131 KB, 441 ms |
| 4,000 rows with a background each | 1.3 MB base64, 1.1 s |
| 20,000 rows with backgrounds | not answered within 30 s |
| `transferMode: "ReturnAsStream"` + `IO.read` | works (stream handle, same bytes); not needed |

Decisions:

- Base64 in the reply (`ReturnAsBase64`) is enough: a large design is a few MB, and the reply is
  read in process. The host bounds a PDF at 60 s and 64 MiB and decodes with the existing
  `decode_base64` (no new dependency).
- A design inside its sandboxed frame cannot be paginated (a frame prints as one box), so the
  host loads a copy of the shown view as the top-level page of a window of its own
  (`Workbench::copy_design_view`). The design policy gains `sandbox allow-scripts`, so that page
  keeps the frame's opaque origin; in a frame the stricter `sandbox` attribute still applies.
- A document's PDF is the renderer's page (`index.html` of the renderer protocol) loaded top-level
  and given the core's markup with no discussion markers, in the light appearance; the renderer's
  host page gains print rules (no reading-column padding, no copy controls).

## Print

`window.print()` (and `CefBrowserHost::Print`, which Tauri's `Webview::print` calls) opens Chrome's
print preview (`chrome://print/` target) modal to the browser it was called on. It prints that
webview's page, so the main window would print the app.

Chosen: a short-lived ordinary window titled "Print ‹file›" loads the page alone (as for the PDF),
and the host calls `print()` on it. The engine's dialog shows the page's preview, the system's
printers, Save as PDF and "Print using system dialog". The window closes itself when the page
reports `afterprint` (the dialog closed) or when the person closes it. Why not the alternatives:

- Printing the generated PDF through the OS hands it to the default PDF application (on Windows
  the browser), which differs per machine and has no Linux equivalent.
- Printing from the off-screen capture window would put the dialog beyond the monitors.
- The design frame cannot print itself: its sandbox has no `allow-modals`, and its owner is
  another lane's surface.

## Implementation check (in process, `page-export` scenario)

`node scripts/e2e/run.mjs page-export` (debug build, Windows): the Export menu holds PNG…, PDF…
and Print…; the 12-part tall design's PDF has 5 A4 pages with the background, and its screen-only
paragraph is absent; Print… opens the dialog ("6 sheets of paper") over a window showing only the
design, and Cancel closes both the dialog and the window (`afterprint`). The requirements document
exports as a 1-page A4 PDF in the light appearance without copy controls, and Print… shows its
preview alone and closes the same way. Not checked: an actual printer, Linux (unbuilt here) and
macOS (entries disabled).
