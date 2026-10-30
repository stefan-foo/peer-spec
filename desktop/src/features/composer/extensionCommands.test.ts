// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { ExtensionCommand, LocatedExtensionCommand } from "../../generated/bindings";
import { commandSource, extensionCommandItems, itemKey, itemPresentation } from "./completion";
import {
  editProjectionAt,
  insertionForExtensionCommand,
  locateProjection,
  projectBody,
  replaceRange,
  sourceOf,
  sourceOfRange,
} from "./mentionProjection";
import { type Completion, useCompletion } from "./useSkillCompletion";

const flow: ExtensionCommand = {
  plugin_id: "event-demo",
  plugin_name: "Event demo viewer",
  name: "design",
  label: "/event-demo:design",
  description: "Design a sample view",
  source: "[/event-demo:design](peer-command:event-demo/design)",
};
const located: LocatedExtensionCommand = {
  plugin_id: flow.plugin_id,
  name: flow.name,
  label: flow.label,
  start_utf8: 0,
  end_utf8: flow.source.length,
  start_utf16: 0,
  end_utf16: flow.source.length,
};

describe("extension commands", () => {
  it("keeps namespaces and extension names visible beside commands with identical local names", () => {
    const other = {
      ...flow,
      plugin_id: "other",
      plugin_name: "Other extension",
      label: "/other:design",
      source: "[/other:design](peer-command:other/design)",
    };
    const items = extensionCommandItems([flow, other], "design");
    expect(items.map(itemKey)).toEqual([
      "extensionCommand:event-demo:design",
      "extensionCommand:other:design",
    ]);
    expect(items.map(itemPresentation)).toMatchObject([
      { name: "/event-demo:design", note: "Event demo viewer" },
      { name: "/other:design", note: "Other extension" },
    ]);
    const builtin = commandSource(null, { designs: true }).items("design")[0];
    expect(builtin && itemPresentation(builtin)).toMatchObject({ name: "/design", note: "Peer Spec" });
    expect(extensionCommandItems([flow, other], "event-demo:")).toEqual([items[0]]);
  });

  it("preserves command identity through insertion, saving, copying, reopening and surrounding edits", async () => {
    const inserted = replaceRange(projectBody("Please /ev", []), 7, 10, insertionForExtensionCommand(flow));
    expect(inserted.text).toBe(`Please ${flow.label} `);
    expect(sourceOf(inserted)).toBe(`Please ${flow.source} `);
    expect(sourceOfRange(inserted, 7, 7 + flow.label.length)).toBe(flow.source);
    const commands = vi.fn(() => Promise.resolve([located]));
    const reopened = await locateProjection(`${flow.source} Check retries`, {
      skills: () => Promise.resolve([]),
      peers: () => Promise.resolve([]),
      references: () => Promise.resolve([]),
      commands,
    });
    expect(reopened.text).toBe(`${flow.label} Check retries`);
    expect(sourceOf(editProjectionAt(reopened, `${flow.label} Check failures`).projection)).toBe(
      `${flow.source} Check failures`,
    );
    expect(sourceOf(editProjectionAt(reopened, "/event-demo:review Check retries").projection)).toBe(
      "/event-demo:review Check retries",
    );
    await locateProjection("Plain text", {
      skills: () => Promise.resolve([]),
      peers: () => Promise.resolve([]),
      references: () => Promise.resolve([]),
      commands,
    });
    expect(commands).toHaveBeenCalledOnce();
  });

  it("discovers commands only when slash is typed, merges built-ins, and refreshes the next slash token", async () => {
    const discover = vi.fn(() =>
      Promise.resolve({
        diagnostic: null,
        rank: (query: string) => Promise.resolve(extensionCommandItems([flow], query)),
      }),
    );
    const local = [commandSource(null, { designs: true })];
    const catalogs = [{ trigger: "/" as const, discover }];
    let completion: Completion | null = null;
    const current = (): Completion => {
      if (completion === null) throw new Error("Completion probe is not mounted");
      return completion;
    };
    function Probe() {
      completion = useCompletion(() => Promise.resolve({ skills: [], diagnostics: [] }), local, catalogs);
      return null;
    }
    const view = mount(h(Probe));
    expect(discover).not.toHaveBeenCalled();
    await act(async () => {
      current().track("/design", 7, false);
      await Promise.resolve();
    });
    expect(discover).toHaveBeenCalledOnce();
    expect(current().matches.map((item) => itemPresentation(item).name)).toEqual([
      "/design",
      "/event-demo:design",
    ]);
    await act(async () => {
      current().track("After /design", 13, false);
      await Promise.resolve();
    });
    expect(current().matches.map((item) => itemPresentation(item).name)).toEqual(["/event-demo:design"]);
    act(() => {
      current().track("", 0, false);
    });
    await act(async () => {
      current().track("/event-demo", 11, false);
      await Promise.resolve();
    });
    expect(discover).toHaveBeenCalledTimes(2);
    expect(current().matches.map((item) => itemPresentation(item).name)).toEqual(["/event-demo:design"]);
    view.unmount();
  });
});
