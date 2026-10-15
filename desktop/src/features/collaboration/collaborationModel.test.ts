import { describe, expect, it } from "vitest";

import type { ReplicaStatus, ShareRequest, ShareStatus } from "../../generated/bindings";
import {
  type AvatarEntry,
  avatarTooltip,
  canAdmit,
  canComment,
  canLeave,
  canReconnect,
  guestAvatars,
  hostAvatars,
  initials,
  inRowOrder,
  joinFailureText,
  joinSettled,
  joinView,
  linkLabel,
  linkNote,
  nameConflictText,
  personAvatar,
  shareStage,
  usableName,
} from "./collaborationModel";
import { personColor } from "./personColor";

const request = (overrides: Partial<ShareRequest>): ShareRequest => ({
  request: 1,
  label: "Anna",
  pin: "a".repeat(64),
  fingerprint: "aaaa aaaa",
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
  session: "x",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  people: [],
  pending: [],
  invite_link: null,
  ...overrides,
});

describe("initials", () => {
  it("takes the first letters of the first two words and falls back to a question mark", () => {
    expect(initials("anna lindqvist")).toBe("AL");
    expect(initials("  Alex ")).toBe("S");
    expect(initials("Ana Maria Costa")).toBe("AM");
    expect(initials("   ")).toBe("?");
  });
});

describe("the avatar row", () => {
  it("names the person and the file they have open, or says they are not connected", () => {
    const tooltip = (connected: boolean, openFile: string | null) =>
      avatarTooltip({ key: "k", pin: "k", name: "Anna", color: 0, isSelf: false, connected, openFile });
    expect(tooltip(true, "design.md")).toBe("Anna · viewing design.md");
    expect(tooltip(true, null)).toBe("Anna");
    expect(tooltip(false, "design.md")).toBe("Anna · not connected");
    expect(
      avatarTooltip({
        key: "s",
        pin: null,
        name: "You",
        color: 0,
        isSelf: true,
        connected: true,
        openFile: null,
      }),
    ).toBe("You (you)");
  });

  it("shows the host alone as themselves, and otherwise only the people with access", () => {
    const alone = hostAvatars(share({ people: [] }), "Alex", null, null);
    expect(alone.map((entry) => [entry.name, entry.isSelf])).toEqual([["Alex", true]]);
    expect(hostAvatars(share({ people: [] }), null, null, null)[0]?.name).toBe("You");
  });

  it("takes who is connected and the file they view from presence, not from the share (REQ-118.6)", () => {
    const entries = hostAvatars(
      share({
        people: [
          // The share's own flag is stale since presence has its own notice.
          { pin: "p1", label: "Anna", role: "editor", connected: false },
          { pin: "p2", label: "Ben", role: "viewer", connected: true },
        ],
      }),
      "Alex",
      {
        version: 3,
        people: [
          {
            pin: "host",
            is_self: true,
            is_host: true,
            open_file: "requirements.md",
            repository: null,
            activity: null,
            typing: null,
          },
          {
            pin: "p1",
            is_self: false,
            is_host: false,
            open_file: "design.md",
            repository: null,
            activity: null,
            typing: null,
          },
        ],
      },
      null,
    );
    expect(entries.map((entry) => [entry.name, entry.connected, entry.openFile])).toEqual([
      ["Anna", true, "design.md"],
      ["Ben", false, null],
    ]);
    expect(avatarTooltip(entries[0] as AvatarEntry)).toBe("Anna · viewing design.md");
  });

  it("shows a guest the people the core lists, themselves as You", () => {
    const replica = {
      people: [
        {
          person: { id: "h", label: "Alex", is_self: false, pin: "h".repeat(64) },
          pin: "h".repeat(64),
          role: "Owner",
          present: true,
        },
        {
          person: { id: "self", label: "", is_self: true, pin: null },
          pin: null,
          role: "Editor",
          present: true,
        },
      ],
    } as ReplicaStatus;
    expect(
      guestAvatars(replica, null, null, null).map((entry) => [entry.name, entry.isSelf, entry.connected]),
    ).toEqual([
      ["Alex", false, false],
      ["You", true, false],
    ]);
    const present = guestAvatars(
      replica,
      {
        version: 1,
        people: [
          {
            pin: "h".repeat(64),
            is_self: false,
            is_host: true,
            open_file: "design.md",
            repository: null,
            activity: null,
            typing: null,
          },
          {
            pin: "s".repeat(64),
            is_self: true,
            is_host: false,
            open_file: null,
            repository: null,
            activity: null,
            typing: null,
          },
        ],
      },
      null,
      null,
    );
    expect(present.map((entry) => [entry.connected, entry.openFile])).toEqual([
      [true, "design.md"],
      [true, null],
    ]);
  });
});

