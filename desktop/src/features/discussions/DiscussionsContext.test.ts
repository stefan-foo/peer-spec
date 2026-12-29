// @vitest-environment happy-dom
import { Fragment, type ReactNode, act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { DesignPick, DiscussionAnchor, Draft } from "../../generated/bindings";
import { releaseEmptyInlineDraft, startSideChatDraft } from "../../ipc/composer";
import { reattachDiscussionToElement } from "../../ipc/design";
import type { DesignDraftControls } from "../design/useDesignDraft";
import { useDesignSelection } from "../design/useDesignSelection";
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
      reload: vi.fn(),
    },
    drafts: {
      drafts: [],
      anchors: new Map(),
      loaded: true,
      failure: null,
      add: vi.fn(),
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
      isReplaced: () => false,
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
  startSideChatDraft: vi.fn(),
  releaseEmptyInlineDraft: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../../ipc/design", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../ipc/design")>()),
  reattachDiscussionToElement: vi.fn(),
}));

const designPick: DesignPick = {
  offset: 5,
  tag: "button",
  reason: "Own",
  text_only: true,
  path: [],
  text: "Continue",
  content: "Continue",
  bounds: { x: 0, y: 0, width: 80, height: 24 },
  styles: {
    font_family: "",
    font_size: "",
    font_weight: "",
    line_height: "",
    color: "",
    background_color: "",
    display: "",
    width: "",
    height: "",
    margin: "",
    padding: "",
    gap: "",
    border_radius: "",
  },
  role: "button",
  name: "Continue",
  component: null,
  shift: false,
  double: false,
};

const designDraft: DesignDraftControls = {
  draft: null,
  loaded: true,
  read: () => null,
  failure: null,
  dismissFailure: vi.fn(),
  keepPlace: vi.fn(),
  ensure: vi.fn(),
  takePlace: vi.fn(),
  setNote: vi.fn(),
  clear: vi.fn(),
  sent: vi.fn(),
};

function DesignProbe({ scope }: { scope: string }) {
  const { pick } = useDesignSelection({
    scope,
    specificationId: "s1",
    screen: {
      path: "screen.html",
      revision: "r1",
      viewport: { width: 900, height: 600, name: null },
      node: null,
    },
    controls: designDraft,
    onPicked: vi.fn(),
    onDoubleClick: vi.fn(),
  });
  return h(
    "button",
    {
      onClick: () => {
        pick(designPick);
      },
    },
    "Pick",
  );
}

