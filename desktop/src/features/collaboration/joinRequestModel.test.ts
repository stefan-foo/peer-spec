import { describe, expect, it } from "vitest";

import type { ShareRequest, ShareStatus } from "../../generated/bindings";
import {
  announce,
  askingRequests,
  joinRequestEntries,
  pendingBySpecification,
  personMeta,
  requestAdmission,
  requestAge,
  shareButtonTooltip,
  sidebarJoinCount,
  visibleNearby,
} from "./joinRequestModel";
import { samePresence } from "./presenceModel";
import { sameSharing } from "./useSharing";

const request = (overrides: Partial<ShareRequest>): ShareRequest => ({
  request: 1,
  label: "Mina",
  pin: "m".repeat(64),
  fingerprint: "mmmm",
  invited: false,
  needs_code: true,
  comparison_code: null,
  name_conflict: null,
  arrived_at_ms: 1_000,
  expired: false,
  ...overrides,
});

const share = (overrides: Partial<ShareStatus>): ShareStatus => ({
  specification_id: "s1",
  state: "Active",
  session: "session-1",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  people: [],
  pending: [],
  invite_link: null,
  ...overrides,
});

describe("announcing join requests (REQ-111.4)", () => {
  it("announces each request once for the window's lifetime, whatever reads follow", () => {
    const first = joinRequestEntries([share({ pending: [request({ request: 1 })] })]);
    const once = announce(first, new Set());
    expect(once.fresh.map((entry) => entry.request.label)).toEqual(["Mina"]);

    // The same request read again, and again after it left and came back, is not new.
    expect(announce(first, once.seen).fresh).toEqual([]);
    expect(announce([], once.seen).fresh).toEqual([]);
    const again = announce(first, announce([], once.seen).seen);
    expect(again.fresh).toEqual([]);

    const second = joinRequestEntries([
      share({ pending: [request({ request: 1 }), request({ request: 2, label: "Jana" })] }),
    ]);
    expect(announce(second, again.seen).fresh.map((entry) => entry.request.label)).toEqual(["Jana"]);
  });

  it("tells a new session's request from an old one with the same number", () => {
    const old = announce(joinRequestEntries([share({ pending: [request({ request: 1 })] })]), new Set());
    const restarted = joinRequestEntries([
      share({ session: "session-2", pending: [request({ request: 1 })] }),
    ]);
    expect(announce(restarted, old.seen).fresh).toHaveLength(1);
  });

  it("lists only the requests of active shares", () => {
    expect(joinRequestEntries([share({ state: "Paused", pending: [request({})] })])).toEqual([]);
  });
});

describe("the counts of the sidebar and the Share button (REQ-111.1, .5)", () => {
  it("dots a specification's row while it has requests and is not the one shown", () => {
    const pending = pendingBySpecification([
      { specification_id: "s1", pending: 2 },
      { specification_id: "s2", pending: 0 },
    ]);
    expect(sidebarJoinCount(pending, "s1", null)).toBe(2);
    expect(sidebarJoinCount(pending, "s1", "s3")).toBe(2);
    expect(sidebarJoinCount(pending, "s1", "s1")).toBeNull();
    expect(sidebarJoinCount(pending, "s2", null)).toBeNull();
  });

  it("names the first requester on the Share button, else says what it does", () => {
    expect(shareButtonTooltip([request({ label: "Mina Vuković" })], false)).toBe(
      "Mina Vuković is asking to join",
    );
    expect(shareButtonTooltip([request({}), request({ request: 2 })], false)).toBe(
      "Mina and 1 other are asking to join",
    );
    expect(shareButtonTooltip([], false)).toBe("Share this specification");
    expect(shareButtonTooltip([], true)).toBe("Sharing is paused");
  });
});

describe("an expiring request (REQ-111.2, .7)", () => {
  it("says its age from the core's arrival time, and Expired only once the core says so", () => {
    const arrived = request({ arrived_at_ms: 100_000 });
    expect(requestAge(arrived, 100_400)).toBe("0 s ago");
    expect(requestAge(arrived, 140_000)).toBe("40 s ago");
    expect(requestAge(arrived, 230_000)).toBe("2 min ago");
    expect(requestAge({ ...arrived, expired: true }, 100_000)).toBe("Expired");
  });

  it("no longer counts or announces an expired request", () => {
    const expired = request({ request: 2, expired: true });
    const asking = request({ request: 3 });
    expect(askingRequests([expired, asking])).toEqual([asking]);
    const entries = joinRequestEntries([share({ pending: [expired, asking] })]);
    expect(entries.map((entry) => entry.request.request)).toEqual([3]);
  });
});

describe("the people popover (REQ-111.2, .3, REQ-112.4)", () => {
  it("allows Admit for a Secured request only once its code is on screen", () => {
    expect(requestAdmission(request({}), null)).toEqual({ code: null, admissible: false });
    expect(requestAdmission(request({}), "482 117")).toEqual({ code: "482 117", admissible: true });
    expect(requestAdmission(request({ comparison_code: "482 117" }), null).admissible).toBe(true);
    expect(requestAdmission(request({ needs_code: false }), null).admissible).toBe(true);
  });

  it("gives each person their role and, while present, the file they view", () => {
    const jana = { pin: "j".repeat(64), label: "Jana", role: "editor" as const, connected: true };
    expect(personMeta(jana, null)).toBe("Editor · not connected");
    const present = {
      pin: jana.pin,
      is_self: false,
      is_host: false,
      open_file: "design.md",
      repository: null,
      activity: null,
      typing: null,
    };
    const presence = { version: 1, people: [present] };
    expect(personMeta(jana, presence)).toBe("Editor · design.md");
    expect(personMeta(jana, { ...presence, people: [{ ...present, open_file: null }] })).toBe("Editor");
  });

  it("says Visible nearby while anyone nearby can ask to join", () => {
    expect(visibleNearby(share({ general_access: "AnyoneNearby" }))).toBe(true);
    expect(visibleNearby(share({}))).toBe(false);
  });
});

describe("readings that keep their object when nothing changed (SPEC-018 §7.7)", () => {
  it("compares presence by version and people", () => {
    const person = {
      pin: "p",
      is_self: false,
      is_host: false,
      open_file: "a.md",
      repository: null,
      activity: null,
      typing: null,
    };
    const presence = { version: 2, people: [person] };
    expect(samePresence(presence, structuredClone(presence))).toBe(true);
    expect(samePresence(presence, { ...presence, version: 3 })).toBe(false);
    expect(samePresence(presence, { ...presence, people: [{ ...person, open_file: "b.md" }] })).toBe(false);
    expect(samePresence(null, null)).toBe(true);
    expect(samePresence(presence, null)).toBe(false);
  });

  it("compares a sharing reading by its share, replica and failure", () => {
    const reading = { specificationId: "s1", share: share({}), replica: null, failure: null };
    expect(sameSharing(reading, structuredClone(reading))).toBe(true);
    expect(sameSharing(reading, { ...reading, share: share({ pending: [request({})] }) })).toBe(false);
    expect(sameSharing(reading, { ...reading, failure: "Could not read" })).toBe(false);
  });
});
