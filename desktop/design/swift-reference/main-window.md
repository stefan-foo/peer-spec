# Main window: observed reference (screenshot from the user, 2026-10-05)

Source: a light-mode capture of the native macOS app. It is the starting point and the quality bar (D36), not a fixed design: the user wants it improved wherever there is room, for example clearer hierarchy, better use of space, or smoother flows. It shows real chrome, so where it differs from the code-derived estimates in `app-shell.md`, `projects.md`, `reader.md` and `conversations-review.md`, the screenshot is the better record of what exists today. Record each deliberate improvement in `desktop/DESIGN.md` with its reason. Pixel values below are estimates from the image (about 1332 px wide), not measured.

## Overall

- **Three regions:** a sidebar on a translucent, slightly darker grey; the document on white; a narrow discussions rail on the right, also on light grey.
- **Unified title bar:** no separate toolbar band, and the title bar is about 40 px tall.
- **Chrome is quiet:** thin hairline separators, few borders, small grey icons, no filled button backgrounds except the Read/Source segmented control.
- **Density:** small type everywhere in the chrome (about 11–13 px). Only the document body is larger.

## Title bar and toolbar, left to right

1. Traffic lights (macOS only; on Windows the window controls sit at the right, D36).
2. Sidebar toggle icon, sitting over the sidebar.
3. App name "Peer Spec" in semibold, at the start of the content area.
4. Breadcrumb path in small secondary text, each segment with an icon:
   - folder icon + repository (`back-office`);
   - `›`, document icon + specification (`DEMO-112-inventory-control`);
   - `›`, document icon + file (`design.md`), in the primary colour.
5. A flexible space.
6. Icon-only buttons, borderless and about 16 px glyphs:
   - discussions (speech bubbles);
   - notifications (bell);
   - an outline/list toggle;
   - "Open in editor": the editor app's own icon (IntelliJ here) with a small chevron menu to pick an editor.
7. Segmented control **Read | Source**, compact, with the selected segment filled.
8. Zoom out (magnifier minus), the value `100%` as plain text, zoom in (magnifier plus).
9. Table-of-contents/outline icon at the far right.

## Sidebar

- **Header row:**
  - the section title "Projects" in small secondary text;
  - trailing icons: search (magnifier), more (`…`), add (`+`).
- **Project rows:**
  - a disclosure chevron and a folder icon;
  - the project name (`example-storefront`) in regular weight;
  - a trailing branch/fork badge on some rows;
  - a trailing `…` more button.
- **Specification rows** (indented, two lines):
  - a disclosure chevron and a document icon;
  - the title (`SPEC-903-apply-review-decisi…`), truncated with an ellipsis;
  - a second line with the relative path (`.specs/SPEC-903-apply-review-decision…`) in smaller tertiary text;
  - a trailing `…` button.
  - The row is about 36–40 px tall.
- **Show more:** after five specifications, a "Show more" link in accent blue at the indent level.
- **Footer bar:**
  - a branch icon and the current branch (`feature/DEMO-112…ntory-control`), middle-truncated;
  - an orange status dot (uncommitted changes);
  - a chevron that opens a branch menu.
- **Selection:** not visible in this shot (the selected document is in the breadcrumb). Hover and selection follow the macOS source-list style, a rounded inset highlight.

## Document (Read mode)

- Rendered Markdown on white, with a comfortable text column and no visible page edges.
- Body text is about 13 px with line height about 1.45, in the system font.
- Tables have a light border on every cell, a bold header row, a cell padding of about 8 px and a white background.
- Inline code and identifiers are plain text in this sample.
- **Scroll indicators:** at the far right of the document area, small marker ticks show the positions of discussions (a minimap of comments).

## Discussions rail (right)

- **Width:** about 200 px, on a light grey background.
- **Header:**
  - a compact pop-up filter (`All`, with an up/down chevron, filled accent style);
  - a count (`8`) in secondary text;
  - a pin icon in accent blue.
- **Cards:** list items without card borders, separated by spacing.
  - The comment text is two lines, truncated with an ellipsis, in regular 12 px.
  - Below it, a meta line in small secondary text: `Line 1 · Open`, `Lines 21–28 · Open`, `Lines 210–222 · Resolved`.
- Small scroll markers sit at the rail's right edge.
- Far right: a narrow vertical icon strip, the inspector or pane toggle.

## What to reuse in the desktop app

- Use a unified title-bar toolbar on every OS. On Windows, draw the window controls at the right, with the same toolbar content (a custom title bar).
- Show the breadcrumb with icons as the main navigation context.
- Use icon-only toolbar buttons (about 16 px glyphs, 28 px hit area, no border) with tooltips. Keep the segmented Read | Source control and the zoom value as text.
- Use a translucent-looking sidebar background (a flat grey on Windows and Linux; Mica on Windows 11 is a possible improvement), with two-line specification rows, "Show more", per-row `…` and a branch footer.
- Use a borderless discussions rail with a pop-up filter, a count, a pin, two-line previews and a meta line.
- Add comment-position ticks on the scroll edges of both the document and the rail.
