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
