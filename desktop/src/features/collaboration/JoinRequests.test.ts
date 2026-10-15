// @vitest-environment happy-dom
import { act, createElement as h, useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { ShareRequest, ShareStatus } from "../../generated/bindings";
import { pendingJoinCounts, shareStatus } from "../../ipc/collaboration";
import { requestWindowAttention } from "../../ipc/window";
import { JoinRequestsProvider, useJoinRequests } from "./JoinRequests";

// One read per change notice: the test calls `notice()` where the change feed would.
const feed = vi.hoisted(() => ({ read: null as null | (() => Promise<void>) }));
vi.mock("../../app/useCoalescedRead", () => ({
  useCoalescedRead: (
    id: string | null,
    _key: unknown,
    read: (id: string, current: () => boolean) => Promise<void>,
  ) => {
    feed.read = id === null ? null : () => read(id, () => true);
    return () => undefined;
  },
}));
vi.mock("../projects/useCatalog", () => ({
  useCatalog: () => ({
    presentation: {
      projects: [{ specifications: [{ id: "s1", title: "Retry policy" }] }],
      standalone_specs: [],
    },
  }),
}));
vi.mock("../../ipc/host", () => ({ hasHost: () => true }));
vi.mock("../../ipc/window", () => ({ requestWindowAttention: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../../ipc/collaboration", () => ({ pendingJoinCounts: vi.fn(), shareStatus: vi.fn() }));

const mina: ShareRequest = {
  request: 4,
  label: "Mina Vuković",
  pin: "m".repeat(64),
  fingerprint: "mmmm",
  invited: false,
  needs_code: true,
  comparison_code: null,
  name_conflict: null,
  arrived_at_ms: 1_000,
  expired: false,
};

const share = (pending: ShareRequest[]): ShareStatus => ({
  specification_id: "s1",
  state: "Active",
  session: "session-1",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  people: [],
  pending,
  invite_link: null,
});

function hosting(pending: ShareRequest[]): void {
  vi.mocked(pendingJoinCounts).mockResolvedValue(
    pending.length === 0 ? [] : [{ specification_id: "s1", pending: pending.length }],
  );
  vi.mocked(shareStatus).mockResolvedValue(share(pending));
}

async function notice(): Promise<void> {
  await act(async () => {
    await feed.read?.();
  });
}

function buttonNamed(container: ParentNode, text: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((button) => button.textContent === text);
  if (found === undefined) throw new Error(`No button "${text}"`);
  return found;
}

function Counts() {
  const { pending } = useJoinRequests();
  return h("output", null, String(pending.get("s1") ?? 0));
}

let focused = true;
beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  focused = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("join requests across the window (REQ-111.4 to .6)", () => {
  it("toasts a request once, without taking focus, and leaves when it is answered (SCN-335, SCN-336)", async () => {
    hosting([mina]);
    const onOpen = vi.fn();
    const view = mount(h(JoinRequestsProvider, { onOpenSpecification: onOpen, children: h(Counts) }));
    await notice();

    const toast = query(view.container, ".join-toast");
    expect(toast.getAttribute("role")).toBe("status");
    expect(toast.textContent).toContain("Mina Vuković wants to join");
    expect(toast.textContent).toContain("Retry policy");
    expect(toast.contains(document.activeElement)).toBe(false);
    expect(query(view.container, "output").textContent).toBe("1");
    expect(requestWindowAttention).not.toHaveBeenCalled();

    // Another notice for the same request: no second toast.
    await notice();
    expect(view.container.querySelectorAll(".join-toast")).toHaveLength(1);

    // Admitted elsewhere: the toast and the count go.
    hosting([]);
    await notice();
    expect(view.container.querySelector(".join-toast")).toBeNull();
    expect(query(view.container, "output").textContent).toBe("0");

    // The same request read again later is not announced again.
    hosting([mina]);
    await notice();
    expect(view.container.querySelector(".join-toast")).toBeNull();
    view.unmount();
  });

  it("asks for the taskbar's attention for a request that arrives while the window is not focused", async () => {
    focused = false;
    hosting([mina]);
    const view = mount(h(JoinRequestsProvider, { onOpenSpecification: vi.fn(), children: null }));
    await notice();
    expect(requestWindowAttention).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("opens the specification for Review and its people popover, also once its Share button is shown", async () => {
    hosting([mina]);
    const onOpen = vi.fn();
    const openPopover = vi.fn();
    function ShareButton({ shown }: { shown: boolean }) {
      const { followReview } = useJoinRequests();
      useEffect(() => (shown ? followReview("s1", openPopover) : undefined), [followReview, shown]);
      return null;
    }
    const view = mount(
      h(JoinRequestsProvider, { onOpenSpecification: onOpen, children: h(ShareButton, { shown: false }) }),
    );
    await notice();
    click(buttonNamed(view.container, "Review"));
    expect(onOpen).toHaveBeenCalledExactlyOnceWith("s1");
    expect(view.container.querySelector(".join-toast")).toBeNull();
    expect(openPopover).not.toHaveBeenCalled();

    // The specification opened and its Share button appeared: the Review reaches it once.
    view.rerender(
      h(JoinRequestsProvider, { onOpenSpecification: onOpen, children: h(ShareButton, { shown: true }) }),
    );
    expect(openPopover).toHaveBeenCalledOnce();
    view.rerender(
      h(JoinRequestsProvider, { onOpenSpecification: onOpen, children: h(ShareButton, { shown: false }) }),
    );
    view.rerender(
      h(JoinRequestsProvider, { onOpenSpecification: onOpen, children: h(ShareButton, { shown: true }) }),
    );
    expect(openPopover).toHaveBeenCalledOnce();
    view.unmount();
  });
});
