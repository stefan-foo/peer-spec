/**
 * Links in the content frame: what a link opens and the menu the person gets when they ask for one
 * (renderer message `linkMenu`). The core has checked the payload against the renderer protocol
 * (`renderer_protocol.rs`); this module reads it into types and decides which entries the menu
 * offers. Opening is the owner's: the surface only reports what was chosen.
 */
import type { MenuAction } from "../../components";

/** What a link in the document opens. */
export type FrameLink =
  /** Another document of the specification, at a heading when `fragment` is set. */
  | { kind: "document"; path: string; fragment: string | null }
  /** A file outside the specification (or a message's citation): the core resolves it when opened. */
  | { kind: "citation"; path: string; line: number }
  /** A web page or mail address, opened in the system's default application. */
  | { kind: "external"; url: string };

/** A link menu asked for at a place in the scroll content, in the page's window coordinates. */
export interface LinkMenuRequest {
  link: FrameLink;
  left: number;
  top: number;
}

function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

/**
 * The link and place a `linkMenu` payload names, or `null` when it is not one. The place is the
 * payload's fractions of the frame, taken at the frame's `bounds` in the window.
 */
export function parseLinkMenu(
  payload: unknown,
  bounds: { left: number; top: number; width: number; height: number },
): LinkMenuRequest | null {
  const target = field(payload, "target");
  const x = field(payload, "x");
  const y = field(payload, "y");
  if (typeof target !== "string" || typeof x !== "number" || typeof y !== "number") return null;
  const fragment = field(payload, "fragment");
  const line = field(payload, "line");
  const kind = field(payload, "kind");
  let link: FrameLink;
  if (kind === "document") {
    link = { kind, path: target, fragment: typeof fragment === "string" ? fragment : null };
  } else if (kind === "citation" && typeof line === "number") {
    link = { kind, path: target, line };
  } else if (kind === "external") {
    link = { kind, url: target };
  } else {
    return null;
  }
  return { link, left: bounds.left + x * bounds.width, top: bounds.top + y * bounds.height };
}

/** What a menu entry does with a link; an action the owner does not support is absent. */
export interface LinkActions {
  /** Follows the link, as a click does. */
  open?: (link: FrameLink) => void;
  /** Opens what the link names in an external application. */
  openExternally?: (link: FrameLink) => void;
}

/**
 * The menu of `link`: Open (what a click does) and Open in external app. A web or mail link opens
 * in an external application however it is opened, so it has one entry that says which. Entries the
 * owner gave no action for are left out.
 */
export function linkMenuActions(link: FrameLink, actions: LinkActions): MenuAction[] {
  const { open, openExternally } = actions;
  const entries: MenuAction[] = [];
  if (link.kind === "external") {
    const label = link.url.toLowerCase().startsWith("mailto:") ? "Open in mail app" : "Open in browser";
    if (open !== undefined) {
      entries.push({
        label,
        onSelect: () => {
          open(link);
        },
      });
    }
  } else {
    if (open !== undefined) {
      entries.push({
        label: "Open",
        onSelect: () => {
          open(link);
        },
      });
    }
    if (openExternally !== undefined) {
      entries.push({
        label: "Open in external app",
        onSelect: () => {
          openExternally(link);
        },
      });
    }
  }
  return entries;
}