describe("one colour and one name per person", () => {
  const hostPin = "a1".repeat(32);
  const guestPin = "b2".repeat(32);

  it("colours the host the same for the host's title bar and the guest's, and names themselves by their own name", () => {
    const hostSees = hostAvatars(share({ people: [] }), "Alex", null, hostPin);
    const guestSees = guestAvatars(
      {
        people: [
          {
            person: { id: "h", label: "Alex", is_self: false, pin: hostPin },
            pin: hostPin,
            role: "Owner",
            present: true,
          },
          {
            person: { id: "s", label: "", is_self: true, pin: null },
            pin: null,
            role: "Editor",
            present: true,
          },
        ],
      } as ReplicaStatus,
      null,
      "Anna",
      guestPin,
    );
    expect(hostSees[0]?.color).toBe(guestSees[0]?.color);
    expect(guestSees[1]?.color).toBe(personColor(guestPin));
    expect(guestSees[1]?.name).toBe("Anna");
    expect(initials(guestSees[1]?.name ?? "")).toBe("A");
  });

  it("colours a person of the share and their request by the same key pin", () => {
    const [entry] = hostAvatars(
      share({ people: [{ pin: guestPin, label: "Anna", role: "editor", connected: false }] }),
      "Alex",
      null,
      hostPin,
    );
    expect(entry?.color).toBe(personAvatar({ pin: guestPin, label: "Anna" }, false, null).color);
    expect(entry?.color).toBe(personColor(guestPin));
  });
});

describe("a joined specification's link", () => {
  it("words each state and offers Reconnect only where it can help", () => {
    expect(linkLabel("Connected")).toBe("Connected");
    expect(linkLabel({ Reconnecting: { attempt: 2 } })).toBe("Reconnecting…");
    expect(linkLabel("Ended")).toBe("Sharing ended");
    expect(canReconnect("Paused")).toBe(true);
    expect(canReconnect("Left")).toBe(true);
    expect(canReconnect("Ended")).toBe(false);
    expect(canReconnect("Connected")).toBe(false);
    expect(canLeave("Connected")).toBe(true);
    expect(canLeave({ Reconnecting: { attempt: 1 } })).toBe(true);
    expect(canLeave("Left")).toBe(false);
    expect(canLeave("Ended")).toBe(false);
  });

  it("says in plain words what each state means for the person", () => {
    expect(linkNote("Paused")).toBe("Not connected to the host. Reconnect to resume.");
    expect(linkNote({ Reconnecting: { attempt: 2 } })).toBe("Trying to reach the host again (attempt 2).");
    expect(linkNote("Ended")).toBe("Sharing ended. The copy stays readable.");
  });

  it("gives each guest person the role the core listed, the host as Owner", () => {
    const replica = {
      people: [
        {
          person: { id: "h", label: "Alex", is_self: false, pin: "h".repeat(64) },
          pin: "h".repeat(64),
          role: "Owner",
          present: true,
        },
        {
          person: { id: "s", label: "", is_self: true, pin: null },
          pin: null,
          role: "Viewer",
          present: true,
        },
      ],
    } as ReplicaStatus;
    expect(guestAvatars(replica, null, null, null).map((person) => [person.name, person.role])).toEqual([
      ["Alex", "Owner"],
      ["You", "Viewer"],
    ]);
  });

  it("hides the composer only from a Viewer of a joined specification", () => {
    const as = (role: ReplicaStatus["role"]) => ({ role }) as ReplicaStatus;
    expect(canComment(null)).toBe(true);
    expect(canComment(as("Viewer"))).toBe(false);
    expect(canComment(as("Commenter"))).toBe(true);
    expect(canComment(as("Editor"))).toBe(true);
  });
});

