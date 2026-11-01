import { describe, expect, it } from "vitest";

import type { EncodedPeerToken, PersonRef } from "../../generated/bindings";
import {
  type Addressed,
  addressEdit,
  chooseAgent,
  chooseCommand,
  chooseOtherAgent,
  choosePerson,
  commandSpans,
  toggleAnswerOnly,
  toggleChat,
} from "./agentAddressing";
import { addressingSource, commandSource, itemPresentation } from "./completion";
import { type Projection, editProjectionAt, sourceOf } from "./mentionProjection";
import { chat, ownAgent, personAgent } from "./recipient";
import { findCompletionToken } from "./skillToken";

const janaPin = "b".repeat(64);
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: janaPin };
const mina: PersonRef = { id: "p-mina", label: "Mina", is_self: false, pin: "c".repeat(64) };
/** The person token as the core encodes it (`encode_peer_token`). */
const janaToken: EncodedPeerToken = {
  source: `[@Jana](peer-person:${janaPin})`,
  label: "@Jana",
  pin: janaPin,
};
const plain = (text: string): Projection => ({ text, mentions: [] });
const toChat = (text: string): Addressed => ({ projection: plain(text), to: chat, answerOnly: false });

/** Types `text` at the end of the draft, as the text area reports it, and lets the box address it. */
function type(state: Addressed, text: string): Addressed {
  const next = state.projection.text + text;
  return addressEdit(state, editProjectionAt(state.projection, next, next.length).projection);
}

describe("the @ list (SCN-363)", () => {
  const janaRow = { kind: "person", person: jana, token: janaToken };
  const owners = [
    { person: jana, unavailable: null },
    { person: mina, unavailable: { NotIntroduced: { person: mina } } },
  ];

  it("lists your agent, the other people's agents with why one is out of reach, then the people", () => {
    const source = addressingSource([{ person: jana, token: janaToken }], owners, chat);
    expect(source.items("")).toEqual([
      { kind: "agent" },
      { kind: "otherAgent", person: jana, unavailable: null },
      { kind: "otherAgent", person: mina, unavailable: "Mina has not brought an agent here yet" },
      janaRow,
    ]);
    expect(source.items("ja")).toEqual([{ kind: "otherAgent", person: jana, unavailable: null }, janaRow]);
    const [, offline] = addressingSource(
      [],
      [{ person: jana, unavailable: { Offline: { person: jana } } }],
      chat,
    ).items("");
    if (offline === undefined) throw new Error("Jana's agent is not offered");
    expect(itemPresentation(offline).unavailable).toBe("Jana is offline");
  });

  it("does not offer the agent that is To already", () => {
    expect(
      addressingSource([], owners, ownAgent)
        .items("")
        .map((item) => item.kind),
    ).toEqual(["otherAgent", "otherAgent"]);
    const toJana = addressingSource([], owners, personAgent(jana)).items("");
    expect(toJana).toEqual([
      { kind: "agent" },
      { kind: "otherAgent", person: mina, unavailable: "Mina has not brought an agent here yet" },
    ]);
  });

  it("sets To from the typed @a and leaves no agent token in the text", () => {
    const state = toChat("Can @a");
    const token = findCompletionToken(state.projection.text, 6, ["$", "@", "/"]);
    expect(token).toMatchObject({ trigger: "@", start: 4, end: 6, query: "a" });
    const chosen = chooseAgent(state, 4, 6);
    expect(chosen.to).toEqual(ownAgent);
    expect(chosen.projection.text).toBe("Can ");
    expect(chosen.projection.mentions).toEqual([]);
  });

  it("sets To to another person's agent chosen from the list", () => {
    const chosen = chooseOtherAgent(toChat("@Ja what now?"), 0, 3, jana);
    expect(chosen).toEqual({ projection: plain("what now?"), to: personAgent(jana), answerOnly: false });
  });

  it("only mentions a person, keeping To", () => {
    const chosen = choosePerson({ ...toChat("ask @J"), to: ownAgent }, 4, 6, janaToken);
    expect(chosen.to).toEqual(ownAgent);
    expect(sourceOf(chosen.projection)).toBe(`ask ${janaToken.source} `);
  });
});

