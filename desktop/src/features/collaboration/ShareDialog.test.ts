// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query, queryOf } from "../../components/mountForTest";
import type { ShareStatus } from "../../generated/bindings";
import {
  admitShareRequest,
  collaborationProfile,
  ownKeyPin,
  replicaStatus,
  setShareAccess,
  shareSpecification,
  shareStatus,
  showShareCode,
  stopSharing,
  suggestedDisplayName,
} from "../../ipc/collaboration";
import { ShareDialog } from "./ShareDialog";

vi.mock("../../app/useEntityRevision", () => ({ useEntityRevision: () => 0 }));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
const cache = new EntityCache();
vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ cache, ready: true }) }));
// Ben is present: who is connected comes from presence, not from the share (SPEC-018 §7.7).
vi.mock("./usePresence", () => ({
  usePresence: () => ({
    version: 1,
    people: [{ pin: "p".repeat(64), is_self: false, is_host: false, open_file: null, repository: null }],
  }),
}));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/collaboration", () => ({
  admitShareRequest: vi.fn(),
  collaborationProfile: vi.fn(),
  collaborationState: vi.fn(),
  createShareInvitation: vi.fn(),
  declineShareRequest: vi.fn(),
  ownKeyPin: vi.fn(),
  replicaStatus: vi.fn(),
  resumeSharing: vi.fn(),
  saveCollaborationProfile: vi.fn(),
  setShareAccess: vi.fn(),
  setShareOptions: vi.fn(),
  shareSpecification: vi.fn(),
  shareStatus: vi.fn(),
  showShareCode: vi.fn(),
  stopSharing: vi.fn(),
  suggestedDisplayName: vi.fn(),
}));

const specification = { id: "s1", title: "Checkout flow" };

const active: ShareStatus = {
  specification_id: "s1",
  state: "Active",
  session: "session-1",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  people: [{ pin: "p".repeat(64), label: "Ben", role: "viewer", connected: true }],
  pending: [
    {
      request: 7,
      label: "Anna",
      pin: "a".repeat(64),
      fingerprint: "aaaa bbbb",
      invited: false,
      needs_code: true,
      comparison_code: null,
      name_conflict: "Anna",
      arrived_at_ms: 1_000,
      expired: false,
    },
  ],
  invite_link: null,
};

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function buttonNamed(container: HTMLElement, text: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((button) => button.textContent === text);
  if (found === undefined) throw new Error(`No button "${text}"`);
  return found;
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(replicaStatus).mockResolvedValue(null);
  vi.mocked(ownKeyPin).mockResolvedValue(null);
  vi.mocked(collaborationProfile).mockResolvedValue({ display_name: "Alex" });
  vi.mocked(suggestedDisplayName).mockResolvedValue(null);
});

describe("the Share dialog of a shared specification", () => {
  beforeEach(() => {
    vi.mocked(shareStatus).mockResolvedValue(active);
  });

  it("names the specification and lists the people with access and their roles", async () => {
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    expect(query(view.container, "dialog").getAttribute("aria-labelledby")).not.toBeNull();
    expect(view.container.textContent).toContain('Share "Checkout flow"');
    expect(view.container.textContent).toContain("People with access");
    expect(view.container.textContent).toContain("Ben");
    expect(view.container.textContent).toContain("Connected");
    const role = queryOf(view.container, "select[aria-label='Role of Ben']", HTMLSelectElement);
    expect(role.value).toBe("viewer");
    view.unmount();
  });

  it("shows a Secured request's code in the request and allows Admit only once it shows", async () => {
    let resolveCode: (code: string) => void = () => undefined;
    vi.mocked(showShareCode).mockReturnValue(
      new Promise((resolve) => {
        resolveCode = resolve;
      }),
    );
    vi.mocked(admitShareRequest).mockResolvedValue(active);
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    expect(view.container.textContent).toContain("Not the device you know as Anna");
    expect(showShareCode).toHaveBeenCalledExactlyOnceWith("s1", 7);
    expect(buttonNamed(view.container, "Admit").disabled).toBe(true);

    await act(async () => {
      resolveCode("123 456");
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("123 456");
    expect(view.container.textContent).toContain("Check Anna sees");
    expect(buttonNamed(view.container, "Admit").disabled).toBe(false);

    click(buttonNamed(view.container, "Admit"));
    await settle();
    expect(admitShareRequest).toHaveBeenCalledExactlyOnceWith("s1", 7, "viewer");
    view.unmount();
  });

  it("shows a request the core marked expired as Expired, with no action and no code read (SCN-337)", async () => {
    const [anna] = active.pending;
    if (anna === undefined) throw new Error("fixture has a request");
    vi.mocked(shareStatus).mockResolvedValue({ ...active, pending: [{ ...anna, expired: true }] });
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    expect(view.container.textContent).toContain("New device · nearby · Expired");
    expect(buttonNamed(view.container, "Admit").disabled).toBe(true);
    expect(buttonNamed(view.container, "Decline").disabled).toBe(true);
    expect(showShareCode).not.toHaveBeenCalled();
    view.unmount();
  });

  it("removes a person by taking their access away", async () => {
    vi.mocked(setShareAccess).mockResolvedValue(active);
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    click(query(view.container, "button[aria-label='Remove Ben']"));
    await settle();
    expect(setShareAccess).toHaveBeenCalledExactlyOnceWith("s1", "p".repeat(64), null);
    view.unmount();
  });

  it("asks before stopping sharing, and closes once it stopped", async () => {
    vi.mocked(stopSharing).mockResolvedValue(null);
    const onClose = vi.fn();
    const view = mount(h(ShareDialog, { specification, onClose }));
    await settle();
    click(buttonNamed(view.container, "Stop sharing"));
    expect(stopSharing).not.toHaveBeenCalled();
    expect(view.container.textContent).toContain("Stop sharing for everyone?");
    click(buttonNamed(view.container, "Keep sharing"));
    expect(view.container.textContent).not.toContain("Stop sharing for everyone?");
    click(buttonNamed(view.container, "Stop sharing"));
    click(buttonNamed(view.container, "Stop sharing"));
    await settle();
    expect(stopSharing).toHaveBeenCalledExactlyOnceWith("s1");
    expect(onClose).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("the Share dialog before the first share", () => {
  it("shares with the name, secured by default, applying agent edits and without old discussions", async () => {
    vi.mocked(shareStatus).mockResolvedValue(null);
    vi.mocked(shareSpecification).mockResolvedValue(active);
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    expect(queryOf(view.container, "input[type=text]", HTMLInputElement).value).toBe("Alex");
    click(buttonNamed(view.container, "Start sharing"));
    await settle();
    expect(shareSpecification).toHaveBeenCalledExactlyOnceWith("s1", {
      general_access: "PeopleWithAccess",
      join_mode: "secured",
      auto_apply: true,
      host_label: "Alex",
      include_existing_discussions: false,
    });
    view.unmount();
  });

  it("cannot start without a name", async () => {
    vi.mocked(shareStatus).mockResolvedValue(null);
    vi.mocked(collaborationProfile).mockResolvedValue({ display_name: null });
    const view = mount(h(ShareDialog, { specification, onClose: vi.fn() }));
    await settle();
    expect(buttonNamed(view.container, "Start sharing").disabled).toBe(true);
    view.unmount();
  });
});
