// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { Draft, ProjectRow } from "../../generated/bindings";
import { listDrafts, projectOwner, startChatDraft } from "../../ipc/composer";
import { HomeProvider } from "./HomeState";
import { StartComposer } from "./StartComposer";

vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ ready: true }) }));
vi.mock("./useWaitingForYou", () => ({ useWaitingForYou: () => ({}) }));
vi.mock("../../ipc/composer", async (original) => ({
  ...(await original<typeof import("../../ipc/composer")>()),
  listDrafts: vi.fn(),
  startChatDraft: vi.fn(),
}));
vi.mock("../composer/Composer", () => ({
  Composer: ({ draft }: { draft: Draft }) => draft.body,
}));
vi.mock("../composer/ComposerSessions", () => ({
  useComposerSession: () => ({}),
  useComposerSnapshot: () => ({ loaded: false, to: { kind: "own_agent" } }),
}));

it("recovers the project's saved start draft when Retry is clicked after a failed open", async () => {
  const project: ProjectRow = {
    id: "project",
    label: "Project",
    path: "/project",
    roots: [],
    specifications: [],
    warnings: [],
    catalog_generation: 1,
    trust: "Trusted",
    design_system: null,
  };
  const draft: Draft = {
    id: "draft",
    project_id: project.id,
    specification_id: null,
    conversation_id: null,
    scope: "Global",
    visibility: "Everyone",
    revision: 2,
    title: "",
    body: "Work in progress",
    composer_preferences: { to: { kind: "own_agent" }, model: null, mode: null, commands_allowed: false },
    attachments: [],
    excerpt_replies: [],
    viewer_contexts: [],
    side_chat_parent: null,
  };
  vi.mocked(listDrafts)
    .mockRejectedValueOnce(new Error("Temporarily unavailable"))
    .mockResolvedValue([draft]);
  const view = mount(
    h(
      HomeProvider,
      null,
      h(StartComposer, { projects: [project], projectId: project.id, onPosted: vi.fn() }),
    ),
  );
  try {
    await act(async () => {});
    expect(query(view.container, '[role="alert"]').textContent).toContain("Temporarily unavailable");
    expect(listDrafts).toHaveBeenCalledOnce();
    click(query(view.container, '[role="alert"] button'));
    await act(async () => {});
    expect(view.container.textContent).toContain(draft.body);
    expect(listDrafts).toHaveBeenCalledTimes(2);
    expect(listDrafts).toHaveBeenLastCalledWith(projectOwner(project.id), "");
    expect(startChatDraft).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});
