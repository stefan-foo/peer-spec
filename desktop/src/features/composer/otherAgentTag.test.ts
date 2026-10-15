import { describe, expect, it } from "vitest";

import type { EncodedPeerToken, Message, PersonRef } from "../../generated/bindings";
import {
  type Addressed,
  addressEdit,
  agentTokenOwner,
  chooseAgent,
  chooseCommand,
  chooseOtherAgent,
  hasAgentToken,
  selectAction,
  toggleTag,
} from "./agentAddressing";
import {
  type AgentTag,
  bringsAgentIn,
  isTagStale,
  modeOfTag,
  sendLabel,
  tagOfDraft,
  transcriptEvidence,
} from "./agentTag";
import { addressingSource, itemPresentation, taggedAgentOf } from "./completion";
import { type Projection, editProjectionAt, sourceOf } from "./mentionProjection";

const ownPin = "a".repeat(64);
const janaPin = "b".repeat(64);
const minaPin = "c".repeat(64);
const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: janaPin };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: minaPin };
const ownAgent: EncodedPeerToken = {
  source: `[@agent](peer-agent:${ownPin})`,
  label: "@agent",
  kind: "agent",
  pin: ownPin,
};
const janaAgent: EncodedPeerToken = {
  source: `[@Jana's agent](peer-agent:${janaPin})`,
  label: "@Jana's agent",
  kind: "agent",
  pin: janaPin,
};
const minaAgent: EncodedPeerToken = {
  source: `[@Mina's agent](peer-agent:${minaPin})`,
  label: "@Mina's agent",
  kind: "agent",
  pin: minaPin,
};
const plain = (text: string): Projection => ({ text, mentions: [] });
const untagged = (text: string): Addressed => ({
  projection: plain(text),
  tag: { tagged: false, action: "ask" },
  agentToken: ownAgent,
});

describe("the @ list with other people's agents (REQ-115.1, .6)", () => {
  const introduced = [
    { person: jana, token: janaAgent },
    { person: mina, token: minaAgent },
  ];
  const offline = (person: PersonRef) => person.id === mina.id;

  it("lists your agent first, then each introduced agent, and only what was typed", () => {
    const source = addressingSource([], introduced, null, offline);
    expect(source.items("").map((item) => item.kind)).toEqual(["agent", "otherAgent", "otherAgent"]);
    expect(source.items("ja").map((item) => item.kind === "otherAgent" && item.person.label)).toEqual([
      "Jana",
    ]);
    // "agent" is a word of every agent's name.
    expect(source.items("ag")).toHaveLength(3);
    // Nobody introduced, nobody offered (before the owner tags their agent there).
    expect(
      addressingSource([], [], null, offline)
        .items("")
        .map((item) => item.kind),
    ).toEqual(["agent"]);
  });

  it("greys out an agent whose owner is offline, with a tooltip, and never offers yourself", () => {
    const rows = addressingSource(
      [],
      [...introduced, { person: self, token: ownAgent }],
      null,
      offline,
    ).items("");
    const presented = rows.flatMap((item) => (item.kind === "otherAgent" ? [itemPresentation(item)] : []));
    expect(presented.map(({ name, unavailable }) => [name, unavailable])).toEqual([
      ["Jana's agent", null],
      ["Mina's agent", "Mina is offline"],
    ]);
    expect(presented[1]?.title).toBe("Mina is offline");
  });

  it("offers the other agents once one is tagged, but not the tagged one again (one agent tag per message)", () => {
    const withOwn = addressingSource([], introduced, taggedAgentOf("own"), offline).items("");
    expect(withOwn.map((item) => item.kind)).toEqual(["otherAgent", "otherAgent"]);
    const withJana = addressingSource([], introduced, taggedAgentOf(jana), offline).items("");
    expect(withJana.map((item) => (item.kind === "otherAgent" ? item.person.id : item.kind))).toEqual([
      "agent",
      "p-mina",
    ]);
  });
});

