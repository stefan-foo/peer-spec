// @vitest-environment happy-dom
import { createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import type { Draft } from "../../generated/bindings";
import { starters } from "./designSelection";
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
const composerProps = vi.hoisted(() => ({ latest: null as { suggestions?: readonly string[] } | null }));
vi.mock("../composer/Composer", () => ({
  Composer: (props: { suggestions?: readonly string[] }) => {
    composerProps.latest = props;
    return h("textarea", { "aria-label": "Design request" });
  },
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
      pictures: async (_current, send) => send([]),
      designSystem: null,
      componentRequest: null,
      edits: { style: { disabled: false, unavailable: null, onClick: style } },
    }),
  );
  return { view, parent, child, style, cancel };
}

/** Opens the "…" menu and returns its entries by label. */
function openMenu(container: HTMLElement): Map<string, HTMLButtonElement> {
  click(query(container, '[aria-label="More selection actions"]'));
  return new Map(
    [...container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].map((item) => [
      item.textContent?.trim() ?? "",
      item,
    ]),
  );
}

describe("design selection controls", () => {
  it("opens the request composer as soon as the element is selected, with no Discuss action", () => {
    const { view } = renderSelection();
    expect(view.container.querySelector("textarea")).not.toBeNull();
    expect(query(view.container, '[role="dialog"]').getAttribute("aria-label")).toBe("New discussion");
    const labels = [...view.container.querySelectorAll("button")].map((button) => button.textContent);
    expect(labels).not.toContain("Discuss…");
    view.unmount();
  });

  it("gives the composer the starters of the selected kind and shows no starter row of its own", () => {
    const { view } = renderSelection();
    expect(composerProps.latest?.suggestions).toEqual(starters.container);
    expect(view.container.querySelector(".design-starters")).toBeNull();
    view.unmount();
  });

  it("keeps parent and child navigation in the header and the direct edits in the menu", () => {
    const { view, parent, child, style } = renderSelection();
    click(query(view.container, '[aria-label="Select parent"]'));
    click(query(view.container, '[aria-label="Select child"]'));
    const entries = openMenu(view.container);
    expect([...entries.keys()]).toEqual([
      "Variations",
      "Another place",
      "Add states",
      "Fill with realistic content",
      "Check at other sizes",
      "Style",
    ]);
    click(entries.get("Style") as HTMLButtonElement);
    expect(parent).toHaveBeenCalledOnce();
    expect(child).toHaveBeenCalledOnce();
    expect(style).toHaveBeenCalledOnce();
    expect(session.submit).not.toHaveBeenCalled();
    view.unmount();
  });

  it("closes the selection with the close control and with Escape", () => {
    const { view, cancel } = renderSelection();
    click(query(view.container, '[aria-label="Clear selection"]'));
    expect(cancel).toHaveBeenCalledOnce();
    pressKey(query(view.container, '[role="dialog"]'), "Escape");
    expect(cancel).toHaveBeenCalledTimes(2);
    view.unmount();
  });

  it("offers Variations in the menu and says why it is off", () => {
    const alone = renderSelection();
    // The composer says whether it can send; with no agent configured that is why Variations is off.
    const noAgent = openMenu(alone.view.container).get("Variations");
    expect(noAgent?.disabled).toBe(true);
    expect(noAgent?.title).toBe("No agent configured");
    alone.view.unmount();
    const several = renderSelection(1);
    const refused = openMenu(several.view.container).get("Variations");
    expect(refused?.disabled).toBe(true);
    expect(refused?.title).toBe("Variations work on one place at a time");
    several.view.unmount();
  });
});
