// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import type { PresenceStatus, ShareRequest, ShareStatus } from "../../generated/bindings";
import { admitShareRequest, setHostOpenFile, showShareCode } from "../../ipc/collaboration";
import { CollaborationControls } from "./CollaborationControls";

const hooks = vi.hoisted(() => ({
  collaborationEnabled: vi.fn(),
  codeContext: vi.fn(),
  displayName: vi.fn(),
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
vi.mock("../../ipc/host", () => ({ describeFailure: (error: unknown) => String(error) }));
vi.mock("./ShareDialog", () => ({ ShareDialog: () => null }));
vi.mock("./JoinDialog", () => ({ JoinDialog: () => null }));
vi.mock("./useNearbyShares", () => ({ useNearbyShares: () => ({ shares: [], failure: null }) }));
vi.mock("./usePresence", () => ({ usePresence: hooks.presence }));
vi.mock("./JoinRequests", () => ({ useJoinRequests: hooks.joinRequests }));
vi.mock("./useSharing", () => ({
  useCollaborationEnabled: hooks.collaborationEnabled,
  useCodeContext: hooks.codeContext,
  useDisplayName: hooks.displayName,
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
  hooks.displayName.mockReturnValue({
    saved: "Alex",
    suggestion: "Alex",
    loaded: true,
    save: vi.fn(),
  });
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
