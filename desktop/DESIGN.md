# Desktop design system

The retired native macOS (Swift) app is the visual reference for the desktop app on every OS
(SPEC-008 D36, D10, REQ-057.1); its source is available in the Git history of `macOS/PeerSpecApp/`. This file records the reference and how `src/theme`,
`src/components` and the shell (`src/app`) implement it.

**Principle (user, 2026-10-05).** The app is a general, cross-platform desktop app, not a macOS
clone. The Swift app supplies the foundation: its density, hierarchy, quiet chrome and polish. On
top of that each OS keeps its own conventions (window controls, menus, shortcuts, system font), and
improvements to layout, hierarchy and flows are welcome wherever they make the app better. Each
deliberate improvement is listed under "Improvements over the Swift app" with its reason. The
appearance of the retired Swift app is described in `design/swift-reference/main-window.md`.
The inventories beside it record sizes, icon mappings and UX suggestions.

Sources of the values below:

- **Swift source** (`macOS/PeerSpecApp/**` in the native app’s Git history): layout constants, SwiftUI text styles, notice colors,
  corner radii, paddings, motion. Marked _(Swift)_.
- **Screenshots** (`.specs/SPEC-001-local-macos-workbench/evidence/screenshots/**`, Retina captures,
  so pixel distances are halved): colors sampled from the pixels, control proportions. Marked _(shot)_.
- **macOS system values** for what SwiftUI takes from AppKit semantic colors (label colors, accent).
  Marked _(system)_.
- Anything else is a decision of this port and is called out under "Deliberate deviations".

## Window layout

One window under one title bar (SPEC-015, improvement 85). The **navigator** starts on the left
of the **document**, with **Discussions** and **Git** on the right. Each panel has a grip that shows
its available destinations while dragging. Left and Right move a focused grip to the corresponding side.
Git also docks below the workspace and its top divider changes its height. The arrangement lasts until
this window closes. The earlier layout
(a sidebar, and a Document | Discussions switch that replaced the reader) is retired in the Tauri
app; the sizes of the Swift reference below it are kept as background.

```
+-[nav][menu] project > spec v  [ Search or run a command  Ctrl+K ]  2 need you · 1 running  [panel] [_][#][X]-+ 40
| Home                    | requirements.md  design.md  tasks.md  Documents v   [C A E] [Read|Source] [-100%+] [...] | 36
| Projects      [v][Q][..][+]|                                                           | Discussions   [...] [pin]|
| > project             ...|  Document (overview track at its right edge)             | New discussion...        |
|   spec title        (.) |                                                           | Needs you / Open          |
|   spec title             |                                                           | rows or one thread        |
| [branch] footer          |                                                           |                           |
+--------------------------+-----------------------------------------------------------+---------------------------+
```

- **Title bar** (`src/app/TitleBar.tsx`, SPEC-015 REQ-088), 40 tall, one row that never wraps. The
  content part holds, from the start, the navigator toggle (only while the navigator is hidden), the
  breadcrumb `project › specification` whose specification opens the switcher
  (`SpecificationSwitcher.tsx`, Ctrl+P), the search field that opens the command palette, sharing, the
  agent status ("N need you · N running") and the Discussions toggle (Ctrl+Shift+D). Narrow bars
  shorten the search field to 120 px, then the agent status to its count, then the specification
  name, by flex shrink weights in CSS. There is no app menu (SPEC-035 N4): Settings, Add project,
  Git branches and Quit are on their shortcuts and in the palette.
- **Document bar** (`src/app/DocumentBar.tsx`), 36 tall, under the title bar while a specification
  is open: the document tabs and the Documents pop-up (`FileStrip.tsx`, improvement 66), then the
  comment control (pointer mode C, A, E) and the View menu (`…`: Read and Source, zoom with its
  value on Actual size, Find, Open in editor, Reveal). Narrow columns shorten the tab labels.
- A tool appears only when it works: the earlier rule that unbuilt tools stay as disabled
  placeholders "so the layout is final" is dropped (improvement 66).
- **Window chrome per OS** (`src/app/windowChrome.ts` mirrors `app_windows.rs`): Windows has no
  system title bar; the toolbar drags the window (`data-tauri-drag-region="deep"`, double click
  maximizes) and ends with the caption buttons (`WindowControls.tsx`: 46 px wide, full bar height,
  Segoe Fluent Icons glyphs, red close hover). macOS uses a transparent title bar with the native
  traffic lights, and the toolbar leaves 76 px for them (not verified yet). Linux keeps the desktop
  environment's title bar above the toolbar.
- **Regions and width priority** (`src/app/windowLayout.ts`, `useWorkspaceLayout.ts`, `RegionDivider.tsx`):
  each side region sits beside the document (it takes layout width) or over it (it floats on demand),
  decided by the window width (SPEC-035 N7: no pin buttons), and is open or closed. In Design mode,
  Discussions always floats. Its header's move button can be dragged or activated to change edges
  without resizing the preview. The navigator is 200 to 360 px (248 by default); the panel 300 to 1600 px
  (360). The document keeps at least 560 px: while pinned regions would leave it less, the panel
  narrows to its minimum, then the navigator to its minimum, then the navigator floats, then the
  panel floats; widening reverses the order. This is derived from the window width and the saved
  choices every time, never saved. Open state and widths are the core's presentation preferences
  (the core still stores the earlier pin fields; the interface ignores them). The core clamps wider saved widths to the current maxima on load, while rejecting
  widths below the minima. Dividers write a CSS custom property while dragging and commit on release (no React
  state per pointer move); a double-click restores the default width. Panel and navigator moves
  animate the content with a transform (FLIP, 200 ms, `panelMotion.ts`) and are instant under
  reduced motion.
- **Window minimum** 900 x 600, as in the native app (`PeerSpecApp.swift`).
- **Navigator** (`ProjectSidebar.tsx`, Ctrl+B): a header whose Projects heading opens the projects
  menu, with collapse or expand all projects, then search and Add project, then the Home row and
  the projects. A project row is its name with
  a hover caret and a `…` menu; a specification row is one line with at most one state mark
  (amber dot, blue dot or spinner) and shows no document rows. Floating, it opens over the content
  from the shortcut, the toggle or a 300 ms hover at its window edge, and closes on Escape,
  outside click or focus leaving. Footer: the repository control, the Theme menu and (Windows and
  Linux) the Settings gear at the end.
- **Document**: takes the remaining space (at least 560 px); the overview track (14 px) at its right
  edge replaces its scroll bar. Anchored discussions are avatar pins in the text; review changes are
  inline with a review bar.
- **Discussions panel** (`features/discussions/DiscussionsPanel.tsx`): a list (New discussion… with the
  one Filter menu for status, place and order, Needs you / Open / Archived) with a drill-in thread,
  back navigation with Escape, Expand and, while it floats, Close; its `…` menu holds the agent mode, Archive all and Edit
  history. Settings is a full page that replaces the whole window (title bar included), not a region.
- **Swift reference.** The native app's window, for comparison: a sidebar of min 250, ideal 310, max
  440 _(Swift: `navigationSplitViewColumnWidth`)_, the reader (min 360) with its per-file discussion
  rail, an optional outline/inspector of min 340, ideal 420, max 600 on the right, a title-bar toolbar
  with the app title, a breadcrumb of repository, specification and document, and at the end
  discussions toggle, notification bell, activity button, open in editor, the presentation segmented
  control, magnification and outline toggle (icon buttons 32x22, the active toggle tinted with the
  accent). Sidebar rows: projects 28 tall, specifications 36 with the relative path in 11 px
  secondary; 16 px indentation per level; a rotating disclosure chevron.
- **Agent activity panel** (own window, min 640x420): a header (title "Activity" in headline, status
  lines in caption secondary, controls at the end: pop-up menus, a play/pause icon button, a 32x22
  settings button), a blocker strip (caption with warning icon, small buttons), a 1 px divider,
  then a horizontal split: **request list** (min 240, ideal 290, max 320; "Requests" subheadline
  semibold, queue arrows, count in caption secondary, 14/10 padding, a 1 px divider, then an inset
  list) and **detail pane** (min 300, padding 16, title3 semibold state, caption secondary
  metadata, "Submitted instruction" subheadline semibold, buttons). Request rows: caption
  semibold secondary state (with "Queue position N" at the end), body title up to two lines,
  caption secondary footer; vertical padding 7.
- **Discussions column** (Swift, shot): "Discussions" headline, New and Resolve all bordered buttons, a
  Global/Inline segmented control, "Show" caption with a pop-up, then a list whose selected row is
  tinted. A composer at the bottom: rounded 8 field, "Refine" small button, "Comment" pop-up button
  and a round send button.
- **Banners**: the failure banner stacks above the split view, 12 padding, window background, the
  notice scrolls beyond 150 height, a borderless xmark dismisses.

## Metrics

| Token                        | Value                                                             | Source     |
| ---------------------------- | ----------------------------------------------------------------- | ---------- |
| `--size-toolbar-height`      | 40, the unified title bar                                         | shot       |
| `--size-toolbar-item`        | 28 hit area, 16 glyph; 24 small (sidebar header)                  | shot       |
| `--size-caption-button`      | 46 (Windows caption buttons)                                      | Windows 11 |
| `--size-traffic-lights`      | 76 (room for the macOS window buttons)                            | shot       |
| `--size-request-list-*`      | 240 minimum / 290 default                                         | Swift      |
| `--size-control-height`      | 24 regular and small (prototype `.btn`), 16 mini                  | prototype  |
| `--size-combo-height`        | 28, pop-up buttons in Settings and dialogs (prototype `.combo`)   | prototype  |
| `--size-row-height`          | 28 single line, 36 with a path line (`-two-line`)                 | shot       |
| `--size-popover-width`       | 280, padding 12, callout text                                     | Swift      |
| `--space-*`                  | 2, 4, 6, 8, 10, 12, 14, 16, 24, 32                                | Swift      |
| `--radius-small`             | 4 (controls: chevron pill, notice dismiss, small buttons)         | proposal   |
| `--radius-medium`            | 6 (rows: buttons, selection, notices)                             | proposal   |
| `--radius-field`             | 7 (text fields, search field, segmented track, stepper)           | prototype  |
| `--radius-large`             | 8 (cards, change blocks, previews)                                | proposal   |
| `--radius-popover`           | 10 (menus, popovers, the review pill, floating panels)            | prototype  |
| `--radius-sheet`             | 12 (dialogs, rails, overlays)                                     | proposal   |
| `--radius-hair`              | 2 (bars, marks, the top of a tab)                                 | SPEC-015   |
| `--radius-none/-round/-pill` | 0, 50 percent, 999 (shapes, not sizes)                            | SPEC-015   |
| `--z-*`                      | see Layers                                                        | SPEC-015   |
| Separators                   | 1 px; split dividers `--color-divider`, lists `--color-separator` | shot       |

Common paddings: sheet 16 to 18, panel header 16, list row 10 horizontal, notice 10, banner 12.

## Type scale

SwiftUI text styles at macOS point sizes; 1 pt = 1 CSS px at the default root size. Sizes are in
`rem` (`--font-size-*`), so text scaling follows the root size.

| Style (SwiftUI)                      | px       | Weight                               | Token                                | Use                                                                          |
| ------------------------------------ | -------- | ------------------------------------ | ------------------------------------ | ---------------------------------------------------------------------------- |
| title (`.title`)                     | 22       | regular                              | `--font-size-title1`                 | Empty states, reader headings                                                |
| title2                               | 17       | regular                              | `--font-size-title2`                 |                                                                              |
| title3 (`.title3.weight(.semibold)`) | 15       | semibold                             | `--font-size-title3`                 | Detail pane title ("Queued")                                                 |
| headline                             | 13       | semibold                             | `--font-size-body` + semibold        | App title, panel titles, sheet titles                                        |
| body                                 | 13       | regular                              | `--font-size-body`                   | Rows, controls, form labels                                                  |
| callout                              | 12       | regular                              | `--font-size-callout`                | Notices, popovers, sidebar header                                            |
| subheadline                          | 12       | regular, semibold for section titles | `--font-size-subheadline`            | Breadcrumb, "Requests", "Submitted instruction"                              |
| caption / caption2 / mini controls   | 12       | regular, semibold for row status     | `--font-size-caption`, `-mini`       | Row footers, status lines, counts, mini controls                             |
| reading prose                        | 15 / 1.6 | regular                              | Renderer host presentation variables | Document and thread messages; core reading preferences, default document measure 70ch, discussions fluid |
| monospaced body                      | 13       | regular                              | `--font-family-mono`                 | Source, selected text                                                        |

UI text is never below 12 px (REQ-097.2). Line height 1.3 for UI text, 1.45 for popover prose.
Font stack: `-apple-system` on macOS, `"Segoe UI Variable Text"`, `"Segoe UI"` on Windows,
`system-ui` (then Cantarell, Noto Sans) on Linux (`src/theme/platform.css`).

## Colors

Defined once per token with `light-dark()`; the system preference applies unless the root has
`data-theme="light"` or `"dark"` (set by `useAppearance`).

**Margin tokens (SPEC-015 T1, proposal section 5.1).** The roles below are the source of the values;
the `--color-*` names in the next table are kept for the existing components and alias them. New
code should prefer the role names: `--surface-paper`, `-chrome`, `-raised`, `-hover`, `-selected`,
`--line`, `--text`, `--text-2`, `--text-3`, `--accent` (and `--accent-on` for text on an accent
fill), `--attention`, `--diff-add-text`, `--anchor`, `--anchor-quiet`. Diff fills and the anchor
underline are owned by the renderer stylesheet.
Document paper is the brightest (light) or deepest (dark) area, chrome one step off it, 1 px lines
between, shadows only on things that float. No component names a color, radius, shadow or z-index
literal; the one exception is the Windows caption glyph size (an icon font, not text).

Contrast of the text roles (WCAG ratio, `desktop/design` check: composite fills over chrome/paper):

| Role (light / dark)              | on paper         | on chrome   | on raised   | over hover fill | over selected fill         |
| -------------------------------- | ---------------- | ----------- | ----------- | --------------- | -------------------------- |
| `--text`                         | 16.7 / 13.9      | 15.4 / 12.8 | 16.7 / 11.3 | 14.0 / 10.7     | 12.2 / 9.7                 |
| `--text-2`                       | 6.8 / 7.6        | 6.3 / 7.0   | 6.8 / 6.1   | 5.7 / 5.8       | 5.0 / 5.3                  |
| `--text-3`                       | 5.4 / 6.2        | 5.0 / 5.7   | 5.4 / 5.0   | 4.6 / 4.8       | 4.0 / 4.3 (use `--text-2`) |
| `--accent`                       | 5.6 / 6.0        | 5.2 / 5.6   | 5.6 / 4.9   | 4.7 / 4.7       | 4.1 / 4.2                  |
| `--attention`                    | 5.2 / 8.4        | 4.8 / 7.8   | 5.2 / 6.8   | 4.3 / 6.5       | 3.8 / 5.9                  |
| `--accent-on` on `--accent` fill | 5.6 / 6.4        |             |             |                 |                            |
| diff text on its fill            | 6.2, 5.8 (light) |             |             |                 |                            |