describe("admitting a request", () => {
  it("needs the code shown for a Secured request and nothing for an Open one", () => {
    expect(canAdmit(request({ needs_code: true, comparison_code: null }))).toBe(false);
    expect(canAdmit(request({ needs_code: true, comparison_code: "123 456" }))).toBe(true);
    expect(canAdmit(request({ needs_code: false }))).toBe(true);
  });

  it("words the name conflict", () => {
    expect(nameConflictText("Anna")).toBe("Not the device you know as Anna");
  });
});

describe("the Share dialog's stage", () => {
  it("starts a new share for a specification never shared or whose sharing ended", () => {
    expect(shareStage(null)).toBe("new");
    expect(shareStage(share({ state: "Ended" }))).toBe("new");
    expect(shareStage(share({ state: "Paused" }))).toBe("paused");
    expect(shareStage(share({ state: "Active" }))).toBe("active");
  });

  it("accepts a name only when it is not blank", () => {
    expect(usableName("  Alex ")).toBe("Alex");
    expect(usableName("   ")).toBeNull();
  });
});

describe("a join in progress", () => {
  it("maps the core's status to what the dialog shows", () => {
    expect(joinView("Connecting")).toEqual({ kind: "connecting" });
    expect(joinView({ CompareCode: { code: "123 456" } })).toEqual({ kind: "compare", code: "123 456" });
    expect(joinView("WaitingForHost")).toEqual({ kind: "waiting" });
    expect(joinView({ Joined: { specification_id: "s9" } })).toEqual({
      kind: "joined",
      specificationId: "s9",
    });
  });

  it("stops asking the core once the join joined or failed", () => {
    expect(joinSettled(joinView("Connecting"))).toBe(false);
    expect(joinSettled(joinView({ CompareCode: { code: "1" } }))).toBe(false);
    expect(joinSettled(joinView("WaitingForHost"))).toBe(false);
    expect(joinSettled(joinView({ Joined: { specification_id: "s" } }))).toBe(true);
    expect(joinSettled(joinView({ Failed: { reason: "Unreachable" } }))).toBe(true);
  });

  it("keeps reachability, pairing and admission failures apart and marks a cancel", () => {
    const failed = (reason: Parameters<typeof joinFailureText>[0]) => joinView({ Failed: { reason } });
    expect(joinFailureText("Unreachable")).toContain("could not be reached");
    expect(joinFailureText("HostKeyChanged")).toContain("different device key");
    expect(joinFailureText("Declined")).toContain("declined");
    expect(joinFailureText({ Refused: { reason: "InvitationExpired" } })).toContain("expired");
    expect(joinFailureText({ Refused: { reason: "NameConflict" } })).toContain("another person by this name");
    expect(joinFailureText({ Ended: { reason: "SessionEnded" } })).toContain("stopped sharing");
    expect(failed("Cancelled")).toMatchObject({ kind: "failed", cancelled: true });
    expect(failed("Expired")).toMatchObject({ kind: "failed", cancelled: false });
  });

  it("does not hide a refusal it has no words for", () => {
    expect(joinFailureText({ Refused: { reason: "SomethingNew" } })).toContain("SomethingNew");
  });
});

describe("avatar row order", () => {
  const entry = (name: string, connected: boolean | null, isSelf = false): AvatarEntry => ({
    key: name,
    pin: null,
    name,
    color: 0,
    isSelf,
    connected,
    openFile: null,
  });

  it("puts the people connected now first, then those who are not, then the person themselves", () => {
    const ordered = inRowOrder([
      entry("You", true, true),
      entry("Anna", false),
      entry("Ben", true),
      entry("Cleo", false),
      entry("Dan", true),
    ]);
    expect(ordered.map((shown) => shown.name)).toEqual(["Ben", "Dan", "Anna", "Cleo", "You"]);
  });
});
