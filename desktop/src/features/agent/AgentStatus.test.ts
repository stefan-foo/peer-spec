// @vitest-environment happy-dom
import { act, createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import type { DiscussionInboxRow } from "../../generated/bindings";
import type { WaitingForYou } from "../home/useWaitingForYou";
import { AgentStatus } from "./AgentStatus";

vi.mock("../../app/appCommands", () => ({
  useAppCommand: vi.fn(),
  commandShortcutLabel: () => "Ctrl+Shift+A",
}));
vi.mock("../../app/useCoalescedRead", () => ({ useCoalescedRead: () => () => undefined }));
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ cache: { subscribe: () => () => undefined } }),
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
vi.mock("../../ipc/discussions", () => ({ markDiscussionsRead: vi.fn().mockResolvedValue(undefined) }));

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
  },
});
const question = row("Question thread", "NeedsInput", "Question", true);
const review = row("Review thread", "ReadyForReview", "Review");
const work = row("Working thread", "Working", null);
const reply = row("Reply thread", "Unread", null, true);
let state: WaitingForYou;
let mounted: Mounted | undefined;
afterEach(() => {
  mounted?.unmount();
  mounted = undefined;
  vi.clearAllMocks();
});
const reset = () => {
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
    expect(button.textContent).toContain("3 running");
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
    expect(query(mounted.container, ".agent-status-button").textContent).toContain("3 running");
  });
  it("updates a reply badge without opening a surface or taking focus", () => {
    reset();
    const onOpen = vi.fn();
    mounted = mount(createElement(AgentStatus, { specificationId: null, onOpen }));
    const button = query(mounted.container, ".agent-status-button");
    button.focus();
    state = { ...state, items: [], count: 0, replies: { items: [reply], attention_count: 0 } };
    mounted.rerender(createElement(AgentStatus, { specificationId: null, onOpen }));
    expect(query(mounted.container, ".agent-status-button").textContent).toContain("3 running");
    expect(document.activeElement).toBe(button);
    expect(mounted.container.querySelector('[role="dialog"]')).toBeNull();
    expect(onOpen).not.toHaveBeenCalled();
  });
});
