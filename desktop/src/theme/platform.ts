/**
 * The operating system conventions the theme layer follows (platform.css). The design is the same
 * on every OS; this only selects the system font and the focus ring width.
 */

/** The desktop operating systems the app supports. */
export type Platform = "macos" | "windows" | "linux";

/**
 * The platform named by a user agent string. Returns `undefined` when none of the supported
 * systems is named, so the caller keeps the neutral system-ui theme instead of guessing.
 */
export function detectPlatform(userAgent: string): Platform | undefined {
  if (/Windows/i.test(userAgent)) return "windows";
  if (/Macintosh|Mac OS X/i.test(userAgent)) return "macos";
  if (/Linux|X11/i.test(userAgent)) return "linux";
  return undefined;
}

/** Writes `data-platform` on `root` for `userAgent`; removes it when the platform is unknown. */
export function applyPlatform(root: HTMLElement, userAgent: string): Platform | undefined {
  const platform = detectPlatform(userAgent);
  if (platform === undefined) {
    delete root.dataset["platform"];
  } else {
    root.dataset["platform"] = platform;
  }
  return platform;
}

/** The platform of this window, read once from the user agent. */
export const currentPlatform: Platform | undefined =
  typeof navigator === "undefined" ? undefined : detectPlatform(navigator.userAgent);

/**
 * A keyboard shortcut: the primary modifier (Cmd on macOS, Ctrl elsewhere) plus `key`, or with
 * `control` the Control key itself on every OS (Ctrl+Tab: Cmd+Tab is the macOS app switcher).
 */
export interface Shortcut {
  key: string;
  shift?: boolean;
  alt?: boolean;
  control?: boolean;
  /** With `control`: the primary modifier too, so Control and Command together (Ctrl+Cmd+F). */
  command?: boolean;
  /** A key pressed on its own, with no modifier (a function key such as F11). */
  bare?: boolean;
}

/** The name of a key on its own, as this platform's keyboard prints it: Return on a Mac, Enter elsewhere. */
export function keyLabel(key: string, platform: Platform | undefined): string {
  switch (key) {
    // The Delete key of a Mac keyboard is the backspace key.
    case "delete":
      return platform === "macos" ? "⌫" : "Delete";
    // A Mac keyboard names its Enter key Return.
    case "enter":
      return platform === "macos" ? "Return" : "Enter";
    case "tab":
      return platform === "macos" ? "⇥" : "Tab";
    default:
      return key.toUpperCase();
  }
}

/** `key` with Shift alone, as the platform spells it: `⇧Return` on macOS, `Shift+Enter` elsewhere. */
export function shiftedKeyLabel(key: string, platform: Platform | undefined): string {
  const label = keyLabel(key, platform);
  return platform === "macos" ? `⇧${label}` : `Shift+${label}`;
}

/**
 * `shortcut` spelled as the platform spells it in menus and tooltips: `⌥⇧⌘F` on macOS,
 * `Ctrl+Alt+Shift+F` elsewhere.
 */
export function shortcutLabel(shortcut: Shortcut, platform: Platform | undefined): string {
  const key = keyLabel(shortcut.key, platform);
  if (shortcut.bare === true) {
    return key;
  }
  if (platform === "macos") {
    return `${shortcut.control === true ? "⌃" : ""}${shortcut.alt === true ? "⌥" : ""}${shortcut.shift === true ? "⇧" : ""}${shortcut.control === true && shortcut.command !== true ? "" : "⌘"}${key}`;
  }
  return ["Ctrl", shortcut.alt === true ? "Alt" : "", shortcut.shift === true ? "Shift" : "", key]
    .filter((part) => part !== "")
    .join("+");
}

/** The operating system as people name it in texts; "this computer" when it is not known. */
export function platformLabel(platform: Platform | undefined): string {
  switch (platform) {
    case "windows":
      return "Windows";
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    case undefined:
      return "this computer";
  }
}

/** The file manager's name follows the operating system, as the native app's Finder action does. */
export function fileManagerLabel(platform: Platform | undefined): string {
  return platform === "macos"
    ? "Reveal in Finder"
    : platform === "windows"
      ? "Reveal in Explorer"
      : "Reveal in file manager";
}
