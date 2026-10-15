import { describe, expect, it } from "vitest";

import type { Message, PersonRef } from "../../generated/bindings";
import {
  type AgentTag,
  bringsAgentIn,
  defaultMode,
  isTagStale,
  modeOfTag,
  sendLabel,
  tagOfMode,
  transcriptEvidence,
} from "./agentTag";
import { submitModeOf } from "./composerSession";

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "pin-p-jana" };

function message(ordinal: number, person: PersonRef, body: string, agent = false): Message {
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
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

const askTag: AgentTag = { tagged: true, action: "ask" };

describe("the stored mode and the submission (REQ-114.6)", () => {
  it("maps plain, Ask and Edit to comment, ask and agent, and those to Post, Ask and Agent", () => {
    const cases: Array<[AgentTag, string, string]> = [
      [{ tagged: false, action: "edit" }, "comment", "Post"],
      [askTag, "ask", "Ask"],
      [{ tagged: true, action: "edit" }, "agent", "Agent"],
    ];
    for (const [tag, mode, submitted] of cases) {
      expect(modeOfTag(tag)).toBe(mode);
      expect(submitModeOf(modeOfTag(tag))).toBe(submitted);
      expect(tagOfMode(modeOfTag(tag), tag.action)).toEqual(tag);
    }
  });
});

describe("defaults (SCN-343)", () => {
  it("tags your agent with Ask alone and leaves a shared discussion untagged", () => {
    expect(defaultMode("solo")).toBe("ask");
    expect(defaultMode("shared")).toBe("comment");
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

  it("counts a message holding your agent's token as addressed", () => {
    const evidence = transcriptEvidence([
      message(1, jana, "Hi"),
      message(2, self, "[@agent](peer-agent:self) check"),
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
    const joined = transcriptEvidence([
      message(1, jana, "Hi"),
      message(2, self, "[@agent](peer-agent:self) look"),
    ]);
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
