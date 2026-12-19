/**
 * The interface's icons by meaning. Screens name what an icon stands for (`"search"`,
 * `"discussions"`), never a glyph, so the set can be swapped here alone. The glyphs are Phosphor's
 * (vendored in `phosphor.ts`), chosen for their closeness to the SF Symbols of the native app
 * (desktop/DESIGN.md, Icons). Each entry names the SF Symbol it stands in for.
 */
import type { ReactElement } from "react";

import { type PhosphorGlyph, type PhosphorName, phosphorGlyphs } from "./phosphor";

import "./Icon.css";

/** The Phosphor glyph for each meaning, with the SF Symbol of the native app it replaces. */
const glyphs = {
  // Window and navigation
  sidebar: "SidebarSimple", // sidebar.left
  panel: "SidebarSimple", // mirrored sidebar for the right pane
  dictate: "Microphone", // mic
  search: "MagnifyingGlass", // magnifyingglass
  more: "DotsThree", // ellipsis
  add: "Plus", // plus
  remove: "Minus", // minus
  close: "X", // xmark
  clear: "XCircle", // xmark.circle.fill
  disclosure: "CaretRight", // chevron.right, outline disclosure
  back: "CaretRight", // chevron.left: the disclosure chevron drawn mirrored
  disclosureExpanded: "CaretDown", // chevron.down
  breadcrumbSeparator: "CaretRight", // chevron.right
  popUp: "CaretUpDown", // chevron.up.chevron.down
  menu: "CaretDown", // chevron.down of a menu button
  check: "Check", // checkmark
  // Catalog
  project: "Folder", // folder
  specification: "FileText", // doc.text
  file: "File", // doc
  document: "FileText", // doc.text
  unavailable: "FileDashed", // doc.badge.ellipsis
  image: "Image", // photo
  archive: "Archive", // archivebox
  branch: "GitBranch", // arrow.triangle.branch
  refresh: "ArrowClockwise", // arrow.clockwise
  // Toolbar
  discussions: "Chats", // bubble.left.and.bubble.right
  discussion: "Chat", // bubble.left
  inlineDiscussion: "ChatText", // text.bubble
  home: "House", // house
  rename: "PencilSimple", // pencil
  delete: "Trash", // trash
  copy: "Copy", // doc.on.doc
  openExternally: "ArrowSquareOut", // arrow.up.forward.square
  reopen: "ArrowUUpLeft", // arrow.uturn.backward
  revert: "ArrowUUpLeft", // arrow.uturn.backward, undo an applied suggestion
  undo: "ArrowUUpLeft", // arrow.uturn.backward, undo your own change
  redo: "ArrowUUpLeft", // arrow.uturn.forward: the undo arrow drawn mirrored
  attached: "Link", // link
  unattached: "LinkBreak", // link.badge.plus
  question: "Question", // questionmark.bubble, an agent question waiting for an answer
  review: "PencilSimple", // pencil, a suggestion waiting for review
  person: "User", // person.fill
  private: "Lock", // lock, a discussion visible only to you
  agent: "Sparkle", // sparkles
  activity: "ListBullets", // list.bullet.rectangle
  expand: "ArrowsOutSimple", // arrow.up.left.and.arrow.down.right, the panel grows
  collapse: "ArrowsInSimple", // arrow.down.right.and.up.left, the panel returns to its size
  zoomOut: "MagnifyingGlassMinus", // minus.magnifyingglass
  zoomIn: "MagnifyingGlassPlus", // plus.magnifyingglass
  pin: "PushPin", // pin, pin.fill
  send: "ArrowUp", // arrow.up
  parentElement: "ArrowUp", // arrow.up, select the element that holds the selection
  approvalAsk: "Lock", // lock, the agent asks before it acts
  model: "Cpu", // cpu
  accessEdit: "PencilSimple", // pencil, the agent edits your files directly
  // Settings
  settings: "Gear", // gearshape
  storage: "HardDrive", // internaldrive
  selected: "CheckCircle", // checkmark.circle(.fill)
  shown: "Eye", // eye
  hidden: "EyeSlash", // eye.slash
  // Notices
  information: "Info", // info.circle, info.circle.fill
  warning: "Warning", // exclamationmark.triangle.fill
  error: "WarningCircle", // exclamationmark.circle.fill
} as const satisfies Record<string, PhosphorName>;

/**
 * Meanings Phosphor's vendored set has no glyph for, drawn here as one stroked centre line on a
 * 16-unit grid with round caps and joins. `attach` is the composer's paperclip; `interact`, `select`, `area`, `shield` and `tweaks`
 * are the design bar's Interact, Select and Area tools, blocked-requests mark and Tweaks, and `variations` the selection
 * dialog's Variations (SPEC-024); `design` and `canvas` mark those files in document trees. The composer adds a plain question mark, a checked shield for
 * automatic review and an open lock for full access.
 */
const shieldOutline = "M8 1.8 13.2 3.6v4c0 3-2.1 5.3-5.2 6.6C4.9 12.9 2.8 10.6 2.8 7.6v-4Z";