describe("the / list (SCN-364)", () => {
  it("offers built-in commands only at the start while slash completion also opens within text", () => {
    expect(findCompletionToken("/", 1, ["$", "@", "/"])).toMatchObject({ trigger: "/", query: "" });
    expect(findCompletionToken("see /", 5, ["$", "@", "/"])).toMatchObject({ trigger: "/", start: 4 });
    expect(commandSource({ unavailable: null }).items("", 4)).toEqual([]);
    expect(
      commandSource({ unavailable: null })
        .items("")
        .map((item) => itemPresentation(item).name),
    ).toEqual(["/ask", "/chat", "/agent", "/design", "/compact"]);
    expect(commandSource({ unavailable: null }).items("e")).toEqual([]);
    // Only a message to your own agent compacts; to Chat or another person's agent `/compact` is text.
    expect(
      commandSource(null)
        .items("")
        .map((item) => itemPresentation(item).name),
    ).toEqual(["/ask", "/chat", "/agent", "/design"]);
  });

  it("offers the built-in design command in every chat, including project chats and the start composer", () => {
    const item = commandSource(null).items("des")[0];
    expect(item).toMatchObject({ kind: "command", command: "design" });
    if (item === undefined) throw new Error("Design command missing");
    expect(itemPresentation(item).description).toBe("Design screens and flows on a canvas");
    expect(commandSource(null, { addressing: false }).items("")).toEqual([item]);
  });

  it("keeps a typed or selected design command visible and addresses an editing request to your agent", () => {
    const typed = type({ ...toChat(""), answerOnly: true }, "/design Show the checkout flow");
    expect(typed).toEqual({
      projection: plain("/design Show the checkout flow"),
      to: ownAgent,
      answerOnly: false,
    });
    expect(chooseCommand(toChat("/des"), "design", 0, 4)).toEqual({
      projection: plain("/design "),
      to: ownAgent,
      answerOnly: false,
    });
    const prefix = type(type(toChat(""), "/desig"), "n");
    expect(prefix).toEqual(toChat("/design"));
    expect(type(prefix, "er")).toEqual(toChat("/designer"));
    expect(type(prefix, " ").to).toEqual(ownAgent);
    expect(type({ ...typed, to: chat }, " for review").to).toEqual(chat);
    expect(type(toChat(""), "/designer leave this as text").to).toEqual(chat);
  });

  it("reads /ask after a leading /design as text, and drops an /ask that acted when /design is chosen", () => {
    const body = "/design a help page explaining the /ask command";
    const pasted = type(toChat(""), body);
    expect(pasted).toEqual({ projection: plain(body), to: ownAgent, answerOnly: false });
    const typed = type(type(toChat(""), "/design a help page explaining the"), " /ask command");
    expect(typed).toEqual({ projection: plain(body), to: ownAgent, answerOnly: false });
    expect(commandSpans(plain(body), { compacts: false })).toEqual([{ start: 0, end: 7 }]);
    expect(chooseCommand({ projection: plain("/ask /des"), to: ownAgent, answerOnly: true }, "design", 5, 9)).toEqual({
      projection: plain("/design "),
      to: ownAgent,
      answerOnly: false,
    });
  });

  it("sets To with /chat and /agent, and both leave the text; /chat drops /ask", () => {
    const agent = type(toChat(""), "/agent tighten REQ-012");
    expect(agent).toEqual({ projection: plain("tighten REQ-012"), to: ownAgent, answerOnly: false });
    const back = addressEdit(
      { projection: plain("/ask why"), to: ownAgent, answerOnly: true },
      plain("/chat /ask over to you"),
    );
    expect(back).toEqual({ projection: plain("over to you"), to: chat, answerOnly: false });
  });

  it("keeps /ask in the text, answer only, from your agent when To was Chat, and keeps another agent", () => {
    expect(chooseCommand(toChat("/as"), "ask", 0, 3)).toEqual({
      projection: plain("/ask "),
      to: ownAgent,
      answerOnly: true,
    });
    expect(type(toChat(""), "/ask what changed?")).toEqual({
      projection: plain("/ask what changed?"),
      to: ownAgent,
      answerOnly: true,
    });
    const jana_ = { ...toChat(""), to: personAgent(jana) };
    expect(type(jana_, "/ask why?")).toEqual({
      projection: plain("/ask why?"),
      to: personAgent(jana),
      answerOnly: true,
    });
    // Deleting /ask from the text ends answer only; To stays.
    const asked = type(toChat(""), "/ask why?");
    expect(addressEdit(asked, plain("why?"))).toEqual({
      projection: plain("why?"),
      to: ownAgent,
      answerOnly: false,
    });
  });

  it("removes /edit: it stays text", () => {
    expect(type(toChat(""), "/edit this")).toEqual(toChat("/edit this"));
  });
});

