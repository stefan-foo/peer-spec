import type { MenuAction, MenuItemAction } from "../../components";
import type { ArrangeEdit } from "../../generated/bindings";
import { inside, nodeAt } from "./canvasArrange";
import type { StageTransform } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/** What a right click on the canvas opened its menu on, at stage point (`x`, `y`). */
export type CanvasMenu = { x: number; y: number } & (
  | { kind: "screen"; id: string }
  | { kind: "component"; id: string; component: string }
  | { kind: "section"; id: string }
  | { kind: "step"; id: string }
  | { kind: "canvas" }
);

/** The accessible name of each menu. */
export const menuLabels: Readonly<Record<CanvasMenu["kind"], string>> = {
  screen: "Screen",
  component: "Component",
  section: "Section",
  step: "Step",
  canvas: "Canvas",
};

/**
 * What a right click at stage point (`x`, `y`) on `target` opens its menu on: a step's line or
 * label, a node's label (a screen's cover does not name it), the topmost screen under the pointer,
 * a frame of the Components section, a section of the canvas's own, else the canvas itself.
 */
export function canvasMenuAt(
  model: CanvasModel,
  target: EventTarget | null,
  x: number,
  y: number,
  transform: StageTransform,
): CanvasMenu {
  const labelled =
    target instanceof Element ? target.closest("[data-node-id]:not(.canvas-screen), [data-step-id]") : null;
  const stepId =
    labelled instanceof HTMLElement || labelled instanceof SVGElement ? labelled.dataset.stepId : undefined;
  const nodeId = labelled instanceof HTMLElement ? labelled.dataset.nodeId : undefined;
  if (stepId !== undefined && model.steps.some((step) => step.id === stepId))
    return { kind: "step", id: stepId, x, y };
  if (nodeId !== undefined && model.ownNodes.has(nodeId)) {
    const section = model.sections.some((candidate) => candidate.id === nodeId);
    return { kind: section ? "section" : "screen", id: nodeId, x, y };
  }
  const point = { x: (x - transform.x) / transform.scale, y: (y - transform.y) / transform.scale };
  // The topmost screen under the pointer: the last one drawn.
  const screen = nodeAt(model, model.screenNodes, point);
  if (screen !== null) return { kind: "screen", id: screen, x, y };
  const frame = model.components?.screens.find(({ box }) => inside(point, box));
  const component = frame === undefined ? undefined : model.components?.componentOf.get(frame.id);
  if (frame !== undefined && component !== undefined)
    return { kind: "component", id: frame.id, component, x, y };
  const section = nodeAt(
    model,
    model.sections.flatMap(({ id }) => (model.ownNodes.has(id) ? [id] : [])),
    point,
  );
  if (section !== null) return { kind: "section", id: section, x, y };
  return { kind: "canvas", x, y };
}

/** What the canvas's menus act with. */
export interface CanvasMenuCommands {
  model: CanvasModel | null;
  /** Why arranging is off (a guest's device, an agent's result holding the canvas), or `null`. */
  arrangeUnavailable: string | null;
  /** Whether arranging is offered now: available and no write is being saved. */
  canArrange: boolean;
  playUnavailable: string | null;
  /** Why Variations of a screen cannot be asked for (a guest, an untrusted project), or `null`. */
  variationsUnavailable: string | null;
  /** Opens the selection dialog on the whole screen `id`, where Variations is sent. */
  variations: (id: string) => void;
  openScreen: (id: string) => void;
  play: (from: string) => void;
  write: (edits: ArrangeEdit[]) => void;
  editLabel: (kind: "section" | "step", id: string) => void;
  editComponent: (tag: string) => void;
  toggleHistory: () => void;
}

/** The entries of the menu opened on `target`. */
export function canvasMenuActions(target: CanvasMenu, commands: CanvasMenuCommands): MenuAction[] {
  const { model, write, editLabel } = commands;
  /** An entry that arranges: off with the reason on a guest's device, and while a write is saved. */
  const arranging = (
    label: string,
    onSelect: () => void,
    extra: Partial<MenuItemAction> = {},
  ): MenuItemAction => ({
    label,
    disabled: !commands.canArrange,
    title: commands.arrangeUnavailable ?? undefined,
    onSelect,
    ...extra,
  });
  switch (target.kind) {
    case "screen": {
      const playable = model?.screens.some((screen) => screen.id === target.id) === true;
      return [
        ...(playable
          ? [
              {
                label: "Open",
                shortcut: "Enter",
                onSelect: () => {
                  commands.openScreen(target.id);
                },
              },
              {
                label: "Play from here",
                disabled: commands.playUnavailable !== null,
                title: commands.playUnavailable ?? undefined,
                onSelect: () => {
                  commands.play(target.id);
                },
              },
              {
                label: "Variations…",
                disabled: commands.variationsUnavailable !== null,
                title: commands.variationsUnavailable ?? undefined,
                onSelect: () => {
                  commands.variations(target.id);
                },
              },
            ]
          : []),
        arranging(
          "Set as start",
          () => {
            write([{ SetStart: { node: target.id } }]);
          },
          model?.start === target.id ? { disabled: true, title: "This is the start screen" } : {},
        ),
        arranging(
          "Remove from canvas",
          () => {
            write([{ RemoveNode: { id: target.id } }]);
          },
          { separated: true },
        ),
      ];
    }
    case "section":
      return [
        arranging("Rename section…", () => {
          editLabel("section", target.id);
        }),
        arranging(
          "Remove section",
          () => {
            write([{ RemoveNode: { id: target.id } }]);
          },
          { separated: true },
        ),
      ];
    case "step":
      return [
        arranging("Edit label…", () => {
          editLabel("step", target.id);
        }),
        arranging(
          "Remove step",
          () => {
            write([{ RemoveStep: { id: target.id } }]);
          },
          { separated: true },
        ),
      ];
    case "component":
      return [
        {
          label: `Edit ${target.component}…`,
          onSelect: () => {
            commands.editComponent(target.component);
          },
        },
      ];
    case "canvas":
      return [{ label: "Version history…", onSelect: commands.toggleHistory }];
  }
}
