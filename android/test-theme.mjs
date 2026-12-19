// Exercise the installed APK on a selected disposable emulator. No PC pairing is needed.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const serial = process.argv[2];
if (!/^emulator-\d+$/.test(serial ?? "")) throw new Error("Supply a disposable emulator serial.");
const sdk = process.env.ANDROID_HOME ?? join(process.env.LOCALAPPDATA, "Android", "Sdk");
const adb = join(sdk, "platform-tools", "adb.exe");
const app = "app.peerspec.phone";
const device = (...args) => execFileSync(adb, ["-s", serial, ...args], { timeout: 20_000, maxBuffer: 32 * 1024 * 1024 });
const shell = (...args) => device("shell", ...args).toString().trim();
const themeAction = node => node["content-desc"] === "Theme";
const choices = ["System default", "Light", "Dark"];

async function findNode(description, predicate) {
  const deadline = Date.now() + 30_000;
  do {
    const xml = device("exec-out", "uiautomator", "dump", "/dev/tty").toString();
    for (const [tag] of xml.matchAll(/<node\s+[^>]+>/g)) {
      const node = Object.fromEntries(Array.from(tag.matchAll(/([\w-]+)="([^"]*)"/g), m => [m[1], m[2]]));
      if (node.package === app && predicate(node)) return node;
    }
    await delay(250);
  } while (Date.now() < deadline);
  throw new Error(`Could not find ${description} on ${serial}.`);
}

function tap(node) {
  const [left, top, right, bottom] = node.bounds.match(/\d+/g).map(Number);
  shell("input", "tap", String(Math.floor((left + right) / 2)), String(Math.floor((top + bottom) / 2)));
}

async function openPicker() {
  tap(await findNode("the Theme toolbar button", themeAction));
  return (await findNode("the selected theme", n => choices.includes(n.text) && n.checked === "true")).text;
}

async function selectTheme(label) {
  await openPicker();
  tap(await findNode(label, n => n.text === label));
  await findNode("the home screen after choosing a theme", themeAction);
}

function restart() {
  shell("am", "force-stop", app);
  shell("am", "start", "-W", "-n", `${app}/.MainActivity`);
}

function setSystemNight(mode) { shell("cmd", "uimode", "night", mode); }

async function expectSurface(dark) {
  await findNode("the home screen", themeAction);
  const deadline = Date.now() + 10_000;
  let rgb;
  do {
    // Pixel 6 emulator screencap emits header + tightly packed RGBA. The left gutter
    // halfway down the Activity is its background even if catalog or discovery rows change.
    const frame = device("exec-out", "screencap");
    const width = frame.readUInt32LE(0), height = frame.readUInt32LE(4);
    const header = frame.length - width * height * 4;
    assert.ok(header >= 12 && header <= 20 && frame.readUInt32LE(8) === 1, "Expected an RGBA8888 screenshot");
    const pixel = header + (Math.floor(height / 2) * width + 3) * 4;
    rgb = [...frame.subarray(pixel, pixel + 3)];
    if (dark ? Math.max(...rgb) < 75 : Math.min(...rgb) > 200) return;
    await delay(200);
  } while (Date.now() < deadline);
  throw new Error(`Expected a ${dark ? "dark" : "light"} background, saw RGB ${rgb.join(", ")}.`);
}

const originalMode = shell("cmd", "uimode", "night").match(/Night mode:\s*(yes|no|auto)\b/)?.[1];
assert.ok(originalMode, "Could not determine a restorable system night mode");
restart();
const originalTheme = await openPicker();
shell("input", "keyevent", "KEYCODE_BACK");
try {
  setSystemNight("no");
  await selectTheme("Dark");
  await expectSurface(true);
  restart();
  assert.equal(await openPicker(), "Dark", "Forced theme should survive process death");
  shell("input", "keyevent", "KEYCODE_BACK");
  await expectSurface(true);

  setSystemNight("yes");
  await selectTheme("Light");
  await expectSurface(false);
  setSystemNight("no");
  await expectSurface(false);
  setSystemNight("yes");
  await expectSurface(false);

  await selectTheme("System default");
  await expectSurface(true);
  setSystemNight("no");
  await expectSurface(false);
  console.log("Forced light and dark, process restart, and following system changes passed.");
} finally {
  setSystemNight(originalMode);
  restart();
  await selectTheme(originalTheme);
}
