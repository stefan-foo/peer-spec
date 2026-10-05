# Desktop design system

The native macOS app (`macOS/PeerSpecApp`) is the visual reference for the desktop app on every OS
(SPEC-008 D36, D10, REQ-057.1). Layout, visual style and flows match it; only OS conventions differ:
menus, Ctrl or Cmd shortcuts, window controls and the system font. This file records the reference
and how `src/theme` and `src/components` implement it.

Sources of the values below:

- **Swift source** (`macOS/PeerSpecApp/**`): layout constants, SwiftUI text styles, notice colors,
  corner radii, paddings, motion. Marked _(Swift)_.
- **Screenshots** (`.specs/SPEC-001-local-macos-workbench/evidence/screenshots/**`, Retina captures,
  so pixel distances are halved): colors sampled from the pixels, control proportions. Marked _(shot)_.
- **macOS system values** for what SwiftUI takes from AppKit semantic colors (label colors, accent).
  Marked _(system)_.
- Anything else is a decision of this port and is called out under "Deliberate deviations".

## Window layout

One window, a toolbar on top, a split view below (Swift: `WorkbenchView`, `NavigationSplitView`).

```
+--------------------------------------------------------------------------------------+
| Peer Spec | folder > spec > doc | [Discussions] [bell] [Activity] [open] [Read|Source] [...] |  toolbar 52
+--------------------------------------------------------------------------------------+
| error / info banner (InlineNotice + dismiss), 12 padding, on window background       |
+----------------+----------------------------------------------+----------------------+
| Projects  / + ..| Reader (rendered document, discussion rail)  | Outline / inspector   |
| tree rows 28    |                                              | 340-600, ideal 420    |
| 250-440, 310    |                                              |                       |
+----------------+----------------------------------------------+----------------------+
```

- **Sidebar** (projects): min 250, ideal 310, max 440 _(Swift: `navigationSplitViewColumnWidth`)_.
  Header: "Projects" in callout secondary, then search, a more-actions menu and an add button, each
  24x24; padding 16 horizontal, 10 top, 4 bottom. Source-list rows, 28 tall, selection inset with
  radius 6. Footer: the repository control.
- **Reader**: min 360 wide, takes the remaining space. Reading modes Read and Source are a 150 wide
  segmented control in the toolbar.
- **Inspector / outline** (right): min 340, ideal 420, max 600, a list with 10 px indentation per
  heading level. The discussions column sits between reader and inspector in the Swift app.
- **Toolbar**: 52 tall. Navigation group at the start (app title in headline weight, a 14 tall
  divider, breadcrumb of repository, specification and document in subheadline secondary, the
  document in medium weight, chevron separators in tertiary). Primary actions at the end:
  discussions toggle, notification bell, activity button, open in editor, the presentation
  segmented control, magnification, outline toggle. Icon buttons are 32x22 with the glyph centered;
  the active toggle is tinted with the accent.
- **Agent activity panel** (own window, min 640x420): a header (title "Activity" in headline, status
  lines in caption secondary, controls at the end: pop-up menus, a play/pause icon button, a 32x22
  settings button), a blocker strip (caption with warning icon, small buttons), a 1 px divider,
  then a horizontal split: **request list** (min 240, ideal 290, max 320; "Requests" subheadline
  semibold, queue arrows, count in caption secondary, 14/10 padding, a 1 px divider, then an inset
  list) and **detail pane** (min 300, padding 16, title3 semibold state, caption secondary
  metadata, "Submitted instruction" subheadline semibold, buttons). Request rows: caption
  semibold secondary state (with "Queue position N" at the end), body title up to two lines,
  caption secondary footer; vertical padding 7.
- **Discussions column** (shot): "Discussions" headline, New and Resolve all bordered buttons, a
  Global/Inline segmented control, "Show" caption with a pop-up, then a list whose selected row is
  tinted. A composer at the bottom: rounded 8 field, "Refine" small button, "Comment" pop-up button
  and a round send button.
- **Banners**: the failure banner stacks above the split view, 12 padding, window background, the
  notice scrolls beyond 150 height, a borderless xmark dismisses.

## Metrics

