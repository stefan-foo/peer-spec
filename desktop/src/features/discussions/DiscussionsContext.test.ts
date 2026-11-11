// @vitest-environment happy-dom
import { type ReactNode, act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import {
  type DiscussionsState,
  DiscussionsProvider,
  useDiscussions,
  useSideChatId,
} from "./DiscussionsContext";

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
      remove: vi.fn(),
      posted: () => undefined,
      replyDraft: vi.fn((conversationId: string): Promise<unknown> =>
        Promise.resolve({ id: `reply-${conversationId}`, conversation_id: conversationId }),
      ),
    },
    // Composer states by draft, as `ComposerRegistry.peek` reads them.
    composers: new Map<string, unknown>(),
    replacements: new Set<(ids: ReadonlySet<string>) => void>(),
    registry: {
      peek: (draftId: string): unknown => stubs.composers.get(draftId),
      observePosted: () => () => undefined,
      isReplaced: (_id: string) => false,
      observeReplaced: (observer: (ids: ReadonlySet<string>) => void) => {
        stubs.replacements.add(observer);
        return () => {
          stubs.replacements.delete(observer);
        };
      },
      session: vi.fn(),
    },
    passThrough: ({ children }: { children: ReactNode }) => children,
  };
});

vi.mock("./useSpecificationAnchors", () => ({ useSpecificationAnchors: () => stubs.anchors }));
vi.mock("../collaboration/useSharing", () => ({
  useSharing: () => ({ sharing: null, reload: () => undefined }),
}));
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