Values changed from the proposal because they fell below 4.5:1: `--text-3` `#6c717b` to `#656a74`
(light, hover fills) and `#8e939c` to `#979ca5` (dark, raised); `--accent-on` is white on the light
accent and near-black (`#08162b`) on the dark one, since white on `#4a9bff` is 2.7:1. Known limits:
`--text-3`, `--accent` and `--attention` text stay at or above 4.5:1 on paper, chrome and raised,
but not over the selected-row fill (and `--attention` not over the light hover fill); put meta text
in a selected row in `--text-2`, and do not set amber text on a hovered row. `--color-warning`
(notices) keeps its own darker amber because it sits on a tinted notice fill.

| Token                                    | Light                          | Dark                           | Source / macOS role                                    |
| ---------------------------------------- | ------------------------------ | ------------------------------ | ------------------------------------------------------ |
| `--color-window`, `-sidebar`, `-toolbar` | `#f5f6f8`                      | `#222327`                      | alias of `--surface-chrome`                            |
| `--color-content`, `-list`               | `#ffffff`                      | `#1b1c1f`                      | alias of `--surface-paper`                             |
| `--color-field`                          | `#ffffff`                      | `rgba(255,255,255,.06)`        | system: text field fill                                |
| `--color-popover`, `-menu`               | `#ffffff`                      | `#2b2d32`                      | alias of `--surface-raised`                            |
| `--color-separator`, `-divider`          | `#e2e4e9`                      | `#33353b`                      | alias of `--line`                                      |
| `--color-text`                           | `#1c1e22`                      | `#e7e8eb`                      | alias of `--text`                                      |
| `--color-text-secondary`                 | `#565b64`                      | `#a9adb5`                      | alias of `--text-2` (6:1 and more)                     |
| `--color-text-tertiary`                  | `#656a74`                      | `#979ca5`                      | alias of `--text-3` (4.5:1 and more)                   |
| `--color-accent`, `-link`, `-focus-ring` | `#0b62d6`                      | `#4a9bff`                      | alias of `--accent`; text on it `--accent-on`          |
| `--color-selection-inactive`             | `rgba(20,30,50,.12)`           | `rgba(255,255,255,.09)`        | alias of `--surface-selected` (list not focused)       |
| `--color-selection-active`               | `rgba(20,30,50,.12)`           | `rgba(255,255,255,.09)`        | alias of `--surface-selected`: selection stays neutral |
| `--color-row-hover`                      | `rgba(20,30,50,.05)`           | `rgba(255,255,255,.06)`        | alias of `--surface-hover`                             |
| `--color-control`                        | `#ffffff`                      | `#2b2d32`                      | alias of `--surface-raised`: bordered button fill      |
| `--color-control-pressed`                | `#e4e4e4`                      | `.23` white                    | derived                                                |
| `--shadow-control`                       | `0 .5px 1.5px rgba(0,0,0,.25)` | `0 .5px 1.5px rgba(0,0,0,.35)` | shot: raised control edge                              |
| `--color-segment-track`                  | `rgba(0,0,0,.07)`              | `rgba(255,255,255,.08)`        | shot                                                   |
| `--color-segment-selected`               | `#ffffff`                      | `rgba(255,255,255,.18)`        | shot                                                   |
| `--color-error`                          | `#9e403d`                      | `#e0918c`                      | Swift: `InlineNotice` (0.62/.25/.24; .88/.57/.55)      |
| `--color-warning`                        | `#885e29`                      | `#d9b06e`                      | Swift: `InlineNotice` (.53/.37/.16; .85/.69/.43)       |
| `--color-information`                    | secondary text                 | secondary text                 | Swift: `Color.secondary`                               |
| `--color-notice-fill`                    | `rgba(0,0,0,.035)`             | `rgba(255,255,255,.035)`       | Swift: `primary.opacity(0.035)`                        |

Use ordinary text for first-time setup, empty lists and progress. Use red when an action failed or data is invalid. Explain what happened and give the next action when one is available.

Notice border: severity color at 24 percent (65 percent in increased contrast), 1 px.

## Elevation and layers

Only things that float cast a shadow: `--elevation-popover` (popovers, menus, tooltips; also
`--shadow-menu`), `--elevation-panel` (unpinned panels), and `--elevation-toast`.
`--shadow-control`, `--shadow-thumb` and `--shadow-inset` are
control edges. `--color-scrim` dims behind a dialog.

Layers are tokens too. Local steps order siblings inside one component: `--z-below` (-1),
`--z-raised` (1), `--z-lifted` (2), `--z-floating` (3). Named layers order what floats over the
window, low to high: `--z-sidebar-overlay` (10), `--z-panel-overlay` (20), `--z-popover` (30, menus and
popovers), `--z-dialog` (40), `--z-tooltip` (50), `--z-toast` (60). A native `<dialog>` uses the top
layer and needs no value.
Forced colors mode (Windows high contrast) maps focus, selection and borders to system keywords.

## Control styles

- **Bordered button** (prototype `.btn`, SPEC-015 design alignment 2): 24 tall, radius 6, weight
  500, the raised fill with a 1 px `--line` border and no shadow; hover turns the border to tertiary
  text. Disabled uses tertiary text. **Prominent**: accent fill and border, white text. **Borderless** (prototype `.btn.quiet`,
  `.ib`): transparent with no border at rest, the soft `--surface-hover` fill on hover and
  `--surface-selected` while pressed; an icon-only one draws its glyph in secondary text, darker on
  hover, and a toggle that is on takes the accent on `--color-accent-soft`. The border is for text
  buttons only (and form controls): icon buttons are borderless by default and cannot be bordered
  (SPEC-015 design alignment 3). **Toolbar**: borderless, 28 px square hit area (24 small) around a
  16 px glyph in secondary text that darkens on hover; a toggle that is on (`aria-pressed`) takes
  the accent glyph on the `--color-accent-soft` fill, also while hovered, except the title bar's
  navigator and Discussions toggles, whose glyph is drawn filled in the primary text color with no
  fill behind it (SPEC-015 design alignment 3, `TitleBar.css`). **Icon button**: square, borderless (or toolbar, or prominent for Send), needs an accessible label, which is also the tooltip; an
  optional `shortcut` is added to the tooltip in the platform's spelling (`Ctrl+Shift+O`, `⇧⌘O`).
  The tooltip (`Tooltip.tsx`, `useTooltip`) replaces the native `title`: it appears after the pointer
  rests for 500 ms and at once on keyboard focus (`:focus-visible`, so a click shows nothing); it
  goes on Escape (consumed, so a dialog around it stays), blur, press and pointer leave; touch
  hover never opens it; the bubble is a portaled `role="tooltip"` at `--z-tooltip`, linked with
  `aria-describedby` while shown, fading in over 120 ms (kept under reduced motion). Other
  elements use `<Tooltip label>` with a render prop. The native `title` stays on text rows and
  tabs that show a path or longer description.
  **Destructive**: the bordered button with `--color-destructive` text and border (system red,
  4.5:1 on the control in both appearances; `ButtonText` in forced colors), semibold, for the
  confirmation of an action that cannot be undone. It is never the default focus: Cancel is.
- **Pop-up button** (prototype `.combo`): a native `<select>` drawn as a 28 px raised field
  (`--size-combo-height`), radius 6, 1 px `--line` border, text start-aligned and a quiet chevron at
  the end. The menu stays the native select menu, so keyboard and screen readers behave as the
  platform's. Settings and the dialogs (Share, activity options, agent mode, new specification,
  worktree checkout, full review) share it.
- **Segmented control**: 24 tall in total, small too (prototype `.mode`), track radius 7 with 2 padding, segments radius
  5 with 10 horizontal padding in 12 px text; the selected segment is raised (white in light,
  translucent white in dark).
- **Switch** (`Switch`): a 36 x 20 track with a 16 round thumb, accent track when on; a button
  with the switch role (Space and Return toggle it, one tab stop), controlled, so a failed save
  shows the stored state again. Forced colors: `ButtonText` outline and thumb, `Highlight` track
  when on.
- **Menu button** (`MenuButton`, prototype `.mmenu`): an icon button that opens a menu: 260 to
  360 px wide, radius 10 (`--radius-popover`), 6 px vertical padding, about 30 px entries with 6/12
  padding, a neutral hover fill, the check mark at the end in the accent, separators and
  right-aligned shortcuts. Entry kinds: a **header** (11.5 px, 600, tertiary; not focusable), an
  entry with a **second line** (`description`, its accessible description), a **destructive** entry
  in red, an optional decorative leading icon (the approval menu repeats its closed lock, checked shield and open lock), a trailing glyph (a switch drawn as a span for on/off rows, with `menuitemcheckbox`
  semantics on its action), and an inline **control**
  (for example reasoning segments) that Up and Down reach as one stop while Left and Right stay
  inside it. A filter field can carry its own placeholder and the opening shortcut as a key cap. An entry with a
  submenu (the sort orders of the Projects menu, as the inline pickers of the native menu) has a
  trailing chevron and opens beside the entry, flipping at the window edge: after the pointer rests
  on it for 250 ms, on a click, and with Right arrow or Return; Left arrow or Escape closes it back
  to its entry. ArrowDown opens the trigger. A control-only menu focuses its tab stop; an
  all-disabled menu focuses the panel so Escape stays local. Keyboard follows the menu button pattern.
- **Clipped single-line text** (ellipsis labels in rows, menus, captions, footers and dialogs):
  `overflow: hidden` clips at the padding box, and a tight line box is shorter than the font's
  ascent plus descent, so descenders (g, p, y) were cut off in Segoe UI. Every such rule adds
  `padding-block: var(--clip-bleed)` and takes it back with `margin-block: calc(-1 * var(--clip-bleed))`
  (`--clip-bleed` is 0.2em), which leaves row heights and density unchanged.
- **Search field** (sidebar): a 22 tall rounded field with the magnifier inside and a filled clear
  button; Escape clears and closes.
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
- **Toolbar**: 40 tall, toolbar color, 1 px divider below; groups spaced 8, controls spaced 12.
- **Focus ring**: solid accent outline, 3 px on macOS and 2 px on Windows and Linux, offset 1 px,
  shown for keyboard focus only (`:focus-visible`). The macOS ring is translucent in AppKit; the
  solid ring keeps a 3:1 contrast against both appearances.
