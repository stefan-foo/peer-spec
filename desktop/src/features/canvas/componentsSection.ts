import type { CanvasComponents, CustomProperty, DesignSystem } from "../../generated/bindings";
import type { Box } from "./canvasGeometry";
import type { CanvasSection, CanvasStandIn, DesignScreen, ScreenLabel } from "./canvasModel";

/**
 * The design system's Components section on a canvas (SPEC-024 REQ-235.2, design §23): an
 * interface-only grouping to the right of the canvas's own nodes, never written to the canvas.
 * One frame per component shows the gallery at the component's state, labelled with its name and
 * the number of screens using it; a Tokens frame lists the tokens. A design system this device
 * was not given, or one that cannot be read, is a single box saying so.
 */

/** The gallery design of a design-system specification (core `design::system::GALLERY_FILE`). */
export const galleryFile = "gallery.html";

/** The id prefix of the section's own boxes, which JSON Canvas ids of the file never need. */
const idPrefix = "peerspec-components";

/** A component frame's size in canvas pixels. */
const frameWidth = 360;
const frameHeight = 240;
/** The space between frames and around them inside the section. */
const gap = 56;
const padding = 48;
/** How far right of the canvas's own nodes the section starts. */
const offset = 240;
/** Component frames per row. */
const columns = 3;
/** The Tokens frame: its header and the height of one token's row. */
const tokensHeader = 48;
const tokenRow = 32;

/** The Tokens frame: the design system's tokens drawn by the interface, not a design frame. */
export interface TokensFrame {
  id: string;
  box: Box;
  tokens: CustomProperty[];
}

export interface ComponentsSection {
  section: CanvasSection;
  /** The design system the section shows; `null` when it is not shared or cannot be read. */
  designSystem: DesignSystem | null;
  /** One live-capable frame per component the gallery shows. */
  screens: DesignScreen[];
  /** Components without a gallery state, or the one box of a design system not shown. */
  standIns: CanvasStandIn[];
  labels: Map<string, ScreenLabel>;
  tokens: TokensFrame | null;
  /** The component (tag) of each frame or stand-in by id. */
  componentOf: Map<string, string>;
}

function usedOn(count: number): string {
  return `used on ${String(count)} ${count === 1 ? "screen" : "screens"}`;
}

/** The section laid out right of `content` (the canvas's own nodes; `null` for an empty canvas). */
export function componentsSection(components: CanvasComponents, content: Box | null): ComponentsSection {
  const left = content === null ? 0 : content.x + content.width + offset;
  const top = content === null ? 0 : content.y;
  const origin = { x: left + padding, y: top + padding };
  const result: ComponentsSection = {
    section: {
      id: idPrefix,
      box: { x: left, y: top, width: 0, height: 0 },
      label: "Components",
      color: null,
    },
    designSystem: null,
    screens: [],
    standIns: [],
    labels: new Map(),
    tokens: null,
    componentOf: new Map(),
  };
  const boxes: Box[] = [];

  const shown = typeof components === "object" ? components.Shown : undefined;
  if (shown === undefined) {
    const box = { ...origin, width: frameWidth, height: frameHeight };
    const reason = typeof components === "object" ? (components.Unavailable?.reason ?? null) : null;
    result.standIns.push({
      id: `${idPrefix}-unavailable`,
      box,
      title: components === "NotShared" ? "Design system not shared" : "Couldn’t read the design system",
      file: reason,
    });
    boxes.push(box);
  } else {
    const { design_system: system, usage } = shown;
    result.designSystem = system;
    system.components.forEach((component, index) => {
      const id = `${idPrefix}-${component.tag}`;
      const box = {
        x: origin.x + (index % columns) * (frameWidth + gap),
        y: origin.y + Math.floor(index / columns) * (frameHeight + gap),
        width: frameWidth,
        height: frameHeight,
      };
      boxes.push(box);
      result.componentOf.set(id, component.tag);
      const screens = usage.find((used) => used.tag === component.tag)?.screens.length ?? 0;
      result.labels.set(id, { name: component.tag, state: null, detail: usedOn(screens), start: false });
      if (system.gallery_revision !== null && component.gallery_fragment !== null) {
        result.screens.push({
          id,
          box,
          specificationId: system.specification_id,
          file: galleryFile,
          name: component.tag,
          state: component.gallery_fragment,
          revision: system.gallery_revision,
          // The core gives the gallery's frames no dependencies revision: they are not pictured.
          dependenciesRevision: null,
        });
      } else {
        result.standIns.push({ id, box, title: "Not in the gallery", file: galleryFile });
      }
    });
    if (system.tokens.length > 0) {
      const used = Math.min(columns, system.components.length);
      const box = {
        x: origin.x + used * (frameWidth + gap),
        y: origin.y,
        width: frameWidth,
        height: tokensHeader + system.tokens.length * tokenRow,
      };
      boxes.push(box);
      result.tokens = { id: `${idPrefix}-tokens`, box, tokens: system.tokens };
      result.labels.set(result.tokens.id, {
        name: "Tokens",
        state: null,
        detail: `${String(system.tokens.length)} in tokens.css`,
        start: false,
      });
    }
    if (boxes.length === 0) {
      const box = { ...origin, width: frameWidth, height: frameHeight };
      result.standIns.push({ id: `${idPrefix}-empty`, box, title: "No components yet", file: null });
      boxes.push(box);
    }
  }

  const right = Math.max(...boxes.map((box) => box.x + box.width));
  const bottom = Math.max(...boxes.map((box) => box.y + box.height));
  result.section.box = { x: left, y: top, width: right + padding - left, height: bottom + padding - top };
  return result;
}
