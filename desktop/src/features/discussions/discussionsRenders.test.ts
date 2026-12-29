// @vitest-environment happy-dom
import { type ReactNode, act, createElement as h, memo } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Mounted, mount } from "../../components/mountForTest";
import type { ComposerState, Draft, DiscussionSummary } from "../../generated/bindings";
import { setConversationResolved } from "../../ipc/discussions";
import { type ComposerApi, ComposerSession } from "../composer/composerSession";
import { useComposerSnapshot } from "../composer/ComposerSessions";
import { projectBody } from "../composer/mentionProjection";
import { useDocumentDiscussions } from "../reader/useDocumentDiscussions";
import { DiscussionList } from "./DiscussionList";
import { type DiscussionActions, DiscussionsProvider, useDiscussionActions } from "./DiscussionsContext";
import type { DiscussionList as LoadedList } from "./useDiscussionList";

/**
 * SPEC-015 REQ-098.1: typing in a composer, a composer being added to the owner's drafts and a
 * selection elsewhere re-render neither the Discussions panel's list nor the reader.
 */

const summary = (id: string, title: string): DiscussionSummary => ({
  id,
  specification_id: "s1",
  project_id: null,
  scope: "Global",
  visibility: "Everyone",
  may_delete: true,
  title,
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  has_unread_agent_reply: false,
  last_activity_at: null,
  preview: null,
  starter: null,
  // A question waiting for the person gives the row a status line.
  attention: "Question",
  group: "NeedsInput",
  design_request: null,
  side_chat_parent: null,
  is_fork: false,
});

const replyDraft = (id: string, conversationId: string): Draft => ({
  composer_preferences: {
    to: { kind: "own_agent" },
    model: null,
    mode: null,
    commands_allowed: false,
  },
  scope: "Global",
  visibility: "Everyone",
  id,
  specification_id: "s1",
  project_id: null,
  conversation_id: conversationId,
  revision: 1,
  title: "",
  body: "",
  attachments: [],
  excerpt_replies: [],
  viewer_contexts: [],
  side_chat_parent: null,
});

const stubs = vi.hoisted(() => {
  const noAnchors = new Map();
  return {
    anchors: {
      anchors: noAnchors,
      summaries: new Map(),
      loaded: true,
      failure: null,
      reload: () => undefined,
    },
    list: {
      items: [] as unknown[],
      hasMore: false,
      loading: false,
      failure: null,
      loadMore: () => undefined,
    },
    editing: { activity: null, failure: null, busy: false, commandFailure: null, actions: null },
    registry: {
      peek: () => undefined,
      observePosted: () => () => undefined,
      observeReplaced: () => () => undefined,
    },
    draftActions: {
      add: () => undefined,
      remove: () => undefined,
      posted: () => undefined,
      replyDraft: () => Promise.reject(new Error("not used")),
    },
    /** Adds a composer to the owner's drafts, as showing a thread does for its reply composer. */
    addDraft: null as ((draft: unknown) => void) | null,
    passThrough: ({ children }: { children: ReactNode }) => children,
    /** Renders since the last reset: every list row, the reader and the composer. */
    renders: { rows: 0, reader: 0, composer: 0 },
  };
});