describe("typed @agent and Alt+1", () => {
  it("sets To from a typed @agent without a token, and leaves @agents and e-mail addresses as text", () => {
    const typed = type(toChat(""), "ask @agent, please");
    expect(typed.to).toEqual(ownAgent);
    expect(typed.projection).toEqual(plain("ask , please"));
    const spaced = type(toChat(""), "@agent check this");
    expect(spaced.projection.text).toBe("check this");
    for (const text of ["@agents ", "email@agent ", "@agent-x "]) {
      expect(type(toChat(""), text).to).toEqual(chat);
    }
  });

  it("switches Chat and your agent with Alt+1, and another agent goes to Chat", () => {
    const agent = toggleChat(toChat("hello"));
    expect(agent).toEqual({ projection: plain("hello"), to: ownAgent, answerOnly: false });
    expect(toggleChat({ projection: plain("/ask hello"), to: ownAgent, answerOnly: true })).toEqual(
      toChat("hello"),
    );
    expect(toggleChat({ ...toChat("hi"), to: personAgent(jana) }).to).toEqual(chat);
  });
});

describe("/ask anywhere and the mode toggle", () => {
  it("turns a /ask typed anywhere as a word of its own into ask mode and keeps it in the text", () => {
    const toAgent: Addressed = { projection: plain("why does this "), to: ownAgent, answerOnly: false };
    expect(type(toAgent, "/ask fail?")).toEqual({
      projection: plain("why does this /ask fail?"),
      to: ownAgent,
      answerOnly: true,
    });
    // From Chat, as at the start, the ask goes to your agent.
    expect(type(toChat("so "), "/ask what now")).toEqual({
      projection: plain("so /ask what now"),
      to: ownAgent,
      answerOnly: true,
    });
  });

  it("leaves /ask inside a word, a path or a word not yet ended as text", () => {
    const toAgent: Addressed = { projection: plain("see "), to: ownAgent, answerOnly: false };
    for (const typed of ["/asks ", "docs/ask ", "/ask"]) {
      expect(type(toAgent, typed)).toEqual({ ...toAgent, projection: plain(`see ${typed}`) });
    }
  });

  it("switches an agent's message between continuing with the agent and asking; Chat has no mode", () => {
    const toAgent: Addressed = { projection: plain("hello"), to: ownAgent, answerOnly: false };
    expect(toggleAnswerOnly(toAgent)).toEqual({
      ...toAgent,
      projection: plain("/ask hello"),
      answerOnly: true,
    });
    expect(toggleAnswerOnly(toggleAnswerOnly(toAgent))).toEqual(toAgent);
    // Turning it off removes /ask wherever it was typed.
    expect(
      toggleAnswerOnly({ projection: plain("why /ask does it fail"), to: ownAgent, answerOnly: true }),
    ).toEqual({ projection: plain("why does it fail"), to: ownAgent, answerOnly: false });
    expect(toggleAnswerOnly(toChat("hello"))).toEqual(toChat("hello"));
  });
});

describe("the command words the box highlights", () => {
  const both = { compacts: true };
  const none = { compacts: false };

  it("marks /ask as a word of its own, a leading /design and /compact alone", () => {
    expect(commandSpans(plain("/ask why? and /ask again"), none)).toEqual([
      { start: 0, end: 4 },
      { start: 14, end: 18 },
    ]);
    expect(commandSpans(plain("/design a login"), both)).toEqual([{ start: 0, end: 7 }]);
    expect(commandSpans(plain("/compact "), both)).toEqual([{ start: 0, end: 8 }]);
  });

  it("leaves the commands that do not act as plain text", () => {
    expect(commandSpans(plain("/compact"), none)).toEqual([]);
    expect(commandSpans(plain("/compact now"), both)).toEqual([]);
    expect(commandSpans(plain("/asks /designs"), both)).toEqual([]);
  });
});
