// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import type { Draft } from "../../generated/bindings";
import { SelectionDialog } from "./SelectionDialog";
import type { DesignDraftControls } from "./useDesignDraft";
import type { DesignSelection } from "./useDesignSelection";

const session = vi.hoisted(() => ({ attachDesign: vi.fn(), requestState: vi.fn(), submit: vi.fn(), setProjection: vi.fn() }));
vi.mock("../composer/ComposerSessions", () => ({
  useComposerRegistry: () => ({ session: () => session }),
  useComposerSnapshot: () => ({ loaded: true, projection: { text: "" }, draft: { attachments: [] } }),
}));
vi.mock("../composer/composerAdvice", () => ({
  sendAdvice: () => ({ canSend: false, help: "No agent configured" }),
}));
vi.mock("../composer/Composer", () => ({
  Composer: () => h("textarea", { "aria-label": "Design request" }),
}));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

function renderSelection(keptPlaces = 0) {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  const parent = vi.fn();
  const child = vi.fn();
  const style = vi.fn();
  const cancel = vi.fn();
  // The dialog reads only presentation fields; source/anchor validation is tested in the core.
  const selection = {
    place: { kind: "container", label: "<div>", offset: 10, tag: "div", reason: "Own" },
    draft: { id: "selection-draft" } as Draft,
    companions: [],
    restored: false,
  } as unknown as DesignSelection;
  const view = mount(
    h(SelectionDialog, {
      selection,
      screenLabel: "screen.html",
      specificationId: "spec",
      path: "screen.html",
      viewIds: () => [],
      controls: {
        draft: keptPlaces === 0 ? null : { places: new Array(keptPlaces) },
        lookAgain: false,
        setLookAgain: vi.fn(),
      } as unknown as DesignDraftControls,
      placement: {
        anchor: { left: 10, top: 10, right: 100, bottom: 100 },
        stage: { width: 900, height: 700 },
        reservedBottom: 0,
      },
      onCancel: cancel,
      onAnotherPlace: vi.fn(),
      onSelectParent: parent,
      onSelectChild: child,
      onPosted: vi.fn(),
      pictures: async (send) => send([]),
      designSystem: null,
      componentRequest: null,
      edits: { style: { disabled: false, unavailable: null, onClick: style } },
    }),
  );
  return { view, parent, child, style, cancel };
}

describe("design selection controls", () => {
  it("keeps direct styling and parent navigation usable without an agent or request field", () => {
    const { view, parent, child, style } = renderSelection();
    expect(view.container.querySelector("textarea")).toBeNull();
    click(query(view.container, '[aria-label="Select parent"]'));
    click(query(view.container, '[aria-label="Select child"]'));
    const styleButton = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Style",
    );
    if (styleButton === undefined) throw new Error("Style action is missing");
    click(styleButton);
    expect(parent).toHaveBeenCalledOnce();
    expect(child).toHaveBeenCalledOnce();
    expect(style).toHaveBeenCalledOnce();
    expect(session.submit).not.toHaveBeenCalled();
    view.unmount();
  });

  it("opens and closes the composer explicitly while retaining the selection", () => {
    const { view, cancel } = renderSelection();
    click(query(view.container, '[aria-expanded="false"]'));
    expect(view.container.querySelector("textarea")).not.toBeNull();
    click(query(view.container, '[aria-label="Close request"]'));
    expect(view.container.querySelector("textarea")).toBeNull();
    expect(cancel).not.toHaveBeenCalled();
    pressKey(query(view.container, '[role="dialog"]'), "Escape");
    expect(cancel).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("offers Variations in the compact controls and says why it is off", () => {
    const alone = renderSelection();
    const variations = (container: HTMLElement) =>
      [...container.querySelectorAll("button")].find((button) => button.textContent === "Variations");
    // The compact controls open the request first, which then says whether it can send.
    expect(variations(alone.view.container)?.disabled).toBe(false);
    alone.view.unmount();
    const several = renderSelection(1);
    expect(variations(several.view.container)?.disabled).toBe(true);
    expect(variations(several.view.container)?.title).toBe("Variations work on one place at a time");
    several.view.unmount();
  });
});
