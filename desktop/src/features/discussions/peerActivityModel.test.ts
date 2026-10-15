import { describe, expect, it } from "vitest";

import type { PresencePerson, PresenceStatus } from "../../generated/bindings";
import {
  cookingText,
  countedText,
  peerActivityLines,
  peopleNames,
  typingText,
  waitingForOwnerText,
} from "./peerActivityModel";
import type { Sharing } from "../collaboration/useSharing";

const janaPin = "b".repeat(64);
const discussion = "0a0a0a0a-0a0a-0a0a-0a0a-0a0a0a0a0a0a";

function person(overrides: Partial<PresencePerson>): PresencePerson {
  return {
    pin: janaPin,
    is_self: false,
    is_host: false,
    open_file: null,
    repository: null,
    activity: null,
    typing: null,
    ...overrides,
  };
}

function presence(...people: PresencePerson[]): PresenceStatus {
  return { version: 1, people };
}

const names = new Map([[janaPin, "Jana"]]);

describe("peer activity lines (SPEC-018 REQ-117, REQ-119)", () => {
  it("counts another person's agent turn on locally from its age (SCN-352)", () => {
    const status = presence(
      person({ activity: { discussion, elapsed_ms: 12_000, waiting_for_owner: false } }),
    );
    // Local identities may use capitals; the wire form is lowercase.
    const id = discussion.toUpperCase();
    const turn = { name: "Jana", elapsedMs: 12_000 };
    expect(peerActivityLines(status, id, names)).toEqual([{ key: `agent-${janaPin}`, counting: turn }]);
    expect(countedText(turn, 1_000, 1_000)).toBe("Jana's agent is cooking… 12 s");
    expect(countedText(turn, 1_000, 4_500)).toBe("Jana's agent is cooking… 15 s");
    // A clock that reads earlier than the reading never counts back.
    expect(countedText(turn, 1_000, 0)).toBe("Jana's agent is cooking… 12 s");
    expect(peerActivityLines(status, "another", names)).toEqual([]);
  });

  it("says whom the agent waits for (Q4) and stops counting", () => {
    const status = presence(person({ activity: { discussion, elapsed_ms: 1_000, waiting_for_owner: true } }));
    expect(peerActivityLines(status, discussion, names)).toEqual([
      { key: `agent-${janaPin}`, text: "Jana's agent is waiting for Jana" },
    ]);
    expect(waitingForOwnerText("Jana")).toBe("Jana's agent is waiting for Jana");
  });

  it("shows typing and never this device's own person", () => {
    const status = presence(
      person({
        is_self: true,
        pin: "a".repeat(64),
        typing: { discussion },
        activity: { discussion, elapsed_ms: 0, waiting_for_owner: false },
      }),
      person({ typing: { discussion } }),
    );
    expect(peerActivityLines(status, discussion, names)).toEqual([
      { key: `typing-${janaPin}`, text: "Jana is typing…" },
    ]);
    expect(typingText("Jana")).toBe("Jana is typing…");
    expect(cookingText("Jana", 72_000)).toBe("Jana's agent is cooking… 1 min 12 s");
  });

  it("shows nothing without presence, as from a peer without the capability (SCN-358)", () => {
    expect(peerActivityLines(null, discussion, names)).toEqual([]);
    expect(peerActivityLines(presence(person({})), discussion, names)).toEqual([]);
  });

  it("names people from the share or the replica by key pin", () => {
    const sharing = {
      specificationId: "s",
      share: null,
      replica: {
        people: [
          {
            person: { id: "h", label: "Alex", is_self: false, pin: janaPin },
            pin: janaPin,
            role: "Owner",
            present: true,
          },
          {
            person: { id: "self", label: "", is_self: true, pin: null },
            pin: null,
            role: "Commenter",
            present: true,
          },
        ],
      },
      failure: null,
    } as unknown as Sharing;
    expect(peopleNames(sharing)).toEqual(new Map([[janaPin, "Alex"]]));
    expect(peerActivityLines(presence(person({ typing: { discussion } })), discussion, new Map())).toEqual([
      { key: `typing-${janaPin}`, text: "Another person is typing…" },
    ]);
  });
});
