// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { DiscussionOwner, ReplicaStatus, SpecificationRow } from "../../generated/bindings";

let rows: Pick<SpecificationRow, "id" | "project_id">[] = [];
let replicas = new Map<string, ReplicaStatus | null>();
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ ready: true, cache: { subscribe: () => () => undefined } }),
}));
vi.mock("../../ipc/catalog", () => ({ completeCatalogRows: () => Promise.resolve(rows) }));
vi.mock("../../ipc/collaboration", () => ({
  replicaStatus: (id: string) => Promise.resolve(replicas.get(id) ?? null),
}));

const { useProjectJoined } = await import("./useProjectJoined");

function Probe({ owner }: { owner: DiscussionOwner }) {
  return h("span", { id: "state" }, String(useProjectJoined(owner)));
}

async function settle() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

const project: DiscussionOwner = { Project: { project_id: "p1" } };
const specification: DiscussionOwner = { Specification: { specification_id: "s1" } };
const joined = { specification_id: "s1" } as ReplicaStatus;

async function read(owner: DiscussionOwner): Promise<string | undefined> {
  const view = mount(h(Probe, { owner }));
  const before = view.container.querySelector("#state")?.textContent;
  await settle();
  const after = view.container.querySelector("#state")?.textContent;
  view.unmount();
  return owner === project ? `${String(before)}>${String(after)}` : after;
}

describe("useProjectJoined", () => {
  beforeEach(() => {
    rows = [
      { id: "s1", project_id: "p1" },
      { id: "s2", project_id: "p2" },
    ];
    replicas = new Map();
  });

  it("is unknown until read, then true for a project whose specification is a joined replica", async () => {
    replicas.set("s1", joined);
    expect(await read(project)).toBe("null>true");
  });

  it("is false for a project with only local specifications, and for a specification owner", async () => {
    replicas.set("s2", joined);
    expect(await read(project)).toBe("null>false");
    expect(await read(specification)).toBe("false");
  });
});