- **Sentence case** for all labels, menus, buttons and headings ("Last update time", "Open in
  browser"); a trailing ellipsis (U+2026) where an action opens further input.

## Motion

Proposal section 5.2: `--dur-fast` 120 ms (hover, tooltips, popover exit), `--dur-panel` 200 ms
(panel pin and unpin, show and hide, drill-in), `--dur-slow` 250 ms (expand thread, Settings page);
the proposal's `--dur-instant` (press) and `--dur-glide` (layout glide) are not defined because no
control animates them; easings `--ease-enter` and `--ease-move` `cubic-bezier(0.2, 0, 0, 1)`.
`--motion-duration-short` and `--motion-easing-standard` alias `--dur-fast` and `--ease-move`. Under
`prefers-reduced-motion: reduce` every `--dur-*` becomes 0 ms, except opacity cross-fades, which use
`--dur-fade` (120 ms).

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

- **Text colors** follow the Margin roles (see Colors): secondary and tertiary both reach 4.5:1 on
  paper, chrome and raised in both appearances (WCAG 2.2 AA), instead of the system label values.
  Disabled text (`--color-text-disabled`) stays low-contrast, as disabled controls are exempt.
- **Caption size** is 12 px (REQ-097.2) instead of SwiftUI's 10 pt: no UI text is below 12 px.
  Mini controls (16 px tall) use 12 px text too.
- **Control height** is 22 px as on macOS; WCAG 2.2 AA asks for 24 px targets. Accepted for parity;
  revisit with the touch and high-DPI work.
- **Accent fill with white text** (prominent buttons, the chevron pill) is 4:1 on `#007aff`, as in
  macOS; the label is bold-weight body text in practice. Revisit if the audit asks for 4.5:1.
- **Focus ring** is solid, not the translucent AppKit ring, for contrast (see above).
- **Window-inactive states** (dimmed controls, gray selection when the window is in the background)
  are not reproduced; the gray "unfocused list" selection is.
- **Icons** are Phosphor glyphs, because SF Symbols are not redistributable to other platforms
  (see Icons).
- **Reader canvas** uses the content token (`#ffffff` / `#1e1e1e`) in the shared renderer as well
  as the source view and find bar. The app's chosen color scheme selects it; semantic text and
  highlight colors remain system keywords.
- **Body text** in the reader is 15 px at line height 1.6 (the prose default, `renderer/hosts/tauri.html`)
  in the platform UI font stack that the theme names (`--font-family-ui`), sent to the frame with the
  appearance; code uses `--font-family-mono`. Reading settings that change the size come later. The frame follows the appearance the app chose (light, dark or system), not
  the system's.

## Icons

Screens name icons by meaning (`<Icon name="discussions" />`, `src/components/icons/Icon.tsx`),
never by glyph. The one map there says which glyph stands for which meaning and which SF Symbol it
replaces, so the set can be swapped in one file. Sizes: 16 in the toolbar, 15 in the sidebar
header, 14 in rows and the breadcrumb, 12 or less in small controls.

**Bold weight (SPEC-015 design alignment 2).** The prototype draws 1.6 px strokes at 16 px. The
bold geometry is not vendored and vendoring more glyphs was not approved, so `Icon` draws the
regular outlines with an 8-unit round-joined `currentColor` stroke on the 256 grid, which
approaches the bold weight. `panel` (the Discussions toggle) and `back` are mirrored glyphs
(`data-mirrored`, `transform: scaleX(-1)`) of the sidebar and caret.

**Choice: Phosphor (regular, and fill where SF uses a `.fill` symbol), vendored.** Phosphor
(`@phosphor-icons/react` 2.1.10) and Lucide (`lucide-react` 1.52.0, stroke 1.5, and 1.25 at 16)
were rendered side by side for 31 toolbar and sidebar meanings at 13, 14 and 16 px in Chromium
(the Vite development page; the real app's CEF window did not paint at the time, see Verification
status). Phosphor is closer to SF Symbols:

- its outlines are filled shapes on a 256 grid, which at 13 to 16 px give the light, even, about
  1 px strokes of SF's regular weight; Lucide's strokes look heavier;
- it has a filled weight for the states SF draws filled (pin, notices, the clear button);
- its metaphors match more often: two speech bubbles for discussions (`Chats`), a single clockwise
  arrow for refresh, a dashed file for unavailable, carets like SF chevrons, magnifiers with plus
  and minus for zoom.

Lucide was better only for the ellipsis dots and the upright pin. Phosphor's npm package has had
no release since 2025-05, so instead of a dependency the geometry of the 54 glyphs in use (Copy and ArrowSquareOut, for the attachment preview, in the regular weight only) is copied
unmodified into `src/components/icons/phosphor.ts`, with the MIT licence beside it
(`PHOSPHOR-LICENSE.txt`), and recorded in `supply-chain/approvals.toml`. Small glyphs the vendored set lacks are drawn as stroked centre lines on a 16-unit grid at the
stroked Phosphor weight (1.5 px at 16 px) in `Icon.tsx`: the paperclip, design controls (with the design bar's Export, `square.and.arrow.up`), plain
answer-only question mark, checked approval shield and open approval lock. Ask keeps the closed
Phosphor lock. The answer-only question mark is 14 px inside Send; the ordinary arrow stays 12 px.
The composer uses the Phosphor Microphone glyph for on-device dictation.
To add another vendored glyph, copy its `regular` and `fill` paths from the package's
`dist/defs/<Name>.es.js`.

## Improvements over the Swift app

Each is a deliberate departure, with its reason:

1. **Row actions on hover, focus and selection** (projects.md §15.1). An always-visible `…` on
   every row adds noise at 310 px. The menu stays reachable by keyboard (context-menu key,
   Shift+F10), stays visible without hover (touch and pen) and while it is open.
2. _(Superseded by 65: the breadcrumb is gone.)_ **Clickable breadcrumb** (app-shell.md §9.13).
   Each segment selected its project, specification or shown document; in Swift the title is
   display only. The path was the tooltip (the document's inventory-relative path, without
   constructing an operating-system path); it is now the file tab's tooltip.
3. **Toolbar groups that drop by width** (app-shell.md §9.1). Whole groups leave in a fixed order
   as the content column narrows, instead of the system overflow hiding arbitrary items (the
   document switcher truncates its file name, improvement 66).
4. **Shortcuts in tooltips and menus** (app-shell.md §9.12, §9.10). Tooltips and menu entries show
   the shortcut in the platform's spelling, and the empty sidebar shows the Add project shortcut.
5. **Search result count** (projects.md §15.7). While searching, the field says how many
   specifications match, announced politely to screen readers.
6. **Project path as the project row tooltip** (projects.md §15.2). In Swift the path is only in
   the Git footer tooltip.
7. **Sentence case throughout** (app-shell.md §9.2), including the sidebar ("Add project…", "No
   projects").
8. **Windows caption buttons that follow Windows 11** (D36). The unified toolbar is kept on
   Windows, with the system's caption glyphs, sizes and red close hover at the right, instead of a
   system title bar above a second toolbar.
9. **Settings as an in-window panel** (T2.11, user feedback 2026-10-05; pages and size
   2026-10-06, `design/settings-proposal.md`). The native Settings window becomes a modal panel
   with a left navigation of seven pages in groups (General | Agent, Agent edits, Agent safety,
   Prompts | Storage and diagnostics, About), opened with Ctrl+, (Cmd+, from the macOS app menu)
   and, on Windows and Linux, from the app menu, the palette and the gear at the end of the
   navigator footer (after the branch and the Theme menu; SPEC-015 design alignment 3). The panel is 720 x 560 (the native window is 720 x 480) and never taller than
   the window minus 48 (the window minimum is 900 x 600, as in the native app): the page content scrolls inside
   the panel, the header and a draft footer stay. Pages that are not built yet say so in one
   sentence and have no controls. Choice controls save when changed, with a row status (spinner,
   "Saved" for 2 s, or the stored value back with the failure and Retry); text drafts use a footer
   with Revert and Save, a dot on the page in the navigation, and Save / Discard / Cancel when
   closing with unsaved text. The toolbar has no View options menu: Appearance lives in Settings. The navigation is 208 wide (175 in the native window) so that "Storage and diagnostics" stays on one line at the default font size, and the empty reasoning pop-up of a model row reads "Choose…" instead of "Choose reasoning" (the pop-up is 96 wide).
   _(Superseded by 85: Settings is a full page with five sections, General, Agent (with Edits and
   Safety), Prompts, Storage and diagnostics, and About; the panel size and page list here are
   historical.)_
10. **Narrower dialogs** (projects.md §8, user feedback 2026-10-05). The Swift sheet widths (440 and
    520 pt) read as too wide on Windows at 125–150 % scaling, where a two-field form stretches
    across half the window. Small form dialogs are 360 px, Add project is 400 px; list dialogs
    such as the archive keep their room.
11. **Find shows "n of m" and highlights every match** (reader.md §4, §17 item 1). The native bar
    says only "No matches". Matches use the colours of the native discussion find (`#ffd65a`, the
    selected one `#ff9632`). Both views (rendered and source) do the same. Previous and next are
    the same chevron turned over, so no new glyph is vendored.
12. **Line numbers in the source view** (reader.md §11 says the native view has none). Requested
    for T2.9; the source view is read-only CodeMirror 6 with markdown highlighting, in the
    interface's own tokens.
13. **Reading position kept through zoom** (reader.md §5). Changing the magnification keeps the
    same fraction of the document at the top, instead of the same pixel offset.
14. **Unavailable images say so** (reader.md §8). An image the asset protocol refuses, or the core
    left without a reference, is a bordered "Image unavailable: <alternative text>" block, not the
    engine's broken-image glyph.
15. **Images and zoom** (reader.md §8). An image document is shown by the content frame, scaled to
    fit the reader's width and magnified with the rest of the reader; the native viewer shows the
    actual size in a two-axis scroll view.
16. **Diagram zoom controls follow the visible part** (reader.md §3). The three controls sit at
    the top-right of the part of the diagram that is on screen, so they stay reachable while a
    tall diagram scrolls; they are not scaled by the document zoom.
17. **Ctrl+F finds in the shown document** and Ctrl+= (also Ctrl++), Ctrl+- and Ctrl+0 zoom, from
    the keyboard, the View menu and the toolbar alike (one command table, `appCommands.ts`). The
    same table carries the native shortcuts: Ctrl+N adds a specification, Ctrl+Shift+R renames and
    Ctrl+Shift+Delete closes the selected project, Ctrl+G and Ctrl+Shift+G step through find
    matches, Ctrl+1 and Ctrl+2 switch between Read and Source. While the project tree has focus,
    Ctrl+F searches the projects, as in the native app.
18. **Archive all counts first** (conversations-review.md §19.11). A dialog says how many open discussions
    of the scope will be archived, including unloaded pages, before it archives them; the native
    button resolves at once.
19. **An unattached passage is a visible warning** (conversations-review.md §3). The warning, the core's
    reason and Reattach are above the transcript; the native app keeps them in a collapsed
    disclosure.
20. **Message actions sit in the discussion header** (conversations-review.md §5, §19.1). The
    transcript is one content surface, so Edit comment (the last, still editable comment) and Copy
    complete discussion are header actions, not a menu on each message card.
21. **Mode placeholders in the composer** (conversations-review.md §19.2). The empty input says what the next
    message will do ("Add a comment", "Ask Codex about this", "Describe the change you want"); the native
    input has none.
22. **Skill suggestions open on the first `$`, not when the composer opens** (conversations-review.md §7,
    REQ-057.5). Discovering the catalog starts the provider's metadata discovery, so it waits for an
    explicit act; the native app does it quietly when a composer appears. Rows also highlight under the
    pointer (§19.7).
23. **Skill names are tinted, not accent-colored** (conversations-review.md §7). The input is one native text
    area; a layer behind it tints each `$name` (accent at 18 percent with a hairline), which keeps selection,
    spelling, IME and accessibility the browser's.
24. **Unposted discussions show their text in the list** with a Saving state, so a draft is recognizable
    (conversations-review.md §2).
25. **A separator above the composer** and, in the pane and window, the empty note above it for an
    unposted discussion; the native composer floats on the pane's background.
26. _(Superseded by 67: the Discussions view replaces the reader, so the sidebar never gives way.)_
27. **Delayed "Loading…" status** (`LoadingStatus`) for the startup gate, the first reading of a
    document and a detached discussion window: nothing for 400 ms, so quick loads do not flash a
    message, then a polite status line. The native app shows a spinner or nothing.
28. **Focus is kept through work and closing.** A control that is disabled while work runs (dialog
    fields and buttons, Resolve) gets focus back when the work ends (`useFocusAfterBusy`); closing
    a find bar or the rename field returns focus to what opened it (`useReturnFocusOnClose`) and
    Escape in a thread of the Discussions view returns focus to its list (67). The composer's text stays focusable
    (read-only) while a message is sent, as the native text view does, and takes focus again
    afterwards. Row `…` actions stay visible while focus is in the row.
29. **Accent as text uses `--color-link`** (4.5:1: `#0062cc` light, `#5aaaff` dark; `LinkText` in
    forced colors) where `--color-accent` (about 3.5:1 on the sidebar) would carry text, as on the
    sidebar's "Show more" link.
30. **Transient "Copied"** beside Copy complete discussion, and Archive and Unarchive disabled while
    the core saves; the native buttons show neither.
31. **A run's last state stays as one quiet line** (agent.md §5, T3.3). The native composer shows
    the run line only while the turn is active. The desktop composer keeps one caption line for the
    discussion's newest run after it ended (state, model and effort, **Run details**), so the
    enforcement matrix and weakest label of a finished turn (REQ-053.8, SCN-185) stay reachable on
    a computer where a turn can end before anyone opens its details.
32. **The weakest label sits in the run line, and Run details shows the whole matrix** with each
    row's label, whether the probe checked it, the integrations, what each label means and the
    documented residual risk. The native app has no such view yet.
33. **Send stays beside Stop while a turn runs and a steering message is typed**; the native Send is
    replaced by Stop and only Enter steers. The settled steering lines have **Dismiss**.
34. **Continue conversation names its target.** The tooltip says "your latest comment" because the
    desktop has no comment picker (the native default selection is the newest comment of a person).
35. **Secret answers are masked.** A question the provider marks secret gets a password field; the
    native form shows a plain field.
36. **The provisional answer follows its end** while it streams, until the reader scrolls up; it is
    a keyboard-reachable region and is not announced word by word (the state line is, politely).
37. **Pause, Resume and Options are text buttons** in the Activity header (the native ones are icon-only
    `pause.fill`, `play.fill` and `slider.horizontal.3`, which the vendored glyph set does not have); the
    tooltips keep the native wording.
38. **The Agent mode pop-up is in the Activity header**, the same component as Settings → Agent edits
    (`AgentModePicker`), so the mode can be changed where its queue is shown; the native Activity only
    names the mode. The pending caption and the failure notices are shared too.
39. _(Superseded by 60: the desktop app no longer reorders the queue or offers Run now.)_
    **A waiting request moves by keyboard and with a visible drop line.** Alt+Up and Alt+Down in the
    request list move the selected request (the native app only has the arrows and drag), the arrows
    carry their shortcut in the tooltip, the new place is announced politely, and a drag shows an
    insertion line. Whether a move keeps every prerequisite first stays the core's flag on each request.
40. **Activity puts focus where the work is.** The list takes focus when the popover opens; Revise and
    resubmit selects the revised request and keeps focus in the panel; Escape closes the panel and
    returns focus to the toolbar button, and the Run now warning (Cancel first, as the native alert)
    returns focus to the control that opened it.
41. **The receipt and the toolbar say a little more.** Above the composer a request that is not waiting
    shows its state (the native receipt only offers Show activity), a paused queue says "Paused", the
    toolbar button gets a warning dot while a request needs attention, a request's prerequisite is named
    by the start of its instruction (not the first eight characters of an identifier), and a worker
    whose provider cannot compact says so beside the disabled Compact entry.
42. **Activity settings is a panel inside the popover** (Cancel and Save, "Use app default"), not a second
    native popover, because a nested popover would need its own dismissal rules in a 720 px panel.
43. **Suggestions follow the transcript** (conversations-review.md §11.1, T4.1). The transcript is one
    content surface, so a discussion's suggestion cards sit in one scrolling region between the
    transcript and the composer (at most 45 % of the thread, 200 px in the inline card), in creation
    order, instead of between the messages they follow. The core's `starts_collapsed` still collapses
    a suggestion the discussion has moved on from.
44. **The review page is a modal panel** (§11.4, SPEC-035 D8) of 1080 x 720 at most, not a second
    window; it cannot close while a decision is in flight, as the native window. Its toolbar holds the
    whole-change actions and Close; the file list sits on the left and the diff (unified or side by side,
    unchanged lines folded) on the right. The Cmd-/Cmd+ zoom shortcuts are not there yet (the zoom buttons
    are). The Activity request detail opens the same panel (native **Full review**). The change card in the
    transcript is a header with the actions on the right and one row per file; it shows no lines.
45. **Accepting says why it is unavailable** (SCN-217, REQ-045.4). When the core refuses an acceptance
    as `unavailable` (a volume without persistent identity), the suggestion shows "Accepting is
    unavailable" with the core's reason, Accept all and every block Accept turn disabled with that
    reason as their tooltip, and Reject stays available. Refresh asks the core again. The native app
    only shows "Decision not confirmed".
46. **Expand and Collapse glyphs** are Phosphor ArrowsOutSimple and ArrowsInSimple, the nearest to the
    native `arrow.up.left.and.arrow.down.right` and `arrow.down.right.and.up.left` of the Discussions
    panel's expand control. They replaced ArrowSquareOut, which says "open elsewhere" and is no
    longer vendored.
47. **A recovery confirmation shows what the core found** (T4.2, `RecoveryBlockerViews.swift`). The
    native confirmation only explains the action; the desktop panel also shows the blocker's
    diagnostic under "What Peer Spec found" (which files were installed, moved aside or not
    installed), so the person confirms against the core's own observation, not a summary.
48. **Every action that changes or releases files starts on Cancel.** Revert, Discard and also Abandon
    (keep files), which cannot be undone and can leave a specification mixing old and new content,
    never make the action the default button; Complete does. The confirmation stays open, and
    cannot be dismissed, until the core answered (native: the dialog closes and the notice shows a
    spinner); the blocker then shows the core's refusal or disappears when the core no longer
    reports it.
49. **Wording that holds for the Windows move-aside steps** (REQ-048.8, SCN-221). A partly applied
    change says "An accepted change was interrupted part way" (native: "Some files ... were
    installed", untrue when an original was only moved aside), and Complete, Revert and Abandon
    say what happens to an original moved into the private staging folder (installed over, moved
    back, or left there with the file missing from the specification).
50. **Blockers are placed by the core's scope, and their badges are spoken.** A specification's
    blockers sit in a bar above its document or under its summary, a project's under its summary
    and in Add specification, a discussion's at the top of its composer; the caution symbol on a
    project or specification row adds "Needs recovery" to the row's accessible name (the name
    replaces the row's content). A failure to read the blockers shows in the reader (native: an
    alert).
51. **Git commands show Git's progress and their own Cancel** (T4.3, `RepositoryControls.swift`). Fetch
    and branch switch show the phase and percentage Git reports (`Receiving objects 45%`, a bar that is
    determinate while Git knows the total) from the core's `OperationProgressed` notices, read through
    the window's cache and its one change feed (the store skeleton re-reads snapshots; a progress
    sample carries its own payload, so the hook observes the cache's notices directly, before the
    command starts, and nothing polls). The native sheets show an indeterminate spinner until T1.27.
    Cancel and Escape stop the command; Done is disabled while it runs. A stopped Git command is
    shown as the core's `git_interrupted` message as it is (it names leftover `index.lock` and ref
    locks), not as a quiet cancellation.
52. **One Git popover, no Git dialog** (2026-11-03, SPEC-035 T9; replaces the 520 px Git dialog and the
    small footer popover that opened it). The footer's popover (360 px, above the footer button) is the only
    surface for branches: the current branch with its remote, ahead/behind and fetch time, Fetch, one
    search field over every local and remote branch and worktree, and **New branch…** / **New worktree…**.
    The list (fixed 320 px, shrinking with a short window, one scroll) has sections Recent (blank search
    only), Local branches, Worktrees and Remote branches; a branch another worktree holds is listed once,
    as its worktree. A click or Return runs a row's first action; the hovered row's "…", the context-menu
    key and the right button open its menu. Long names lose their middle. Only the worktree sheet (560 px)
    and the confirmations are sheets. Fetch has no arrow glyph: `arrow.down` has no vendored Phosphor
    equivalent.
    - _Three lists_ (2026-12-27, user: a checkout refused for changes nobody could see, worktrees hard to
      find, a search field apart from its results). The docked panel shows **Branches**, **Worktrees** and
      **Changes**: side by side from 640 px of panel width (the bottom dock), below each other in a side
      dock. Each section keeps its command at its own heading: the search field and New branch (+) sit on
      the branch list, New worktree (+) on the worktree list; the footer row is gone and only a running
      command shows there. A held branch stays in the branch list with its worktree's folder, and the
      worktree list starts with this checkout.
    - _Checkout._ A click selects; a double click, Return or the hovered row's **Check out** / **Open**
      runs it, and the panel stays open. Uncommitted changes come along as with `git switch`; only files
      the target has differently stop it, listed by name. This replaces the rule that any change outside
      the specification folders stops a checkout, which still holds for matching a person's version
      (item 87). Changes opens each file's lines read-only; there is no commit, stash or discard.
90. **Access is a chip in the composer and one row in Settings; Instructions replace the Prompts page**
    (2026-11-03, SPEC-035 T5, T10). The composer of a discussion that goes to your agent has an **Access**
    chip left of the model chip, in the same chip family: the icon of the mode the next turn runs in (Ask,
    Auto review, Full access; Full access in the caution colour, `--color-warning`), named in its tooltip
    and accessible name with the specification changes in a specification's discussion ("Ask · Review
    first"). Its menu has a **Mode** group and, in a specification's discussion, a **Specification
    changes** group (Review first, Apply directly; disabled with the reason at Full access), radio items
    with a tooltip each; while the discussion allows commands, a separated checked **Commands allowed**
    row that turns the allowance off; and **Use default** while the discussion has its own choice. No hint
    text. Each provider's default mode is in Settings › Providers (**Mode**); Settings › Agent holds
    **Discussions › Specification changes**, the **Instructions** field and **Other people**. Instructions is a multi-line field with
    no Save button, no draft and no dirty dot: it saves after a pause and when it loses focus (a spinner and
    "Saved" in its heading line, a notice with Retry when it fails), and Settings saves what is left when it
    closes. So the Prompts page, its draft footer, the draft registry and the close question are gone.
53. **Source branch is a native pop-up** (type-ahead, local branches first, remote after), not the
    native searchable popover. The Branches tab's search and selection still lead into the sheet, so a
    long remote list is filtered there; a searchable popover can replace the pop-up when a shared
    popover component exists.
54. **Delete worktree asks the core before it asks you.** The confirmation opens only after
    `preview_repository_worktree_deletion` accepted the target (local data, unreachable commits and
    running agents refuse there), shows the folder and what is kept, starts on Cancel, and the delete
    then runs from the Git popover with progress and Cancel (native: an alert over the sheet).
55. **Not yet carried over from the native sheets (T4.3):** the freezing of reading and drafts across a
    branch switch or deletion (`repositoryMembership`, `prepareToRemove`, `beginRepositoryCheckout`).
    The core still refuses a switch or deletion while an agent turn or a creation runs, and a
    discussion's composer saves its draft after a pause; unsaved correction or question input
    is not flushed first, and an open reader is not paused while Git rewrites files. Closing a
    project already works the same way. Needs `repository_membership` in the host and a
    window-level checkout state.

56. **The reader, not its frame, scrolls, so the inline card is locked to its block** (2026-10-06,
    user report; conversations-review.md §4, T2.4, T3.2). _Problem:_ the inline discussion card
    wobbled while the document scrolled. The sandboxed content frame scrolled itself on the
    compositor, reported its block's rectangle once per animation frame through `postMessage`, the
    core checked each report over IPC, and only then did the host move the card: always one or more
    frames behind the text. _Chosen:_ the content surface owns vertical scrolling. The frame is sized
    to its document (`documentHeight`, sent by `hosts/tauri.js` when the layout changes, never on
    scroll; `tauri.html` hides the frame's vertical overflow and drops the document's `100vh`
    minimum), and the frame, the card and the diagram controls share one scroll container
    (`.content-surface-scroller`), with the card at the block's document coordinates. The compositor
    moves them together and no script runs while scrolling (the reading position is stored from the
    scroll offset; the frame is told the visible range, `setReaderViewport`, 100 ms after scrolling
    rests). Every scroll the renderer makes (restoring a reading position, a heading, Show in
    document, find, magnification, selection-edge scrolling, keyboard scrolling inside the frame)
    goes through `peerSpecHost.viewport` to the surface; the native app supplies none and keeps its
    window-scrolled renderer unchanged. The room after the last block (one view while a card is
    open, shrinking as the reader leaves it) and the card's opening reveal moved from the renderer
    to the surface (`hostScrolling.ts`). The diagram controls ride the same container and stick to
    the top of a tall diagram (`position: sticky`), so item 16 holds without per-frame reports.
    _Rejected:_ (b) a read-only placeholder of the card's size in the frame's flow, with the live
    card hidden while scrolling and shown again at rest: no lag while moving, but the card's content
    blinks out on every scroll and the first scrolled frame still shows the stale card; (c) the host
    intercepts wheel and keys and scrolls frame and card by the same delta: the frame's scroll still
    lands after a `postMessage` hop (and CEF composites the frame separately), so it is not lockstep,
    and wheel events over the frame never reach the host; (d) the card docks to the view's edge with
    a connector while its block scrolls: no wobble, but it breaks the required "locked to the block"
    behaviour of the native app; prediction or smoothing of the reports, and polling per animation
    frame: still behind the compositor by construction. _Cost:_ a frame as tall as its document
    (CEF rasterizes only the visible part), a 1 to 2 frame window when a different document opens in
    which the new text can show at the old offset before the surface applies the restored one, and
    keyboard scrolling with focus inside the frame is the shim's (lines of 40 px, pages of 87.5 % of
    the view, Home and End; Shift extends a selection instead, except Shift+Space, and nothing
    scrolls while text is selected), not the engine's. The frame's own scroll requests are its
    offset until the surface reports having applied the latest (`setReaderViewport`'s
    `scrollSequence`), so a held key does not jump back; the card still follows a horizontal
    scroll of a wide document by report.
    _Superseded for the inline card by improvement 85 (SPEC-015): the card is retired, and the reader still scrolls, not its frame._

