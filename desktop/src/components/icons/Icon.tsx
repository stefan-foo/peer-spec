/**
 * The interface's icons by meaning. Screens name what an icon stands for (`"search"`,
 * `"discussions"`), never a glyph, so the set can be swapped here alone. The glyphs are Phosphor's
 * (vendored in `phosphor.ts`), chosen for their closeness to the SF Symbols of the native app
 * (desktop/DESIGN.md, Icons). Each entry names the SF Symbol it stands in for.
 */
import type { ReactElement } from "react";

import { type PhosphorName, phosphorGlyphs } from "./phosphor";

/** The Phosphor glyph for each meaning, with the SF Symbol of the native app it replaces. */
const glyphs = {
  // Window and navigation
  sidebar: "SidebarSimple", // sidebar.left
  search: "MagnifyingGlass", // magnifyingglass
  more: "DotsThree", // ellipsis
  add: "Plus", // plus
  remove: "Minus", // minus
  close: "X", // xmark
  clear: "XCircle", // xmark.circle.fill
  disclosure: "CaretRight", // chevron.right, outline disclosure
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
  // Home is a house (Phosphor `House`, SF `house`). `House` is not vendored yet and its paths may
  // only be copied unmodified from the package (see phosphor.ts), so the start-page glyph stands
  // in until it is: change this entry to "House" after vendoring it.
  home: "NotePencil",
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
  appearance: "Palette", // paintpalette
  storage: "HardDrive", // internaldrive
  selected: "CheckCircle", // checkmark.circle(.fill)
  unselected: "Circle", // circle
  desktop: "Desktop", // desktopcomputer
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
    >
      {(filled ? glyph.fill : glyph.regular).map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}
