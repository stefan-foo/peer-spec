// @vitest-environment happy-dom
import { type ReactNode, act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import { type DiscussionsState, DiscussionsProvider, useDiscussions } from "./DiscussionsContext";

const stubs = vi.hoisted(() => {
  const blockAnchor = {
    original: {
      relative_path: "design.md",
      original_revision: "a".repeat(64),
      range: { start: 0, end: 5 },
      kind: "Passage",
      selected_source: "the passage",
      context: { before: "", after: "" },
      original_file_identity: "file",
    },
    attachment_version: 1,
    current: {
      Located: {
        Attached: {
          relative_path: "design.md",
          revision: "r1",
          range: { start: 0, end: 5 },
          lines: { first: 4, last: 6 },
          basis: "SameRevision",
        },
      },
    },
  };
  return {
    anchors: {
      anchors: new Map<string, unknown>([["b1", blockAnchor]]),
      summaries: new Map(),
      loaded: true,
      failure: null,
      reload: () => undefined,
    },
    drafts: {
      drafts: [],
      anchors: new Map(),
      loaded: true,
      failure: null,
      add: () => undefined,
      remove: () => undefined,
      posted: () => undefined,
      replyDraft: () => Promise.reject(new Error("not used")),
    },
    registry: { peek: () => undefined, observePosted: () => () => undefined },
    passThrough: ({ children }: { children: ReactNode }) => children,
  };
});

vi.mock("./useSpecificationAnchors", () => ({ useSpecificationAnchors: () => stubs.anchors }));
vi.mock("../collaboration/useSharing", () => ({
  useSharing: () => ({ sharing: null, reload: () => undefined }),
}));
vi.mock("./useProjectJoined", () => ({ useProjectJoined: () => false }));
vi.mock("../composer/useDiscussionDrafts", () => ({ useDiscussionDrafts: () => stubs.drafts }));
vi.mock("../composer/ComposerSessions", () => ({
  ComposerSessionsProvider: stubs.passThrough,
  useComposerRegistry: () => stubs.registry,
}));
vi.mock("../agent/QuestionSessions", () => ({ QuestionSessionsProvider: stubs.passThrough }));
vi.mock("../composer/AgentModels", () => ({ AgentModelsProvider: stubs.passThrough }));
vi.mock("../../ipc/composer", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../ipc/composer")>()),
  startNewDiscussion: vi.fn(),
}));

describe("the views of the shown specification", () => {
  let state: DiscussionsState | null = null;
  function Probe() {
    state = useDiscussions();
    return null;
  }
  const current = (): DiscussionsState => {
    if (state === null) throw new Error("not mounted");
    return state;
  };
  const run = (action: (discussions: DiscussionsState) => void) => {
    act(() => {
      action(current());
    });
  };

  const openDocument = vi.fn();
  const provider = (specificationId: string | null) =>
    h(DiscussionsProvider, {
      owner: specificationId === null ? null : { Specification: { specification_id: specificationId } },
      openDocument,
      children: h(Probe),
    });
  const projectPage = (projectId: string) =>
    h(DiscussionsProvider, {
      owner: { Project: { project_id: projectId } },
      openDocument,
      children: h(Probe),
    });

  afterEach(() => {
    state = null;
    openDocument.mockClear();
  });

  it("toggles between Document and Discussions and keeps each specification's view", () => {
    const view = mount(provider("s1"));
    expect(current().view).toBe("document");
    run((discussions) => {
      discussions.toggleView();
    });
    expect(current().view).toBe("discussions");
    view.rerender(provider("s2"));
    expect(current().view).toBe("document");
    view.rerender(provider("s1"));
    expect(current().view).toBe("discussions");
    run((discussions) => {
      discussions.toggleView();
    });
    expect(current().view).toBe("document");
    view.unmount();
  });

  it("opens a discussion in the Discussions view, as the card's Open in Discussions does", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    expect(current().view).toBe("discussions");
    expect(current().selectedId).toBe("b1");
    view.unmount();
  });

  it("shows a block discussion in Document with its card open, keeping it selected", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    run((discussions) => {
      discussions.showInDocument("b1");
    });
    expect(current().view).toBe("document");
    expect(openDocument).toHaveBeenCalledWith("s1", "design.md");
    expect(current().inline).toEqual({ conversationId: "b1", path: "design.md" });
    expect(current().selectedId).toBe("b1");
    view.unmount();
  });

  it("opens a discussion of another specification once the caller shows it", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussionIn("s2", "g1");
    });
    expect(current().view).toBe("document");
    view.rerender(provider("s2"));
    expect(current().view).toBe("discussions");
    expect(current().selectedId).toBe("g1");
    view.unmount();
  });

  it("opens a project discussion on its project page, apart from the specifications' selections", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    run((discussions) => {
      discussions.openProjectDiscussion("p1", "d1");
    });
    view.rerender(projectPage("p1"));
    expect(current().specificationId).toBeNull();
    expect(current().selectedId).toBe("d1");
    // A project has no document: its page never switches a specification's view.
    expect(current().view).toBe("document");
    run((discussions) => {
      discussions.select(null);
    });
    expect(current().selectedId).toBeNull();
    view.rerender(projectPage("p2"));
    expect(current().selectedId).toBeNull();
    view.unmount();
  });
});