57. **Queued requests are pending items by the composer, and a paused queue says so everywhere**
    (T4.5, SPEC-008 D41). Modelled on Claude Code's queued messages: a discussion's waiting requests
    sit right above its composer as compact items ("Queued · n") with **Edit**, which takes the
    request out of the queue and puts its text back into the draft (before anything already typed),
    and **Remove**; neither pauses the queue, and they run in order on their own. A paused queue has a
    persistent indicator in Activity and in every discussion it affects (one with a waiting request
    or a blocking one): the core's typed reason as its title ("Queue paused: a request failed",
    "Queue paused after restart"), how to continue, and **Show request**, **Retry** (when the core
    allows it) and **Resume** (which skips the requests holding the queue). The toolbar's warning dot
    stays while the queue is paused. A request that no longer waits gets a status line with Retry and
    Show activity. The agent modes are called **At the same time** and **One at a time**; a
    specification another app put in Single worker shows that mode as a disabled entry with a line
    saying how to switch. Reorder (arrows, Alt+Up and Alt+Down, drag), Run now, the prerequisite
    picker, the worker context menu and the Single worker settings are not offered in this app; the
    core keeps them, so the choice can be reversed. Native app: Parallel, Sequential and Single
    worker, queue controls in Activity only, Skip and resume.

