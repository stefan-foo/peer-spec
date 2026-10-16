// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { click, fire, mount, query, queryOf } from "../../components/mountForTest";
import {
  beginJoin,
  cancelJoin,
  collaborationProfile,
  collaborationState,
  joinStatus,
  nearbyShares,
  saveCollaborationProfile,
  startNearbyBrowse,
  stopNearbyBrowse,
  suggestedDisplayName,
} from "../../ipc/collaboration";
import { JoinDialog } from "./JoinDialog";
import { JoinWaitingChip } from "./JoinWaitingChip";
import { forgetJoin, usePendingJoinFollower } from "./pendingJoin";

/** The dialog with the window's join follower and the title bar's chip, as the window mounts them. */
function Window({
  onClose,
  onJoined,
  dialog = true,
  nearbySession,
}: {
  onClose: () => void;
  onJoined: (specificationId: string) => void;
  dialog?: boolean;
  nearbySession?: string;
}) {
  usePendingJoinFollower(onJoined);
  return h(
    "div",
    null,
    h(JoinWaitingChip),
    dialog ? h(JoinDialog, { onClose, ...(nearbySession === undefined ? {} : { nearbySession }) }) : null,
  );
}

vi.mock("../../app/useEntityRevision", () => ({ useEntityRevision: () => 0 }));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/collaboration", () => ({
  beginJoin: vi.fn(),
  cancelJoin: vi.fn(),
  collaborationProfile: vi.fn(),
  collaborationState: vi.fn(),
  joinStatus: vi.fn(),
  nearbyShares: vi.fn(),
  saveCollaborationProfile: vi.fn(),
  startNearbyBrowse: vi.fn(),
  stopNearbyBrowse: vi.fn(),
  suggestedDisplayName: vi.fn(),
}));

async function advance(milliseconds: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(milliseconds);
  });
}

function buttonNamed(container: HTMLElement, text: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((button) => button.textContent === text);
  if (found === undefined) throw new Error(`No button "${text}"`);
  return found;
}