const drawn = {
  phone: "M5 1.5h6a1.3 1.3 0 0 1 1.3 1.3v10.4a1.3 1.3 0 0 1-1.3 1.3H5a1.3 1.3 0 0 1-1.3-1.3V2.8A1.3 1.3 0 0 1 5 1.5Zm2 10.8h2",
  attach: "M10.6 4.6 5.4 9.8a1.4 1.4 0 0 0 2 2l5.5-5.5a2.8 2.8 0 0 0-4-4L3.4 7.8a4.2 4.2 0 0 0 6 6l4.4-4.4", // paperclip
  dockGrip: "M6 4h.01M10 4h.01M6 8h.01M10 8h.01M6 12h.01M10 12h.01",
  interact:
    "M6.2 8.8V3.7a1.2 1.2 0 0 1 2.4 0V7.2l3-.5a1.1 1.1 0 0 1 1.2 1.1l-.4 3.4a3 3 0 0 1-3 2.6H8a3 3 0 0 1-2.3-1.1L3.6 9.9a1.1 1.1 0 0 1 1.5-1.4Z", // hand.point.up: use the design as it runs
  select: "M3.4 2.4 13 6.6 8.8 8.2 7.2 12.4Z", // cursorarrow
  area: "M2.5 5V2.5H5M7 2.5h2M11 2.5h2.5V5M13.5 7v2M13.5 11v2.5H11M9 13.5H7M5 13.5H2.5V11M2.5 9V7", // rectangle.dashed
  shield: shieldOutline,
  sendForAnswer: "M4.8 4.8a3.2 3.2 0 0 1 6.4.2c0 2.3-3.2 2.5-3.2 4.6M8 12.5h.01", // questionmark
  approvalAutoReview: `${shieldOutline}M5.6 7.8l1.6 1.6 3.2-3.2`, // checkmark.shield
  accessReview:
    "M4 1.8h5.2L12.5 5v8.2a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V2.8a1 1 0 0 1 1-1ZM9 1.8V5h3.5M5.6 9.6l1.6 1.6 3.2-3.3", // checkmark.document: the agent's proposal waits for review
  accessFull: `${shieldOutline}M8 5.2v3.2M8 10.6h.01`, // exclamationmark.shield: full access, with a caution
  approvalFullAccess:
    "M7 7V4.5a3 3 0 0 1 6 0M4 7h7a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1ZM7.5 10v1.5", // lock.open
  tweaks:
    "M2.5 5h1.9m3.2 0h5.9M6 3.4a1.6 1.6 0 1 1 0 3.2 1.6 1.6 0 0 1 0-3.2ZM2.5 11h5.9m3.2 0h1.9M10 9.4a1.6 1.6 0 1 1 0 3.2 1.6 1.6 0 0 1 0-3.2Z", // slider.horizontal.3
  variations: "M2.5 5.5h7.5v8H2.5ZM5.5 2.5h8v8.5", // square.on.square: one of several alternatives
  design: "M2.5 3.5h11v9h-11ZM2.5 6h11", // macwindow: an HTML design
  canvas: "M2 2.5h5v4H2ZM9 9.5h5v4H9ZM7 4.5h3.5v5", // rectangle.connected.to.line.below: a canvas of screens
} as const;

/** The weight of the vendored glyphs once stroked: 24 of their 256 units, i.e. 1.5 of these. */
const drawnStrokeWidth = 1.5;

/** What an icon means. */
export type IconName = keyof typeof glyphs | keyof typeof drawn;

/** Props of {@link Icon}. */
export interface IconProps {
  name: IconName;
  /** Edge length in CSS pixels: 16 in toolbars and headers, 14 in rows, 12 in small controls. */
  size?: number;
  /** The filled weight, where the native app uses a `.fill` symbol (selected or severity states). */
  filled?: boolean;
}

/**
 * Phosphor's regular outlines are 16 units wide on the 256-unit grid; an 8-unit outline stroke in
 * the same color widens them to 24, the width of Phosphor's bold weight, which matches the
 * prototype's 1.6 px stroke at 16 px. The bold geometry itself is not vendored (desktop/DESIGN.md).
 */
const boldStrokeWidth = 8;

/**
 * Meanings drawn mirrored: the Discussions panel toggle is the sidebar glyph for the right pane,
 * Back is the disclosure chevron pointing left, and Redo is the Undo arrow turned forward.
 */
const mirrored: ReadonlySet<IconName> = new Set(["panel", "back", "redo"]);

/**
 * A decorative icon in the current text color. It is hidden from assistive technology: the
 * control or row around it carries the accessible name.
 */
export function Icon({ name, size = 16, filled = false }: IconProps): ReactElement {
  if (name in drawn) {
    return (
      <svg
        className="ps-icon"
        width={size}
        height={size}
        viewBox="0 0 16 16"
        fill="none"
        aria-hidden="true"
        focusable="false"
        stroke="currentColor"
        strokeWidth={drawnStrokeWidth}
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d={drawn[name as keyof typeof drawn]} />
      </svg>
    );
  }
  const glyph: PhosphorGlyph = phosphorGlyphs[glyphs[name as keyof typeof glyphs]];
  return (
    <svg
      className="ps-icon"
      width={size}
      height={size}
      viewBox="0 0 256 256"
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
      stroke={filled ? undefined : "currentColor"}
      strokeWidth={filled ? undefined : boldStrokeWidth}
      strokeLinejoin={filled ? undefined : "round"}
      data-mirrored={mirrored.has(name) || undefined}
    >
      {(filled ? (glyph.fill ?? glyph.regular) : glyph.regular).map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}