58. **UX fixes from the 2026-10-06 audit** (small and settled; each is a departure from the native
    app).
    - _Read means seen._ A discussion is acknowledged as read when the end of its transcript has
      been in view in a focused window for 0.8 s, not when it is selected: arrowing through the list
      (selection follows focus) reads nothing, and the version acknowledged is the one that was
      shown, so a message that arrives later stays unread until it is seen
      (`useReadAcknowledgement.ts`). The core call is unchanged.
    - _Message times carry the day_ when the message is not from today ("Yesterday 14:05", "3 Oct
      14:05", with the year when it is not this year); the full date and time stays the tooltip.
      Day separators in the transcript are not added: the transcript's styles belong to the shared
      renderer.
    - _Disabled placeholders say why._ Open in editor, Choose an editor and Show outline stay
      (the layout is final, window layout above) with the tooltip "… (not available yet)" and the
      description "Not available yet", so they do not read as faults.
    - _Panel shortcuts._ Ctrl+Shift+D (Cmd+Shift+D) shows or hides Discussions (keyboard only),
      Ctrl+Shift+A opens Agent work and Ctrl+Shift+N Edit history; the last two are also in
      `menu.rs`. The chords show in the buttons' tooltips.
    - _Accept all names what it accepts_ when it is more than one change: "Accept all 12 changes in
      3 files", from the displayed evidence. There is no extra confirmation.
    - _Destructive buttons._ Delete (discussion), Delete worktree and the recovery actions that
      discard work use the destructive variant; Cancel keeps the default focus.
    - _Edit comment_ is the title of the dialog the Edit comment action opens (it was "Edit message").
    - _Notification rows_ show the specification and how long ago the result finished (the full date
      is the tooltip), and each has Dismiss in addition to Clear all.

59. **Large documents stay responsive without leaving any block out of the page** (2026-10-06, user
    request). _Measured_ in headless Chrome with the Tauri shim and a 2 MB specification (30,621
    spans, 134 tables, 200 code blocks, 50 diagrams;
    `.specs/SPEC-008-tauri-desktop/evidence/reader-performance.md`). _Problem:_ turning on the block
    start controls, which the app does for every shown document, took 134 s (10 s for a quarter of
    that), and re-ran on every layout change: each control looked its block up with a document-wide
    query and forced a layout. A refresh took 5 s: Mermaid ran again for every diagram, and each
    diagram viewport forced its own layout. _Chosen_ (shared renderer, so the native app gets it
    too): an index of source spans, rebuilt after the content changes and checked on every hit;
    markers and start controls read every rectangle before they move anything, and are inserted in
    one fragment; `peerSpecDiagramViewports.installAll` measures all of a document's diagrams in one
    layout; a cache of 64 rendered diagrams (appearance and definition, document renders only, each
    taken once per render so SVG ids stay unique) makes a refresh or a return to a document copy
    them. Start controls 134 s → 0.8 s, refresh 5.0 s → 2.1 s (medium 2.2 s → 0.7 s), first find
    0.4 s → 0.25 s; opening a new document is unchanged (4.2 s; Mermaid at about 0.1 s a diagram,
    one full layout, sanitizing). `documentHeight` already coalesces (one report per layout change,
    two while opening), so it was left alone. _Rejected:_ `content-visibility: auto` on blocks (the
    first layout drops from 0.74 s to 0.11 s, but every rectangle the renderer, find and the start
    controls read lays out its block again: find took 22 s; and the frame's height, which the host
    scrolls by, becomes an estimate that changes while reading); windowing that removes blocks
    (breaks find, selection, anchors and reading positions); rendering diagrams after the document
    is shown (their heights change content above the reader, which the host-owned scroll cannot
    absorb without a visible jump, and a saved position would land elsewhere); DOMPurify returning a
    fragment (no measurable gain). _Cost:_ up to 64 detached SVGs kept per frame; a new document
    still waits for its diagrams before it replaces the shown one.

60. **Discussion rows explain themselves, and Needs attention filters them** (2026-10-06,
    `discussions-direction.md` items 3 and 4, under SPEC-008). A posted row has two lines at one
    fixed height: the title with a compact last-activity time trailing (tabular digits; the full
    date and time in the tooltip and spoken label; one shared minute clock, no per-row timers),
    then "Resolved" or an inline passage's problem when there is one, followed by the newest
    message as a single truncated line ("Codex: " only before an agent's message, since who spoke
    last decides the next step). A trailing caption badge, a 12px icon in a semantic color, names
    what the discussion needs: Question and Review (accent), Paused (warning), Failed (error). The
    unread dot and queue badge stay where they were. Rows always keep the second line ("No
    messages" when the core has no preview), so a badge or preview never shifts the list. The
    Show menu gains **Needs attention** right after All. Open, attached and unread are no longer
    words on the row (icon, tone and dot carry them) but stay in the row's spoken text. The empty
    list names its filter's state and offers New discussion with an inline-discussion hint. The
    core derives preview, time and attention per discussion (`DiscussionSummary`), so a later
    shared-discussion peer computes the same. Native app: a status line ("Open · Unread ·
    Attached") and no attention or time on rows.

61. **Messages written while Codex works wait for the next turn, or steer it now** (SPEC-008 D42).
    Modelled on Claude Code and Codex CLI: while the discussion's own turn runs, **Enter** keeps an
    Ask or Agent message as a follow-up and **Ctrl+Enter** (⌘Return) steers the running turn now
    (the prominent Send is "Queue for next turn"; a small **Steer now** button sits beside it). A
    quiet hint line under the input says so ("Enter to queue · Ctrl+Enter to steer", or "Esc to
    stop · ↑ to edit queued" while the input is empty). Follow-ups are pending items right above
    the input, the same rows as queued requests (57): "Queued · Ask" or a **Held** badge with its
    reason (turn stopped, turn failed, Codex asked a question, app restarted, not sent), and
    **Edit** (back into the composer, after what is typed), **Steer now** or **Send now**, and
    **Remove**. The core keeps them and batches text with the same mode and model into the last
    waiting one, so the row shows exactly what will be posted; it sends the first when the turn
    completes and never sends anything automatically after a stop, failure, question or restart.
    **Up** in the empty composer edits the newest follow-up; **Esc** in the empty composer stops
    the turn (only when no skill suggestions are open). A steer that arrives after the turn ended
    starts the next turn instead of failing. Native app: Send steers only, and a late steer fails.

62. **Home, and one discussion list per specification** (2026-10-08, `discussions-direction.md`
    items 1 and 2, under SPEC-008; the larger chat-first work is SPEC-014).
    - _Home._ While nothing is selected the reader's place shows **Start a discussion**: a chip "In
      [specification]" (a small pop-up over the open projects' specifications, then the opened
      standalone ones, in the sidebar's order, "Title — Project"; unavailable ones disabled) and the
      usual composer (mode, model, effort, Refine, `$` skills) with the prompt "Start a
      discussion…". Enter posts through the composer's own path and opens the new discussion in its
      specification, in the Discussions pane. The chip shows the specification viewed last in this
      window; with none (a fresh launch) it says "Choose a specification" and nothing can be sent,
      instead of guessing one. Each specification keeps its own Home composer for the window's
      lifetime (an unposted global discussion, saved by the core once it has text), so navigation
      and switching the chip keep every text. **New specification…** opens the existing Add
      specification dialog (disabled while no project has a location). _Reason:_ an obvious start
      before choosing where to read. _Not built:_ the cross-specification "Needs attention" and
      recent list below the composer, because the core has no query across specifications
      (SPEC-014); reopening the last specification on launch, which needs a saved preference.
      Native app: an empty reader.
    - _One list._ _(The selection behaviour below is superseded by 67: every row opens its thread
      in the Discussions view, and Show in document goes to the passage.)_ The Global and Inline
      segmented control is gone: the core lists both scopes in one
      order (`DiscussionListScope::All`), the row icon is the kind, and an inline row's second line
      names where the core finds its passage ("requirements.md · Lines 21–28", the lines counted by
      the core) before the newest message. The Show filter applies across both. Selecting an inline
      discussion whose passage is located opens its document, scrolls to the block and opens its
      card there; the thread column then says "Open at its passage in …" with **Show in document**
      and **Open here**, instead of repeating the thread. An inline discussion that cannot be
      located opens in the pane, where it can be reattached. Archive all archives the open
      discussions of both scopes ("Archive all discussions?"). _Reason:_ a reviewer sweeps one list,
      and selecting no longer flips a scope toggle. _Cost:_ arrowing over inline rows moves the
      reader with the selection. Native app: the Global/Inline toggle, a thread for every row.
63. **Live reader refresh keeps the reading position** (2026-10-08, T2.9). Unlike Swift's changed
    document banner and Reload action, the read-only desktop reader adopts changed saved bytes
    automatically. The same document's rendering retains its position, and unchanged revisions
    keep the existing view. Window-scoped registration also watches the source of a shown inline
    discussion, including in a detached window, so leaving the reader does not stop its updates.
64. **A compact document opening menu** (2026-10-08, T2.9). The toolbar's split control opens the
    shown file through the system association and offers Reveal in Explorer / Finder / file
    manager. Core-rejected actions show a failure sheet; launcher types only reveal.
    The Swift app's installed-editor and Other application choices remain a later Settings task.
    The menu names the actions that work today and keeps the existing toolbar footprint.
    _(The split control is superseded by 66: both actions now sit in the View menu.)_
65. **Home is a start page: "Waiting for you", a Home row and the last specification**
    (2026-10-08, SPEC-014 D6 and REQ-076, REQ-078.1; replaces the Home part of item 62).
    _(Home's content is superseded by 85 and REQ-096: Needs you, Working, Continue and Shared with
    you.)_
    - _Home._ While nothing is selected the reader's place shows a calm column: the title "Home",
      **New specification…** at its right (the existing Add specification dialog, disabled while no
      project has a location) and **Waiting for you**. _(Superseded for the composer by 76: Home
      now has a start composer with a project menu.)_ Home has no composer, destination pop-ups
      or skill suggestions: a specification-wide discussion exists only inside a selected
      specification, so its start field belongs to that specification's discussions view. The strip
      lists up to five open discussions across the catalog from the first page of the core's inbox
      (`discussion_inbox`): those that need input or are ready for review, then unread ones, in the
      core's order. Each row has a kind icon, title, the attention badge (Question,
      Review, Failed, Paused) or the unread dot, the specification's name as secondary text and the
      relative time. **Show all N** expands the strip in place (**Show fewer** collapses it). With
      nothing waiting the strip is not drawn at all. Choosing a row opens the discussion in its
      specification's Discussions view (67), a block discussion at its passage card in Document (in
      the Discussions view when the core cannot locate it). The rows are one roving list: one tab stop, arrow keys, Home and End move, Enter or
      Space opens. Below 560 px of content the specification name is dropped before the title.
    - _Sidebar._ A **Home** row sits above the Projects header, selected while Home is shown, and
      carries a count badge ("99+" beyond 99; tooltip "Waiting for you"). Choosing it clears the
      selection. The badge is the inbox's Waiting for you count (needs input plus ready for review);
      it and the strip come from one read of the core that follows the change feed
      (`DiscussionGroupChanged`, catalog changes) and never polls.
    - _Start._ A window reopens the specification it last showed when the catalog still lists it
      and its folder is available, and shows Home otherwise, with no message. The id is a
      presentation preference of the window, kept by the host beside the window geometry
      (`window-selection.json`, keyed by window label), not domain state. The remembered
      specification is forgotten only when the catalog no longer lists it; one that is listed but
      cannot be shown now (its folder is briefly unavailable, or it is archived) stays remembered
      while the window is on Home, and the next specification the person shows replaces it. A
      restored (or linked) specification is shown inside its project, which expands for it; the
      expansion of other rows is not remembered across restarts.
    - _Icon._ Home uses Phosphor's `House` (the `home` meaning).
      _Reason:_ a start page that answers "what needs me" without a second list to learn, and a
      session that continues where it stopped. Native app: an empty reader and no Home row; it starts
      with nothing selected.

66. **Title bar: a file strip and a View menu** (2026-10-08, `design/experience-direction-2026-10-08.md`
    Direction D, increment 1). The breadcrumb is replaced by what the person needs to know and use:
    - _Title and files._ The selected specification's title is one plain label (its folder is the
      tooltip) that never shares its room with a path. Beside it the **file strip** lists the
      specification's documents in the order the core's inventory returns them (today alphabetical
      by relative path, so Design, Requirements, Tasks), each Markdown file as a 22 px text tab
      labelled by its stem in sentence case without `.md` ("Requirements"; the relative path is the
      tooltip). Markdown files in a subfolder are one menu tab named after the folder ("ADRs ▾",
      `adrs` is spelled as the project does); files that are not Markdown (configuration, images,
      scripts) are in a trailing "More ▾" menu by file name. The shown file is the selected tab
      (`role="tab"` in a `tablist` named "Files"; Left and Right arrow, Home and End move the focus,
      Enter or Space opens, Down arrow opens a menu tab). When the strip does not fit, the trailing
      tabs collapse into More, never a label cut mid-word: it is measured against a hidden copy of
      every tab with a `ResizeObserver`. **Ctrl+Tab and Ctrl+Shift+Tab** (the Control key on every
      OS, because Cmd+Tab is the macOS app switcher) move to the next and previous file, in the
      strip's order and wrapping, and are listed in the host's View menu and the command palette.
    - _View menu._ One `…` button (tooltip "View") replaces the zoom group and the Open split
      button: **Zoom** (the current value, as a title row), **Zoom out**, **Zoom in** and **Actual
      size** (they keep the menu open so a step can be repeated, and show their shortcuts),
      **Export as PDF…** and **Print…** for a Markdown document (SPEC-034 D9), **Open in editor** and
      **Reveal in Explorer / Finder / file manager**. It is drawn only while
      a document is shown, together with Read | Source; on Home the bar holds only "Peer Spec", the
      panel tools and the window controls.
    - _Departures._ The "layout is final" rule of the Window layout section (unbuilt tools stay as
      disabled placeholders) is dropped: the permanently disabled Outline is gone, and a tool
      appears when it works. The sidebar still lists the files under the selected specification
      (they leave in a later increment, with the Direction A work). _Reason:_ at 1200 px the five
      tool groups left the breadcrumb ~120 px, so every segment ended in an ellipsis, on Home the
      same disabled tools implied a document, and the breadcrumb repeated the sidebar. _Cost:_ a
      shown file that has collapsed into More is marked on More and checked in its menu, not named
      in the bar; the strip lists the core's order, not the conventional Requirements, Design,
      Tasks (a core-owned order would fix that). Native app: the breadcrumb, the zoom group and the
      Open split button (see `mac-session.md` §25).
    - _Amended 2026-10-08, same day: a document switcher replaces the tabs._ One tab per Markdown
      file, labelled by its stem, assumed every specification has Requirements, Design and Tasks;
      specifications come from different skills and formats and may have many files (`api.md`,
      `data-model.md`, `adrs/…`), and alphabetical tabs with "More" showed an arbitrary subset. The
      strip is now, after the title: **quick tabs** for those of top-level `requirements.md`,
      `design.md` and `tasks.md` that exist, in that order (labels "Requirements", "Design",
      "Tasks"); one **Documents** pop-up tab that lists every document from the core's inventory by
      real file name, grouped as top-level Markdown (conventional ones first, then inventory order),
      one labelled section per folder, and "Other files" for what is not Markdown, the shown one
      checked, with a type-to-filter field above eight documents; and the Discussions tab (item 67).
      A shown file with no quick tab is named on the pop-up (relative path inside a folder; full path
      as the tooltip). The conventional order is a presentation default, not a requirement: a
      specification with none of those files shows only the pop-up, and nothing is hidden or implied
      when one is absent. No label prettifying and no overflow measuring remain (the pop-up ends a
      long path in an ellipsis). Ctrl+Tab and Ctrl+Shift+Tab step through the pop-up's order. The
      sidebar still lists the files.
      _Partly superseded by improvement 85 (SPEC-015): the title bar keeps the breadcrumb, search and status; the file strip and View menu moved to the document bar._

67. **Document and Discussions: two whole views of a specification** (2026-10-08,
    `design/discussions-layout-2026-10-08.md` Option 1, increment 1; SPEC-014 D8, D9 and T2.2).
    Replaces the Discussions pane beside the reader (items 26, 62 and the window minimum notes).
    - _Two views._ A selected specification has two views of the content column: **Document**, the
      reader at full width with its block markers and inline card, and **Discussions**, which
      replaces the reader entirely. The **Discussions** tab at the end of the title-bar file strip
      (after a hairline, never collapsed into More, with an accent pill counting the discussions
      that need the person: the core's `NeedsAttention` rows, "N+" when it has more pages) and
      **Ctrl+Shift+D** (⇧⌘D) switch between them; choosing a file tab returns to Document. Each
      specification keeps the view it was left in. Both views stay mounted once shown, and the
      hidden one is only invisible and inert at the same size, so switching twice returns the reader
      to the same position and the Discussions view to its selection, list scroll and transcript.
      Read | Source and the View menu belong to Document and are not drawn in Discussions. The
      separate toolbar Discussions toggle is gone.
    - _One list of every discussion._ The list column (300 px, 340 px from 1100 px of content,
      resizable 260 to 480) starts with the field **Start a discussion about this specification…**,
      the only place a specification-wide discussion starts (D8); it opens the unposted composer in
      the thread column. Then **Needs you** (the core's `NeedsAttention` filter), **Open** (unposted
      composers, then the core's `Open` filter without the discussions already under Needs you,
      de-duplicated by id only) and, when **Show** is "Open and archived", **Archived**. Block and
      specification-wide discussions of every file share the rows of item 60 (kind icon, location,
      badge, unread dot). **Archive all…** stays beside Show. The view selects the first row when
      nothing is selected, so the thread column is never an empty "Choose a discussion". Up and
      Down select and show a thread without moving the document; Enter moves to its composer.
    - _Thread._ The thread column is the standard thread. A block discussion's thread starts with
      its passage: the quoted `selected_source` (three lines, then a fade), its location and **Show
      in document** (Alt+Enter, ⌥Return), which switches to Document, scrolls to the block and opens
      its card. The card's "Show in Discussions pane" is **Open in Discussions**. The two views are
      exclusive, so a thread is never on screen twice and no intermediate "Open at its passage"
      state exists. Reattach switches to Document, where the new passage is chosen. An agent's reply
      streams in place and never switches views or takes the focus.
    - _Text measure._ The reader's text column is at most 720 px wide
      (the layout document's budget) and a thread's conversation column follows the separate Discussion
      width setting (by default the fluid column of the project pages, 75% of the thread between 640 and
      1040 px, so it fills a side panel), each centred in their view: the reader's document frame is
      capped in `renderer/hosts/tauri.html` (the shared renderer's own 980 px cap stays for the
      native app); in the thread the header, passage, transcript and composer share one gutter
      (`--thread-gutter`) so their text aligns while the separators run the column's width.
      While a modal dialog or the command palette is open, the app's shortcuts and menu commands
      are suspended (Quit still works), so nothing acts behind it.
    - _Entries._ The bell, the Activity popover and Home's "Waiting for you" open a discussion in its
      specification's Discussions view with it selected; a located block discussion from Home or the
      palette still opens at its passage card in Document.
    - _Narrow._ Below 760 px of content the view is one column: the list, and Enter or a click shows
      the thread with **Back to list** (Escape too). The sidebar never gives way.
      _Reason:_ the pane left a ~320 px text column and an empty column at 1500 px; if discussions take
      space they may as well take all of it, and one list of every discussion replaces the per-file
      views. _Cost:_ a specification-wide thread cannot be read beside the text (the passage quote,
      Show in document and the detached window cover most of it). _Not built yet:_ the list's file
      filter, Ctrl+Tab into Discussions, Ctrl+1/Ctrl+2 returning to Document, F6 between list and
      thread, and the scroll-bar marks (increment 2). Native app: a per-file rail beside the reader
      (`ReaderDiscussionRail.swift`; see `mac-session.md` §28). _Later (SPEC-014 D10):_ Document
      gained that rail as the in-document overview beside the text (item 71); this view stays the
      full list of every discussion.
      _Superseded by improvement 85 (SPEC-015, D1): there is no Document | Discussions switch; discussions are a panel on the right._

68. **Suggestions live in the document, with a specification review bar** (2026-10-08,
    experience direction increment 3). Core-placed markup appears after its source block in Read;
    compact 22 px host buttons share the inline discussion card's coordinate system. Accept carries
    the displayed block evidence when offered, otherwise the whole suggestion's; Reject acts on
    the whole suggestion because the core has no block rejection. In discussion opens its record.
    The pinned bar names outstanding core preview changes per file, Previous/Next traverses spans
    in document inventory order, and Accept all/Reject all explicitly act on this specification.
    Unplaceable suggestions keep an exact-source review action. Source has no slots and offers
    Show in Read. The thread keeps one publication line and Show in document, rather than a second
    expanded diff. Slot changes use the renderer's live-refresh anchor (item 63). This brings the
    desktop to Swift's in-place review and adds the review bar, which Swift lacks. Bracket shortcuts
    work in host reader controls, excluding text fields; forwarding them from the sandboxed document
    frame needs a protocol change. Detached threads retain exact-source review; cross-window document
    navigation is not available. Focused validation, from `desktop/`:
    `npx vitest run src/features/review src/features/reader src/features/discussions`.
    Real-window appearance, resizing and focus remain unverified.
    _Design alignment 2 (2026-10-11):_ the bar is now the prototype's floating pill (`.revbar`):
    centred over the document's bottom, radius 10 and the menu shadow, "Change N of M" with
    "k left · file", Previous and Next icon buttons, **Reject R** and **Accept A** for the focused
    change (the same held decision as the keys), **Accept all**, and **Reject all** as the
    destructive entry of its ⋯ menu. The held decision's Undo is an inverse toast above it. Inline
    change blocks are 1 px ring cards (radius 8, prototype `.chgblk`) with "Agent · suggested
    change", In discussion, Reject and Accept.

69. **Where things are: overview marks and file-strip change dots** (2026-10-08, experience direction
    increment 5 and discussions layout increment 2, SPEC-014 T2.2). The core reads a specification's
    outstanding proposals directly (`Workbench::outstanding_proposals`: current Pending or Conflicted
    versions, resolved discussions included, and the files they still change, from one read
    snapshot without reading source; host command `outstanding_proposals`). The review collector
    discovers suggestions from it instead of discussions whose attention is Review, so a suggestion
    in a resolved discussion is still collected. The title-bar file strip shows a small change dot
    on each file the core lists, on its folder tab and on More (whose menu names it). The Document
    view draws a 14 px overview track beside the reader's scroll bar from the shared renderer's
    `scrollOverview` extents (enabled with each passage's last span, as Swift does): an accent bar
    per open block discussion (a dot when it needs the person, the core's NeedsInput or
    ReadyForReview group) and a warning-coloured diamond per placed suggestion slot. Marks are
    buttons named by their discussion or suggestion, the track's label counts both, a click reveals
    the card or slot through the existing reveal path (no animation), and a wheel over the track
    scrolls the reader. Swift instead replaces its scroller with the overview and has no
    suggestion marks or file change dots. Running the review scenario for the first time found
    two defects of item 68, fixed with it: inline slot ids were JSON text, which the renderer's
    identifier alphabet refuses (no slot was placed), and envelopes of message frames removed
    after posting were shown as rejected messages. Not built: per-file discussion counts on the
    strip's tabs. Focused validation: `npx vitest run src/features/review src/features/reader src/app`
    in `desktop/`, `node scripts/e2e/run.mjs review`.
70. **One agent status, from durable inbox state** (2026-10-08, SPEC-014 T3 / REQ-078,
    experience direction C). One trailing title-bar item replaces both the bell and Activity:
    a quiet glyph while idle, Working with the core's Working count, or an accent "N need you"
    pill from the inbox's `waiting_for_you_count` (NeedsInput + ReadyForReview), Home's count.
    Its popover shares Home's row component and Question / Review / Failed / Paused wording:
    Needs you, Working (Stop on active runs), and unread agent Replies. Mark replies read sends
    displayed message versions in one core transaction; later replies stay unread. No session
    completion list or Clear all. A reply never opens a discussion or takes focus. Reduce Motion
    substitutes a static glyph for the spinner. Rows use Home's existing destination path,
    including block discussions at their passage. For the shown specification only, the footer
    offers Agent mode, Pause / Resume and Edit history…; the existing queue, history, options
    and job details are retained in a dialog, and Settings retains mode and pause controls.
    Native app: the separate bell and Activity remain until adoption (`mac-session.md` §31).
    Seen on screen only empty (toolbar e2e).

71. **A discussion rail beside the text in Document** (2026-10-08, SPEC-014 D10; user: "It didn't
    take much space on macOS, and it clearly shows where discussions are and gives easy access to
    them"). The shown file's block discussions sit in the margin right of the 720 px text column,
    each **level with its block** and stacked below the one before when they would overlap. The rail
    lies in the content surface's scroll content like the inline card (item 56), so it scrolls with
    the text without any script. It reads the same `scrollOverview` report as the overview track
    (item 69): one report, one parser (`scrollOverview.ts`), placed at each extent's start; enabling
    reporting now reports at once, since the frame never scrolls itself. An
    entry is the kind or attention glyph (Question, Review, Failed, Paused in their tones; a check
    when resolved), the title cut to one line and a 6 px unread dot (Swift's rail row: radius 7,
    accent 14 % when its card is open). Hovering or focusing an entry shows the whole title and
    "Line 12 · Open". Click, Enter or Space opens the discussion's card at its block (the same
    path as the block marker; again closes it) without moving the reading position; the entries
    are one tab stop in document order (Up, Down, Home, End), Escape closes the open card. Where the
    margin is narrower than 164 px (a 140 px rail with 12 px gaps; about 1200 x 800 at 100 %, or
    magnified) the rail narrows to 24 px markers (glyph and dot), as Swift's 28 px overview strip; it
    never moves or narrows the text. A sticky toggle at the rail's top (Swift's `sidebar.right` /
    `text.bubble`) hides it for the window; it is shown by default and only drawn for a file with
    block discussions. Reduce Motion drops the fade. _Departures from Swift:_ Swift's list is a
    220 px floating or docked panel in document order but not level with the blocks, with a status
    filter, a pin and a separate card; here the entries follow their blocks and open the existing
    inline card, so there is no filter, pin, docking, separate card or rail resize (Swift resizes
    only its card, as the inline card already does here). Not shown: queue position and the
    working spinner per entry, "Show in document" on double-click (the entry is already at its
    block). Specification-wide discussions stay in the Discussions view (item 67).
    Focused validation, from `desktop/`:
    `npx vitest run src/features/reader src/features/discussions`; on screen:
    `node scripts/e2e/run.mjs discussions` (rail at 1200 x 800 and 1500 x 1000, click to open).
    _Superseded by improvement 85 (SPEC-015): the in-document rail is retired; anchored discussions are pins in the text and the overview track marks them._

72. **The discussion rail as cards beside their passages, and the overview left of the scroll bar**
    (2026-10-08, user: the rail was inferior to the native one, and "the discussion mark is right of
    the scroll bar instead of left"; refines items 69 and 71). Compared with Swift's row (title, then
    "Line 12 · Open", accent 14 % when open, 6 px unread dot, radius 7) the first rail was a one-line
    chip that dropped the location and state. An entry is now a two-line card of 44 px on the list
    colour with a hairline and the control shadow (radius 8): glyph and title in callout medium, a
    caption with the line and state, the unread dot, hover and open fills, the whole title as the
    tooltip. In the narrow margin the markers keep their hover detail, the only place it is still
    needed. _Improvement over Swift:_ a 2 px bar in the 6 px gap beside the text spans each
    discussion's passage (from the same extents), accent while its card is open and tinted while it
    needs the person, so a card that stacked below another still points at its block (the first
    rail only aligned the top). The overview track (14 px) is no longer a column after the scroller,
    right of its scroll bar: the scroller keeps a 14 px strip at its end and the track lies in it,
    positioned by the bar's measured width (none for an overlay bar), so it sits between the text and
    the scroll bar as the native overview sits beside its scroller. Because the strip is in the
    scroller, the frame, the rail and the card layer are 14 px narrower, which moves no text (the
    column is centred and its trailing padding is 24 to 64 px). Seen on screen in the discussions
    scenario (`05a-1500-rail*.png`, `01b-1200-rail*.png`, dark and light).
    _Superseded by improvement 85 (SPEC-015) as item 71; the overview track at the scroll bar's place remains, restyled._
73. **Title bar: tabs that read as navigation, quiet app name, whole parts that leave**
    (2026-10-08, user: "the current navbar doesn't look ideal"; refines item 66). The title,
    the tabs and the tools ran together as one line of similar grey text. Now: the app name is
    secondary text (it names the window; the specification is what the bar is about); the title is
    callout semibold in primary text and may shrink first (flex-shrink 8, to 5 rem); hairlines
    separate app name, title and tabs; the document tabs are as tall as the bar with 7 px padding,
    primary text for the shown one and an accent underline on the bar's lower edge (a rounded hover
    fill inside the tab), so navigation (underlined tabs) differs from view controls (the Read | Source
    track, the View and agent buttons). Narrow content columns drop whole parts in a fixed order
    instead of overlapping: app name below 860 px (only while a title takes its place), title below
    780, Read | Source below 660 (was 540: at 590 px the tabs and the control overlapped); while
    the agent status is a pill the three leave at 1000, 880 and 820; the tabs, View menu and agent
    status stay. The tabs keep whole labels (they shorten only below 720 px: a label shrunk by a
    fraction of a pixel already lost four letters to its ellipsis). At the default 1200 px window the column is 890 px and everything
    is drawn. Not done: an icon before the title (it cost 20 px of the 890), moving Read | Source into
    the View menu when narrow (done in item 81), and the app name on Home below 860 px stays. Selectors and accessible names the
    scenarios use are unchanged; the toolbar scenario now also checks 1200, 1000 and 900 px, dark and
    light, for overflow and overlap (`08-toolbar-*.png`).
74. **Rounder corners where a discussion is started** (2026-10-08, user: "round some edges in the
    dialogue for creating discussions"). The specification-wide start field was a 4 px square-ish box
    with a 1 px line on the content colour; it is now a field as the composer and search fields
    (radius 8, field fill, 0.5 px field border). In the inline card the messages sat in an inset with
    square corners between the rounded card and the rounded composer; the inset clips to radius 8.
    Seen in `00a-new-block-discussion.png`, `00b-new-discussion.png`, `01b-1200-rail-card.png`.
75. **The worktree list keeps its rows apart, shows locations that tell them apart and drops the
    hand-drawn glyph** (2026-10-08, user screenshot: a broken glyph, a path cut from its start, rows
    running into each other). Cause of the overlap: selectable lists are flex columns with their
    own scrolling and rows could shrink below their content, so with many worktrees (this repository
    has ~35) rows overlapped; rows (and group headings and dividers) are now `flex: none` in
    `SelectableList.css`, and the list scrolls. The linked-worktree mark (two small arrows drawn
    in code) read as a "◁" at 13 px and was the only hand-drawn glyph (see Icons: nothing is
    hand-drawn); every worktree, the sidebar footer and the project badge now use the Phosphor
    branch glyph, and the wording ("Linked worktree", "Current") says which is which. A worktree
    inside the main worktree's folder (`.claude/worktrees/<name>`) shows its location from the main
    folder's name (`peer-spec\.claude\worktrees\agent-…`) instead of a path cut at the start;
    the full path is the tooltip. Rows use a tighter inset. Seen in the repository scenario (16
    linked worktrees: `.build/e2e/repository/01-worktrees.png`, scrolled `02-…`).

<!-- Items 72 to 78 are reserved for concurrent work; keep 79 numbered as is. -->

76. **Home's start composer, with a project menu** (2026-10-08, SPEC-014 D11 and T5, REQ-076.3,
    076.4; supersedes "Home has no composer" in item 65; user: "similar to the Claude Code or Codex
    select for project … I don't want recent … also have Open project…"). Under Home's title row
    sits the discussion composer as a card (radius 10, a hairline border, the composer's own field
    and control row): Comment and Ask, the model and effort, Refine and the chosen project's `$`
    skills, prompt "Start a discussion…". The **first control of its row** is the project: a compact
    borderless 22 px pop-up with the folder glyph, the project's name (cut with an ellipsis at
    220 px, its folder as the tooltip) and a chevron, reading **Choose project** in a new window.
    Its menu (the shared `MenuPopup`) lists every loaded project in the sidebar's order as radio
    items, the chosen one checked, then after a separator **Open project…**, which runs Add project
    (the sidebar then selects the added project, which shows its page, item 77). There is no
    Recent section and no "No project" entry. Without a project the field still takes text, Send
    is disabled and a quiet caption beside it (also its tooltip and accessible description) says
    "Choose a project to send"; choosing a project moves the text into that project's composer.
    Choosing in the menu stays on Home. Each project keeps its own unsent start text: the core's
    unposted project draft (the first unposted one `list_drafts` returns, else a new
    `start_chat_draft`), so it survives navigation and restart; which project was chosen does not
    survive a restart. Agent mode is offered only where the core says so
    (`ComposerState.agent_mode_available`, false in a project discussion until creation proposals,
    T6); a saved Agent choice stays listed. Posting opens the new discussion on its project page (item 78).
    _Departures:_ Codex and Claude Code put a "No folder" entry first; a project discussion needs
    a project, so the menu has none. No keyboard shortcut opens the menu (none requested while the
    core is unfinished). Native app: no Home composer (adoption in SPEC-011).
77. **A project's page: Home scoped to the project** (2026-10-08, SPEC-014 D11, REQ-076.5). Choosing
    a project row in the sidebar (not one of its specifications) selects it with the sidebar's
    selection highlight, chooses it in Home's composer and shows its page in the content column:
    the project's name as the title (its folder as the tooltip) with **New specification…** (the
    existing Add specification dialog, for this project), the start composer with this project
    chosen, and **Discussions**: the project's open discussions from the core's inbox limited to
    the project (`discussion_inbox(project)`, its project discussions and its specifications'
    discussions in the core's order, what needs the person first), in Home's row component with
    Show all N and "No open discussions in this project" when there are none. Choosing another
    project in the page's composer menu shows that project's page; the Home row returns to Home
    and keeps the composer's last project. The title bar names the project, as before. _Replaces_
    the project placeholder (name, folder and specification count) that a selected project showed;
    its recovery summary stays under the title. While the catalog is read again the composer keeps
    its card's height and says nothing rather than "Choose project" for a moment.
    _D13:_ rows keep their owner and attention fields; nothing about other people is shown.
78. **Project discussions open on their project page** (2026-10-08, SPEC-014 T5, REQ-079.2,
    REQ-078.3). A project discussion's thread takes the project page's whole width, as the
    Discussions view's thread column does for a specification: **Back to <project>** in a bar on
    top, then the standard thread (title with Rename, Copy, Open in window, Archive or Unarchive,
    Delete, the 720 px text measure, find, the transcript and its composer with Comment and Ask).
    Posting from the start composer, a row of the project page, a row of Home's Waiting for you
    and an Agent Status row all open it there (previously such a row opened nothing). The thread's
    selection is the window's discussion selection keyed by owner, so it is kept while Home or
    another page is shown. A project discussion also opens in its own window. The discussions
    state, drafts and composer sessions are keyed by owner (`DiscussionOwner`) instead of a
    specification; the composer reads its send gating, skills, refinement and validation for the
    owner, and only a specification's composer follows its editing queue. _Not built:_ a project
    discussion's window does not close itself when its project is closed (a specification's does;
    done in item 81); a project page's list has no Resolved filter. Escape does not leave the thread (the composer
    uses Escape). Focused validation, from `desktop/`:
    `npx vitest run src/features/home src/features/composer src/features/discussions`; on screen:
    `node scripts/e2e/run.mjs home project-discussions`.