vi.mock("../../ipc/discussions", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../ipc/discussions")>()),
  setConversationResolved: vi.fn(),
}));
vi.mock("./useSpecificationAnchors", () => ({ useSpecificationAnchors: () => stubs.anchors }));
vi.mock("./useDiscussionList", () => ({ useDiscussionList: () => stubs.list }));
vi.mock("../editing/useEditing", () => ({ useSpecificationEditing: () => stubs.editing }));
vi.mock("../collaboration/useSharing", () => ({
  useSharing: () => ({ sharing: null, reload: () => undefined }),
}));
vi.mock("../composer/useDiscussionDrafts", async () => {
  const { useMemo, useState } = await import("react");
  return {
    useDiscussionDrafts: () => {
      const [drafts, setDrafts] = useState<unknown[]>([]);
      stubs.addDraft = (draft) => {
        setDrafts((known) => [draft, ...known]);
      };
      // The composer actions are stable per owner, as the real hook's are.
      return useMemo(
        () => ({
          drafts,
          anchors: stubs.anchors.anchors,
          loaded: true,
          failure: null,
          ...stubs.draftActions,
        }),
        [drafts],
      );
    },
  };
});
vi.mock("../composer/ComposerSessions", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../composer/ComposerSessions")>()),
  ComposerSessionsProvider: stubs.passThrough,
  useComposerRegistry: () => stubs.registry,
}));
// Counts the rows' renders; every list render renders each row again, whose status is a new value.
vi.mock("./DiscussionRow", async (importOriginal) => {
  const { PostedDiscussionRow } = await importOriginal<typeof import("./DiscussionRow")>();
  return {
    PostedDiscussionRow: memo(function CountedRow(props: Parameters<typeof PostedDiscussionRow>[0]) {
      stubs.renders.rows += 1;
      return h(PostedDiscussionRow, props);
    }),
  };
});
vi.mock("../agent/QuestionSessions", () => ({ QuestionSessionsProvider: stubs.passThrough }));
vi.mock("../composer/AgentModels", () => ({ AgentModelsProvider: stubs.passThrough }));

const composerState: ComposerState = {
  to: { kind: "own_agent" },
  editing_action: "Agent",
  next_submission_queued: false,
  waiting_job_id: null,
  selection: { model: { provider: "codex", model_id: "m" }, reasoning_effort: "high" },
  send_unavailable: null,
  agent_mode_unavailable: null,
  offers_visibility_choice: false,
  audience: "Solo",
  turn_run_id: null,
  stop_requested: false,
  ask: null,
  turn_answers_only: false,
  unsandboxed_commands: false,
  mode: "ask",
  mode_overridden: false,
  auto_review_unavailable: null,
  commands_allowed: false,
  app_screenshots_allowed: false,
  to_notice: null,
  to_unavailable: null,
  attachments_unavailable: null,
  image_input: "Supported",
  compact_command: "CompactsNow",
  send_without_text: false,
  agents: [],
};

/** A composer session whose host answers only what loading and typing ask. */
function typingSession(): ComposerSession {
  const never = () => Promise.reject(new Error("not used in this test"));
  const api: ComposerApi = {
    submitAndAct: never,
    submitDesignScreen: never,
    submissionReceipt: never,
    queueFollowUp: never,
    editFollowUp: never,
    takeBackQueuedEdit: never,
    saveDraft: never,
    addDraftAttachment: never,
    removeDraftAttachment: never,
    addDraftExcerptReply: never,
    updateDraftExcerptReplyNote: never,
    removeDraftExcerptReply: never,
    readDraft: never,
    saveComposerPreferences: never,
    setDraftVisibility: never,
    composerStateForDraft: () => Promise.resolve(composerState),
    conversationSnapshot: never,
    latestHumanMessage: never,
    beginAgentAction: never,
    retryFailedRun: never,
    dismissRunFailure: never,
    resetAgentContext: never,
    compactAgentContext: never,
    stopAgent: never,
    setSecondAgent: never,
    removeSecondAgent: never,
    locateSkillMentions: () => Promise.resolve([]),
    locateExtensionCommands: () => Promise.resolve([]),
    locatePeerTokens: () => Promise.resolve([]),
    locateReferences: () => Promise.resolve([]),
    prepareSkillMentions: never,
    refinePrompt: never,
    cancelOperation: never,
  };
  return new ComposerSession(
    replyDraft("typed", "c1"),
    { api, newId: () => "id", later: () => () => undefined },
    { Specification: { specification_id: "s1" } },
  );
}

