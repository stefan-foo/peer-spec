// Exercise the platform's Back dispatch in both navigation modes on an unpaired emulator.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const serial = process.argv[2];
if (!/^emulator-\d+$/.test(serial ?? "")) throw new Error("Supply the serial of an unpaired disposable emulator.");
const sdk = process.env.ANDROID_HOME ?? join(process.env.LOCALAPPDATA, "Android", "Sdk");
const adb = join(sdk, "platform-tools", "adb.exe");
const app = "app.peerspec.phone";
const device = (...args) => execFileSync(adb, ["-s", serial, ...args], { encoding: "utf8", timeout: 20_000 });
const shell = (...args) => device("shell", ...args).trim();
const navbar = "com.android.internal.systemui.navbar.";
const overlay = (...args) => shell("cmd", "overlay", ...args);
const navigationMode = () => shell("settings", "get", "secure", "navigation_mode");
const imeSetting = "show_ime_with_hard_keyboard";

async function until(description, read) {
  const deadline = Date.now() + 15_000;
  do {
    const value = read();
    if (value) return value;
    await delay(200);
  } while (Date.now() < deadline);
  throw new Error("Did not observe " + description + ".");
}

function nodes() {
  const xml = device("exec-out", "uiautomator", "dump", "/dev/tty");
  return Array.from(xml.matchAll(/<node\s+[^>]+>/g), ([tag]) =>
    Object.fromEntries(Array.from(tag.matchAll(/([\w-]+)="([^"]*)"/g), m => [m[1], m[2]])));
}
const find = (description, predicate) => until(description, () => nodes().find(n => n.package === app && predicate(n)));
const named = label => find(label, n => n.text === label || n["content-desc"] === label);
const bounds = node => node.bounds.match(/-?\d+/g).map(Number);
function tap(node) {
  const [left, top, right, bottom] = bounds(node);
  shell("input", "tap", String((left + right) >> 1), String((top + bottom) >> 1));
}
const imeVisible = () => /\bmInputShown=true\b/.test(shell("dumpsys", "input_method"));
const backKey = () => shell("input", "keyevent", "KEYCODE_BACK");

async function checkNavigation(gesture) {
  const mode = gesture ? "gestural" : "threebutton";
  overlay("enable-exclusive", "--category", "--user", "current", navbar + mode);
  await until(mode + " navigation", () => navigationMode() === (gesture ? "2" : "0"));
  if (gesture) {
    await until("Android's edge-swipe input monitor (use an AVD with hw.mainKeys=no)",
      () => shell("dumpsys", "input").includes("edge-swipe"));
  }
  shell("am", "force-stop", app);
  shell("input", "keyevent", "KEYCODE_HOME");
  shell("am", "start", "-W", "-n", app + "/.MainActivity");
  tap(await named("Add connection"));
  const link = await named("Use a pairing link");
  const [left, top, right, bottom] = bounds(await find("the activity window", n => n.class === "android.widget.FrameLayout"));
  const y = Math.round(top + (bottom - top) * 0.4);
  function back(fromRight = false) {
    if (!gesture) return backKey();
    // Start at a physical display edge, outside the centered dialog and above the keyboard.
    const start = fromRight ? right - 1 : left;
    shell("input", "touchscreen", "-d", "0", "swipe", String(start), String(y),
      String((left + right) >> 1), String(y), "150");
  }

  tap(link);
  await named("Pair with a link");
  tap(await find("connection details", n => n["content-desc"]?.endsWith("Connection details")));
  await named("Connections");
  back();
  await named("Pair with a link");
  tap(await find("the pairing link field", n => n.class === "android.widget.EditText"));
  await until("the soft keyboard", imeVisible);
  back(true);
  await until("the keyboard to close", () => !imeVisible());
  await named("Pair with a link");
  back();
  await named("Use a pairing link");
  back(true);
  await named("Connections");
  back();
  await until("leaving the root activity", () => nodes().some(n => n.package?.includes("launcher")));
  console.log(mode + " Back dismissed the dialog and keyboard, returned through Add connection and Connections, then left the app.");
}

const initialOverlays = overlay("list", "--user", "current", "android");
const active = [...initialOverlays.matchAll(/^\[x\]\s+(com\.android\.internal\.systemui\.navbar\.(?:threebutton|twobutton|gestural\w*))\s*$/gm)].map(m => m[1]);
assert.ok(active.length <= 1, "Cannot restore multiple enabled navigation overlays");
assert.ok(initialOverlays.includes(navbar + "threebutton") && initialOverlays.includes(navbar + "gestural"),
  "This check needs an AOSP emulator with both navigation overlays");
const initialMode = navigationMode();
const initialIme = shell("settings", "get", "secure", imeSetting);
try {
  shell("settings", "put", "secure", imeSetting, "1");
  await checkNavigation(false);
  await checkNavigation(true);
} finally {
  if (active.length) overlay("enable-exclusive", "--category", "--user", "current", active[0]);
  else {
    overlay("disable", "--user", "current", navbar + "threebutton");
    overlay("disable", "--user", "current", navbar + "gestural");
  }
  if (initialIme === "null") shell("settings", "delete", "secure", imeSetting);
  else shell("settings", "put", "secure", imeSetting, initialIme);
  await until("the original navigation mode", () => navigationMode() === initialMode);
}
