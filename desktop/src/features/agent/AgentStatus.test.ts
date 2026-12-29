// @vitest-environment happy-dom
import { act, createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import type { DiscussionInboxRow, PendingAppView } from "../../generated/bindings";
import { runWorkSteps } from "../../ipc/agentRuns";
import { answerAppViewPermission } from "../../ipc/appViews";
import type { WaitingForYou } from "../home/useWaitingForYou";
import { AgentStatus } from "./AgentStatus";

vi.mock("../../app/appCommands", () => ({
  useAppCommand: vi.fn(),
  commandShortcutLabel: () => "Ctrl+Shift+A",
}));
const cache = { subscribe: () => () => undefined };
let readRun = false;
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ cache, ready: readRun }),
}));
vi.mock("../home/HomeState", () => ({ useHome: () => ({ waiting: state }) }));
vi.mock("../editing/useEditing", () => ({
  useSpecificationEditing: () => ({
    activity: null,
    actions: null,
    busy: false,
    loadFailure: null,
    commandFailure: null,
    dispatchFailure: null,
  }),
}));
vi.mock("../editing/ActivityPresenter", () => ({ useActivityPresenter: () => null }));
vi.mock("../editing/ActivityPopover", () => ({ ActivityPanel: () => null }));
vi.mock("./ConversationQuestions", () => ({ ConversationQuestions: () => null }));
vi.mock("./AppViewApproval", async (original) => ({
  ...(await original<typeof import("./AppViewApproval")>()),
  useAppViewApprovals: () => ({ requests: screenshotRequests, failure: null, refresh: refreshScreenshots }),
}));
vi.mock("../../ipc/appViews", () => ({ answerAppViewPermission: vi.fn().mockResolvedValue(null) }));
vi.mock("../../ipc/agentRuns", () => ({ runWorkSteps: vi.fn() }));
vi.mock("../../ipc/discussions", () => ({
  conversationSnapshot: vi.fn().mockResolvedValue({ active_run_id: "retry-run" }),
  markDiscussionsRead: vi.fn().mockResolvedValue(undefined),
}));

import { markDiscussionsRead } from "../../ipc/discussions";

const row = (
  id: string,
  group: DiscussionInboxRow["discussion"]["group"],
  attention: DiscussionInboxRow["discussion"]["attention"],
  unread = false,
): DiscussionInboxRow => ({
  specification_id: "s",
  specification_title: "Updater",
  project_id: null,
  project_title: null,
  discussion: {
    id,
    specification_id: "s",
    project_id: null,
    scope: "Global",
    visibility: "Everyone",
    may_delete: true,
    title: id,
    ordinal: 1,
    message_version: 4,
    read_message_version: unread ? 3 : 4,
    resolution_version: 0,
    resolved: false,
    latest_message_ordinal: 1,
    is_unread: unread,
    has_unread_agent_reply: unread,
    last_activity_at: null,
    preview: null,
    starter: null,
    attention,
    group,
    design_request: null,
    side_chat_parent: null,
    is_fork: false,
  },
});
const question = row("Question thread", "NeedsInput", "Question", true);
const review = row("Review thread", "ReadyForReview", "Review");
const work = row("Working thread", "Working", null);
const reply = row("Reply thread", "Unread", null, true);
let state: WaitingForYou;
let mounted: Mounted | undefined;
let screenshotRequests: PendingAppView[];
const refreshScreenshots = vi.fn();
afterEach(() => {
  mounted?.unmount();
  mounted = undefined;
  readRun = false;
  vi.restoreAllMocks();
  vi.clearAllMocks();
});
const reset = () => {
  screenshotRequests = [];
  state = {
    items: [question, review],
    count: 1,
    inbox: {
      items: [question, review, work, reply],
      counts: { needs_input: 1, ready_for_review: 1, working: 3, unread: 1, recent: 0 },
      waiting_for_you_count: 1,
      next_cursor: null,
      has_more: false,
    },
    replies: { items: [question, review, reply], attention_count: 1 },
    failure: null,
    more: false,
    refresh: vi.fn(),
    showMore: vi.fn(),
  };
};

