// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { Message, PersonRef } from "../../generated/bindings";
import {
  locateExtensionCommands,
  locatePeerTokens,
  locateReferences,
  locateSkillMentions,
  steerAgentWithMessage,
} from "../../ipc/composer";
import { AgentRequestActions } from "./AgentRequestActions";

vi.mock("../../ipc/composer", () => ({
  steerAgentWithMessage: vi.fn(),
  locateSkillMentions: vi.fn(),
  locatePeerTokens: vi.fn(),
  locateReferences: vi.fn(),
  locateExtensionCommands: vi.fn(),
}));

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };

function message(ordinal: number, waiting: boolean): Message {
  return {
    id: `m${String(ordinal)}`,
    conversation_id: "c1",
    ordinal,
    version: 1,
    body: "Can you check REQ-012?",
    html: "",
    actor: "local-human",
    author: "LocalHuman",
    person: jana,
    sync: "Committed",
    addressed: waiting ? { action: "edit", agent_owner: self } : null,
    agent_request: waiting ? { agent_owner: self, state: "Waiting", card: "Decide" } : null,
    replies_to: null,
    suggested_replies: [],
    attachments: [],
    design_pictures: [],
    second_agent: false,
    excerpt_replies: [],
    viewer_contexts: [],
    side_chats: [],
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

const buttons = (container: HTMLElement) =>
  Array.from(container.querySelectorAll("button")).map((button) => button.textContent);
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

describe("Steer my agent under the transcript", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(locateSkillMentions).mockResolvedValue([]);
    vi.mocked(locatePeerTokens).mockResolvedValue([]);
    vi.mocked(locateReferences).mockResolvedValue([]);
    vi.mocked(locateExtensionCommands).mockResolvedValue([]);
  });

  function show(messages: Message[], steerableAfter: number | null) {
    const outcomes: Array<{ failure: string | null; notice: string | null }> = [];
    const changed = vi.fn();
    const view = mount(
      h(AgentRequestActions, {
        messages,
        steerableAfter,
        onChanged: changed,
        onOutcome: (outcome) => outcomes.push(outcome),
      }),
    );
    return { view, outcomes, changed };
  }

  it("shows nothing when there is no request and the agent is not cooking", () => {
    const { view } = show([message(1, false)], null);
    expect(view.container.querySelector("ul")).toBeNull();
  });

  it("offers Steer my agent beside a later message while the agent cooks, and reports why it became a follow-up", async () => {
    vi.mocked(steerAgentWithMessage).mockResolvedValue({
      AddedToFollowUps: { follow_up_id: "f2", reason: "The turn takes no messages yet." },
    });
    const { view, outcomes } = show([message(1, false), message(5, false)], 4);
    expect(buttons(view.container)).toEqual(["Steer my agent"]);
    click(query(view.container, "button"));
    await settle();
    expect(steerAgentWithMessage).toHaveBeenCalledExactlyOnceWith("m5");
    expect(outcomes.at(-1)?.notice).toBe("Added to your follow-ups: The turn takes no messages yet.");
  });

  it("offers only Steer my agent on a request that waits while the agent cooks: its card has Approve", () => {
    const { view } = show([message(5, true)], 4);
    expect(buttons(view.container)).toEqual(["Steer my agent"]);
  });

  it("shows the message as the reader sees it, never its stored token links", async () => {
    const reference = "[#REQ-012](peer-ref:requirement/REQ-012)";
    const body = `Please reword ${reference}`;
    const start = body.indexOf(reference);
    vi.mocked(locateReferences).mockResolvedValue([
      {
        kind: "requirement",
        label: "#REQ-012",
        passage: null,
        start_utf8: start,
        end_utf8: start + reference.length,
        start_utf16: start,
        end_utf16: start + reference.length,
      },
    ]);
    const { view } = show([{ ...message(5, false), body }], 4);
    await settle();
    expect(query(view.container, ".discussion-agent-request-excerpt").textContent).toBe(
      "Please reword #REQ-012",
    );
    expect(view.container.innerHTML).not.toContain("](peer-");
  });
});
