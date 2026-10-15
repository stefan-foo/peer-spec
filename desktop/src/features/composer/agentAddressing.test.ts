import { describe, expect, it } from "vitest";

import type { PersonRef } from "../../generated/bindings";
import {
  type Addressed,
  addressEdit,
  chooseAgent,
  chooseCommand,
  choosePerson,
  hasAgentToken,
  leadWithAgentToken,
  removeTag,
  selectAction,
  toggleTag,
} from "./agentAddressing";
import { addressingSource, commandSource } from "./completion";
import { type Projection, editProjectionAt, sourceOf } from "./mentionProjection";
import { findCompletionToken } from "./skillToken";

const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: "pin-p-jana" };
const plain = (text: string): Projection => ({ text, mentions: [] });
const untagged = (text: string): Addressed => ({
  projection: plain(text),
  tag: { tagged: false, action: "ask" },
});

/** Types `text` at the end of the draft, as the text area reports it, and lets the box address it. */
function type(state: Addressed, text: string): Addressed {
  const next = state.projection.text + text;
  return addressEdit(state, editProjectionAt(state.projection, next, next.length).projection);
}

/** Deletes the character before `caret` (Backspace). */
function backspace(state: Addressed, caret: number): Addressed {
  const text = state.projection.text;
  const next = text.slice(0, caret - 1) + text.slice(caret);
  return addressEdit(state, editProjectionAt(state.projection, next, caret - 1).projection);
}

describe("the @ list (SCN-363)", () => {
  it("lists your agent first and the people of a shared discussion, filtered by what was typed", () => {
    const source = addressingSource([jana, { id: "self", label: "", is_self: true, pin: null }], false);
    expect(source.items("")).toEqual([{ kind: "agent" }, { kind: "person", person: jana }]);
    expect(source.items("a")).toEqual([{ kind: "agent" }]);
    expect(source.items("ja")).toEqual([{ kind: "person", person: jana }]);
    // At most one agent token: once it is in the text the list no longer offers it.
    expect(addressingSource([jana], true).items("")).toEqual([{ kind: "person", person: jana }]);
  });

  it("replaces the typed @a with the agent token and turns the chip on with Ask", () => {
    const state = untagged("Can @a");
    const token = findCompletionToken(state.projection.text, 6, ["$", "@", "/"]);
    expect(token).toMatchObject({ trigger: "@", start: 4, end: 6, query: "a" });
    const chosen = chooseAgent(state, 4, 6);
    expect(chosen.tag).toEqual({ tagged: true, action: "ask" });
    expect(chosen.projection.text).toBe("Can @agent ");
    expect(sourceOf(chosen.projection)).toBe("Can [@agent](peer-agent:self) ");
  });

  it("keeps Edit when it is already selected", () => {
    const chosen = chooseAgent({ projection: plain("@"), tag: { tagged: true, action: "edit" } }, 0, 1);
    expect(chosen.tag).toEqual({ tagged: true, action: "edit" });
  });
});

describe("the / list (SCN-364, SCN-345)", () => {
  it("opens only at the start of the message, with a description for each command", () => {
    expect(findCompletionToken("/", 1, ["$", "@", "/"])).toMatchObject({ trigger: "/", query: "" });
    expect(findCompletionToken("see /", 5, ["$", "@", "/"])).toBeNull();
    expect(commandSource.items("").map((item) => item.kind === "command" && item.name)).toEqual([
      "/ask",
      "/edit",
    ]);
    expect(commandSource.items("e").map((item) => item.kind === "command" && item.description)).toEqual([
      "Ask your agent to propose changes for review",
    ]);
  });

  it("turns a typed /edit into the tag with Edit and the agent token at the start", () => {
    const state = type(untagged(""), "/edit ");
    expect(state.tag).toEqual({ tagged: true, action: "edit" });
    const typed = type(state, "tighten REQ-012");
    expect(typed.projection.text).toBe("@agent tighten REQ-012");
    expect(typed.projection.text).not.toContain("/edit");
    expect(sourceOf(typed.projection)).toBe("[@agent](peer-agent:self) tighten REQ-012");
  });

  it("turns /ask into the tag with Ask and adds no token", () => {
    const chosen = chooseCommand(untagged("/as"), "ask", 0, 3);
    expect(chosen).toEqual({ projection: plain(""), tag: { tagged: true, action: "ask" } });
    expect(type(untagged(""), "/ask what changed?").projection.text).toBe("what changed?");
  });

  it("does not add a second agent token for /edit", () => {
    const withToken = chooseAgent(untagged("@"), 0, 1);
    const edited = chooseCommand({ ...withToken, projection: { ...withToken.projection } }, "edit", 0, 0);
    expect(edited.projection.mentions.filter((mention) => mention.peer?.kind === "agent")).toHaveLength(1);
  });
});

describe("token and chip in sync (SCN-367)", () => {
  it("keeps the sentence in place, turns the chip off when the token is deleted, and adds no token when turned on again", () => {
    let state = untagged("Can @");
    state = chooseAgent(state, 4, 5);
    state = type(state, "check REQ-012, and @");
    const at = state.projection.text.length;
    state = choosePerson(state, at - 1, at, jana);
    state = type(state, "confirm 57?");
    expect(state.projection.text).toBe("Can @agent check REQ-012, and @Jana confirm 57?");
    expect(state.tag).toEqual({ tagged: true, action: "ask" });
    expect(sourceOf(state.projection)).toBe(
      "Can [@agent](peer-agent:self) check REQ-012, and [@Jana](peer-person:p-jana) confirm 57?",
    );

    // Backspace at the end of the agent token removes all of it and turns the chip off.
    const edited = backspace(state, "Can @agent".length);
    expect(edited.projection.text).toBe("Can  check REQ-012, and @Jana confirm 57?");
    expect(hasAgentToken(edited.projection)).toBe(false);
    expect(edited.tag.tagged).toBe(false);
    // The person token is untouched.
    expect(edited.projection.mentions.map((mention) => mention.peer?.kind)).toEqual(["person"]);

    const again = toggleTag(edited);
    expect(again.tag.tagged).toBe(true);
    expect(again.projection).toBe(edited.projection);
  });

  it("removes the agent token with the chip's ✕", () => {
    const tagged = chooseAgent(untagged("Can @ help?"), 4, 5);
    const removed = removeTag(tagged);
    expect(removed.projection.text).toBe("Can help?");
    expect(removed.tag.tagged).toBe(false);
  });

  it("turns a typed @agent into the token, and leaves @agents and e-mail addresses as text", () => {
    const typed = type(untagged(""), "ask @agent, please");
    expect(typed.tag.tagged).toBe(true);
    expect(sourceOf(typed.projection)).toBe("ask [@agent](peer-agent:self), please");
    for (const text of ["@agents ", "email@agent ", "@agent-x "]) {
      expect(type(untagged(""), text).tag.tagged).toBe(false);
    }
  });

  it("sets Ask / Edit only from the bar, tagging without a token", () => {
    const edit = selectAction(untagged("hello"), "edit");
    expect(edit).toEqual({ projection: plain("hello"), tag: { tagged: true, action: "edit" } });
  });
});

describe("first entry (SCN-369)", () => {
  it("puts the agent token at the start unless the text holds one", () => {
    const led = leadWithAgentToken(plain("what changed?"));
    expect(sourceOf(led)).toBe("[@agent](peer-agent:self) what changed?");
    expect(leadWithAgentToken(led)).toBe(led);
  });
});
