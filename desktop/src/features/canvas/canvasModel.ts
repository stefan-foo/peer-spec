import designProtocol from "../../../../renderer/design/protocol.json";
import type { CanvasComponents, CanvasLayout, CanvasStep, ScreenPictureKey } from "../../generated/bindings";
import { type Box, boundsOf, nodeBox } from "./canvasGeometry";
import { type ComponentsSection, componentsSection } from "./componentsSection";

/**
 * The canvas as the view draws it (SPEC-024 REQ-231.3, REQ-232.1): the nodes of the core's layout
 * sorted into sections, screens that show a design, screens whose file is not one, and
 * placeholders, in the file's drawing order; and after them the design system's Components
 * section when the canvas's screens link it (REQ-235.2), which is the interface's own and never
 * written to the canvas.
 */

/** A section (`group` node) with its label and JSON Canvas colour. */
export interface CanvasSection {
  id: string;
  box: Box;
  label: string | null;
  color: string | null;
}

/**
 * A screen whose file is a design at its saved revision: one of the canvas's specification, or
 * the design system's gallery (REQ-235), which is another specification's.
 */
export interface DesignScreen {
  id: string;
  box: Box;
  /** The specification the design belongs to, which its live view is registered with. */
  specificationId: string;
  file: string;
  name: string;
  state: string | null;
  revision: string;
  /**
   * What tells the screen's pictures apart beyond its file: the core's `dependencies_revision`,
   * which also covers the local files the design links (the design system's tokens and components
   * among them). `null` where the core gives none (a frame of the Components section, a result's
   * after side): such a screen is not pictured, so it never shows a picture of other files.
   */
  dependenciesRevision: string | null;
  /**
   * The agent's proposal whose after side the screen shows (a canvas result with After chosen,
   * REQ-238.2); absent for the saved design.
   */
  proposal?: string;
}

/** A screen that cannot be shown, or a node type the canvas view does not draw, with why. */
export interface CanvasStandIn {
  id: string;
  box: Box;
  /** What the box says: "File not found", "Not a design", "Couldn’t read the design", or the node type. */
  title: string;
  /** The line under the title: the screen's file, or why the design system cannot be shown. */
  file: string | null;
}

export interface CanvasModel {
  sections: CanvasSection[];
  /** The canvas's own screens, the ones steps and Play know. */
  screens: DesignScreen[];
  standIns: CanvasStandIn[];
  /** Each node's box by id, for the steps. */
  boxes: Map<string, Box>;
  /** The label of each screen node (resolved or not) by id, for its caption. */
  labels: Map<string, ScreenLabel>;
  steps: CanvasStep[];
  start: string | null;
  /**
   * The nodes of the canvas file, which arranging moves, resizes and removes (REQ-234); the
   * Components section's frames are the interface's own and not among them.
   */
  ownNodes: ReadonlySet<string>;
  /** The canvas file's screen (`file`) nodes, shown or not: where a step can start and end. */
  screenNodes: ReadonlySet<string>;
  /** The design system's Components section, when the canvas shows one (REQ-235.2). */
  components: ComponentsSection | null;
}

/**
 * A screen's caption above it (REQ-232.1): name, state and size; Start on the start screen. A
 * component's frame reads "used on ‹n› screens" instead of its size (REQ-235.2).
 */
export interface ScreenLabel {
  name: string;
  state: string | null;
  detail: string;
  start: boolean;
}

/** "Text", "Link" and other JSON Canvas node types as a placeholder's title. */
function nodeTypeTitle(nodeType: string): string {
  return nodeType.length === 0 ? "Node" : `${nodeType.charAt(0).toUpperCase()}${nodeType.slice(1)} node`;
}

/**
 * The canvas `layout` of the specification `specificationId`, with the Components section of
 * `components` (the core's `CanvasDocument.components`) placed to the right of the canvas's nodes.
 */
export function canvasModel(
  layout: CanvasLayout,
  specificationId: string,
  components: CanvasComponents | null,
): CanvasModel {
  const model: CanvasModel = {
    sections: [],
    screens: [],
    standIns: [],
    boxes: new Map(),
    labels: new Map(),
    steps: layout.steps,
    start: layout.start,
    ownNodes: new Set(layout.nodes.map((node) => node.id)),
    screenNodes: new Set(layout.nodes.flatMap((node) => ("Screen" in node.kind ? [node.id] : []))),
    components: null,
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
        detail: `${String(Math.round(node.width))} × ${String(Math.round(node.height))}`,
        start: node.id === layout.start,
      });
      const resolution = screen.resolution;
      if (typeof resolution === "object" && "Design" in resolution) {
        model.screens.push({
          id: node.id,
          box,
          specificationId,
          file: screen.file,
          name: screen.name,
          state: screen.state,
          revision: resolution.Design.revision,
          dependenciesRevision: resolution.Design.dependencies_revision,
        });
      } else if (typeof resolution === "object" && "DesignSystemGallery" in resolution) {
        // The design system's gallery runs live in its own specification (REQ-235).
        const gallery = resolution.DesignSystemGallery;
        model.screens.push({
          id: node.id,
          box,
          specificationId: gallery.specification_id,
          file: gallery.relative_path,
          name: screen.name,
          state: screen.state,
          revision: gallery.revision,
          dependenciesRevision: gallery.dependencies_revision,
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
  if (components !== null) {
    addComponents(model, componentsSection(components, boundsOf([...model.boxes.values()])));
  }
  return model;
}

/** Adds the Components section after the canvas's own sections, with its frames' boxes and labels. */
function addComponents(model: CanvasModel, section: ComponentsSection): void {
  model.components = section;
  model.sections.push(section.section);
  model.boxes.set(section.section.id, section.section.box);
  for (const frame of section.screens) model.boxes.set(frame.id, frame.box);
  for (const standIn of section.standIns) {
    model.standIns.push(standIn);
    model.boxes.set(standIn.id, standIn.box);
  }
  for (const [id, label] of section.labels) model.labels.set(id, label);
  if (section.tokens !== null) model.boxes.set(section.tokens.id, section.tokens.box);
}

/** Every screen that can run live: the canvas's own and the Components section's frames. */
export function liveCandidates(model: CanvasModel): DesignScreen[] {
  return model.components === null ? model.screens : [...model.screens, ...model.components.screens];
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

/**
 * The picture cache's key of `screen` (design §20): its design, the revision of it and the files
 * it links, state, size and whether scripts ran; `null` for a screen without a dependencies
 * revision, which is not pictured.
 */
export function pictureKey(screen: DesignScreen, scripts: boolean): ScreenPictureKey | null {
  if (screen.dependenciesRevision === null) return null;
  return {
    specification_id: screen.specificationId,
    relative_path: screen.file,
    dependencies_revision: screen.dependenciesRevision,
    state: screen.state,
    width: Math.max(1, Math.round(screen.box.width)),
    height: Math.max(1, Math.round(screen.box.height)),
    scripts,
  };
}

/** One string per picture key, to compare keys and to index pictures by. */
export function pictureKeyText(key: ScreenPictureKey): string {
  return JSON.stringify([
    key.specification_id,
    key.relative_path,
    key.dependencies_revision,
    key.state,
    key.width,
    key.height,
    key.scripts,
  ]);
}