describe("tagging another person's agent (REQ-115.2)", () => {
  it("inserts the agent token, tags that agent with Ask and keeps the sentence", () => {
    const chosen = chooseOtherAgent(untagged("Can @Ja"), 4, 7, janaAgent, jana);
    expect(chosen.projection.text).toBe("Can @Jana's agent ");
    expect(chosen.tag).toEqual({ tagged: true, action: "ask", owner: jana });
    expect(sourceOf(chosen.projection)).toBe(`Can ${janaAgent.source} `);
    expect(agentTokenOwner(chosen.projection)).toEqual(jana);
  });

  it("keeps Edit when it is already selected", () => {
    const state: Addressed = { ...untagged("@"), tag: { tagged: true, action: "edit" } };
    expect(chooseOtherAgent(state, 0, 1, janaAgent, jana).tag).toEqual({
      tagged: true,
      action: "edit",
      owner: jana,
    });
  });

  it("replaces the agent token before it: your own, then another person's, then yours again", () => {
    const own = chooseAgent(untagged("Ask @ then @"), 4, 5);
    expect(own.projection.text).toBe("Ask @agent then @");
    const janas = chooseOtherAgent(
      own,
      own.projection.text.length - 1,
      own.projection.text.length,
      janaAgent,
      jana,
    );
    expect(janas.projection.text).toBe("Ask then @Jana's agent ");
    expect(janas.projection.mentions.filter((mention) => mention.peer?.kind === "agent")).toHaveLength(1);
    expect(janas.tag.owner).toEqual(jana);

    const minas = chooseOtherAgent(janas, 4, 4, minaAgent, mina);
    expect(minas.projection.mentions.filter((mention) => mention.peer?.kind === "agent")).toHaveLength(1);
    expect(agentTokenOwner(minas.projection)).toEqual(mina);
    expect(minas.tag.owner).toEqual(mina);

    const back = chooseAgent(minas, 0, 0);
    expect(agentTokenOwner(back.projection)).toBe("own");
    expect(hasAgentToken(back.projection)).toBe(true);
    expect(back.tag).toEqual({ tagged: true, action: "ask" });
  });

  it("turns the tag off with the chip's ✕ or by deleting the token, and tags nobody again without a token", () => {
    const chosen = chooseOtherAgent(untagged("@"), 0, 1, janaAgent, jana);
    const removed = toggleTag(chosen);
    expect(removed.projection.text).toBe("");
    expect(removed.tag).toEqual({ tagged: false, action: "ask" });

    // Backspace at the end of the token removes all of it.
    const text = chosen.projection.text;
    const next = text.slice(0, text.length - 2) + text.slice(text.length - 1);
    const edited = addressEdit(chosen, editProjectionAt(chosen.projection, next, text.length - 2).projection);
    expect(hasAgentToken(edited.projection)).toBe(false);
    expect(edited.tag).toEqual({ tagged: false, action: "ask" });
    // Tagging again from the chip is your own agent.
    expect(toggleTag(edited).tag).toEqual({ tagged: true, action: "ask" });
  });

  it("changes Ask and Edit for that agent, and /edit adds no token of yours", () => {
    const chosen = chooseOtherAgent(untagged("@"), 0, 1, janaAgent, jana);
    expect(selectAction(chosen, "edit").tag).toEqual({ tagged: true, action: "edit", owner: jana });
    const edited = chooseCommand(chosen, "edit", 0, 0);
    expect(edited.tag).toEqual({ tagged: true, action: "edit", owner: jana });
    const sticky = chooseCommand(
      { ...untagged(""), tag: { tagged: true, action: "ask", owner: jana } },
      "edit",
      0,
      0,
    );
    expect(hasAgentToken(sticky.projection)).toBe(false);
    expect(sticky.tag.owner).toEqual(jana);
  });
});

describe("the tag of another person's agent as the box shows and sends it", () => {
  const request: AgentTag = { tagged: true, action: "ask", owner: jana };

  it("is stored as a plain post, because it runs nothing on this device", () => {
    expect(modeOfTag(request)).toBe("comment");
    expect(modeOfTag({ ...request, action: "edit" })).toBe("comment");
    expect(tagOfDraft("comment", "edit", jana)).toEqual({ tagged: true, action: "edit", owner: jana });
    expect(tagOfDraft("ask", "ask", null)).toEqual({ tagged: true, action: "ask" });
  });

  it("words the send button after the agent's owner", () => {
    expect(sendLabel(request, false)).toBe("Ask Jana's agent");
    expect(sendLabel({ ...request, action: "edit" }, false)).toBe("Edit with Jana's agent");
    expect(sendLabel({ tagged: true, action: "ask" }, false)).toBe("Ask agent");
  });

  it("never brings your own agent in on a request, and dims by your last request to that agent", () => {
    const evidence = transcriptEvidence([]);
    expect(bringsAgentIn({ tagged: true, action: "ask" }, "shared", evidence, false)).toBe(true);
    expect(bringsAgentIn(request, "shared", evidence, false)).toBe(false);

    const message = (ordinal: number, person: PersonRef, owner: PersonRef | null): Message => ({
      id: `m${String(ordinal)}`,
      conversation_id: "c1",
      ordinal,
      version: 1,
      body: "",
      html: "",
      actor: "local-human",
      author: "LocalHuman",
      person,
      sync: "Committed",
      addressed: owner === null ? null : { action: "ask", agent_owner: owner },
      agent_request: null,
      recorded_at: "2026-10-15T10:00:00Z",
    });
    const asked = transcriptEvidence([message(1, self, jana), message(2, mina, null)]);
    expect(asked.lastRequested.get(jana.id)).toBe(1);
    expect(asked.lastAddressed).toBeNull();
    // Mina wrote after your request to Jana's agent: dimmed; the same message does not dim a tag for your own agent.
    expect(isTagStale(request, "shared", asked, null)).toBe(true);
    expect(isTagStale({ ...request, owner: mina }, "shared", asked, null)).toBe(false);
    expect(isTagStale(request, "shared", asked, 2)).toBe(false);
  });
});
