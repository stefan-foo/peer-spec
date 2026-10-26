import designProtocol from "../../../../renderer/design/protocol.json";
import type { CanvasLayout, CanvasStep, ScreenPictureKey } from "../../generated/bindings";
import { type Box, nodeBox } from "./canvasGeometry";

/**
 * The canvas as the view draws it (SPEC-024 REQ-231.3, REQ-232.1): the nodes of the core's layout
 * sorted into sections, screens that show a design, screens whose file is not one, and
 * placeholders, in the file's drawing order.
 */

/** A section (`group` node) with its label and JSON Canvas colour. */
export interface CanvasSection {
  id: string;
  box: Box;
  label: string | null;
  color: string | null;
}

/** A screen whose file is a design of the specification, at its saved revision. */
export interface DesignScreen {
  id: string;
  box: Box;
  file: string;
  name: string;
  state: string | null;
  revision: string;
}

/** A screen that cannot be shown, or a node type the canvas view does not draw, with why. */
export interface CanvasStandIn {
  id: string;
  box: Box;
  /** What the box says: "File not found", "Not a design", "Couldn’t read the design", or the node type. */
  title: string;
  /** The screen's file, or `null` for a placeholder. */
  file: string | null;
}

export interface CanvasModel {
  sections: CanvasSection[];
  screens: DesignScreen[];
  standIns: CanvasStandIn[];
  /** Each node's box by id, for the steps. */
  boxes: Map<string, Box>;
  /** The label of each screen node (resolved or not) by id, for its caption. */
  labels: Map<string, ScreenLabel>;
  steps: CanvasStep[];
  start: string | null;
}

/** A screen's caption above it (REQ-232.1): name, state and size; Start on the start screen. */
export interface ScreenLabel {
  name: string;
  state: string | null;
  size: string;
  start: boolean;
}

/** "Text", "Link" and other JSON Canvas node types as a placeholder's title. */
function nodeTypeTitle(nodeType: string): string {
  return nodeType.length === 0 ? "Node" : `${nodeType.charAt(0).toUpperCase()}${nodeType.slice(1)} node`;
}

export function canvasModel(layout: CanvasLayout): CanvasModel {
  const model: CanvasModel = {
    sections: [],
    screens: [],
    standIns: [],
    boxes: new Map(),
    labels: new Map(),
    steps: layout.steps,
    start: layout.start,
  };
  for (const node of layout.nodes) {
    const box = nodeBox(node);
    model.boxes.set(node.id, box);
    const { kind } = node;
    if ("Section" in kind) {
      model.sections.push({ id: node.id, box, label: kind.Section.label, color: node.color });
    } else if ("Screen" in kind) {
      const screen = kind.Screen;
      model.labels.set(node.id, {
        name: screen.name,
        state: screen.state,
        size: `${String(Math.round(node.width))} × ${String(Math.round(node.height))}`,
        start: node.id === layout.start,
      });
      const resolution = screen.resolution;
      if (typeof resolution === "object" && "Design" in resolution) {
        model.screens.push({
          id: node.id,
          box,
          file: screen.file,
          name: screen.name,
          state: screen.state,
          revision: resolution.Design.revision,
        });
      } else {
        const title =
          resolution === "NotFound"
            ? "File not found"
            : resolution === "NotADesign"
              ? "Not a design"
              : "Couldn’t read the design";
        model.standIns.push({ id: node.id, box, title, file: screen.file });
      }
    } else if ("Placeholder" in kind) {
      model.standIns.push({ id: node.id, box, title: nodeTypeTitle(kind.Placeholder.node_type), file: null });
    }
  }
  return model;
}

const limits = designProtocol.limits;

function utf8Length(text: string): number {
  return new TextEncoder().encode(text).length;
}

/** The steps leaving screen `id` that name a start element the frame can look for (`setSteps`). */
export function stepSelectors(steps: CanvasStep[], id: string): { step: string; selector: string }[] {
  return steps
    .flatMap((step) =>
      step.from_node === id &&
      step.start_element !== null &&
      utf8Length(step.id) <= limits.maximumIdentifierBytes &&
      utf8Length(step.start_element) <= limits.maximumSelectorBytes
        ? [{ step: step.id, selector: step.start_element }]
        : [],
    )
    .slice(0, limits.maximumSteps);
}

/** The picture cache's key of `screen` (design §20): its design, revision, state, size and whether scripts ran. */
export function pictureKey(
  specificationId: string,
  screen: DesignScreen,
  scripts: boolean,
): ScreenPictureKey {
  return {
    specification_id: specificationId,
    relative_path: screen.file,
    revision: screen.revision,
    state: screen.state,
    width: Math.max(1, Math.round(screen.box.width)),
    height: Math.max(1, Math.round(screen.box.height)),
    scripts,
  };
}

/** One string per picture key, to compare keys and to index pictures by. */
export function pictureKeyText(key: ScreenPictureKey): string {
  return JSON.stringify([key.relative_path, key.revision, key.state, key.width, key.height, key.scripts]);
}
