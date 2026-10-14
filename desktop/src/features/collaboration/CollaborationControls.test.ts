// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import type { ShareStatus } from "../../generated/bindings";
import { setHostOpenFile } from "../../ipc/collaboration";
import { CollaborationControls } from "./CollaborationControls";

const hooks = vi.hoisted(() => ({
  collaborationEnabled: vi.fn(),
  codeContext: vi.fn(),
  displayName: vi.fn(),
  sharing: vi.fn(),
}));

vi.mock("../../ipc/collaboration", () => ({
  leaveShare: vi.fn(),
  reconnectShare: vi.fn(),
  setHostOpenFile: vi.fn().mockResolvedValue(null),
  setReplicaOpenFile: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../ipc/host", () => ({ describeFailure: (error: unknown) => String(error) }));
vi.mock("./ShareDialog", () => ({ ShareDialog: () => null }));
vi.mock("./useSharing", () => ({
  useCollaborationEnabled: hooks.collaborationEnabled,
  useCodeContext: hooks.codeContext,
  useDisplayName: hooks.displayName,
  useSharing: hooks.sharing,
}));

const active: ShareStatus = {
  specification_id: "s1",
  state: "Active",
  session: "session-1",
  general_access: "PeopleWithAccess",
  auto_apply: true,
  join_mode: "secured",
  host_open_file: "design.md",
  people: [],
  pending: [],
  invite_link: null,
};

beforeEach(() => {
  vi.clearAllMocks();
  hooks.collaborationEnabled.mockReturnValue(true);
  hooks.codeContext.mockReturnValue(null);
  hooks.displayName.mockReturnValue({
    saved: "Alex",
    suggestion: "Alex",
    loaded: true,
    save: vi.fn(),
  });
  hooks.sharing.mockReturnValue({
    sharing: {
      specificationId: "s1",
      share: active,
      replica: null,
      failure: null,
    },
    reload: vi.fn(),
  });
});

describe("the host title-bar sharing controls", () => {
  it("shows the people immediately after Share while preserving open-file presence", async () => {
    const view = mount(
      h(CollaborationControls, {
        specification: { id: "s1", title: "Checkout flow" },
        shownPath: "design.md",
      }),
    );
    await act(async () => {
      await Promise.resolve();
    });

    const share = query(view.container, "button[aria-label='Share']");
    expect(share.nextElementSibling?.querySelector(".avatar-row")).not.toBeNull();
    expect(setHostOpenFile).toHaveBeenCalledExactlyOnceWith("s1", "design.md");
    view.unmount();
  });
  it("opens a person's full name from their avatar and closes it with Escape", async () => {
    hooks.sharing.mockReturnValue({
      sharing: {
        specificationId: "s1",
        share: {
          ...active,
          people: [
            {
              pin: "p1",
              label: "Ana Petrović",
              role: "commenter",
              connected: true,
              open_file: "requirements.md",
            },
          ],
        },
        replica: null,
        failure: null,
      },
      reload: vi.fn(),
    });
    const view = mount(
      h(CollaborationControls, {
        specification: { id: "s1", title: "Checkout flow" },
        shownPath: "design.md",
      }),
    );
    await act(async () => {
      await Promise.resolve();
    });

    const avatar = query(view.container, "button.avatar");
    expect(avatar.textContent).toBe("AP");
    click(avatar);
    const popover = query(document.body, ".avatar-popover");
    expect(popover.textContent).toContain("Ana Petrović");
    expect(popover.textContent).toContain("Viewing requirements.md");
    expect(avatar.getAttribute("aria-expanded")).toBe("true");

    pressKey(popover, "Escape");
    expect(document.body.querySelector(".avatar-popover")).toBeNull();
    view.unmount();
  });
});