describe("the panel's selection of the shown specification", () => {
  const observed = vi.fn<(state: DiscussionsState) => void>();
  function Probe() {
    observed(useDiscussions());
    return null;
  }
  const current = (): DiscussionsState => {
    const state = observed.mock.lastCall?.[0];
    if (!state) throw new Error("not mounted");
    return state;
  };
  const run = (action: (discussions: DiscussionsState) => void) => {
    act(() => {
      action(current());
    });
  };

  const openDocument = vi.fn();
  const showPanel = vi.fn();
  const provider = (specificationId: string | null, designScope?: string) =>
    h(DiscussionsProvider, {
      owner: specificationId === null ? null : { Specification: { specification_id: specificationId } },
      openDocument,
      showPanel,
      children: h(
        Fragment,
        null,
        h(Probe),
        designScope === undefined ? null : h(DesignProbe, { scope: designScope }),
      ),
    });
  const projectPage = (projectId: string) =>
    h(DiscussionsProvider, {
      owner: { Project: { project_id: projectId } },
      openDocument,
      showPanel,
      children: h(Probe),
    });

  afterEach(() => {
    observed.mockClear();
    openDocument.mockClear();
    showPanel.mockClear();
    stubs.drafts.add.mockClear();
    stubs.drafts.remove.mockClear();
    vi.mocked(startSideChatDraft).mockReset();
    vi.mocked(releaseEmptyInlineDraft).mockClear();
    stubs.composers.clear();
    stubs.anchors.reload.mockClear();
    vi.mocked(reattachDiscussionToElement).mockReset();
  });

  it.each(["Point changes", "another reattachment starts after navigation"])(
    "reconciles a successful Design reattachment when %s",
    async (transition) => {
      const view = mount(provider("s1", "point"));
      try {
        const request = { conversationId: "b1", specificationId: "s1", anchorVersion: 1 };
        run((discussions) => {
          discussions.beginReattach(request);
        });
        const anchor = current().anchors.anchors.get("b1");
        if (anchor === undefined) throw new Error("No anchor for the test discussion.");
        let finish!: (value: DiscussionAnchor) => void;
        const pending = new Promise<DiscussionAnchor>((resolve) => {
          finish = resolve;
        });
        vi.mocked(reattachDiscussionToElement).mockReturnValueOnce(pending);
        await act(async () => {
          click(query(view.container, "button"));
          await Promise.resolve();
        });
        expect(reattachDiscussionToElement).toHaveBeenCalledOnce();

        // A repeated request can name the same discussion and anchor version.
        const replacement = transition === "Point changes" ? null : { ...request };
        view.rerender(provider("s1", replacement === null ? "interact" : undefined));
        if (replacement !== null)
          run((discussions) => {
            discussions.beginReattach(replacement);
          });
        await act(async () => {
          finish(anchor);
          await pending;
        });

        expect(stubs.anchors.reload).toHaveBeenCalledOnce();
        expect(current().reattach).toBe(replacement);
      } finally {
        view.unmount();
      }
    },
  );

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
    run((discussions) => {
      discussions.openDraft("first");
    });
    replaced("first");
    expect(current().selectedDraftId).toBeNull();
    expect(current().threadOpen).toBe(false);

    run((discussions) => {
      discussions.openDraft("second");
    });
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
      draft: {
        scope: "Inline",
        conversation_id: null,
        title: "",
        revision: 3,
        body,
        attachments,
        excerpt_replies: excerptReplies,
        viewer_contexts: viewerContexts,
      },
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
    expect(releaseEmptyInlineDraft).toHaveBeenCalledExactlyOnceWith("empty", 3);
    view.unmount();
  });

  it.each(["back", "switch", "close"])(
    "releases a blank passage on %s without losing typed drafts",
    (exit) => {
      stubs.composers.set("blank", {
        projection: { text: "" },
        draft: {
          scope: "Inline",
          conversation_id: null,
          revision: 0,
          title: "",
          body: "",
          attachments: [],
          excerpt_replies: [],
          viewer_contexts: [],
        },
        pendingAttachments: [],
        posting: false,
      });
      const view = mount(provider("s1"));
      run((discussions) => {
        discussions.openDraft("blank");
      });
      if (exit === "back") {
        run((discussions) => {
          discussions.showList();
        });
      } else if (exit === "switch") {
        view.rerender(provider("s2"));
      }
      view.unmount();
      expect(releaseEmptyInlineDraft).toHaveBeenCalledExactlyOnceWith("blank", 0);
    },
  );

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

  it("shows a fork only while its source is still open, and leaves the panel alone on a project page", () => {
    const fork = (id: string) => ({
      conversation_id: id,
      draft: { id: `reply-${id}`, conversation_id: id } as Draft,
    });
    const view = mount(provider("s1"));
    run((discussions) => {
      discussions.openDiscussion("b1");
    });
    run((discussions) => {
      expect(discussions.openFork("b1", fork("f1"))).toBe(true);
    });
    expect(current().selectedId).toBe("f1");
    run((discussions) => {
      discussions.openDiscussion("b2");
    });
    run((discussions) => {
      expect(discussions.openFork("b1", fork("f2"))).toBe(false);
    });
    expect(current().selectedId).toBe("b2");

    view.rerender(projectPage("p1"));
    run((discussions) => {
      discussions.openProjectDiscussion("p1", "d1");
    });
    showPanel.mockClear();
    run((discussions) => {
      expect(discussions.openFork("d1", fork("f3"))).toBe(true);
    });
    expect(current().selectedId).toBe("f3");
    expect(showPanel).not.toHaveBeenCalled();
    view.unmount();
  });

  it.each(["switch", "back", "close", "another chat"])(
    "releases only the late side chat when interrupted by %s",
    async (exit) => {
      const view = mount(provider("s1"));
      run((discussions) => {
        discussions.openDiscussion("parent");
      });
      const draft = { id: "late", revision: 1, conversation_id: null } as Draft;
      vi.mocked(startSideChatDraft).mockResolvedValueOnce(draft);
      const opening = current().startSideChat("parent", "message", "excerpt");
      if (exit === "switch") view.rerender(provider("s2"));
      else if (exit === "back") {
        run((discussions) => {
          discussions.showList();
        });
      } else if (exit === "close") view.unmount();
      else {
        run((discussions) => {
          discussions.showSideChat("parent", "other");
        });
      }
      await act(async () => {
        await opening;
      });
      expect(stubs.drafts.add).not.toHaveBeenCalled();
      expect(releaseEmptyInlineDraft).toHaveBeenCalledExactlyOnceWith("late", 1);
      if (exit !== "close") view.unmount();
    },
  );

  it("keeps the latest side chat when two starts overlap in a detached thread", async () => {
    const view = mount(provider("s1"));
    const earlier = { id: "first", revision: 1, conversation_id: null } as Draft;
    const latest = { ...earlier, id: "second" };
    vi.mocked(startSideChatDraft).mockResolvedValueOnce(earlier).mockResolvedValueOnce(latest);
    await act(async () => {
      await Promise.all([
        current().startSideChat("parent", "first-message", "first excerpt"),
        current().startSideChat("parent", "second-message", "second excerpt"),
      ]);
    });
    expect(stubs.drafts.add).toHaveBeenCalledExactlyOnceWith(latest);
    expect(releaseEmptyInlineDraft).toHaveBeenCalledExactlyOnceWith("first", 1);
    view.unmount();
  });

  it("shows a side chat beside its parent opened from elsewhere, and not again after navigating away and back", () => {
    const sideChat = vi.fn<(id: string | null) => void>();
    function SideChatProbe() {
      sideChat(useSideChatId("parent"));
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
    expect(sideChat).toHaveBeenLastCalledWith("side");
    // Leaving the project ends the side chat; coming back shows the parent alone (D17).
    view.rerender(page("p2"));
    view.rerender(page("p1"));
    expect(current().selectedId).toBe("parent");
    expect(sideChat).toHaveBeenLastCalledWith(null);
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