describe("Agent Status popover", () => {
  it("shows the core groups with Home's badges, opens only by a click, and restores focus on Escape", () => {
    reset();
    const onOpen = vi.fn();
    mounted = mount(createElement(AgentStatus, { specificationId: null, onOpen }));
    const button = query(mounted.container, ".agent-status-button");
    expect(button.textContent).toContain("1 need you");
    expect(button.textContent).toContain("3 working");
    expect(mounted.container.querySelector('[role="dialog"]')).toBeNull();
    click(button);
    expect(query(mounted.container, '[role="dialog"]').getAttribute("popover")).toBe("manual");
    expect(query(mounted.container, '[role="dialog"] h2').textContent).toBe("Agent work");
    expect(query(mounted.container, 'section[aria-label="Needs you"]').textContent).toContain("Question");
    expect(query(mounted.container, 'section[aria-label="Needs you"]').textContent).toContain("Review");
    expect(mounted.container.querySelector('section[aria-label="Ready for review"]')).toBeNull();
    expect(query(mounted.container, 'section[aria-label="Working"]').textContent).toContain("Working thread");
    expect(query(mounted.container, 'section[aria-label="Replies"]').textContent).toContain("Reply thread");
    expect(query(mounted.container, 'section[aria-label="Replies"]').textContent).not.toContain(
      "Question thread",
    );
    expect(mounted.container.querySelector("footer")).toBeNull();
    pressKey(query(mounted.container, '[role="dialog"]'), "Escape");
    expect(document.activeElement).toBe(button);
    click(button);
    click(query(mounted.container, 'section[aria-label="Needs you"] .home-waiting-row'));
    expect(onOpen).toHaveBeenCalledWith(question);
    expect(mounted.container.querySelector('[role="dialog"]')).toBeNull();
  });
  it("times a retry from its current run, even if the last message is sixteen hours old", async () => {
    reset();
    const now = new Date(2026, 10, 22, 18).getTime();
    vi.spyOn(Date, "now").mockReturnValue(now);
    readRun = true;
    const inbox = state.inbox!;
    const old = new Date(now - 16 * 60 * 60 * 1000).toISOString();
    state = {
      ...state,
      inbox: {
        ...inbox,
        items: [
          { ...work, discussion: { ...work.discussion, last_activity_at: old } },
          { ...reply, discussion: { ...reply.discussion, last_activity_at: old } },
        ],
      },
      replies: {
        items: [{ ...reply, discussion: { ...reply.discussion, last_activity_at: old } }],
        attention_count: 0,
      },
    };
    let finish!: (steps: Awaited<ReturnType<typeof runWorkSteps>>) => void;
    vi.mocked(runWorkSteps).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    mounted = mount(createElement(AgentStatus, { specificationId: null, onOpen: vi.fn() }));
    click(query(mounted.container, ".agent-status-button"));
    const working = query(mounted.container, 'section[aria-label="Working"]');
    expect(working.textContent).not.toContain("16h");
    expect(query(mounted.container, 'section[aria-label="Replies"]').textContent).toContain("16h");
    await act(async () => {
      await Promise.resolve();
    });
    expect(runWorkSteps).toHaveBeenCalledWith("retry-run");
    await act(async () => {
      finish([
        {
          kind: "Command",
          label: "Read",
          detail: null,
          started_at: new Date(now - 12000).toISOString(),
          ended_at: null,
        },
      ]);
    });
    expect(working.textContent).toContain("0:12");
  });
  it("passes displayed versions to Mark replies read without clearing attention locally", async () => {
    reset();
    mounted = mount(createElement(AgentStatus, { specificationId: null, onOpen: vi.fn() }));
    const container = mounted.container;
    click(query(container, ".agent-status-button"));
    await act(async () => {
      click(query(container, 'section[aria-label="Replies"] .ps-button'));
      await Promise.resolve();
    });
    expect(markDiscussionsRead).toHaveBeenCalledWith([
      { conversation_id: question.discussion.id, message_version: 4 },
      { conversation_id: reply.discussion.id, message_version: 4 },
    ]);
    expect(state.refresh).toHaveBeenCalled();
    expect(query(mounted.container, ".agent-status-button").textContent).toContain("1 need you");
    expect(query(mounted.container, ".agent-status-button").textContent).toContain("3 working");
  });
  it("updates a reply badge without opening a surface or taking focus", () => {
    reset();
    const onOpen = vi.fn();
    mounted = mount(createElement(AgentStatus, { specificationId: null, onOpen }));
    const button = query(mounted.container, ".agent-status-button");
    button.focus();
    state = { ...state, items: [], count: 0, replies: { items: [reply], attention_count: 0 } };
    mounted.rerender(createElement(AgentStatus, { specificationId: null, onOpen }));
    expect(query(mounted.container, ".agent-status-button").textContent).toContain("3 working");
    expect(document.activeElement).toBe(button);
    expect(mounted.container.querySelector('[role="dialog"]')).toBeNull();
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("announces a screenshot approval from another chat and lets the person decide it from Agent work", async () => {
    reset();
    const onOpen = vi.fn();
    const status = createElement(AgentStatus, { specificationId: null, onOpen });
    mounted = mount(status);
    const { container } = mounted;
    const button = query(container, ".agent-status-button");
    button.focus();
    screenshotRequests = [
      {
        request_id: "screenshot-1",
        run_id: "remote-run",
        conversation_id: "other-chat",
        conversation_title: "Review the toolbar",
        reason: null,
        state: "AwaitingApproval",
        can_allow_for_chat: true,
      },
    ];
    mounted.rerender(createElement(AgentStatus, { specificationId: null, onOpen }));
    expect(query(container, ".agent-status-screenshot-indicator")).toBeDefined();
    expect(query(container, '[role="status"]').textContent).toBe("1 screenshot approval pending");
    expect(button.getAttribute("aria-label")).toContain("1 screenshot approval pending");
    expect(button.textContent).toContain("1 need you");
    expect(button.textContent).toContain("3 working");
    expect(document.activeElement).toBe(button);
    expect(container.querySelector('[role="dialog"]')).toBeNull();

    click(button);
    const card = query(container, 'section[aria-label="Screenshot approvals"] .app-view-approval');
    expect(card.textContent).toContain("Chat Review the toolbar");
    const deny = Array.from(card.querySelectorAll("button")).find(
      (candidate) => candidate.textContent === "Deny",
    );
    if (deny === undefined) throw new Error("No Deny button");
    await act(async () => {
      click(deny);
    });
    expect(answerAppViewPermission).toHaveBeenCalledExactlyOnceWith("screenshot-1", "Deny");
    expect(refreshScreenshots).toHaveBeenCalledOnce();
    expect(onOpen).not.toHaveBeenCalled();
  });
});