| Token                   | Value                                                             | Source      |
| ----------------------- | ----------------------------------------------------------------- | ----------- |
| `--size-toolbar-height` | 52                                                                | shot        |
| `--size-sidebar-*`      | 250 / 310 / 440 (min, ideal, max)                                 | Swift       |
| `--size-inspector-*`    | 340 / 420 / 600                                                   | Swift       |
| `--size-request-list-*` | 240 / 290 / 320                                                   | Swift       |
| `--size-detail-min`     | 300                                                               | Swift       |
| `--size-control-height` | 22 regular, 19 small                                              | shot        |
| `--size-row-height`     | 28 (tree rows), request rows 7 vertical padding                   | shot, Swift |
| `--size-popover-width`  | 280, padding 12, callout text                                     | Swift       |
| `--space-*`             | 2, 4, 6, 8, 10, 12, 14, 16, 24, 32                                | Swift       |
| `--radius-small`        | 4 (chevron pill, notice dismiss)                                  | shot        |
| `--radius-medium`       | 6 (buttons, selection, notices, rows)                             | Swift       |
| `--radius-field`        | 8 (text fields, segmented track, composer)                        | Swift       |
| `--radius-large`        | 10 (popovers)                                                     | shot        |
| `--radius-sheet`        | 12 (rails, overlays)                                              | Swift       |
| Separators              | 1 px; split dividers `--color-divider`, lists `--color-separator` | shot        |

Common paddings: sheet 16 to 18, panel header 16, list row 10 horizontal, notice 10, banner 12.

## Type scale

SwiftUI text styles at macOS point sizes; 1 pt = 1 CSS px at the default root size. Sizes are in
`rem` (`--font-size-*`), so text scaling follows the root size.

| Style (SwiftUI)                      | px       | Weight                               | Token                         | Use                                             |
| ------------------------------------ | -------- | ------------------------------------ | ----------------------------- | ----------------------------------------------- |
| title (`.title`)                     | 22       | regular                              | `--font-size-title1`          | Empty states, reader headings                   |
| title2                               | 17       | regular                              | `--font-size-title2`          |                                                 |
| title3 (`.title3.weight(.semibold)`) | 15       | semibold                             | `--font-size-title3`          | Detail pane title ("Queued")                    |
| headline                             | 13       | semibold                             | `--font-size-body` + semibold | App title, panel titles, sheet titles           |
| body                                 | 13       | regular                              | `--font-size-body`            | Rows, controls, form labels                     |
| callout                              | 12       | regular                              | `--font-size-callout`         | Notices, popovers, sidebar header               |
| subheadline                          | 11       | regular, semibold for section titles | `--font-size-subheadline`     | Breadcrumb, "Requests", "Submitted instruction" |
| caption / caption2                   | 10 -> 11 | regular, semibold for row status     | `--font-size-caption`         | Row footers, status lines, counts               |
| monospaced body                      | 13       | regular                              | `--font-family-mono`          | Source, selected text                           |

Line height 1.3 for UI text, 1.45 for prose (popovers, reader).
Font stack: `-apple-system` on macOS, `"Segoe UI Variable Text"`, `"Segoe UI"` on Windows,
`system-ui` (then Cantarell, Noto Sans) on Linux (`src/theme/platform.css`).

## Colors

Defined once per token with `light-dark()`; the system preference applies unless the root has
`data-theme="light"` or `"dark"` (set by `useAppearance`). Values were sampled from the screenshots
where marked.

