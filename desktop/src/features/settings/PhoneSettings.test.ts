// @vitest-environment happy-dom
import { act, createElement as h, useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { click, mount } from "../../components/mountForTest";
import type { PhoneAccessStatus } from "../../generated/bindings";
import * as phone from "../../ipc/phone";
import { PhonePairingApproval } from "./PhonePairingApproval";
import { PhoneSettings } from "./PhoneSettings";

vi.mock("../../ipc/host", () => ({ hasHost: () => true, describeFailure: String }));
vi.mock("../../ipc/window", () => ({ requestWindowAttention: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../../ipc/phone", () => ({
  phoneStatus: vi.fn(),
  startPhoneAccess: vi.fn(),
  stopPhoneAccess: vi.fn(),
  openPhonePairing: vi.fn(),
  invitePhone: vi.fn(),
  approvePhone: vi.fn(),
  declinePhone: vi.fn(),
  revokePhone: vi.fn(),
}));

const stopped: PhoneAccessStatus = {
  state: "Stopped",
  address: null,
  phone_address: null,
  port: null,
  host_pin: null,
  pending: [],
  paired: [],
  pairing_open: false,
};
const pin = "fedcba9876543210".repeat(4);
const device = { pin, name: "My phone", phone_address: "192.168.1.42" };
beforeEach(() => vi.clearAllMocks());

function PhonePage({ onPairing }: { onPairing?: () => void }) {
  const [addresses, changeAddresses] = useState({ computer: "", phone: "" });
  return h(PhoneSettings, { addresses, changeAddresses, onPairing });
}

function button(container: HTMLElement, label: string): HTMLButtonElement {
  const match = Array.from(container.querySelectorAll("button")).find((b) => b.textContent === label);
  if (!match) throw new Error(`Missing button ${label}`);
  return match;
}

it("opens first pairing on request without asking for an address", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue(stopped);
  const onPairing = vi.fn();
  const view = mount(h(PhonePage, { onPairing }));
  try {
    await act(async () => {});
    expect(phone.startPhoneAccess).not.toHaveBeenCalled();
    click(button(view.container, "Turn on and pair"));
    await act(async () => {});
    expect(phone.startPhoneAccess).toHaveBeenCalledWith(null, null, false);
    expect(phone.openPhonePairing).toHaveBeenCalledOnce();
    expect(onPairing).toHaveBeenCalledOnce();
    expect(phone.invitePhone).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it("can start access and pair an additional phone in a single action", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue({ ...stopped, paired: [device] });
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    expect(phone.openPhonePairing).not.toHaveBeenCalled();
    vi.mocked(phone.phoneStatus).mockResolvedValue({
      ...stopped, state: "Running", paired: [device], advertising: true, pairing_open: true,
      address: "10.20.30.40", port: 37841, host_pin: pin,
    });
    click(button(view.container, "Start remote control"));
    await act(async () => {});
    expect(phone.startPhoneAccess).toHaveBeenCalledOnce();
    expect(phone.openPhonePairing).toHaveBeenCalledOnce();
    expect(view.container.querySelector('[aria-label="Scan to pair"]')).not.toBeNull();
    expect(phone.approvePhone).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it.each(["Codes match", "Decline"])(
  "%s resolves only the request whose code the PC displayed",
  async (action) => {
    const attempt_id = "554aa8ac-ff48-4974-ba80-3022ee5172aa";
    vi.mocked(phone.phoneStatus).mockResolvedValue({
      ...stopped,
      state: "Running",
      pairing_open: true,
      pending: [{ name: device.name, pin, comparison_code: "183 550", attempt_id }],
    });
    const done = vi.fn();
    const view = mount(h(PhonePairingApproval, { onFinished: done }));
    try {
      await act(async () => {});
      expect(document.querySelector("dialog")?.textContent).toContain("183 550");
      expect(phone.approvePhone).not.toHaveBeenCalled();
      click(button(document.body, action));
      await act(async () => {});
      expect(action === "Codes match" ? phone.approvePhone : phone.declinePhone).toHaveBeenCalledWith(
        pin,
        attempt_id,
      );
      expect(done).toHaveBeenCalledOnce();
    } finally {
      view.unmount();
    }
  },
);

it("removes a previously paired phone while access is stopped", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue({ ...stopped, paired: [device] });
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    click(button(view.container, "Remove access"));
    await act(async () => {});
    expect(phone.revokePhone).toHaveBeenCalledWith(pin);
    expect(phone.startPhoneAccess).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it("can turn off future startup while the remembered network is absent", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue({ ...stopped, paired: [device], remembered_network: true });
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    expect(view.container.textContent).toContain("Waiting for your private network");
    click(button(view.container, "Stop remote control"));
    await act(async () => {});
    expect(phone.stopPhoneAccess).toHaveBeenCalledOnce();
    expect(phone.startPhoneAccess).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it("opens and cancels manual pairing without starting phone access", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue(stopped);
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    const open = button(view.container, "Use a pairing link");
    expect(view.container.querySelector("form")).toBeNull();
    click(open);
    expect(view.container.textContent).not.toContain("Turn on and pair");
    expect(button(view.container, "Create pairing link").disabled).toBe(true);
    click(button(view.container, "Cancel"));
    expect(view.container.querySelector("form")).toBeNull();
    expect(phone.startPhoneAccess).not.toHaveBeenCalled();
    expect(phone.invitePhone).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it("focuses the create action when the running connection already has a phone address", async () => {
  vi.mocked(phone.phoneStatus).mockResolvedValue({
    ...stopped,
    state: "Running",
    address: "192.168.1.20",
    phone_address: device.phone_address,
    port: 37841,
    host_pin: pin,
  });
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    click(button(view.container, "Use a pairing link"));
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    expect(document.activeElement).toBe(button(view.container, "Create pairing link"));
    expect(phone.invitePhone).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});

it.each([true, false])("offers the QR for an open pairing window with advertising %s", async (advertising) => {
  vi.mocked(phone.phoneStatus).mockResolvedValue({
    ...stopped,
    state: "Running",
    pairing_open: true,
    advertising,
    host_pin: pin,
    address: "10.20.30.40",
    port: 37841,
  });
  const view = mount(h(PhonePage, {}));
  try {
    await act(async () => {});
    expect(view.container.querySelector('[aria-label="Scan to pair"]')).not.toBeNull();
    if (advertising) {
      click(button(view.container, "Hide QR code"));
      expect(view.container.querySelector('[aria-label="Scan to pair"]')).toBeNull();
      expect(view.container.textContent).toContain("Nearby devices");
      click(button(view.container, "Show QR code"));
    }
    expect(view.container.querySelector('[aria-label="Scan to pair"]')).not.toBeNull();
    expect(view.container.textContent?.includes("Nearby search is unavailable.")).toBe(!advertising);
    expect(view.container.textContent).toContain("10.20.30.40");
    expect(view.container.querySelector("input")).toBeNull();
    vi.mocked(phone.phoneStatus).mockResolvedValue(stopped);
    click(button(view.container, "Stop remote control"));
    await act(async () => {});
    expect(view.container.querySelector('[aria-label="Scan to pair"]')).toBeNull();
    expect(phone.stopPhoneAccess).toHaveBeenCalledOnce();
  } finally {
    view.unmount();
  }
});