79. **Codex models are ready when the app opens** (2026-10-08, SPEC-014 D12, overriding SPEC-008
    REQ-057.5 for the desktop app). The host starts one model discovery after the workbench opens
    (also after Retry and Start fresh), on the core's external lane; quitting cancels it. Every
    window adopts that result through `latest_agent_setup`, waiting while it runs ("Loading
    models…") without starting a provider process of its own, and a window opened later reads it.
    So the first composer shows the models instead of a "Choose model" step. A Codex that cannot
    start shows its reason in the composer as before; Refresh models stays a manual action and its
    result becomes the one later windows read. Swift discovers when a composer appears. The same
    change makes every core path judge the executable discovery resolves: a saved Codex app path
    whose version an update replaced no longer reads "Codex is unavailable" while the models list
    loads. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core launch_discovery`,
    from `desktop/` `npx vitest run src/features/composer`.

80. **Creation proposals are cards and a modal review** (2026-10-08, SPEC-014 T8, REQ-080.5,
    REQ-081.3). No Swift reference exists (the native app refuses project discussions), so this
    reuses the existing review language rather than improving on it. A project discussion's
    proposed specifications are one-line cards in the suggestions region (item 43): title, revision, file
    count and state, with Review (bordered, Pending) or Show (borderless, decided).
    Review is the modal panel of item 44 at 1000 x 720: header (title, revision, state, short
    identity) and the agent's rationale, the proposed files in a list grouped like the document
    switcher beside the chosen file as Read or Source, then for a Pending proposal an editable
    folder name under the discovery root with the core's destination check (resolved path, parent
    folders, conflict naming the folder; the field shares Add specification's styles). Create
    specification (prominent) is enabled only from a current plan; Reject and Close sit beside it.
    After Create the window selects the new specification at `requirements.md` (else its first
    Markdown file) with the moved discussion selected in its list. Decided proposals stay read-only
    cards. Focused validation, from `desktop/`: `npx vitest run src/features/review`; on screen:
    `node scripts/e2e/run.mjs creation-review`. Item 81 is not used.

81. **Review fixes: own posts are read, project discussion windows close, Read | Source in View**
    (2026-10-09, batch review). (a) The core counts the author's own message or correction as read
    when it is posted, in the posting transaction, unless an unseen agent reply is waiting (then the
    acknowledgement stays behind it), so the rail, the inbox and the tabs no longer show a person's
    own post as unread; the interface's read marking is unchanged. (b) A project discussion's
    window closes when its project is closed, as a specification discussion's does: the window asks
    the complete catalog whether the discussion's owner (a specification, or an opened project) is
    still in it (`useOwnerRegistered`); its drafts are saved on page hide as before. (c) The View
    menu lists **Read** and **Source** first (current mode checked, Ctrl+1 and Ctrl+2) so the mode
    stays reachable below 660 px, where the Read | Source control leaves the bar; it is listed at
    every width, like the macOS View menu, so no width measurement leaves the stylesheet. The Git
    dialog's backdrop was checked too: it is the shared modal sheet and dims the page (dark and
    light, from the footer and the project menu; the `repository` scenario asserts it). Focused
    validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --test discussion_rules`, from
    `desktop/` `npx vitest run src/app src/ipc src/features/discussions`; on screen,
    `node scripts/e2e/run.mjs toolbar repository project-discussion-window`.

82. **Sharing in the title bar, the Share and Join dialogs, attributed discussions** (2026-10-10,
    SPEC-009 revision 2026-10-10, WP-D, D10 to D13; the Swift app has no counterpart yet). (a) A
    group before the agent status: for a local specification with Collaboration on a bordered
    small **Share** button (a person glyph, because the vendored icon set has no share glyph and
    nothing is hand-drawn), with the avatar row while it is shared (22 px circles overlapping by
    6 px, a dot on connected people, the tooltip `‹Name› · viewing ‹file›`, the person in the
    accent color); for a joined specification `Shared by ‹host›` with the link state, the avatar
    row, **Reconnect** and **Leave**. Nothing is drawn for a specification that is neither, so the
    single-user bar is unchanged. The bar is already full at the default 890 px column, so the
    group is compact and gives way in the narrow-window order of improvement 73. Host: the avatar
    row shows the people with access (the host alone as themselves), the Share label goes below
    960 px (icon only, named by `aria-label`), the avatar row below 820 px, and two or more avatars
    take the room of Read | Source between 820 and 1000 px (the View menu keeps both). Guest: other
    people's avatars go below 1100 px; below 1000 px the host's name (a tooltip keeps it), the
    state label of a healthy link (the dot stays) and the Reconnect and Leave buttons (one menu
    holds them) go. (b) **Share "‹specification›"** is the shared modal
    sheet at 520 px with a scrolling body; **Stop sharing** acts at once, without a
    confirmation. In a Secured share **Admit** stays disabled
    until **Show code** was used and the code shows with `Do these codes match?`; the core
    decides, the sheet only reads `needs_code` and `comparison_code`. Join mode is chosen at the
    first share and shown read-only afterwards because the core does not change it for a running
    session. (c) **Join a shared specification** (File menu with Ctrl/Cmd+Shift+J, the command
    palette, and a borderless button in Home's heading while Collaboration is on) searches nearby
    only while it is open and asks `join_status` only while a join is in progress. (d) Message
    authors read `You`, `‹Name›`, `‹Agent›` for the own agent and `‹Agent› · ‹Name›'s agent` for
    another person's; a joined specification's message says **Sending…** or **Not sent** after its
    time (the text shares the renderer's time element, so the shared renderer stays unchanged).
    **Not sent** has no Retry yet: the core exposes no retry command for a refused message. A
    Viewer of a joined specification sees a short note instead of every composer and
    new-discussion control. Focused validation: from `desktop/` `npx vitest run
src/features/collaboration src/features/discussions src/features/settings`; on screen
    `node scripts/e2e/run.mjs share share-join`.
83. **Different code is a warning under the title bar; the checkout link is in the sidebar footer**
    (2026-10-10, SPEC-009 D16, WP-G; no Swift counterpart). The title bar has no room for a
    sentence, so a shared or joined specification whose people work from different code shows a
    dismissible warning `InlineNotice` under it (`Different code: ‹Name› is on ‹branch› @‹commit›
· you are on …`) with an info icon saying why it matters and that nothing is blocked;
    dismissing hides that wording until the divergence changes. Avatar tooltips add
    `‹branch› @‹commit›` and `uncommitted code changes`. A joined specification's app-owned folder
    has no Git control, so the sidebar footer shows its linked checkout's branch in that place, or
    **Link your checkout…**; its menu lists the local projects of the host's repository first,
    then **Choose folder…**, and shows the linked path with **Unlink**. Nothing is drawn when
    nothing is shared or the host shares no repository. The core decides what matches; the
    interface words it (`codeContextModel.ts`). Focused validation: from `desktop/` `npx vitest
run src/features/collaboration`.
    _The footer's Link your checkout…, Choose folder… and Unlink are superseded by improvement 88:
    the checkout is linked by itself and the footer offers the fix for a missing one._

84. **Optional providers, one icon toggle for Read and Source, round Send** (2026-10-11,
    SPEC-010 increment 2, E14). (a) Settings → Agent lists each provider as a bordered section
    (Zed's and Cursor's per-provider layout): name, state with version, the on switch; while it
    is on, a Program row (the path on one line, **Find automatically** or **Reset to automatic**,
    **Choose…** opening the native file dialog, an info popover) and a Models row; a warning
    notice carries sign-in or install guidance. Both providers look alike and either can be off.
    (b) The title bar's Read | Source segmented control is **one** toolbar icon toggle that shows
    the view it switches to (the source icon in the rendered view, the preview icon in the source
    view), as VS Code's preview toggle does. It is named by the action ("Show source", "Show
    rendered document"), carries `aria-pressed` while the source is shown and has that tooltip.
    Its two icons are drawn inline (`app/ReaderModeIcon.tsx`, 16 unit grid, 1.25 stroke,
    `currentColor`) because the vendored Phosphor set has no matching glyphs; the View menu keeps
    Read and Source with their shortcuts. (c) Home's sidebar row uses Phosphor's `House`
    (vendored now, replacing the start-page stand-in of improvement 65). (d) In the composer,
    Send and Stop are round 19 px primary buttons (as tall as the small pop-ups; superseded by the
    settings and composer alignment: Send is the prototype's 28 px rounded square and Stop a
    labelled small button), Refine is a
    small bordered button with a sparkle. Keyboard behavior is unchanged. Focused validation:
    from `desktop/` `npx vitest run src/features/settings src/features/composer src/app`; on
    screen `node scripts/e2e/run.mjs agent-providers`.
    _Part (b), the one-icon Read and Source toggle, is superseded by improvement 85: the document bar has the Read | Source control again._

85. **The redesign: one navigator, the document, a Discussions panel** (2026-10-11, SPEC-015,
    `.specs/SPEC-015-desktop-app-redesign/`, prototype `design/v1-redesign/`). Replaces items 56
    (inline card), 67 (two views), 71 and 72 (rail) and parts of 66 and 84. Windows and Linux; the
    native macOS app adopts it later.
    - _Layout._ See Window layout: navigator, document, panel; pin, hover-open, width priority
      (document at least 560 px), saved pins and widths. Settings is a full page over the window.
    - _Navigator._ Quiet rows, one state mark, no document rows, project `…` menu, collapse all.
      Ctrl+B toggles it and Ctrl+Shift+F searches projects (the Ctrl+Alt shortcuts are gone, Q4).
    - _Bars._ Title bar: navigator toggle, app menu, breadcrumb and switcher (Ctrl+P), search to the
      palette (Ctrl+K), agent status, sharing, panel toggle (Ctrl+Shift+D). Document bar: tabs, the
      Documents pop-up, pointer-mode control, Read | Source, zoom, View.
    - _Discussions panel._ One list (Needs you, Open, Archived; status and place filters), rows of at
      most two lines with the agent state in words, a thread that slides in with Back (Escape) and
      Expand, and a `…` menu with the three agent modes, Archive all and Edit history. No separate
      agent tab (D3). Status is coloured text and at most one dot per row; unread is a bolder title.
      Archive and Unarchive (2026-12-27, user: the common words, and no need to open a discussion
      first; before, Resolve and Reopen) is also an icon button on the hovered row, in the place of
      its time or status, so rows at rest stay as they were.
    - _Comment anywhere._ Pointer mode with C, A, E (D9), a selection bar, a floating composer with
      Alt+1/2/3 to switch mode, and avatar pins with a quiet tint and underline on the passage. No
      gutter plus, no inline card.
    - _Review._ J and K step through changes, A and R accept or reject the focused one; the decision
      is held 5 seconds with Undo (Ctrl+Z) because the core has no revert.
    - _Agent work._ Each reply starts with a collapsible work line (provider-reported steps only,
      elapsed time while running), questions stack vertically with number keys, `@agent` always
      means your own agent, and One session mode shows its place in line in rows and the composer.
    - _Reader._ The overview track replaces the scroll bar; reading font, size, width and spacing
      are settings (15 px, 1.6 by default); reading positions of the last 200 documents survive
      restarts and feed Home's Continue.
    - _Home._ The start composer always addresses the agent (D6), then Needs you, Working, Continue,
      Shared with you.
    - _Visual system._ Margin tokens, text roles at 4.5:1 or more, UI text at least 12 px, tooltips
      after 500 ms, motion tokens (see Colors, Elevation and layers, Motion).
    - _Not built yet:_ the sharing interface (REQ-093) and auto-accept per person.
    - _Verification._ Real-window scenarios `navigator`, `toolbar`, `discussions-panel`, `discussions`,
      `comment-anywhere`, `review`, `reader`, `settings-page`, `settings`, `home`, `one-session` and
      `project-discussions` (`node scripts/e2e/run.mjs <scenario>` after `pwsh scripts/run-desktop.ps1
-BuildOnly`); from `desktop/` `npx vitest run src/app src/features/discussions
src/features/reader src/features/review src/features/home src/features/settings`.
      Documentation was written from the merged code and the requirements; screenshots of every state
      were not re-captured for this entry.

86. **The guest's title-bar control is one trigger with a popover** (2026-10-15). Replaces the guest part
    of item 82 (`Shared by ‹host›`, the link state, the avatar row, Reconnect and Leave side by side).
    - _Trigger._ One small bordered button: the host's avatar, the host's label as the host gave it
      (truncated with an ellipsis), the link state only while it is not Connected (Connecting…,
      Reconnecting… and Paused tinted like a warning, Left and Sharing ended grey), the other
      people as the title bar's overlapping avatars, and a chevron. Its `aria-label` and tooltip
      keep `Shared by ‹host label› · ‹state› · You are a ‹role›`.
    - _Popover._ The people popover's surface: the host's full label with the link state on the
      same row, the people with their role and the file they view, and Reconnect and Leave where
      the link state offers them. Escape, a press outside or the trigger closes it.
    - _Checkout detail._ A row's code part is the branch and how its commit compares with the
      host's: `2 commits ahead`, `1 commit behind`, `2 ahead, 1 behind` as the core counted them
      with Git (2026-10-15), `different commit` when it could not count them (a commit this
      device's repository does not hold, unrelated histories, no linked checkout), `same as host`;
      the host's own row has none. The commit hash stays in the row's tooltip.
    - _Reconnect._ Also an accent-tinted button beside the trigger while the link is paused or the
      person left, because it is the one action that needs a quick click. Leave only lives in the
      popover.
    - _Narrow bar._ Below 1000 px Reconnect is its icon; below 820 px the host's name and the other
      people go; below 760 px the state label goes and its dot stays. The name shrinks with an
      ellipsis before the bar overflows. The Reconnect and Leave
      menu of item 82 is gone.
    - _Verification._ From `desktop/` `npx vitest run src/features/collaboration`; real-window
      scenario `share-join` (`node scripts/e2e/run.mjs share-join` after `pwsh scripts/run-desktop.ps1
-BuildOnly`). Not captured in the real app yet: the trigger in light appearance and at narrow widths.
      _"No linked checkout" in the checkout detail now means no checkout of the host's repository
      was found or chosen (improvement 88)._

87. **Another person's code menu** (2026-10-15). A people row (the host's people popover, the
    guest's popover) and an avatar popover give each other person whose branch or commit is known
    a "…" menu button at the row's end, after the role.
    - _Button._ The small borderless MenuButton with the `more` icon, `Actions for ‹name›`. It
      takes a fixed slot in every row, so rows keep their columns; it is transparent until the row
      is hovered or has keyboard focus, or its menu is open, and always visible without hover
      (touch). A right-click on the row opens the same menu. In an avatar popover it sits beside
      the name.
    - _Entries._ Open ‹branch› in new worktree… (first: it never touches the current checkout),
      Switch to ‹branch›, a separator, Copy branch name, Copy commit hash. A detached HEAD shows
      Open commit in detached worktree…. A guest without a linked checkout sees Link your
      checkout… in place of Open and Switch. Labels wrap rather than clip in the menu.
    - _Unavailable._ Every entry stays in place; one that cannot work is disabled and its tooltip
      says why in a short sentence ("You have uncommitted changes", "Their commit isn't in your
      repository", "Trust your project to use Git with it"). A caution on an enabled entry ("Their
      branch is not on the remote") uses the same tooltip. While the core is asked about the
      checkout (on opening only), Open and Switch say "Checking your checkout…".
    - _Running._ Open and Switch run in a small dialog titled `Open ‹branch›` / `Switch to
‹branch›` with the person, branch and project as subtitle, the Git dialog's progress line and
      Cancel; a stop is an inline notice with Close. Open continues in the Git dialog's worktree
      sheet; for a commit the sheet's Source branch row reads Source commit with the short hash in
      the monospace face, and Detached HEAD is not offered (a commit is detached unless a branch is
      named).
    - _Verification._ From `desktop/` `npx vitest run src/features/collaboration
src/features/repositories`; real-window scenario `share-join` opens the guest's menu on the
      host's row (Link your checkout… and the Copy entries) and screenshots it in light and dark
      (`.build/e2e/share-join/guest/04e-…`, `12-…`, `13-…`). Escape closes the menu, then (after
      dismissing the button's focus tooltip) the popover, the focus back on the trigger. Not
      captured in the real app: the host's menu with a guest's checkout, the Open and Switch
      dialogs, and the worktree sheet on a commit.
      _Entries, Unavailable and Running are superseded by improvement 88: the menu lists the ways
      of the match flow, a guest without a checkout sees its fix (Add your checkout…, Trust
      ‹project›, Use ‹project›), nothing is asked of the core when it opens, and the worktree sheet
      has no commit variant any more. The button and its slot are unchanged._

88. **Match another person's version** (2026-10-15, SPEC-009 D16; no Swift counterpart). Getting
    onto the code someone else in a shared specification is on took a link step, a folder
    choice and a Git dialog. Now it is one button, and the checkout is found by itself.
    - _Which checkout._ The core's code watch (`collaboration::local_code`) holds this device's
      side in memory: the checkout a joined specification's agents read, its worktrees, whether
      the repository has a remote, and an agent at work. A guest's checkout is linked by repository
      identity (the smallest root commit) when exactly one trusted opened project matches; several
      ask for a choice, an untrusted one asks for trust, none asks for Add your checkout…. Path
      and URL are never shared, so identity is the only safe match; a guess between several
      checkouts could point agents at the wrong code, so it is not made. The sidebar footer
      words it (`checkoutLabel`) and its menu offers the same fixes.
    - _The ways and the default._ `matchPlan` reads only that held state, so building a menu or
      the warning starts no Git process:

      | Situation                                                              | Default                                                     | Also listed                                                                                  |
      | ---------------------------------------------------------------------- | ----------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
      | A worktree of yours is on their commit, or has their branch            | Use your worktree ‹name› (moved forward when needed)        | new worktree                                                                                 |
      | Guest, clean checkout, no agent, other branch                          | Switch to ‹branch›                                          | new worktree                                                                                 |
      | Guest, clean checkout, on a branch of their branch's name              | Update your ‹branch› (fast-forward only)                    | new worktree                                                                                 |
      | Guest with uncommitted code changes or an agent at work                | Open in new worktree                                        | Switch / Update disabled with the reason                                                     |
      | Host (its branch is everyone's)                                        | Open in new worktree                                        | Switch with the caution "Everyone in the shared specification will see it on the new branch" |
      | Detached HEAD the repository lacks, or a missing commit without remote | none: disabled with the reason                              | Copy entries                                                                                 |
      | No checkout (guest)                                                    | the fix: Add your checkout…, Trust ‹project›, Use ‹project› | Copy entries                                                                                 |

      A worktree that already fits is preferred because it changes nothing; a new worktree is the
      safe fallback because it never touches the current checkout.

    - _Specification folders._ Uncommitted changes inside the specification roots never decide the
      way. Before a switch or a move forward the core reports what would come along
      (`repository_switch_carry`): changes outside the roots stop it; changes inside them come
      along when both commits have the same files there, and any file their version changes stops
      it by name. Nothing is stashed, reset or overwritten, and Git's own refusal stays the last
      guard. The confirmation says when specification changes came along.
    - _Running._ The window has one flow (`matchVersionStore`), started by the warning or any
      person's menu and run by the warning under the title bar, in a small dialog with the
      operation progress line and Cancel. It fetches only when the commit or a branch at it is
      missing and a remote exists. Stops are sentences with the resolution ("Their branch isn't
      on the remote. Ask them to push it."), and one a new worktree avoids offers Open in new
      worktree. Success turns the warning into an information notice: "You're on feature/x, same
      as Ana." with Switch back (the previous branch, or on a guest the previous checkout linked
      again) and Show worktree when it is in another worktree.
    - _Warning._ The Different code warning has the split button Match ‹host›'s version on a guest
      whose commit differs from the host's; its arrow lists every way. Icon, text, buttons and
      dismiss share one centre line.
    - _Read-only copy._ A local specification inside the guest's linked checkout with the joined
      specification's folder name is the host's specification on the host's code (`SharedCopy`).
      The document bar shows **Read only** after the tabs with a tooltip naming the host; agent
      edits are unavailable (`SharedSpecificationCopy`) and accepting or applying a suggestion is
      refused by the core (`Conflict`). Not enforced: edits outside Peer Spec, Git operations, and
      copies in other checkouts of the repository. The copy is read only as long as the link
      holds, also in a checkout linked by itself before any match.
    - _Removed._ Link your checkout…, Choose folder… and Unlink; the person checkout dialog; the
      worktree sheet's commit variant; the Tauri commands `shared_checkout`,
      `suggested_replica_checkouts`, `unlink_replica_checkout` and `repository_commit_preview`
      (internal to the app; added: `repository_switch_carry`, `fast_forward_repository_branch`,
      `shared_copy`).
    - _Verification._ From `desktop/` `npx vitest run src/features/collaboration
src/features/repositories src/components`; real-window scenarios `match-version` (warning,
      the ways, the confirmation, Switch back, the Read only marker; dark and light) and
      `share-join` (`node scripts/e2e/run.mjs match-version share-join` after `pwsh
scripts/run-desktop.ps1 -BuildOnly`). Not captured in the real app: a stop, the worktree and
      Use routes, Show worktree, the host's menu, and the footer's fixes.
89. **Files without a preview and the saved editor follow Windows** (2026-10-09, reader parity with
    `ExternalFileOpenButton`). A file the reader cannot preview shows the Swift screen (file icon, name,
    "Peer Spec can't preview this file.", prominent **Open in native app**) beside **Reveal in
    Explorer**; it always uses the file's system association and never the saved editor, as on
    macOS, and showing a file launches nothing. Departures: Swift's Open split button and its menu
    (installed editors, **Other application…**, **Use default application**) have no Windows
    equivalent to enumerate, so the saved
    editor is chosen in Settings > General > Editor (**Choose…**, the native file dialog filtered to
    `.exe`, through the same `choose_program_file` dialog as a provider program; **Use default**) and is used by **Open in editor** and clicked file citations. There is
    no one-shot "other application" choice and no HTML-in-browser special case: Windows associates
    `.html` with the browser. The host starts the editor with the document's path as its only
    argument, outside the application job like every other open (`external_launch.rs`), and
    re-checks that it is still a startable `.exe`. Focused validation: `npx vitest run
src/features/reader/UnsupportedFileView.test.ts src/features/reader/useExternalOpening.test.ts`
    from `desktop/`, `cargo test -p peer-spec-desktop`; on screen: `node scripts/e2e/run.mjs
other-files`.

90. **An inline agent response timeline** (2026-11-08). Commentary stays between commands and
    other work while the turn runs. Commentary separates collapsed groups of consecutive internal activities, following the T3
    adjacent-work pattern. Each group has a native count disclosure; commands inside retain their
    own compact Running a command / Ran a command disclosure. Both choices survive live updates,
    regrouping and settlement. Cooking is status text. Full commands and retained metadata stay
    inside their own details. Steering shortcuts live in the empty field’s placeholder and
    disappear when typing starts. Internal traces remain owner-only in shared discussions. Stable core step identities preserve disclosures, focus and selected text
    when earlier commentary is inserted. Each subagent has a row (2026-12-29):
    name, what it does now, time, opening into its own steps. Each row stays where the agent started it,
    live and settled, and rows started together read as one small table. Nothing already shown moves: a message
    also stays where it began when work follows it. Rejected: rows kept below the newest work (every
    finished message jumped above them), a bar above the composer
    (takes space from writing), columns and a time axis (too narrow for commands), everything
    expanded (buries the answer) and a separate side chat (hides the work behind a click). Its state is an
    explicit observation, with no implied completion from the parent. This follows the compact inline
    activity pattern of [T3 Code](https://github.com/pingdotgg/t3code/blob/main/apps/web/src/components/chat/MessagesTimeline.tsx)
    and [OpenCode](https://github.com/anomalyco/opencode/blob/dev/packages/session-ui/src/tools/tool-renderer.tsx)
    while keeping Peer Spec's exclusion of raw command output. Focused checks are listed under
    [Work display](../docs/features/agent-and-proposals.md#work-display-and-failure-guidance-in-the-desktop-app).

91. **A fork starts at an answer** (2026-12-29). **Fork from here** is a branch button in the hover row of
    every agent answer, beside Copy, because the answer is the point the person goes back to. The fork
    opens in place of the thread with its message box focused. A line after the copied messages names the
    original; since that line scrolls away, the thread's bar has the same branch icon as a button, and
    lists show it before the title, where source and fork can read alike. Rejected: an action on the whole
    discussion (it hides which point is meant), a choice of name or point in a dialog (a step before every
    fork), a tree of forks in the list (side chats already nest there, and a fork is a discussion of its
    own) and a split view (the panel is too narrow for two threads).

## Implementation map

| File                                          | Role                                                                                                                                                       |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/theme/tokens.css`                        | Color, type, spacing, radii, layout, motion tokens; light, dark, system; reduced motion                                                                    |
| `src/theme/platform.css`, `platform.ts`       | Per-OS font stack and focus ring; `applyPlatform(root, userAgent)`                                                                                         |
| `src/theme/appearance.ts`, `useAppearance.ts` | Preference (system, light, dark) and `data-theme`                                                                                                          |
| `src/components/*.tsx`                        | Button, IconButton, MenuButton, PopUpButton, SegmentedControl, Switch, InfoButton, SelectableList and ListRow, SplitView, Toolbar, InlineNotice, Separator |
| `src/components/icons/`                       | `Icon` and the meaning-to-glyph map; vendored Phosphor geometry and licence                                                                                |
| `src/components/localTime.ts`                 | Local calendar days, "Yesterday" and short dates for every relative time, with formatters built once; `useMinuteClock.ts`, the window's one minute clock   |
| `src/app/`                                    | Shell: `App`, `TitleBar`, `DocumentBar`, `SpecificationSwitcher`, `windowLayout`, `useWorkspaceLayout`, `RegionDivider`, `WindowControls`, `windowChrome`  |
| `src/features/discussions/`                   | The Discussions panel (list and thread), thread, transcript markup, row agent status, dialogs, anchors (improvement 85)                                    |

| `src/features/composer/` | The composer: session (draft autosave, send, refinement), text input with skill mentions and popup, model controls, drafts of a specification (T3.2) |
| `src/features/home/` | Home: the specification chip, the window's Home composers, the view shown while nothing is selected (2026-10-08) |
| `src/features/agent/` | Agent runs in the composer: run line, details and enforcement matrix, question form, steering, retained action, notification bell (T3.3) |
| `src/features/review/` | Proposal review: the discussion's shared review model, suggestion cards, the shared diff block, the full review panel (T4.1) |
| `src/features/recovery/` | Recovery blockers: the window's shared blocker store, wording and request mapping, the notices, confirmation and catalog badge (T4.2) |
| `src/features/editing/` | Editing coordination: the shared activity model, the Activity popover and its options, receipt, queue badges, the shared Agent mode control (T3.4) |
| `src/components/Gallery.tsx` | Non-routed gallery in the workbench layout; dev URL `/src/components/gallery.html` |

The shell uses the design tokens directly; the old alias tokens are gone. `main.tsx` applies the
platform layer (`data-platform`) before the first render.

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

The Windows comparison used CEF, dark appearance and 125 % scaling. It covered the projects list, breadcrumb, caption buttons and More menu. The header, rows, Show more action and footer followed the Swift layout.

**TODO, open:**

- The CEF window painted nothing on this machine (a Chrome-style browser that never attached its
  page; with the Alloy style, a page that never painted). The comparison used two
  local, uncommitted changes: the Alloy runtime style and `--disable-gpu`. That needs its own
  investigation and a decision.
- Not captured in the real app: light appearance (checked only in Chromium on the development
  page), narrow widths, hover and focus states, the search row, maximize and snap behaviour;
  macOS and Linux entirely. Windows Snap layouts on the maximize button are not available with
  drawn caption buttons.

Tokens and components are covered by Vitest component tests (keyboard selection, popover,
splitter and pane collapse, notice roles, theme switching, shortcut spelling). The visual comparison against the screenshots is a
manual check on the gallery (`/src/components/gallery.html` in development, or the same page in the
packaged app); see the T2.6 status in `.specs/SPEC-008-tauri-desktop/tasks.md` for what has been
verified on which OS.