| Token                           | Light                          | Dark                           | Source / macOS role                               |
| ------------------------------- | ------------------------------ | ------------------------------ | ------------------------------------------------- |
| `--color-window`                | `#ececec`                      | `#323232`                      | shot: windowBackground (panels, inspector)        |
| `--color-sidebar`, `-toolbar`   | `#f0f0f0`                      | `#282828`                      | shot: sidebar and toolbar material                |
| `--color-content`               | `#ffffff`                      | `#1e1e1e`                      | system: textBackground (reader)                   |
| `--color-list`                  | `#fcfcfc`                      | `#262626`                      | shot: controlBackground (lists)                   |
| `--color-field`                 | `#ffffff`                      | `rgba(255,255,255,.06)`        | system: text field fill                           |
| `--color-popover`               | `#f6f6f6`                      | `#3a3a3a`                      | system: popover material                          |
| `--color-separator`             | `rgba(0,0,0,.10)`              | `rgba(255,255,255,.10)`        | shot (`#d5d5d5` on window, `#464646` dark)        |
| `--color-divider`               | `#d5d5d5`                      | `#000000`                      | shot: split divider, toolbar border               |
| `--color-text`                  | `rgba(0,0,0,.85)`              | `rgba(255,255,255,.85)`        | system: labelColor                                |
| `--color-text-secondary`        | `rgba(0,0,0,.60)`              | `rgba(255,255,255,.65)`        | system secondary (.50/.55) darkened, see below    |
| `--color-text-tertiary`         | `rgba(0,0,0,.30)`              | `rgba(255,255,255,.30)`        | system: tertiaryLabel (icons, decoration)         |
| `--color-accent`                | `#007aff`                      | `#0a84ff`                      | system accent (blue), shot: chevron pill          |
| `--color-selection-inactive`    | `#dcdcdc`                      | `#464646`                      | shot: selected row, list not focused              |
| `--color-selection-active`      | `#bcc6da`                      | `#3f4a5e`                      | shot: selected row, list focused (tinted)         |
| `--color-control`               | `#ffffff`                      | `rgba(255,255,255,.25)`        | shot: bordered button fill (`#656565` dark)       |
| `--color-control-hover/pressed` | `#f5f5f5` / `#e4e4e4`          | `.32` / `.40` white            | derived                                           |
| `--shadow-control`              | `0 .5px 1.5px rgba(0,0,0,.25)` | `0 .5px 1.5px rgba(0,0,0,.35)` | shot: raised control edge                         |
| `--color-segment-track`         | `rgba(0,0,0,.07)`              | `rgba(255,255,255,.10)`        | shot                                              |
| `--color-segment-selected`      | `#ffffff`                      | `rgba(255,255,255,.30)`        | shot (`#6d6d6d` dark)                             |
| `--color-error`                 | `#9e403d`                      | `#e0918c`                      | Swift: `InlineNotice` (0.62/.25/.24; .88/.57/.55) |
| `--color-warning`               | `#885e29`                      | `#d9b06e`                      | Swift: `InlineNotice` (.53/.37/.16; .85/.69/.43)  |
| `--color-information`           | secondary text                 | secondary text                 | Swift: `Color.secondary`                          |
| `--color-notice-fill`           | `rgba(0,0,0,.035)`             | `rgba(255,255,255,.035)`       | Swift: `primary.opacity(0.035)`                   |

Notice border: severity color at 24 percent (65 percent in increased contrast), 1 px.
Forced colors mode (Windows high contrast) maps focus, selection and borders to system keywords.

## Control styles

- **Bordered button**: 22 tall (19 small), radius 6, horizontal padding 10 (8 small), body text,
  control fill and `--shadow-control`, hairline border in light mode. Hover and pressed darken the fill.
  Disabled uses tertiary text. **Prominent**: accent fill, white text. **Borderless**: no fill;
  hover shows a translucent fill. **Icon button**: square, min 22x22, needs an accessible label.
- **Pop-up button**: the same field as a button, text start-aligned with 8 padding, a 18 wide accent
  pill with up/down chevrons inset 2 on the right (shot). The menu is the native select menu.
- **Segmented control**: track radius 8, 2 padding, segments radius 6 with 12 horizontal padding;
  the selected segment is raised (white in light, translucent white in dark).
- **Info button**: a 16 outlined "i" in secondary text, popover 280 wide with 12 padding in callout
  text, radius 10, soft shadow. Opens on hover and on activation; hover alone closes after 150 ms,
  activation keeps it open. The text is also the button's accessible description (Swift:
  `accessibilityHint`).
- **Selectable list**: container with list color and 8 padding; rows radius 6 with 10 padding.
  Selection is gray while the list is not focused and tinted while it is (shot). Hover on
  unselected rows shows a faint fill. Keyboard: arrows move and select, Home and End jump.
- **Split view**: 1 px divider with a 9 px hit area, drag, arrow keys (10 px, Shift 50), Home and
  End to the limits, Enter or double click for the default size.
- **Inline notice**: icon, optional semibold title, selectable fully wrapped message, radius 6,
  10 padding, severity color and fill as above; errors use `role="alert"`, others `role="status"`;
  a spoken severity prefix backs up the icon and color; an optional dismiss button.
- **Toolbar**: 52 tall, toolbar color, 1 px divider below; groups spaced 8, controls spaced 12.
- **Focus ring**: solid accent outline, 3 px on macOS and 2 px on Windows and Linux, offset 1 px,
  shown for keyboard focus only (`:focus-visible`). The macOS ring is translucent in AppKit; the
  solid ring keeps a 3:1 contrast against both appearances.
