import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";

export const name = "remote-control";
export const description = "Remote control keyboard flow, QR code and approval dialog in wide and narrow windows; the real phone listener stays off";

const PAGE = '.settings-page-scroll[aria-label="Remote control"]';
const PHONE = `${PAGE} .phone-link-form input`;
const PC = `${PAGE} input[aria-label="Computer’s Wi-Fi address"]`;
const LINK_BUTTON = `[...document.querySelectorAll(${JSON.stringify(PAGE + " button")})]
  .find(button => button.textContent.trim() === "Use a pairing link")`;

async function expectOff(window) {
  const status = await invoke(window, "phone_status");
  if (status.state !== "Stopped" || status.pairing_open) {
    throw new StepFailure("Reading or editing the Remote control settings started access or opened pairing.");
  }
}

async function expectCreateEnabled(window, enabled) {
  const ready = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(PAGE + " button")})]
    .find(button => button.textContent.trim() === "Create pairing link" && button.checkVisibility())?.disabled === ${!enabled}`);
  if (!ready) throw new StepFailure(`Create pairing link should be ${enabled ? "enabled" : "disabled"}.`);
}

async function checkLayout(window) {
  const layout = await window.evaluate(`(() => {
    const page = document.querySelector(${JSON.stringify(PAGE)});
    const body = page.querySelector(".settings-pane-body").getBoundingClientRect();
    const title = document.querySelector(".settings-header h2").getBoundingClientRect();
    const endpoint = page.querySelector(".phone-endpoint");
    const address = endpoint.getBoundingClientRect();
    const label = endpoint.closest(".settings-row").querySelector(".settings-row-label").getBoundingClientRect();
    const controls = [...page.querySelectorAll("summary, input, button")].filter(el => el.checkVisibility());
    const outside = controls.filter(el => {
      const rect = el.getBoundingClientRect();
      return rect.left < body.left - 1 || rect.right > body.right + 1;
    });
    const collisions = controls.flatMap((first, index) => controls.slice(index + 1).filter(second => {
      if (first.contains(second) || second.contains(first)) return false;
      const a = first.getBoundingClientRect(), b = second.getBoundingClientRect();
      return Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1
        && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1;
    }).map(second => [first, second].map(el => el.getAttribute("aria-label") || el.textContent.trim())));
    return {
      titleLeft: title.left,
      bodyLeft: body.left,
      overflow: page.scrollWidth > page.clientWidth + 1,
      detachedAddress: address.top >= label.bottom && Math.abs(address.left - label.left) > 1,
      outside: outside.map(el => el.getAttribute("aria-label") || el.textContent.trim()),
      collisions,
    };
  })()`);
  if (Math.abs(layout.titleLeft - layout.bodyLeft) > 1 || layout.overflow || layout.detachedAddress
      || layout.outside.length || layout.collisions.length) {
    throw new StepFailure(`Remote control layout: ${JSON.stringify(layout)}.`);
  }
}

/** Only the disposable page's phone_status read is substituted. No start, pair or decision is sent. */
async function checkPairingScreens(window, appearance) {
  const running = {
    state: "Running", address: "192.168.43.20", phone_address: null, port: 37841,
    host_pin: "0123456789abcdef".repeat(4), pairing_open: true, advertising: true, pending: [], paired: [],
  };
  const pending = {
    pin: "fedcba9876543210".repeat(4), name: "Example Android phone", comparison_code: "183 550",
    attempt_id: "554aa8ac-ff48-4974-ba80-3022ee5172aa",
  };
  await window.evaluate(`(() => {
    const realFetch = window.fetch;
    window.__phoneScreenFixture = { status: ${JSON.stringify(running)}, restore() { window.fetch = realFetch; } };
    window.fetch = function (input, init) {
      const url = String(input instanceof Request ? input.url : input);
      if (url === "http://ipc.localhost/phone_status") {
        return Promise.resolve(new Response(JSON.stringify(window.__phoneScreenFixture.status), {
          headers: { "Content-Type": "application/json", "Tauri-Response": "ok" },
        }));
      }
      return realFetch.call(this, input, init);
    };
  })()`);
  try {
    await window.clickByName("Show QR code", { role: "button" });
    await window.waitForName("Scan to pair", { role: "img" });
    await checkLayout(window);
    const qrLayout = await window.evaluate(`(() => {
      const symbol = document.querySelector(${JSON.stringify(PAGE + ' svg[aria-label="Scan to pair"]')});
      const section = symbol.closest("section");
      const box = section.getBoundingClientRect();
      const symbolBox = symbol.getBoundingClientRect();
      const items = [symbol, section.querySelector("h3"), section.querySelector(".phone-access-actions")];
      return {
        centerErrors: items.map(item => {
          const r = item.getBoundingClientRect();
          return Math.abs((r.left + r.right) / 2 - (box.left + box.right) / 2);
        }),
        clipped: symbolBox.top < box.top || symbolBox.bottom > box.bottom || symbolBox.left < box.left ||
          symbolBox.right > box.right || symbolBox.width !== symbolBox.height,
        size: symbolBox.width,
      };
    })()`);
    if (qrLayout.centerErrors.some(dx => dx > 1) || qrLayout.clipped || qrLayout.size < 190 || qrLayout.size > 230) {
      throw new StepFailure(`Pairing QR layout: ${JSON.stringify(qrLayout)}.`);
    }
    await window.screenshot(`${appearance}-qr`);

    await window.evaluate(`window.__phoneScreenFixture.status.pending = [${JSON.stringify(pending)}]`);
    await window.waitForName("Pair this phone?", { role: "dialog" });
    await window.waitUntil("the settings pane to hide the invitation QR", () =>
      window.evaluate(`!document.querySelector(${JSON.stringify(PAGE + ' svg[aria-label="Scan to pair"]')})`));
    const dialogLayout = await window.evaluate(`(() => {
      const dialog = document.querySelector("dialog[open]");
      const box = dialog.getBoundingClientRect();
      const digits = dialog.querySelector(".phone-approval-code");
      const range = document.createRange();
      range.selectNodeContents(digits);
      const ink = range.getBoundingClientRect();
      const outside = [...dialog.querySelectorAll("h2, p, button")].some(el => {
        const r = el.getBoundingClientRect();
        return r.left < box.left || r.right > box.right || r.top < box.top || r.bottom > box.bottom;
      });
      return {
        wrongDevice: !dialog.textContent.includes("Example Android phone") || digits.textContent.trim() !== "183 550",
        offCenter: Math.abs((ink.left + ink.right) / 2 - (box.left + box.right) / 2) > 2 ||
          Math.abs((box.left + box.right) / 2 - innerWidth / 2) > 1 ||
          Math.abs((box.top + box.bottom) / 2 - innerHeight / 2) > 1,
        clipped: outside || box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight,
      };
    })()`);
    if (Object.values(dialogLayout).some(Boolean)) {
      throw new StepFailure(`Phone approval layout: ${JSON.stringify(dialogLayout)}.`);
    }
    await window.screenshot(`${appearance}-approval`);
  } finally {
    await window.evaluate("window.__phoneScreenFixture.restore(); delete window.__phoneScreenFixture");
  }
  await window.waitUntil("the synthetic phone approval to close", () =>
    window.evaluate('!document.querySelector("dialog[open]")'));
  await expectOff(window);
}

export async function run({ window }) {
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  try {
    for (const [appearance, width, height] of [["Light", 1400, 900], ["Dark", 740, 680]]) {
      await window.emulateViewport(width, height);
      await window.chooseAppearance(appearance);
      await window.clickByName("Remote control", { role: "option" });
      await window.waitForName("Turn on and pair", { role: "button" });
      await window.waitForSelector(PC);
      await window.waitForName("Use a pairing link", { role: "button" });
      if (await window.evaluate(`Boolean(document.querySelector(${JSON.stringify(PHONE)})?.checkVisibility()
          || document.querySelector(${JSON.stringify(PAGE + " details")}))`)) {
        throw new StepFailure("The inactive page includes an open phone field or a disclosure menu.");
      }
      await checkLayout(window);
      await expectOff(window);
      await window.screenshot(`${appearance.toLowerCase()}-off`);

      await window.click(PC);
      await window.press("a", { ctrl: true });
      await window.type("192.168.43.20");
      await window.evaluate(`(${LINK_BUTTON}).focus()`);
      await window.press("Enter");
      await window.waitForName("Phone’s Wi-Fi address", { role: "textbox" });
      await window.waitUntil("the phone address to receive keyboard focus", () =>
        window.evaluate(`document.activeElement.matches(${JSON.stringify(PHONE)})`));
      if (appearance === "Dark" &&
          !(await window.evaluate(`document.activeElement.value === "192.168.43.1"`))) {
        throw new StepFailure("The phone address draft was lost on returning to Remote control.");
      }
      await window.press("a", { ctrl: true });
      await window.press("Backspace");
      await expectCreateEnabled(window, false);
      await window.type("192.168.43.1");
      await expectCreateEnabled(window, true);
      await checkLayout(window);
      await expectOff(window);
      await window.screenshot(`${appearance.toLowerCase()}-hotspot-form`);
      await window.clickByName("Cancel", { role: "button" });
      await window.waitUntil("the pairing-link form to close", () =>
        window.evaluate(`!document.querySelector(${JSON.stringify(PHONE)})?.checkVisibility()`));
      await window.waitUntil("Cancel to restore keyboard focus", () =>
        window.evaluate(`document.activeElement === (${LINK_BUTTON})`));
      await expectOff(window);
      await checkPairingScreens(window, appearance.toLowerCase());
    }
  } finally {
    await window.emulateViewport(null);
  }
}
