/**
 * The interface's icons by meaning. Screens name what an icon stands for (`"search"`,
 * `"discussions"`), never a glyph, so the set can be swapped here alone. The glyphs are Phosphor's
 * (vendored in `phosphor.ts`), chosen for their closeness to the SF Symbols of the native app
 * (desktop/DESIGN.md, Icons). Each entry names the SF Symbol it stands in for.
 */
import type { ReactElement } from "react";

import { type PhosphorName, phosphorGlyphs } from "./phosphor";

import "./Icon.css";

/** The Phosphor glyph for each meaning, with the SF Symbol of the native app it replaces. */
const glyphs = {
  // Window and navigation
  sidebar: "SidebarSimple", // sidebar.left
  panel: "SidebarSimple", // mirrored sidebar for the right pane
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
  sourceText: "BracketsCurly", // curlybraces
  unsupported: "Question", // questionmark.square.dashed
  archive: "Archive", // archivebox
  branch: "GitBranch", // arrow.triangle.branch
  refresh: "ArrowClockwise", // arrow.clockwise
  // Toolbar
  discussions: "Chats", // bubble.left.and.bubble.right
  discussion: "Chat", // bubble.left
  inlineDiscussion: "ChatText", // text.bubble
  newDiscussion: "NotePencil", // square.and.pencil
  home: "House", // house
  rename: "PencilSimple", // pencil
  copy: "Copy", // doc.on.doc
  delete: "Trash", // trash
  reopen: "ArrowUUpLeft", // arrow.uturn.backward
  attached: "Link", // link
  unattached: "LinkBreak", // link.badge.plus
  question: "Question", // questionmark.bubble, an agent question waiting for an answer
  review: "PencilSimple", // pencil, a suggestion waiting for review
  showInDocument: "CrosshairSimple", // text.viewfinder
  person: "User", // person.fill
  agent: "Sparkle", // sparkles
  notifications: "Bell", // bell, bell.badge.fill
  activity: "ListBullets", // list.bullet.rectangle
  openExternally: "ArrowSquareOut", // arrow.up.forward.app
  zoomOut: "MagnifyingGlassMinus", // minus.magnifyingglass
  zoomIn: "MagnifyingGlassPlus", // plus.magnifyingglass
  outline: "TextIndent", // list.bullet.indent
  pin: "PushPin", // pin, pin.fill
  send: "ArrowUp", // arrow.up
  moveUp: "ArrowUp", // arrow.up; drawn upside down for moving later
  model: "Cpu", // cpu
  // Settings
  settings: "Gear", // gearshape
  storage: "HardDrive", // internaldrive
  selected: "CheckCircle", // checkmark.circle(.fill)
  desktop: "Desktop", // desktopcomputer
  lightTheme: "Sun", // sun.max
  darkTheme: "Moon", // moon
  shown: "Eye", // eye
  hidden: "EyeSlash", // eye.slash
  // Notices
  information: "Info", // info.circle, info.circle.fill
  warning: "Warning", // exclamationmark.triangle.fill
  error: "WarningCircle", // exclamationmark.circle.fill
} as const satisfies Record<string, PhosphorName>;

/** What an icon means. */
export type IconName = keyof typeof glyphs;

/** Every icon meaning, for the gallery and tests. */
export const iconNames = Object.keys(glyphs) as IconName[];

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
 * Meanings drawn mirrored: the Discussions panel toggle is the sidebar glyph for the right pane, and
 * Back is the disclosure chevron pointing left.
 */
const mirrored: ReadonlySet<IconName> = new Set(["panel", "back"]);

/**
 * A decorative icon in the current text color. It is hidden from assistive technology: the
 * control or row around it carries the accessible name.
 */
export function Icon({ name, size = 16, filled = false }: IconProps): ReactElement {
  const glyph = phosphorGlyphs[glyphs[name]];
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
      {(filled ? glyph.fill : glyph.regular).map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}
