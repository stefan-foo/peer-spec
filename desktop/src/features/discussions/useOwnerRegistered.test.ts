// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { DiscussionOwner } from "../../generated/bindings";

// The catalog the core reports, and the listeners the change feed would call on a catalog change.
let registered = true;
const listeners = new Set<() => void>();
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({
    ready: true,
    cache: {
      subscribe: (_key: string, listener: () => void) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    },
  }),
}));
vi.mock("../../ipc/catalog", () => ({ ownerRegistered: () => Promise.resolve(registered) }));

const { useOwnerRegistered } = await import("./useOwnerRegistered");

const project: DiscussionOwner = { Project: { project_id: "p1" } };

function Probe() {
  const { registered: value } = useOwnerRegistered(project);
  return h("span", { id: "state" }, String(value));
}

async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

describe("useOwnerRegistered", () => {
  beforeEach(() => {
    registered = true;
    listeners.clear();
  });

  it("reports a closed project once the catalog changes, which is when its discussion window closes", async () => {
    const view = mount(h(Probe));
    await settle();
    expect(view.container.querySelector("#state")?.textContent).toBe("true");
    registered = false;
    act(() => {
      listeners.forEach((listener) => {
        listener();
      });
    });
    await settle();
    expect(view.container.querySelector("#state")?.textContent).toBe("false");
    view.unmount();
  });
});