- **Sentence case** for all labels, menus, buttons and headings ("Last update time", "Open in
  browser"); a trailing ellipsis (U+2026) where an action opens further input.

## Motion

Durations `--motion-duration-short` 120 ms for hover and press, `-medium` 180 ms and `-long`
220 ms for panels sliding in and out, easing ease-in-out (Swift: `.easeInOut(duration: 0.18)` and
`0.22`). Slides use opacity only when motion is reduced: the media query
`prefers-reduced-motion: reduce` sets all three durations to 0 ms, matching the Swift app's
`accessibilityReduceMotion` handling (opacity-only transitions, no animation).

## Per-OS conventions

The design is identical on every OS. These conventions differ, selected by `data-platform`
(`src/theme/platform.ts`) and by the host:

| Convention      | macOS                    | Windows                              | Linux                             |
| --------------- | ------------------------ | ------------------------------------ | --------------------------------- |
| System font     | `-apple-system` (SF Pro) | `Segoe UI Variable Text`, `Segoe UI` | `system-ui`, Cantarell, Noto Sans |
| Monospace       | SF Mono, Menlo           | Cascadia Mono, Consolas              | DejaVu Sans Mono                  |
| Focus ring      | 3 px                     | 2 px                                 | 2 px                              |
| Shortcuts       | Cmd                      | Ctrl                                 | Ctrl                              |
| Menus           | Menu bar at the top      | Window menus (T2.7)                  | Window menus (T2.7)               |
| Window controls | Traffic lights at start  | Caption buttons at end               | Per desktop environment           |

Pop-up menus open as the OS draws them (the native select), so their look follows the OS; the
control that opens them follows this design.

## Deliberate deviations from the Swift app

- **Secondary text** is `rgba(0,0,0,.60)` and `rgba(255,255,255,.65)` instead of the system .50 and
  .55, to reach 4.5:1 contrast for small text on the window colors (WCAG 2.2 AA). Tertiary stays at
  the system value and is used only for decoration and disabled states.
- **Caption size** is 11 px instead of SwiftUI's 10 pt, for legibility on non-Retina Windows and
  Linux displays.
- **Control height** is 22 px as on macOS; WCAG 2.2 AA asks for 24 px targets. Accepted for parity;
  revisit with the touch and high-DPI work.
- **Accent fill with white text** (prominent buttons, the chevron pill) is 4:1 on `#007aff`, as in
  macOS; the label is bold-weight body text in practice. Revisit if the audit asks for 4.5:1.
- **Focus ring** is solid, not the translucent AppKit ring, for contrast (see above).
- **Window-inactive states** (dimmed controls, gray selection when the window is in the background)
  are not reproduced; the gray "unfocused list" selection is.
- **Icons** are drawn as inline SVG; the Swift app uses SF Symbols, which are not redistributable
  to other platforms. The set is small and replaced by the same shapes where a feature needs more.

## Implementation map

| File                                          | Role                                                                                                                                   |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `src/theme/tokens.css`                        | Color, type, spacing, radii, layout, motion tokens; light, dark, system; reduced motion                                                |
| `src/theme/platform.css`, `platform.ts`       | Per-OS font stack and focus ring; `applyPlatform(root, userAgent)`                                                                     |
| `src/theme/appearance.ts`, `useAppearance.ts` | Preference (system, light, dark) and `data-theme`                                                                                      |
| `src/components/*.tsx`                        | Button, IconButton, PopUpButton, SegmentedControl, InfoButton, SelectableList and ListRow, SplitView, Toolbar, InlineNotice, Separator |
| `src/components/Gallery.tsx`                  | Non-routed gallery in the workbench layout; dev URL `/src/components/gallery.html`                                                     |

The old shell tokens (`--color-background`, `--color-surface`, `--font-size-title`, ...) are kept
as aliases of the new tokens until the shell is restyled (T2.7).

### React Aria Components

Not used. The controls are small, built on the native elements that carry most of the behavior
(`button`, `select`, `hr`), and follow the WAI-ARIA authoring patterns for what the browser does
not provide: radio group (segmented control), listbox with `aria-activedescendant` (selectable
list), window splitter (split view) and a hover and activation popover with its text as the
accessible description (info button). React Aria has no split view, pulls a large dependency tree,
and its popover, menu and combobox are better judged when a feature needs them (menus for T2.7,
the skill completion combobox, dialogs). Add it then, with an approval record, behind these same
component names.

## Verification status

Tokens and components are covered by Vitest component tests (keyboard selection, popover,
splitter, notice roles, theme switching). The visual comparison against the screenshots is a
manual check on the gallery (`/src/components/gallery.html` in development, or the same page in the
packaged app); see the T2.6 status in `.specs/SPEC-008-tauri-desktop/tasks.md` for what has been
verified on which OS.
