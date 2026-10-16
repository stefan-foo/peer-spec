// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query } from "../../components/mountForTest";
import type {
  CheckoutMissing,
  CodeContextStatus,
  LocalCode,
  PersonContext,
  PresenceStatus,
  ReplicaStatus,
  ShareRequest,
  ShareStatus,
} from "../../generated/bindings";
import {
  admitShareRequest,
  leaveShare,
  reconnectShare,
  setHostOpenFile,
  showShareCode,
} from "../../ipc/collaboration";
import { runCheckoutFix, WorkspaceContextIndicator } from "./CodeContext";
import { CollaborationControls } from "./CollaborationControls";
import { matchVersion } from "./matchVersionStore";

const hooks = vi.hoisted(() => ({
  collaborationEnabled: vi.fn(),
  codeContext: vi.fn(),
  savedDisplayName: vi.fn(),
  ownKeyPin: vi.fn(),
  sharing: vi.fn(),
  presence: vi.fn(),
  joinRequests: vi.fn(),
}));

vi.mock("../../ipc/collaboration", () => ({
  admitShareRequest: vi.fn().mockResolvedValue(null),
  createShareInvitation: vi.fn(),
  declineShareRequest: vi.fn(),
  leaveShare: vi.fn(),
  reconnectShare: vi.fn(),
  setHostOpenFile: vi.fn().mockResolvedValue(null),
  setReplicaOpenFile: vi.fn().mockResolvedValue(null),
  setShareAccess: vi.fn(),
  showShareCode: vi.fn(),
}));
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ cache: { refresh: vi.fn() }, ready: true }),
}));
vi.mock("../../ipc/host", () => ({
  hasHost: () => false,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("./ShareDialog", () => ({ ShareDialog: () => null }));
vi.mock("./CodeContext", async (original) => ({
  ...(await original<typeof import("./CodeContext")>()),
  runCheckoutFix: vi.fn(),
}));
vi.mock("./matchVersionStore", () => ({ matchVersion: { start: vi.fn() } }));
vi.mock("./JoinDialog", () => ({ JoinDialog: () => null }));
vi.mock("./useNearbyShares", () => ({ useNearbyShares: () => ({ shares: [], failure: null }) }));
vi.mock("./usePresence", () => ({ usePresence: hooks.presence }));
vi.mock("./JoinRequests", () => ({ useJoinRequests: hooks.joinRequests }));
vi.mock("./useSharing", () => ({
  useCollaborationEnabled: hooks.collaborationEnabled,
  useCodeContext: hooks.codeContext,
  useSavedDisplayName: hooks.savedDisplayName,
  useOwnKeyPin: hooks.ownKeyPin,
  useSharing: hooks.sharing,
}));

const active: ShareStatus = {
  specification_id: "s1",
  state: "Active",
  session: "session-1",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  people: [],
  pending: [],
  invite_link: null,
};

const mina: ShareRequest = {
  request: 4,
  label: "Mina Vuković",
  pin: "m".repeat(64),
  fingerprint: "mmmm nnnn",
  invited: false,
  needs_code: true,
  comparison_code: null,
  name_conflict: null,
  arrived_at_ms: 1_000,
  expired: false,
};

/** This device's trusted checkout, with a remote. */
const ready: LocalCode = {
  checkout: {
    Ready: {
      project_id: "p",
      project_label: "Repo",
      root: "C:\\work\\repo",
      agent_running: false,
    },
  },
  worktrees: [],
  has_remote: true,
  candidates: [],
};

function sharingWith(share: ShareStatus): void {
  hooks.sharing.mockReturnValue({
    sharing: { specificationId: "s1", share, replica: null, failure: null },
    reload: vi.fn(),
  });
}

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function controls() {
  return mount(
    h(CollaborationControls, {
      specification: { id: "s1", title: "Checkout flow" },
      shownPath: "design.md",
    }),
  );
}

function buttonNamed(container: ParentNode, text: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((button) => button.textContent === text);
  if (found === undefined) throw new Error(`No button "${text}"`);
  return found;
}

beforeEach(() => {
  vi.clearAllMocks();
  hooks.collaborationEnabled.mockReturnValue(true);
  hooks.codeContext.mockReturnValue(null);
  hooks.presence.mockReturnValue(null);
  hooks.joinRequests.mockReturnValue({
    pending: new Map(),
    requests: [],
    review: vi.fn(),
    followReview: () => () => undefined,
    peopleShown: () => () => undefined,
  });
  hooks.ownKeyPin.mockReturnValue(null);
  hooks.savedDisplayName.mockReturnValue("Alex");
  sharingWith(active);
});

describe("the host title-bar sharing controls", () => {
  it("shows the people immediately after Share while preserving open-file presence", async () => {
    const view = controls();
    await settle();

    const share = query(view.container, "button[aria-label='Share']");
    expect(share.closest(".share-split")?.nextElementSibling?.querySelector(".avatar-row")).not.toBeNull();
    expect(setHostOpenFile).toHaveBeenCalledExactlyOnceWith("s1", "design.md");
    view.unmount();
  });

  it("opens a person's full name from their avatar and closes it with Escape", async () => {
    sharingWith({
      ...active,
      people: [{ pin: "p1", label: "Ana Petrović", role: "commenter", connected: true }],
    });
    const view = controls();
    await settle();

    const avatar = query(view.container, "button.avatar");
    expect(avatar.textContent).toBe("AP");
    click(avatar);
    const popover = query(document.body, ".avatar-popover");
    expect(popover.textContent).toContain("Ana Petrović");
    expect(avatar.getAttribute("aria-expanded")).toBe("true");

    pressKey(popover, "Escape");
    expect(document.body.querySelector(".avatar-popover")).toBeNull();
    view.unmount();
  });

  it("says which file a guest views from presence alone (SCN-356)", async () => {
    sharingWith({
      ...active,
      people: [{ pin: "p1", label: "Ana", role: "commenter", connected: false }],
    });
    const presence: PresenceStatus = {
      version: 2,
      people: [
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
    };
    hooks.presence.mockReturnValue(presence);
    const view = controls();
    await settle();

    const avatar = query(view.container, "button.avatar");
    expect(avatar.getAttribute("title")).toBe("Ana · viewing design.md");
    expect(avatar.dataset["connected"]).toBe("true");
    view.unmount();
  });
});

describe("another person's code menu (host)", () => {
  const head = "c0ffee".padEnd(40, "0");
  const ana: PersonContext = {
    person: "Ana Petrović",
    pin: "p1",
    is_self: false,
    is_host: false,
    branch: "feature/x",
    head_short: head.slice(0, 7),
    head,
    outside_spec_changes: false,
    state: "DifferentCommit",
    distance: { ahead: 2, behind: 0 },
    commit: "Present",
    remote_branch: "Pushed",
  };
  const you: PersonContext = {
    ...ana,
    person: "",
    pin: null,
    is_self: true,
    is_host: true,
    branch: "main",
    head: "b".repeat(40),
    state: "Matches",
    distance: null,
  };
  function sharedWithAna(person: PersonContext, self: PersonContext = you): void {
    sharingWith({
      ...active,
      people: [{ pin: "p1", label: "Ana Petrović", role: "commenter", connected: true }],
    });
    const context: CodeContextStatus = { you: self, people: [self, person], aligned: false, local: ready };
    hooks.codeContext.mockReturnValue(context);
  }
  function openMenu(container: HTMLElement): HTMLElement {
    click(query(container, "button.avatar"));
    click(query(document.body, ".avatar-popover button[aria-label='Actions for Ana Petrović']"));
    return query(document.body, "[role='menu']");
  }
  function item(menu: HTMLElement, label: string): HTMLButtonElement {
    const found = [...menu.querySelectorAll<HTMLButtonElement>("[role='menuitem']")].find(
      (entry) => entry.textContent === label,
    );
    if (found === undefined) throw new Error(`No entry "${label}"`);
    return found;
  }

  it("shows only an icon beside the people and reveals the full workspace status on hover", async () => {
    sharedWithAna(ana);
    const view = controls();
    await settle();
    const button = query(view.container, "button[aria-label='Different workspaces']");
    expect(button.textContent).toBe("");
    expect(button.closest(".toolbar-group-sharing")).not.toBeNull();
    expect(view.container.querySelector(".ps-info-popover")).toBeNull();
    const description = document.getElementById(button.getAttribute("aria-describedby") ?? "");
    expect(description?.textContent).toContain(
      "Different workspaces: Ana Petrović is on feature/x @c0ffee0 · you are on main @c0ffee0",
    );
    fire(button, "pointerover");
    expect(query(view.container, ".ps-info-popover").textContent).toContain(description?.textContent);
    expect(query(view.container, ".ps-info-popover").textContent).toContain(
      "Each person's agents read their own workspace.",
    );
    hooks.codeContext.mockReturnValue({ ...hooks.codeContext(), aligned: true });
    view.rerender(
      h(CollaborationControls, {
        specification: { id: "s1", title: "Checkout flow" },
        shownPath: "design.md",
      }),
    );
    expect(view.container.querySelector(".workspace-context-indicator")).toBeNull();
    view.unmount();
  });

  it("keeps the guest's match actions in the workspace popover and starts only on selection", () => {
    const host = { ...ana, is_host: true };
    const self = { ...you, is_host: false, state: "DifferentCommit" as const };
    const context: CodeContextStatus = { you: self, people: [host, self], aligned: false, local: ready };
    const view = mount(h(WorkspaceContextIndicator, { specificationId: "s1", context }));
    click(query(view.container, "button[aria-label='Different workspaces']"));
    expect(matchVersion.start).not.toHaveBeenCalled();
    const popover = query(view.container, ".ps-info-popover");
    expect(popover.hasAttribute("aria-hidden")).toBe(false);
    const match = buttonNamed(popover, "Match Ana Petrović's version");
    click(query(popover, "button[aria-label='Ways to match']"));
    expect(query(popover, "[role='menu']")).not.toBeNull();
    click(match);
    expect(matchVersion.start).toHaveBeenCalledOnce();
    expect(vi.mocked(matchVersion.start).mock.calls[0]?.[0]).toMatchObject({
      specificationId: "s1",
      person: host,
      you: self,
      local: ready,
    });
    view.unmount();
  });

  it("shows status without match controls in a detached chat, and nothing without context", () => {
    const host = { ...ana, is_host: true };
    const self = { ...you, is_host: false, state: "DifferentCommit" as const };
    const context: CodeContextStatus = { you: self, people: [host, self], aligned: false, local: ready };
    const view = mount(h(WorkspaceContextIndicator, { specificationId: "s1", context, allowMatch: false }));
    click(query(view.container, "button[aria-label='Different workspaces']"));
    expect(view.container.querySelector(".match-split")).toBeNull();
    view.rerender(h(WorkspaceContextIndicator, { specificationId: "s1", context: null }));
    expect(view.container.querySelector(".workspace-context-indicator")).toBeNull();
    view.unmount();
  });

  it("builds the menu from the code context in memory and copies the full commit hash", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    sharedWithAna(ana);
    const view = controls();
    await settle();

    const menu = openMenu(view.container);
    expect(item(menu, "Open feature/x in new worktree").disabled).toBe(false);
    // The host's branch is everyone's shared specification: switching is offered with a caution.
    expect(item(menu, "Switch to feature/x").title).toBe(
      "Everyone in the shared specification will see it on the new branch",
    );
    click(item(menu, "Copy commit hash"));
    expect(writeText).toHaveBeenCalledExactlyOnceWith(head);
    // Choosing closes the menu and the popover, and the focus returns to the avatar.
    expect(document.body.querySelector(".avatar-popover")).toBeNull();
    expect(document.activeElement).toBe(query(view.container, "button.avatar"));
    view.unmount();
  });

  it("starts the match flow with the chosen way", async () => {
    sharedWithAna(ana);
    const view = controls();
    await settle();

    click(item(openMenu(view.container), "Open feature/x in new worktree"));
    expect(matchVersion.start).toHaveBeenCalledExactlyOnceWith({
      specificationId: "s1",
      person: ana,
      route: { kind: "worktree" },
      you,
      local: ready,
    });
    view.unmount();
  });

  it("disables Switch while your checkout has uncommitted workspace changes and keeps the new worktree", async () => {
    sharedWithAna(ana, { ...you, outside_spec_changes: true });
    const view = controls();
    await settle();

    const menu = openMenu(view.container);
    const switching = item(menu, "Switch to feature/x");
    expect(switching.disabled).toBe(true);
    expect(switching.title).toBe(
      "You have uncommitted workspace changes. Commit or stash them, or open their version in a new worktree",
    );
    expect(item(menu, "Open feature/x in new worktree").disabled).toBe(false);
    view.unmount();
  });

  it("offers no menu for a person whose code is not known", async () => {
    sharedWithAna({ ...ana, branch: null, head: null, head_short: null, state: "NoCodeContext" });
    const view = controls();
    await settle();

    click(query(view.container, "button.avatar"));
    expect(document.body.querySelector(".avatar-popover button[aria-label^='Actions for']")).toBeNull();
    view.unmount();
  });
});

function joinedAs(
  link: ReplicaStatus["link"],
  code: Pick<ReplicaStatus, "host_shares_repository" | "linked_checkout"> = {
    host_shares_repository: false,
    linked_checkout: null,
  },
): void {
  const replica: ReplicaStatus = {
    specification_id: "s1",
    host_label: "example-user",
    role: "Commenter",
    link,
    people: [
      {
        person: { id: "h", label: "example-user", is_self: false, pin: "h".repeat(64) },
        pin: "h".repeat(64),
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
    pending_count: 0,
    refused_proposals: [],
    ...code,
  };
  hooks.sharing.mockReturnValue({
    sharing: { specificationId: "s1", share: null, replica, failure: null },
    reload: vi.fn(),
  });
}

describe("the guest title-bar trigger", () => {
  it("shows the host and keeps the role, the people and Leave in its popover", async () => {
    joinedAs("Connected");
    const view = controls();
    await settle();

    const trigger = query(view.container, "button[data-guest-trigger]");
    expect(query(trigger, ".guest-trigger-name").textContent).toBe("example-user");
    expect(trigger.getAttribute("aria-label")).toBe(
      "Shared by example-user · Connected · You are a commenter",
    );
    expect(trigger.querySelector(".guest-trigger-state")).toBeNull();
    expect([...view.container.querySelectorAll("button")].map((button) => button.textContent)).not.toContain(
      "Reconnect",
    );

    click(trigger);
    const popover = query(document.body, ".guest-popover");
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(popover.textContent).toContain("Shared by example-user");
    expect(popover.textContent).toContain("Commenter");
    expect(popover.textContent).toContain("Owner");
    expect(buttonNamed(popover, "Leave")).toBeDefined();
    expect([...popover.querySelectorAll("button")].map((button) => button.textContent)).not.toContain(
      "Reconnect",
    );

    pressKey(popover, "Escape");
    expect(document.body.querySelector(".guest-popover")).toBeNull();
    view.unmount();
  });

  it("names a paused link and reconnects from the button beside the trigger", async () => {
    vi.mocked(reconnectShare).mockResolvedValue(null);
    joinedAs("Paused");
    const view = controls();
    await settle();

    expect(query(view.container, ".guest-trigger-state").textContent).toBe("Paused");
    click(query(view.container, "button[aria-label='Reconnect']"));
    expect(reconnectShare).toHaveBeenCalledExactlyOnceWith("s1");
    view.unmount();
  });

  it("leaves from the popover and closes it", async () => {
    vi.mocked(leaveShare).mockResolvedValue(null);
    joinedAs("Connected");
    const view = controls();
    await settle();

    const trigger = query(view.container, "button[data-guest-trigger]");
    click(trigger);
    click(buttonNamed(query(document.body, ".guest-popover"), "Leave"));
    expect(leaveShare).toHaveBeenCalledExactlyOnceWith("s1");
    expect(document.body.querySelector(".guest-popover")).toBeNull();
    expect(document.activeElement).toBe(trigger);
    view.unmount();
  });

  it("offers neither action once the sharing ended", async () => {
    joinedAs("Ended");
    const view = controls();
    await settle();

    click(query(view.container, "button[data-guest-trigger]"));
    expect(query(document.body, ".guest-popover").querySelector(".guest-popover-actions")).toBeNull();
    expect(query(view.container, ".guest-trigger-state").textContent).toBe("Sharing ended");
    view.unmount();
  });
});

describe("another person's code menu (guest)", () => {
  const head = "c0ffee".padEnd(40, "0");
  const host: PersonContext = {
    person: "example-user",
    pin: "h".repeat(64),
    is_self: false,
    is_host: true,
    branch: "feature/x",
    head_short: head.slice(0, 7),
    head,
    outside_spec_changes: false,
    state: "DifferentCommit",
    distance: null,
    commit: "Present",
    remote_branch: "Pushed",
  };
  const you: PersonContext = {
    ...host,
    person: "",
    pin: null,
    is_self: true,
    is_host: false,
    branch: "main",
    head: "b".repeat(40),
  };
  function rowMenu(container: HTMLElement): HTMLElement {
    click(query(container, "button[data-guest-trigger]"));
    click(query(document.body, ".guest-popover button[aria-label='Actions for example-user']"));
    return query(document.body, "[role='menu']");
  }
  function labels(menu: HTMLElement): [string | null, boolean, string][] {
    return [...menu.querySelectorAll<HTMLButtonElement>("[role='menuitem']")].map((entry) => [
      entry.textContent,
      entry.disabled,
      entry.title,
    ]);
  }
  function withLocal(local: LocalCode): void {
    hooks.codeContext.mockReturnValue({ you, people: [host, you], aligned: false, local });
  }
  const missing = (reason: CheckoutMissing): LocalCode => ({
    ...ready,
    checkout: { Missing: { reason } },
  });

  it("offers Add your checkout… while no project of the host's repository is open", async () => {
    vi.mocked(runCheckoutFix).mockResolvedValue(undefined);
    withLocal(missing("NoMatchingProject"));
    joinedAs("Connected", { host_shares_repository: true, linked_checkout: null });
    const view = controls();
    await settle();

    const menu = rowMenu(view.container);
    expect(labels(menu)).toEqual([
      ["Add your checkout…", false, "Open your checkout of the shared repository as a project"],
      ["Copy branch name", false, ""],
      ["Copy commit hash", false, ""],
    ]);
    click(menu.querySelectorAll<HTMLButtonElement>("[role='menuitem']")[0] as HTMLButtonElement);
    expect(runCheckoutFix).toHaveBeenCalledExactlyOnceWith("s1", {
      kind: "addProject",
      label: "Add your checkout…",
    });
    expect(document.body.querySelector(".guest-popover")).toBeNull();
    view.unmount();
  });

  it("closes the menu, then the popover, with Escape and returns the focus to the trigger", async () => {
    withLocal(ready);
    joinedAs("Connected", { host_shares_repository: true, linked_checkout: "C:\\work\\repo" });
    const view = controls();
    await settle();

    const menu = rowMenu(view.container);
    pressKey(menu, "Escape");
    expect(document.body.querySelector("[role='menu']"), "the menu").toBeNull();
    const button = query(
      document.body,
      ".guest-popover button[aria-label='Actions for example-user']",
    );
    expect(document.activeElement).toBe(button);
    // The focus back on the button shows its tooltip, which the next Escape dismisses first.
    pressKey(button, "Escape");
    pressKey(button, "Escape");
    expect(document.body.querySelector(".guest-popover"), "the popover").toBeNull();
    expect(document.activeElement).toBe(query(view.container, "button[data-guest-trigger]"));
    view.unmount();
  });

  it("offers switching the checkout its agents read, and a new worktree", async () => {
    withLocal(ready);
    joinedAs("Connected", { host_shares_repository: true, linked_checkout: "C:\\work\\repo" });
    const view = controls();
    await settle();

    expect(labels(rowMenu(view.container)).slice(0, 2)).toEqual([
      ["Switch to feature/x", false, ""],
      ["Open feature/x in new worktree", false, ""],
    ]);
    view.unmount();
  });

  it("says why nothing can be checked out when the host shares no repository", async () => {
    withLocal(missing("NoRepositoryShared"));
    joinedAs("Connected");
    const view = controls();
    await settle();

    expect(labels(rowMenu(view.container))[0]).toEqual([
      "Match example-user's version",
      true,
      "The host shares no repository",
    ]);
    view.unmount();
  });
});

describe("join requests on the Share button (REQ-111)", () => {
  it("tints the button with a count and names the first requester (SCN-335)", async () => {
    sharingWith({ ...active, pending: [mina] });
    const view = controls();
    await settle();

    const share = query(view.container, ".share-split button[data-state='asking']");
    expect(share.getAttribute("title")).toBe("Mina Vuković is asking to join");
    expect(query(share, ".share-badge").textContent).toBe("1");
    expect(share.getAttribute("aria-label")).toBe("Share, 1 asking to join");
    view.unmount();
  });

  it("opens the people popover with the code in the request, and admits only once it shows (SCN-336)", async () => {
    let resolveCode: (code: string) => void = () => undefined;
    vi.mocked(showShareCode).mockReturnValue(
      new Promise((resolve) => {
        resolveCode = resolve;
      }),
    );
    sharingWith({ ...active, pending: [mina], general_access: "AnyoneNearby" });
    const view = controls();
    await settle();

    click(query(view.container, ".share-split button[data-state='asking']"));
    await settle();
    const popover = query(document.body, ".people-popover");
    expect(showShareCode).toHaveBeenCalledExactlyOnceWith("s1", 4);
    expect(buttonNamed(popover, "Admit").disabled).toBe(true);
    expect(popover.textContent).toContain("Visible nearby");
    expect(popover.textContent).toContain("Copy invite link");

    await act(async () => {
      resolveCode("482 117");
      await Promise.resolve();
    });
    expect(popover.textContent).toContain("482 117");
    const admit = buttonNamed(popover, "Admit");
    expect(admit.disabled).toBe(false);
    click(admit);
    expect(admitShareRequest).toHaveBeenCalledExactlyOnceWith("s1", 4, "viewer");
    view.unmount();
  });

  it("opens the people popover when Review on a toast or on Home asks for it", async () => {
    let openForReview: () => void = () => undefined;
    const followReview = vi.fn((_id: string, open: () => void) => {
      openForReview = open;
      return () => undefined;
    });
    const endPeopleShown = vi.fn();
    const peopleShown = vi.fn(() => endPeopleShown);
    hooks.joinRequests.mockReturnValue({
      pending: new Map(),
      requests: [],
      review: vi.fn(),
      followReview,
      peopleShown,
    });
    vi.mocked(showShareCode).mockResolvedValue("482 117");
    sharingWith({ ...active, pending: [mina] });
    const view = controls();
    await settle();
    expect(followReview).toHaveBeenCalledWith("s1", expect.any(Function));
    expect(document.body.querySelector(".people-popover")).toBeNull();

    act(() => {
      openForReview();
    });
    await settle();
    expect(document.body.querySelector(".people-popover")).not.toBeNull();
    // Its requests are in the popover, so their toasts must not cover it.
    expect(peopleShown).toHaveBeenCalledExactlyOnceWith("s1");
    view.unmount();
    expect(endPeopleShown).toHaveBeenCalledOnce();
  });
});
