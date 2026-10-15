import { describe, expect, it } from "vitest";

import type { Message, MessageAddressed, PersonRef } from "../../generated/bindings";
import {
  type AgentTag,
  bringsAgentIn,
  composerAudience,
  editUnavailableWording,
  isTagStale,
  modeOfTag,
  sendLabel,
  tagOfMode,
  transcriptEvidence,
} from "./agentTag";

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };
/** The core's mark on your message to your agent. */
const toOwnAgent: MessageAddressed = { action: "ask", agent_owner: self };

function message(
  ordinal: number,
  person: PersonRef,
  body: string,
  agent = false,
  addressed: MessageAddressed | null = null,
): Message {
  return {
    id: `m${String(ordinal)}`,
    conversation_id: "c1",
    ordinal,
    version: 1,
    body,
    html: "",
    actor: agent ? "codex:m" : "local-human",
    author: agent ? { Provider: { provider: "codex", model: "m" } } : "LocalHuman",
    person,
    sync: "Committed",
    addressed,
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

const askTag: AgentTag = { tagged: true, action: "ask" };

describe("the stored mode and the submission (REQ-114.6)", () => {
  it("maps plain, Ask and Edit to comment, ask and agent", () => {
    const cases: Array<[AgentTag, string]> = [
      [{ tagged: false, action: "edit" }, "comment"],
      [askTag, "ask"],
      [{ tagged: true, action: "edit" }, "agent"],
    ];
    for (const [tag, mode] of cases) {
      expect(modeOfTag(tag)).toBe(mode);
      expect(tagOfMode(modeOfTag(tag), tag.action)).toEqual(tag);
    }
  });
});

describe("the dimmed tag (SCN-344)", () => {
  const asked = [message(1, self, "What changed?"), message(2, self, "Two rules.", true)];

  it("stays on and is not dimmed for follow-ups to your agent", () => {
    const evidence = transcriptEvidence(asked);
    expect(evidence.lastAddressed).toBe(1);
    expect(isTagStale(askTag, "shared", evidence, null)).toBe(false);
  });

  it("dims when another person writes after your last message to your agent, until you send, remove or toggle", () => {
    const evidence = transcriptEvidence([...asked, message(3, jana, "Looks right to me")]);
    expect(isTagStale(askTag, "shared", evidence, null)).toBe(true);
    expect(isTagStale(askTag, "shared", evidence, evidence.newest)).toBe(false);
    expect(isTagStale({ ...askTag, tagged: false }, "shared", evidence, null)).toBe(false);
    expect(isTagStale(askTag, "solo", evidence, null)).toBe(false);
  });

  it("counts a message the core marks as sent to your agent as addressed", () => {
    const evidence = transcriptEvidence([
      message(1, jana, "Hi"),
      message(2, self, "check", false, toOwnAgent),
      message(3, self, "a plain note"),
    ]);
    expect(evidence.lastAddressed).toBe(2);
    expect(isTagStale(askTag, "shared", evidence, null)).toBe(false);
  });
});

describe("first entry (SCN-369)", () => {
  it("leads only the message that brings your agent into a shared discussion", () => {
    const fresh = transcriptEvidence([message(1, jana, "Hi")]);
    expect(bringsAgentIn(askTag, "shared", fresh, false)).toBe(true);
    expect(bringsAgentIn(askTag, "shared", fresh, true)).toBe(false);
    expect(bringsAgentIn(askTag, "solo", fresh, false)).toBe(false);
    expect(bringsAgentIn({ ...askTag, tagged: false }, "shared", fresh, false)).toBe(false);
    const joined = transcriptEvidence([message(1, jana, "Hi"), message(2, self, "look", false, toOwnAgent)]);
    expect(bringsAgentIn(askTag, "shared", joined, false)).toBe(false);
  });
});

describe("the send button (SCN-370)", () => {
  it("reads what the tag does, also when dimmed", () => {
    expect(sendLabel(askTag, false)).toBe("Ask agent");
    expect(sendLabel({ tagged: true, action: "edit" }, false)).toBe("Edit with agent");
    expect(sendLabel({ tagged: false, action: "ask" }, false)).toBe("Send");
    expect(sendLabel(askTag, true)).toBe("Start with agent");
    expect(sendLabel({ tagged: false, action: "ask" }, true)).toBe("Start");
  });
});

describe("composerAudience", () => {
  it("treats an owner-only discussion as solo even while the specification is shared", () => {
    expect(composerAudience("OnlyMe", true)).toBe("solo");
    expect(composerAudience("OnlyMe", null)).toBe("solo");
    expect(composerAudience("Everyone", true)).toBe("shared");
    expect(composerAudience("Everyone", false)).toBe("solo");
    expect(composerAudience("Everyone", null)).toBeNull();
  });
});

describe("editUnavailableWording", () => {
  it("words the core's reason as the greyed Edit tooltip", () => {
    expect(editUnavailableWording("SharedDiscussionRequired")).toBe("Edits need a shared discussion");
    expect(editUnavailableWording(null)).toBeNull();
  });
});