const listing = {
  session: "session-1",
  title: "Checkout flow",
  host_name: "Alex",
  join_mode: "Secured" as const,
  known_host: false,
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(collaborationState).mockResolvedValue({ phase: "EnabledIdle", generation: 1 });
  vi.mocked(collaborationProfile).mockResolvedValue({ display_name: "Anna" });
  vi.mocked(suggestedDisplayName).mockResolvedValue(null);
  vi.mocked(startNearbyBrowse).mockResolvedValue(null);
  vi.mocked(stopNearbyBrowse).mockResolvedValue(null);
  vi.mocked(nearbyShares).mockResolvedValue([listing]);
  vi.mocked(saveCollaborationProfile).mockResolvedValue(null);
  vi.mocked(cancelJoin).mockResolvedValue(null);
  forgetJoin();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the Join dialog", () => {
  it("searches nearby only while it is open", async () => {
    const view = mount(h(JoinDialog, { onClose: vi.fn() }));
    await advance(0);
    expect(startNearbyBrowse).toHaveBeenCalledOnce();
    expect(nearbyShares).toHaveBeenCalledTimes(1);
    expect(view.container.textContent).toContain("Checkout flow");
    expect(view.container.textContent).toContain("Shared by Alex");
    await advance(2000);
    expect(vi.mocked(nearbyShares).mock.calls.length).toBeGreaterThanOrEqual(3);
    expect(stopNearbyBrowse).not.toHaveBeenCalled();

    view.unmount();
    expect(stopNearbyBrowse).toHaveBeenCalledOnce();
    const polls = vi.mocked(nearbyShares).mock.calls.length;
    await advance(3000);
    expect(nearbyShares).toHaveBeenCalledTimes(polls);
  });

  it("does not search while Collaboration is off", async () => {
    vi.mocked(collaborationState).mockResolvedValue({ phase: "Disabled", generation: 0 });
    const view = mount(h(JoinDialog, { onClose: vi.fn() }));
    await advance(0);
    expect(startNearbyBrowse).not.toHaveBeenCalled();
    expect(view.container.textContent).toContain("Collaboration is off");
    view.unmount();
  });

  it("joins with a pasted link, shows the code to compare, and opens the specification when joined", async () => {
    vi.mocked(beginJoin).mockResolvedValue("join-1");
    vi.mocked(joinStatus)
      .mockResolvedValueOnce("Connecting")
      .mockResolvedValueOnce({ CompareCode: { code: "123 456" } })
      .mockResolvedValueOnce("WaitingForHost")
      .mockResolvedValue({ Joined: { specification_id: "s9" } });
    const onJoined = vi.fn();
    const onClose = vi.fn();
    const view = mount(h(Window, { onClose, onJoined }));
    await advance(0);

    const field = queryOf(view.container, "#join-link-field", HTMLInputElement);
    act(() => {
      // The native setter, so React sees a typed value rather than its own tracked assignment.
      Reflect.set(HTMLInputElement.prototype, "value", " psl1:invite ", field);
      fire(field, "input");
    });
    click(query(view.container, "form button[type=submit]"));
    await advance(0);
    expect(beginJoin).toHaveBeenCalledExactlyOnceWith({ Invitation: { link: "psl1:invite" } }, "Anna");

    expect(view.container.textContent).toContain("Connecting to the host");
    await advance(500);
    expect(view.container.textContent).toContain("Check that the host sees the same code:");
    expect(view.container.textContent).toContain("123 456");
    expect(buttonNamed(view.container, "Codes differ")).toBeDefined();
    await advance(500);
    expect(view.container.textContent).toContain("Admitted. Receiving the specification");
    await advance(500);
    expect(onJoined).toHaveBeenCalledExactlyOnceWith("s9");
    // The dialog closes itself once the join it showed completed.
    expect(onClose).toHaveBeenCalled();

    // A settled join is never asked about again.
    const asked = vi.mocked(joinStatus).mock.calls.length;
    await advance(3000);
    expect(joinStatus).toHaveBeenCalledTimes(asked);
    view.unmount();
  });

  it("cancels a join whose codes differ and shows why it ended", async () => {
    vi.mocked(beginJoin).mockResolvedValue("join-1");
    vi.mocked(joinStatus)
      .mockResolvedValueOnce({ CompareCode: { code: "123 456" } })
      .mockResolvedValue({ Failed: { reason: "Cancelled" } });
    const view = mount(h(Window, { onClose: vi.fn(), onJoined: vi.fn() }));
    await advance(0);
    click(buttonNamed(view.container, "Join"));
    await advance(0);
    expect(beginJoin).toHaveBeenCalledExactlyOnceWith({ Nearby: { session: "session-1" } }, "Anna");
    expect(view.container.textContent).toContain("Check that Alex sees the same code:");

    click(buttonNamed(view.container, "Codes differ"));
    expect(cancelJoin).toHaveBeenCalledExactlyOnceWith("join-1");
    await advance(500);
    expect(view.container.textContent).toContain("Joining was cancelled.");
    expect(buttonNamed(view.container, "Back")).toBeDefined();
    view.unmount();
  });

  it("returns to choices after an automatic nearby join fails, without joining again until asked", async () => {
    vi.mocked(beginJoin).mockResolvedValueOnce("join-1").mockResolvedValue("join-2");
    vi.mocked(joinStatus)
      .mockResolvedValueOnce({ Failed: { reason: "Cancelled" } })
      .mockResolvedValue("Connecting");
    const onClose = vi.fn();
    const onJoined = vi.fn();
    const view = mount(h(Window, { onClose, onJoined, nearbySession: listing.session }));
    await advance(0);
    expect(beginJoin).toHaveBeenCalledExactlyOnceWith({ Nearby: { session: listing.session } }, "Anna");
    expect(view.container.textContent).toContain("Joining was cancelled.");

    click(buttonNamed(view.container, "Back"));
    await advance(3000);
    expect(view.container.textContent).toContain("Checkout flow");
    expect(beginJoin).toHaveBeenCalledOnce();
    expect(onClose).not.toHaveBeenCalled();
    expect(onJoined).not.toHaveBeenCalled();

    click(query(view.container, 'button[aria-label="Join Checkout flow"]'));
    await advance(0);
    expect(beginJoin).toHaveBeenCalledTimes(2);
    expect(view.container.textContent).toContain("Connecting to Alex");
    view.unmount();
  });

  it("keeps an immediate start rejection visible and permits an explicit retry", async () => {
    vi.mocked(beginJoin)
      .mockImplementationOnce(() => {
        throw new Error("This specification is hosted here.");
      })
      .mockResolvedValue("join-2");
    vi.mocked(joinStatus).mockResolvedValue("Connecting");
    const view = mount(h(Window, { onClose: vi.fn(), onJoined: vi.fn(), nearbySession: listing.session }));
    await advance(3000);
    expect(beginJoin).toHaveBeenCalledOnce();
    expect(view.container.textContent).toContain("This specification is hosted here.");
    expect(joinStatus).not.toHaveBeenCalled();

    click(query(view.container, 'button[aria-label="Join Checkout flow"]'));
    await advance(0);
    expect(beginJoin).toHaveBeenCalledTimes(2);
    expect(view.container.textContent).toContain("Connecting to Alex");
    expect(view.container.textContent).not.toContain("This specification is hosted here.");
    view.unmount();
  });

  it("starts only one join while saving the name, even for clicks before the next render", async () => {
    let finishSaving!: (value: null) => void;
    const saving = new Promise<null>((resolve) => {
      finishSaving = resolve;
    });
    vi.mocked(saveCollaborationProfile).mockReturnValue(saving);
    vi.mocked(beginJoin).mockResolvedValue("join-1");
    vi.mocked(joinStatus).mockResolvedValue("Connecting");
    const view = mount(h(Window, { onClose: vi.fn(), onJoined: vi.fn() }));
    await advance(0);
    const name = queryOf(view.container, ".dialog-field > input", HTMLInputElement);
    act(() => {
      Reflect.set(HTMLInputElement.prototype, "value", "Alex", name);
      fire(name, "input");
    });
    const join = query(view.container, 'button[aria-label="Join Checkout flow"]');
    act(() => {
      join.click();
      join.click();
    });
    expect(saveCollaborationProfile).toHaveBeenCalledExactlyOnceWith({ display_name: "Alex" });
    expect(beginJoin).not.toHaveBeenCalled();
    expect(
      queryOf(view.container, 'button[aria-label="Join Checkout flow"]', HTMLButtonElement).disabled,
    ).toBe(true);

    await act(async () => {
      finishSaving(null);
      await saving;
    });
    await advance(0);
    expect(beginJoin).toHaveBeenCalledExactlyOnceWith({ Nearby: { session: listing.session } }, "Alex");
    view.unmount();
  });

  it("keeps a join going when the dialog closes, in the title bar's chip with the code and Cancel (SCN-339)", async () => {
    vi.mocked(beginJoin).mockResolvedValue("join-1");
    vi.mocked(joinStatus).mockResolvedValue({ CompareCode: { code: "482 117" } });
    let dialog = true;
    const onClose = vi.fn(() => {
      dialog = false;
    });
    const view = mount(h(Window, { onClose, onJoined: vi.fn() }));
    await advance(0);
    click(buttonNamed(view.container, "Join"));
    await advance(0);
    click(buttonNamed(view.container, "Close"));
    expect(onClose).toHaveBeenCalledOnce();
    view.rerender(h(Window, { onClose, onJoined: vi.fn(), dialog }));
    expect(cancelJoin).not.toHaveBeenCalled();
    await advance(500);
    const chip = query(view.container, ".join-waiting-chip");
    expect(chip.textContent).toBe("Waiting for Alex482 117");
    expect(query(chip, ".join-waiting-code").textContent).toBe("482 117");
    expect(chip.getAttribute("title")).toBe("Waiting for Alex to admit you · 482 117");

    click(buttonNamed(view.container, "Cancel"));
    expect(cancelJoin).toHaveBeenCalledExactlyOnceWith("join-1");
    await advance(0);
    expect(view.container.querySelector(".join-waiting-chip")).toBeNull();
    view.unmount();
  });
});