describe("the panel's selection of the shown specification", () => {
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
  const showPanel = vi.fn();
  const provider = (specificationId: string | null) =>
    h(DiscussionsProvider, {
      owner: specificationId === null ? null : { Specification: { specification_id: specificationId } },
      openDocument,
      showPanel,
      children: h(Probe),
    });
  const projectPage = (projectId: string) =>
    h(DiscussionsProvider, {
      owner: { Project: { project_id: projectId } },
      openDocument,
      showPanel,
      children: h(Probe),
    });

  afterEach(() => {
    state = null;
    openDocument.mockClear();
    showPanel.mockClear();
    stubs.drafts.remove.mockClear();
    stubs.composers.clear();
  });

  it("opens a thread in the panel and goes back to the list with the row still selected", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    expect(current().selectedId).toBe("b1");
    expect(current().threadOpen).toBe(true);
    expect(showPanel).toHaveBeenCalledTimes(1);
    run((discussions) => {
      discussions.showList();
    });
    expect(current().threadOpen).toBe(false);
    expect(current().selectedId).toBe("b1");
    view.unmount();
  });

  it("selects with the keyboard without opening the thread", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.select("b1");
    });
    expect(current().selectedId).toBe("b1");
    expect(current().threadOpen).toBe(false);
    expect(showPanel).not.toHaveBeenCalled();
    view.unmount();
  });

  it("closes a draft replaced from another window and keeps a newer selection", () => {
    const view = mount(provider("s1"));
    const replaced = (id: string) => {
      act(() => {
        for (const observer of stubs.replacements) observer(new Set([id]));
      });
    };
    run((discussions) => discussions.openDraft("first"));
    replaced("first");
    expect(current().selectedDraftId).toBeNull();
    expect(current().threadOpen).toBe(false);

    run((discussions) => discussions.openDraft("second"));
    replaced("first");
    expect(current().selectedDraftId).toBe("second");
    expect(current().threadOpen).toBe(true);
    view.unmount();
  });

  it("opens a block discussion at its passage: the thread in the panel and its document scrolled to it", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.selectAtPassage("b1");
    });
    expect(openDocument).toHaveBeenCalledWith("s1", "design.md");
    expect(current().reveal).toMatchObject({ conversationId: "b1", path: "design.md" });
    expect(current().selectedId).toBe("b1");
    expect(current().threadOpen).toBe(true);
    view.unmount();
  });

  it("opens a discussion of another specification once the caller shows it", () => {
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussionIn("s2", "g1");
    });
    expect(current().selectedId).toBeNull();
    view.rerender(provider("s2"));
    expect(current().selectedId).toBe("g1");
    expect(current().threadOpen).toBe(true);
    view.rerender(provider("s1"));
    expect(current().threadOpen).toBe(false);
    view.unmount();
  });

  it("forgets a cancelled composer without text or attachments even when its chosen mode is not saved yet", () => {
    const composer = (
      text: string,
      body: string,
      attachments: unknown[] = [],
      pendingAttachments: unknown[] = [],
      excerptReplies: unknown[] = [],
      viewerContexts: unknown[] = [],
    ) => ({
      projection: { text },
      draft: { body, attachments, excerpt_replies: excerptReplies, viewer_contexts: viewerContexts },
      pendingAttachments,
      unsaved: true,
      posting: false,
    });
    stubs.composers.set("empty", composer("", ""));
    stubs.composers.set("stored-file", composer("", "", [{ id: "a1" }]));
    stubs.composers.set("uploading-file", composer("", "", [], [{ key: "pending-1" }]));
    stubs.composers.set("quoted", composer("", "", [], [], [{ excerpt: "kept" }]));
    stubs.composers.set(
      "pointed",
      composer("", "", [], [], [], [{ label: "Item", relative_path: "main.inventory.json" }]),
    );
    stubs.composers.set("typed", composer("A question", ""));
    stubs.composers.set("cleared", composer("", "Saved text"));
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.forgetEmptyDraft("empty");
      discussions.forgetEmptyDraft("typed");
      discussions.forgetEmptyDraft("cleared");
      discussions.forgetEmptyDraft("stored-file");
      discussions.forgetEmptyDraft("uploading-file");
      discussions.forgetEmptyDraft("quoted");
      discussions.forgetEmptyDraft("pointed");
    });
    expect(stubs.drafts.remove.mock.calls).toEqual([["empty"]]);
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
    run((discussions) => {
      discussions.select(null);
    });
    expect(current().selectedId).toBeNull();
    view.rerender(projectPage("p2"));
    expect(current().selectedId).toBeNull();
    view.unmount();
  });

  it("shows a side chat beside its parent opened from elsewhere, and not again after navigating away and back", () => {
    let sideChat: string | null = null;
    function SideChatProbe() {
      sideChat = useSideChatId("parent");
      return h(Probe);
    }
    const page = (projectId: string) =>
      h(DiscussionsProvider, { owner: { Project: { project_id: projectId } }, children: h(SideChatProbe) });
    const view = mount(provider("s1"));
    // A Home row of a side chat opens its parent's thread on the project page with the side chat beside it.
    run((discussions) => {
      discussions.openProjectDiscussion("p1", "parent");
      discussions.showSideChat("parent", "side");
    });
    view.rerender(page("p1"));
    expect(current().selectedId).toBe("parent");
    expect(sideChat).toBe("side");
    // Leaving the project ends the side chat; coming back shows the parent alone (D17).
    view.rerender(page("p2"));
    view.rerender(page("p1"));
    expect(current().selectedId).toBe("parent");
    expect(sideChat).toBeNull();
    view.unmount();
  });

  it("adds a passage reference at the end of the open discussion's composer, and refuses without one", async () => {
    let projection = { text: "Look at", mentions: [] as unknown[] };
    const session = {
      getProjection: () => projection,
      setProjection: vi.fn((next: typeof projection) => {
        projection = next;
        return true;
      }),
    };
    stubs.registry.session.mockReturnValue(session);
    const insertion = {
      text: "#retries stop… ",
      mentions: [
        {
          start: 0,
          end: 14,
          source: "[#retries stop…](peer-ref:passage/x?text=y&before=&after=)",
          path: "retries stop on a hard failure",
          reference: "passage" as const,
        },
      ],
    };
    const view = mount(provider("s1"));
    await expect(current().insertInOpenComposer(insertion)).rejects.toThrow("No discussion is open.");
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    await act(() => current().insertInOpenComposer(insertion));
    expect(stubs.drafts.replyDraft).toHaveBeenCalledWith("b1");
    expect(stubs.registry.session).toHaveBeenCalledWith({ id: "reply-b1", conversation_id: "b1" });
    expect(projection.text).toBe("Look at #retries stop… ");
    expect(projection.mentions).toEqual([{ ...insertion.mentions[0], start: 8, end: 22 }]);
    view.unmount();
  });
});
