import { describe, expect, it } from "vitest";

import type { ReplicaStatus, ShareRequest, ShareStatus } from "../../generated/bindings";
import {
  avatarTooltip,
  canAdmit,
  canComment,
  canDecideSuggestions,
  canDeleteDiscussions,
  canLeave,
  canReconnect,
  guestAvatars,
  hostAvatars,
  initials,
  joinFailureText,
  joinSettled,
  joinView,
  linkLabel,
  nameConflictText,
  shareStage,
  usableName,
} from "./collaborationModel";

const request = (overrides: Partial<ShareRequest>): ShareRequest => ({
  request: 1,
  label: "Anna",
  pin: "a".repeat(64),
  fingerprint: "aaaa aaaa",
  invited: false,
  needs_code: true,
  comparison_code: null,
  name_conflict: null,
  ...overrides,
});

const share = (overrides: Partial<ShareStatus>): ShareStatus => ({
  specification_id: "s1",
  state: "Active",
  session: "x",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  host_open_file: "design.md",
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
      avatarTooltip({ key: "k", pin: "k", name: "Anna", isSelf: false, connected, openFile });
    expect(tooltip(true, "design.md")).toBe("Anna · viewing design.md");
    expect(tooltip(true, null)).toBe("Anna");
    expect(tooltip(false, "design.md")).toBe("Anna · not connected");
    expect(
      avatarTooltip({ key: "s", pin: null, name: "You", isSelf: true, connected: true, openFile: null }),
    ).toBe("You (you)");
  });

  it("shows the host alone as themselves, and otherwise only the people with access", () => {
    const alone = hostAvatars(share({ people: [] }), "Alex");
    expect(alone.map((entry) => [entry.name, entry.isSelf, entry.openFile])).toEqual([
      ["Alex", true, "design.md"],
    ]);
    expect(hostAvatars(share({ people: [] }), null)[0]?.name).toBe("You");
  });

  it("lists the people with access with their connection and open file", () => {
    const entries = hostAvatars(
      share({
        people: [
          { pin: "p1", label: "Anna", role: "editor", connected: true, open_file: "tasks.md" },
          { pin: "p2", label: "Ben", role: "viewer", connected: false, open_file: null },
        ],
      }),
      "Alex",
    );
    expect(entries.map((entry) => [entry.name, entry.connected, entry.openFile])).toEqual([
      ["Anna", true, "tasks.md"],
      ["Ben", false, null],
    ]);
  });

  it("shows a guest the people the core lists, themselves as You", () => {
    const replica = {
      people: [
        {
          person: { id: "h", label: "Alex", is_self: false },
          pin: "h".repeat(64),
          role: "Owner",
          present: true,
          open_file: "design.md",
        },
        {
          person: { id: "self", label: "", is_self: true },
          pin: null,
          role: "Editor",
          present: true,
          open_file: null,
        },
      ],
    } as ReplicaStatus;
    expect(guestAvatars(replica).map((entry) => [entry.name, entry.isSelf])).toEqual([
      ["Alex", false],
      ["You", true],
    ]);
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

  it("hides the composer only from a Viewer of a joined specification", () => {
    const as = (role: ReplicaStatus["role"]) => ({ role }) as ReplicaStatus;
    expect(canComment(null)).toBe(true);
    expect(canComment(as("Viewer"))).toBe(false);
    expect(canComment(as("Commenter"))).toBe(true);
    expect(canComment(as("Editor"))).toBe(true);
  });

  it("offers accepting and rejecting suggestions to the host and Editors only", () => {
    const as = (role: ReplicaStatus["role"]) => ({ role }) as ReplicaStatus;
    expect(canDecideSuggestions(null)).toBe(true);
    expect(canDecideSuggestions(as("Owner"))).toBe(true);
    expect(canDecideSuggestions(as("Editor"))).toBe(true);
    expect(canDecideSuggestions(as("Commenter"))).toBe(false);
    expect(canDecideSuggestions(as("Viewer"))).toBe(false);
  });

  it("offers deleting discussions only outside a joined specification", () => {
    const as = (role: ReplicaStatus["role"]) => ({ role }) as ReplicaStatus;
    expect(canDeleteDiscussions(null)).toBe(true);
    expect(canDeleteDiscussions(as("Viewer"))).toBe(false);
    expect(canDeleteDiscussions(as("Commenter"))).toBe(false);
    expect(canDeleteDiscussions(as("Editor"))).toBe(false);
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