describe("what a change in the discussions state re-renders", () => {
  const renders = stubs.renders;
  let actions: DiscussionActions | null = null;
  let view: Mounted | null = null;

  function Reader() {
    useDocumentDiscussions();
    renders.reader += 1;
    return null;
  }
  function ComposerProbe({ session }: { session: ComposerSession }) {
    renders.composer += 1;
    return h("p", null, useComposerSnapshot(session).projection.text);
  }
  function Actions() {
    actions = useDiscussionActions();
    return null;
  }

  const session = typingSession();
  const opened = vi.fn();
  const needsYou: LoadedList = {
    items: [],
    hasMore: false,
    loading: false,
    failure: null,
    loadMore: () => undefined,
  };

  beforeEach(async () => {
    await session.load();
    stubs.list.items = [summary("c1", "Naming"), summary("c2", "Scope")];
    view = mount(
      h(DiscussionsProvider, {
        owner: { Specification: { specification_id: "s1" } },
        children: [
          h(Actions, { key: "actions" }),
          h(DiscussionList, {
            key: "list",
            needsYou,
            open: stubs.list as LoadedList,
            shownPath: null,
            place: "all",
            onPlaceChange: () => undefined,
            order: "activity",
            onOrderChange: () => undefined,
            documentPaths: [],
            listRef: null,
            onOpen: opened,
          }),
          h(Reader, { key: "reader" }),
          h(ComposerProbe, { key: "composer", session }),
        ],
      }),
    );
    // The session's state read settles after mounting.
    await new Promise((resolve) => setTimeout(resolve, 0));
    renders.rows = 0;
    renders.reader = 0;
    renders.composer = 0;
    opened.mockClear();
  });

  afterEach(() => {
    view?.unmount();
    view = null;
    actions = null;
  });

  const act$ = (change: (discussions: DiscussionActions) => void) => {
    act(() => {
      if (actions === null) throw new Error("not mounted");
      change(actions);
    });
  };

  it("re-renders only the composer on a keystroke", () => {
    for (const text of ["N", "Na", "Nam"]) {
      act(() => {
        session.setProjection(projectBody(text, []));
      });
    }
    expect(renders).toEqual({ rows: 0, reader: 0, composer: 3 });
  });

  it("re-renders neither the list nor the reader when a reply composer joins the drafts", () => {
    act(() => {
      stubs.addDraft?.(replyDraft("r2", "c2"));
    });
    expect(renders).toEqual({ rows: 0, reader: 0, composer: 0 });
  });

  it("re-renders the list but not the reader when a row is selected without opening it", () => {
    act$((discussions) => {
      discussions.select("c2");
    });
    expect(renders.rows).toBe(2);
    expect(renders.reader).toBe(0);
  });

  it("re-renders neither when a discussion of another specification is opened", () => {
    act$((discussions) => {
      discussions.openDiscussionIn("s2", "x1");
    });
    expect(renders).toEqual({ rows: 0, reader: 0, composer: 0 });
  });

  it("archives a row in place, without selecting or opening it, and says why when it fails", async () => {
    const archive = document.querySelectorAll<HTMLElement>('[aria-label="Archive"]')[1];
    if (archive === undefined) throw new Error("Missing Archive");
    vi.mocked(setConversationResolved).mockRejectedValueOnce(new Error("It changed."));
    await act(async () => {
      archive.click();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(setConversationResolved).toHaveBeenCalledWith(expect.objectContaining({ id: "c2" }), true);
    expect(opened).not.toHaveBeenCalled();
    expect(document.querySelector('[aria-selected="true"]')).toBeNull();
    expect(document.body.textContent).toContain("The discussion could not be archived");
  });

  it("opens the clicked row, not the one selected before the click", () => {
    act$((discussions) => {
      discussions.select("c1");
    });
    const row = [...document.querySelectorAll<HTMLElement>('[role="option"]')].find((option) =>
      option.textContent.includes("Scope"),
    );
    if (row === undefined) throw new Error("no Scope row");
    act(() => {
      row.click();
    });
    expect(opened).toHaveBeenCalledWith("pointer", "c2", null);
  });

  it("re-renders the reader when a thread opens, for its focused marker", () => {
    act$((discussions) => {
      discussions.openDiscussion("c1");
    });
    expect(renders.reader).toBe(1);
  });
});
