// Drive the installed debug APK and the Windows desktop app together on a disposable emulator.
import { execFileSync } from "node:child_process";
import { createSocket } from "node:dgram";
import { createHash, randomInt, randomUUID } from "node:crypto";
import { networkInterfaces } from "node:os";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { launchApp, REPOSITORY } from "../scripts/e2e/app.mjs";
import { addFixtureProject, openFixtureDocument } from "../scripts/e2e/scenarios/fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow } from "../scripts/e2e/scenarios/conversation-steps.mjs";
import { installFakeProvider, invoke } from "../scripts/e2e/scenarios/fake-provider.mjs";
import { sendWithAttachments } from "../scripts/e2e/scenarios/transcript-attachment-steps.mjs";

const serial = process.argv[2];
const nearby = process.argv.includes("--nearby");
const connectionControls = process.argv.includes("--connection-controls");
if (!/^emulator-\d+$/.test(serial ?? "")) throw new Error("Supply the serial of a disposable Android emulator.");
if (connectionControls && !nearby) {
  throw new Error("The focused connection-controls check requires --nearby for production pairing.");
}
const sdk = process.env.ANDROID_HOME ?? join(process.env.LOCALAPPDATA, "Android", "Sdk");
const adb = join(sdk, "platform-tools", "adb.exe");
const output = join(REPOSITORY, ".build", "e2e", "android-phone");
// Bind the test PC to a host-only virtual interface. The emulator's virtual router opens the
// connection from Windows, so the observed peer is the same host-only address.
const adapter = process.env.PEER_SPEC_E2E_PRIVATE_ADAPTER ?? "VirtualBox Host-Only Network";
const hostOnlyAddress = networkInterfaces()[adapter]?.find(address => address.family === "IPv4")?.address;
if (!hostOnlyAddress) throw new Error("Set PEER_SPEC_E2E_PRIVATE_ADAPTER to an installed host-only IPv4 adapter.");
const device = (...args) => execFileSync(adb, ["-s", serial, ...args], { timeout: 20000, maxBuffer: 4 * 1024 * 1024 });
const originalFontScale = device("shell", "settings", "get", "system", "font_scale").toString().trim();
const keyboardSetting = "show_ime_with_hard_keyboard";
const originalKeyboard = device("shell", "settings", "get", "secure", keyboardSetting).toString().trim();
const mobileData = device("shell", "settings", "get", "global", "mobile_data").toString().trim();
if (!["0", "1"].includes(mobileData)) throw new Error("Cannot restore the emulator's mobile data setting.");
const originalNightMode = device("shell", "cmd", "uimode", "night").toString().match(/Night mode:\s*(yes|no|auto)\b/)?.[1];
if (!originalNightMode) throw new Error("The disposable emulator needs a standard night mode for the appearance checks.");
const rotation = device("shell", "wm", "user-rotation").toString().trim();
if (nearby && !/^(free|lock [0-3])$/.test(rotation)) throw new Error("Cannot restore the emulator's rotation mode.");
const app = await launchApp("android-phone", output);
let pcPin;
const documentHeading = "Reading lists";
const original = `# Reading lists

Readers can collect books in a list and share it with someone they trust.

## Saving a book

A reader can save a book from its detail page. Saving it twice keeps a single entry in the list.

## Reading order

New books appear at the end of a list. The owner can move a book earlier or later without changing anyone's reading progress. A reader who returns to the list can pick up at the last book they opened.

## Removing a book

When the owner removes a book, the remaining books keep their order. Removing the final book leaves the list available for new entries. The list keeps its title and its invited readers.

## Sharing permissions

Only the owner can invite someone to a list. An invitation gives the reader access to the books already saved and any books added later.

## Acceptance criteria

1. Opening an invitation shows the list title and its owner.
2. Removing a reader ends their access to the list.

![Project icon](project-icon.png)
`;
const requestText = "Make shared lists read only";
const longModelName = "Extended context reasoning model for specification review";
const refinement = "Invited readers can view books. Only the owner can add or remove them.";
const editReply = "I updated Sharing permissions to make the owner the only person who can change the list.";
const followUp = "Can a reader remove a book?";
const answer = "Only the owner can remove a book. Invited readers can open the list and read its contents.";

function screenNodes() {
  const xml = device("exec-out", "uiautomator", "dump", "/dev/tty").toString("utf8");
  return Array.from(xml.matchAll(/<node\s+[^>]+>/g), ([node]) =>
    Object.fromEntries(Array.from(node.matchAll(/([\w-]+)="([^"]*)"/g), m => [m[1], m[2]])));
}

async function findNode(description, predicate) {
  const deadline = Date.now() + 40000;
  while (Date.now() < deadline) {
    const match = screenNodes().find(predicate);
    if (match) return match;
    await delay(300);
  }
  throw new Error(`The Android screen did not show ${description}.`);
}

function boundsOf(node) {
  const [left, top, right, bottom] = node.bounds.match(/-?\d+/g).map(Number);
  return { left, top, right, bottom, width: right - left, height: bottom - top };
}

async function tap(description, predicate) {
  const { left, top, right, bottom } = boundsOf(await findNode(description, predicate));
  device("shell", "input", "tap", String(Math.floor((left + right) / 2)), String(Math.floor((top + bottom) / 2)));
}

// The emulator drops keystrokes when adb injects a whole invitation in one burst.
// Send short chunks and keep the invitation off the clipboard and out of diagnostics.
function typeFixtureText(value) {
  try {
    for (let i = 0; i < value.length; i += 8) {
      const chunk = value.slice(i, i + 8).replaceAll(" ", "%s").replaceAll("'", "'\\''");
      device("shell", `input text '${chunk}'`);
    }
  } catch {
    throw new Error("The emulator could not enter the fixture text.");
  }
}
const button = (label) => (node) => [node.text, node["content-desc"]].some(value => value?.toLowerCase() === label.toLowerCase());
const modelPickerButton = node => node["content-desc"] === "Change model"
  || node["content-desc"]?.startsWith("Change model:");
const workbenchTab = label => node => node.package === "app.peerspec.phone"
  && node.class === "android.widget.ImageButton" && node["content-desc"] === label && !node.text;
const tapTab = label => tap(label + " tab", workbenchTab(label));

// Use the real system picker on the disposable emulator. Delete the source before sending
// so the test also checks that the draft has a private copy of the selected document.
async function attachChatDocument() {
  const name = "Note-" + randomUUID().slice(0, 8) + ".txt";
  const content = Buffer.from("Keep the shared list read-only.\n");
  const local = join(output, "phone-note.txt");
  const source = "/sdcard/Download/" + name;
  writeFileSync(local, content);
  device("push", local, source);
  try {
    device("shell", "am", "broadcast", "-a", "android.intent.action.MEDIA_SCANNER_SCAN_FILE", "-d", "file://" + source);
    await tap("add an attachment", button("Add attachment"));
    await tap("upload a file", button("Upload file"));
    await tap("the generated file in the system picker", button(name));
    await findNode("the private file draft", node => node["content-desc"]?.startsWith("File 1 of 1, " + name));
  } finally {
    device("shell", "rm", source);
  }
  return { name, digest: createHash("sha256").update(content).digest("hex") };
}

async function tapDocumentAction(label) {
  const control = await findNode(label + " or document menu", n => button(label)(n) || button("Document actions")(n));
  if (button("Document actions")(control)) await tap("Document actions", button("Document actions"));
  await tap(label, button(label));
}

function checkTabsHidden(screen) {
  if (screenNodes().some(node => workbenchTab("Specifications")(node) || workbenchTab("Discussions")(node))) {
    throw new Error("Workbench navigation is visible " + screen + ".");
  }
}

function scrollToDiscussionRow(label, viewport) {
  const row = n => n["content-desc"] === label && n.clickable === "true";
  const x = String(Math.round((viewport.left + viewport.right) / 2));
  const from = String(Math.round(viewport.top + viewport.height * 0.85));
  const to = String(Math.round(viewport.top + viewport.height * 0.18));
  for (let attempt = 0; attempt < 14; attempt++) {
    const visible = screenNodes().find(row);
    if (visible && boundsOf(visible).height > 0) return visible;
    device("shell", "input", "swipe", x, from, x, to, "230");
  }
  throw new Error("Could not scroll the discussion list to " + label + ".");
}

async function checkPagedDiscussionReturn(specificationId) {
  // The phone receives at most 50 conversations per page. These are local Chat notes.
  const title = index => "Reading list review " + index;
  for (let index = 1; index <= 52; index++) {
    await sendWithAttachments(app.window, specificationId, title(index), []);
  }
  await tapTab("Discussions");
  await findNode("the first seeded discussion", button("Conversation: " + title(1)));
  const viewport = boundsOf(await findNode("the discussion list viewport", n =>
    n.package === "app.peerspec.phone" && n.class === "android.widget.ScrollView"));
  scrollToDiscussionRow("More conversations", viewport);
  await tap("the next page of discussions", button("More conversations"));
  const lastRow = "Conversation: " + title(52);
  const position = boundsOf(scrollToDiscussionRow(lastRow, viewport));
  const samePlace = n => n["content-desc"] === lastRow && Math.abs(boundsOf(n).top - position.top) <= 1;
  await tapTab("Specifications");
  await findNode("the specification that opened the list", button("Back to specifications"));
  await tapTab("Discussions");
  await findNode("the same row and scroll position after switching tabs", samePlace);
  await tap("the last seeded discussion", samePlace);
  await findNode("the thread on the second page", button("Back to conversations"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the same row and scroll position after leaving the thread", samePlace);
  await tapTab("Specifications");
}

function checkComposerFooter() {
  const nodes = screenNodes().filter(n => n.package === "app.peerspec.phone");
  const control = predicate => {
    const node = nodes.find(predicate);
    if (!node) throw new Error("A composer control is missing from the visible screen.");
    return boundsOf(node);
  };
  const field = control(n => n.class === "android.widget.EditText");
  const mode = control(n => n["content-desc"]?.startsWith("Send to "));
  const model = control(modelPickerButton);
  const microphone = control(button("Dictate"));
  const attach = control(button("Add attachment"));
  const send = control(button("Send request"));
  const centerY = (send.top + send.bottom) / 2;
  const wrapped = model.bottom <= mode.top;
  const modelInRow = model.right <= mode.left && model.top < centerY && model.bottom > centerY;
  const fitsOneRow = attach.width + microphone.width + model.width + mode.width + send.width <= field.width - 2;
  if (field.bottom > Math.min(mode.top, model.top, send.top, microphone.top)
      || Math.abs(mode.right - send.left) > 1 || send.right > field.right || model.width < send.width
      || attach.right > microphone.left || attach.width < send.width || attach.height < send.height
      || microphone.right > model.left || mode.top >= centerY || mode.bottom <= centerY
      || (!modelInRow && !wrapped) || (fitsOneRow && wrapped)) {
    throw new Error("The composer controls must fit on one row when there is space.");
  }
}

async function openWhileOffline(description, row, content) {
  // Let the parent list finish its online read before exercising the child's first offline read.
  await findNode(description + " before disconnecting", row);
  device("shell", "svc", "wifi", "disable");
  try {
    await tap(description, row);
    await findNode("the failed first read", button("Computer needs attention. Connection details"));
    if (screenNodes().some(content)) throw new Error("The first read completed before Wi-Fi went offline.");
  } finally {
    device("shell", "svc", "wifi", "enable");
  }
  try {
    await findNode(description + " after Wi-Fi returns", content);
  } catch (error) {
    writeFileSync(join(output, "first-read-reconnect-failed.png"), device("exec-out", "screencap", "-p"));
    throw error;
  }
}

function pairingGeometry(code) {
  const nodes = screenNodes().filter(node => node.package === "app.peerspec.phone");
  const rect = predicate => {
    const node = nodes.find(predicate);
    return node ? boundsOf(node) : null;
  };
  return {
    viewport: rect(node => node.class === "android.widget.ScrollView"),
    heading: rect(button("Compare the code")),
    digits: rect(node => node.text === code),
    cancel: rect(node => node["content-desc"] === "Cancel pairing" && node.clickable === "true"),
  };
}

function pairingLayoutIssue({ viewport, heading, digits, cancel }, landscape, expectedDigitHeight) {
  if (!viewport || !heading || !digits || !cancel) return "missing pairing controls";
  if ((viewport.width > viewport.height) !== landscape || !expectedDigitHeight(digits.height)) {
    return "orientation or text size did not settle";
  }
  if (cancel.width <= 0 || cancel.height <= 0 || cancel.left < viewport.left ||
      cancel.right > viewport.right || cancel.top < viewport.top || cancel.bottom > viewport.bottom) {
    return "cancel outside the viewport";
  }
  const centerX = (viewport.left + viewport.right) / 2;
  if (Math.abs((cancel.left + cancel.right) / 2 - centerX) > viewport.width * 0.015) return "cancel off-center";
  if (!landscape) {
    const groupY = (heading.top + cancel.bottom) / 2;
    if (Math.abs(groupY - (viewport.top + viewport.bottom) / 2) > viewport.height * 0.04 ||
        digits.top < heading.bottom || digits.bottom > cancel.top) {
      return "code and actions do not form a centered group";
    }
  }
  return null;
}

async function capturePairingLayout(name, code, landscape, expectedDigitHeight = () => true) {
  const deadline = Date.now() + 25000;
  let previous;
  let issue;
  do {
    const geometry = pairingGeometry(code);
    const bounds = JSON.stringify(geometry);
    issue = pairingLayoutIssue(geometry, landscape, expectedDigitHeight);
    if (!issue && bounds === previous) {
      writeFileSync(join(output, name + ".png"), device("exec-out", "screencap", "-p"));
      return geometry.digits.height;
    }
    previous = bounds;
    await delay(300);
  } while (Date.now() < deadline);
  writeFileSync(join(output, name + "-failed.png"), device("exec-out", "screencap", "-p"));
  throw new Error(`${name}: ${issue ?? "layout kept changing"}. Bounds: ${previous}`);
}

async function compareOnBothDevices(pin) {
  device("shell", "am", "instrument", "-e", "host", hostOnlyAddress, "-e", "pin", pin,
    "app.peerspec.phone.fixture/.NearbyRunner");
  return compareDisplayedCodes();
}

async function compareDisplayedCodes() {
  const displayed = await findNode("the six-digit code derived by Android", n => /^\d{3} \d{3}$/.test(n.text));
  await app.window.waitForSelector("dialog .phone-approval-code", { timeout: 30_000 });
  const onPc = await app.window.evaluate("document.querySelector('dialog .phone-approval-code').textContent.trim()");
  if (displayed.text !== onPc) throw new Error("The two independently derived pairing codes differ.");
  return onPc;
}

async function checkNearbyPairingScreens(pin) {
  verifySelfAdvertisementRejected();
  await compareOnBothDevices(pin);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("Nearby devices after cancelling", button("Nearby devices"));
  await findNode("device search after cancelling", button("Find devices"));
  await expectWithdrawn();
  await app.window.clickByName("Pair a phone", { role: "button" });
  await app.window.clickByName("Back", { role: "button" });
  const code = await compareOnBothDevices(pin);
  const digitHeight = await capturePairingLayout("compare-code", code, false);
  device("shell", "settings", "put", "system", "font_scale", "2.0");
  await capturePairingLayout("compare-code-large", code, false, height => height > digitHeight);
  device("shell", "settings", "put", "system", "font_scale", "1.0");
  await findNode("ordinary text size before rotating", node =>
    node.text === code && Math.abs(boundsOf(node).height - digitHeight) <= 1);
  device("shell", "wm", "user-rotation", "lock", "1");
  await waitForOrientation(true);
  await capturePairingLayout("compare-code-landscape", code, true, height => Math.abs(height - digitHeight) <= 1);
  device("shell", "wm", "user-rotation", "lock", "0");
  await waitForOrientation(false);
  await findNode("the same code after returning to portrait", n => n.text === code);
}

function verifySelfAdvertisementRejected() {
  const report = execFileSync(adb, ["-s", serial, "shell", "am", "instrument", "-w", "-e", "mode",
    "self-advertisement", "app.peerspec.phone.fixture/.NearbyRunner"],
  { encoding: "utf8", timeout: 45_000, maxBuffer: 4 * 1024 * 1024 });
  if (!report.includes("self_advertisement=self-advertisement-rejected") ||
      !report.includes("INSTRUMENTATION_CODE: -1")) {
    throw new Error("Android NSD did not prove that the phone's own service was resolved and rejected.");
  }
}

async function expectWithdrawn() {
  const deadline = Date.now() + 15_000;
  do {
    const status = await invoke(app.window, "phone_status");
    if (status.paired.length) throw new Error("A cancelled request admitted a phone.");
    if (!status.pairing_open && !status.pending.length) return;
    await delay(250);
  } while (Date.now() < deadline);
  throw new Error("The cancelled pairing request remained on the PC.");
}

async function waitForPhoneStatus(description, predicate, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const status = await invoke(app.window, "phone_status");
    if (predicate(status)) return status;
    await delay(250);
  }
  throw new Error("The desktop did not show " + description + ".");
}

async function openDesktopRemoteSettings() {
  await app.window.focusApplicationPage();
  await app.window.press(",", { ctrl: true });
  await app.window.waitForSelector(".settings-view");
  await app.window.clickByName("Remote control", { role: "option" });
}

async function setDesktopAddress() {
  await app.window.click("input[aria-label='Computer’s Wi-Fi address']");
  await app.window.press("a", { ctrl: true });
  await app.window.type(hostOnlyAddress);
}

async function stopDesktopPhoneAccess() {
  await openDesktopRemoteSettings();
  const status = await invoke(app.window, "phone_status");
  if (status.state === "Running") {
    await app.window.clickByName("Stop remote control", { role: "button" });
    await app.window.waitForName("Start remote control", { role: "button" });
  }
  checkFixtureListener(false);
}

async function startDesktopPhoneAccess() {
  await openDesktopRemoteSettings();
  const status = await invoke(app.window, "phone_status");
  if (status.state !== "Running") await startFixtureListener();
  checkFixtureListener(true);
  return invoke(app.window, "phone_status");
}

// The emulator's host-only adapter has no Windows Private network identity.
async function startFixtureListener() {
  await invoke(app.window, "start_phone_access", { address: hostOnlyAddress, phone_address: null, remember: false });
  await app.window.waitForName("Stop remote control", { role: "button" });
}

const pcName = process.env.COMPUTERNAME;
if (!pcName) throw new Error("The Windows fixture needs a computer name.");
const connectToPc = button("Connect to " + pcName);
const reconnectToPc = button("Reconnect to " + pcName);
const disconnectFromPc = button("Disconnect from " + pcName);
const savedOptions = button("Saved computer options");
const unpairAction = button("Unpair both devices…");
const confirmUnpair = button("Unpair");

function checkDeviceLabels() {
  if (screenNodes().some(node => node.package === "app.peerspec.phone"
      && [node.text, node["content-desc"]].some(value => /\b(?:\d{1,3}\.){3}\d{1,3}\b/.test(value)))) {
    throw new Error("The connection UI displayed an IP in a device label.");
  }
}

async function waitForOrientation(landscape) {
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    const frame = device("exec-out", "screencap", "-p");
    const width = frame.readUInt32BE(16);
    const height = frame.readUInt32BE(20);
    if ((width > height) === landscape) return;
    await delay(250);
  }
  throw new Error("The emulator did not settle in " + (landscape ? "landscape" : "portrait") + ".");
}

async function assertDisconnectedScreen(description) {
  await findNode(description, node => reconnectToPc(node) && node.checked === "false");
  await delay(750);
  if (!screenNodes().some(reconnectToPc)) {
    throw new Error("The phone reconnected while its connection was explicitly disconnected.");
  }
}

async function checkSavedComputerStartup() {
  device("shell", "am", "force-stop", "app.peerspec.phone");
  device("shell", "am", "start", "-W", "-n", "app.peerspec.phone/.MainActivity");
  await findNode("the computer chooser after a connected session", button("Connections"));
  await findNode("the saved PC in the chooser", connectToPc);
  checkDeviceLabels();
  checkTabsHidden("before selecting a saved PC");
  await tap("options beside the saved computer", button("Saved computer options"));
  await tap("local removal", button("Forget on this phone…"));
  await findNode("local-only removal confirmation", button("Forget on this phone?"));
  await tap("keep the saved pairing", button("Cancel"));
  writeFileSync(join(output, "saved-computers.png"), device("exec-out", "screencap", "-p"));

  // Check both cancellation actions before a fast LAN response can replace the progress screen.
  runFixture("connection-cancel", { computer: pcName });
  await stopDesktopPhoneAccess();
  device("shell", "am", "start", "-W", "-n", "app.peerspec.phone/.MainActivity");
  await tap("the saved PC while remote control is off", connectToPc);
  const title = boundsOf(await findNode("the connection error heading", button("Couldn’t connect")));
  await findNode("the reason the connection failed", node => node["resource-id"]?.endsWith("/connection_reason") && node.text);
  const retry = boundsOf(await findNode("Retry on the connection error", button("Retry")));
  const back = boundsOf(await findNode("the way back from the connection error", button("Back to connections")));
  const viewport = boundsOf(await findNode("the connection viewport", node => node.class === "android.widget.ScrollView"));
  const offsetX = Math.abs((title.left + title.right) / 2 - (viewport.left + viewport.right) / 2);
  const offsetY = Math.abs((title.top + Math.max(retry.bottom, back.bottom)) / 2 - (viewport.top + viewport.bottom) / 2);
  writeFileSync(join(output, "saved-computer-offline.png"), device("exec-out", "screencap", "-p"));
  if (offsetX > 2 || offsetY > viewport.height * 0.08) throw new Error("The connection error is off-center.");
  checkTabsHidden("after an unsuccessful connection");
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the chooser after dismissing a connection error", button("Connections"));
  await tap("the still-saved offline PC", connectToPc);
  await findNode("Retry after explicitly selecting the offline PC again", button("Retry"));
  await startDesktopPhoneAccess();
  await tap("Retry when the saved PC is available", button("Retry"));
  await findNode("the catalog after retry", button("Your specifications"));
  await findNode("authenticated access after retry", button("Computer connected. Connection details"));
}

async function runConnectionControls() {
  const paired = await waitForPhoneStatus("the approved phone grant", status => status.paired.length === 1);
  const phonePin = paired.paired[0].pin;
  await findNode("the paired phone catalog", button("Your specifications"));
  const label = "New desktop project";
  const path = join(app.runDirectory, "new-project");
  mkdirSync(path);
  await invoke(app.window, "add_project", { operation_id: randomUUID(), path, label, trust: "Trusted" });
  await findNode("the newly added empty project on the already-open phone catalog", node =>
    node.text === label || node["content-desc"] === "Collapse " + label);
  await checkSavedComputerStartup();

  // The connected entry point must be cancellable without changing the live grant.
  await tap("the connected computer details", button("Computer connected. Connection details"));
  await findNode("the connected device switch", disconnectFromPc);
  checkDeviceLabels();
  writeFileSync(join(output, "connection-controls-connected.png"), device("exec-out", "screencap", "-p"));
  await tap("device options", savedOptions);
  await tap("the connected unpair action", unpairAction);
  await tap("cancel the connected unpair", button("Cancel"));
  await findNode("the still-connected status after cancelling unpair",
    button("Computer connected. Connection details"));
  await waitForPhoneStatus("the grant after cancelling connected unpair", status =>
    status.paired.length === 1 && status.paired[0].pin === phonePin);

  // Disconnect is a phone-session control, not a revocation. The desktop grant must survive it.
  await tap("the connected computer details", button("Computer connected. Connection details"));
  await tap("the phone Disconnect action", disconnectFromPc);
  await assertDisconnectedScreen("the explicitly disconnected phone");
  await waitForPhoneStatus("the intact desktop grant after Disconnect", status =>
    status.paired.length === 1 && status.paired[0].pin === phonePin);

  // A paused connection is durable. Process death and a configuration change must not turn it
  // into an implicit reconnect.
  device("shell", "am", "force-stop", "app.peerspec.phone");
  device("shell", "am", "start", "-W", "-n", "app.peerspec.phone/.MainActivity");
  await findNode("the paused home after relaunch", reconnectToPc);
  await assertDisconnectedScreen("the paused status after relaunch");
  device("shell", "wm", "user-rotation", "lock", "1");
  await waitForOrientation(true);
  await findNode("the paused home after rotation", reconnectToPc);
  await assertDisconnectedScreen("the paused status after rotation");
  device("shell", "wm", "user-rotation", "lock", "0");
  await waitForOrientation(false);

  // Reconnect is explicit and uses the same approved device; no new desktop approval is needed.
  await tap("the explicit Reconnect action", reconnectToPc);
  await findNode("the catalog after explicit Reconnect", button("Your specifications"));
  await findNode("the connected status after explicit Reconnect",
    button("Computer connected. Connection details"));
  await waitForPhoneStatus("the desktop grant after explicit Reconnect", status =>
    status.paired.length === 1 && status.paired[0].pin === phonePin);

  // An unpair request that cannot be confirmed by the PC must not clear the local admission. Stop
  // the listener before confirming so this cannot race a successful request on a fast emulator.
  await tap("the connected details before the failed unpair", button("Computer connected. Connection details"));
  await tap("Disconnect before the failed unpair", disconnectFromPc);
  await assertDisconnectedScreen("the paused state before the failed unpair");
  await tap("the paused computer options", savedOptions);
  await tap("the phone unpair action", unpairAction);
  await findNode("the unpair confirmation dialog", confirmUnpair);
  writeFileSync(join(output, "connection-controls-unpair-confirmation.png"), device("exec-out", "screencap", "-p"));
  await stopDesktopPhoneAccess();
  await tap("confirm the phone unpair", confirmUnpair);
  await findNode("the retry after an unconfirmed unpair", button("Retry"));
  await findNode("the local-only recovery action", button("Forget on this phone"));
  await findNode("the saved PC after an unconfirmed unpair", reconnectToPc);
  writeFileSync(join(output, "connection-controls-unpair-recovery.png"), device("exec-out", "screencap", "-p"));
  device("shell", "am", "force-stop", "app.peerspec.phone");
  device("shell", "am", "start", "-W", "-n", "app.peerspec.phone/.MainActivity");
  await findNode("unconfirmed removal after reopening the app", button("Forget on this phone"));
  await waitForPhoneStatus("the intact desktop grant after an unconfirmed unpair", status =>
    status.paired.length === 1 && status.paired[0].pin === phonePin);
  await startDesktopPhoneAccess();

  // With the PC reachable again, self-unpair removes the desktop grant and the phone's saved
  // endpoint. A fresh pairing below proves that Reconnect is not silently accepted.
  await tap("retry removal with the PC back online", button("Retry"));
  await findNode("the unpaired phone screen", button("Add connection"));
  await waitForPhoneStatus("the removed phone grant", status => status.paired.length === 0);
  if (screenNodes().some(savedOptions)) {
    throw new Error("The unpaired phone still offered Reconnect without a fresh approval.");
  }
  checkFixtureListener(false);
  await openDesktopRemoteSettings();
  await setDesktopAddress();
  await app.window.clickByName("Turn on and pair", { role: "button" });
  await waitForPhoneStatus("the nearby pairing window", status => status.pairing_open);
  const restarted = await invoke(app.window, "phone_status");
  const newPcPin = restarted.host_pin;
  await compareOnBothDevices(newPcPin);
  await app.window.clickByName("Codes match", { role: "button" });
  await findNode("the catalog after fresh approval", button("Your specifications"));
  const onePhone = status => status.paired.length === 1 && status.paired[0].pin === phonePin;
  await waitForPhoneStatus("the newly approved phone grant", onePhone);

  // Android forgets just its PC record. Windows must allow the same device key to request approval again.
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("saved computer options", button("Saved computer options"));
  await tap("local removal", button("Forget on this phone…"));
  await tap("confirm forgetting only on Android", button("Forget on this phone"));
  await findNode("the unpaired phone after local removal", button("Add connection"));
  await waitForPhoneStatus("the existing Windows approval after local removal", onePhone);
  await app.window.clickByName("Pair a phone", { role: "button" });
  await compareOnBothDevices(newPcPin);
  await app.window.clickByName("Codes match", { role: "button" });
  await findNode("the catalog after pairing again with the retained key", button("Your specifications"));
  await waitForPhoneStatus("exactly one matching Windows approval after pairing again", onePhone);

  // The opposite mismatch requires fresh Windows approval even when Android retains its PC pin.
  await app.window.clickByName("Remove access", { role: "button" });
  await waitForPhoneStatus("the removed Windows approval", status => status.paired.length === 0);
  await app.window.waitForName("Turn on and pair", { role: "button" });
  await setDesktopAddress();
  await app.window.clickByName("Turn on and pair", { role: "button" });
  device("shell", "am", "force-stop", "app.peerspec.phone");
  device("shell", "am", "start", "-W", "-n", "app.peerspec.phone/.MainActivity");
  await tap("open the saved PC after Windows removed the phone", connectToPc);
  await tap("pair again with the pinned PC", button("Pair again"));
  await compareDisplayedCodes();
  await app.window.clickByName("Codes match", { role: "button" });
  await findNode("the catalog after Windows grants fresh approval", button("Your specifications"));
  await waitForPhoneStatus("exactly one matching approval after Windows removed the phone", onePhone);
}

function checkFixtureListener(running) {
  const command = "$ErrorActionPreference='Stop'; $rows=@(Get-NetTCPConnection -State Listen | Where-Object LocalPort -eq 37841 | Select-Object LocalAddress,OwningProcess); ConvertTo-Json -InputObject $rows -Compress";
  const rows = JSON.parse(execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", command], { encoding: "utf8" }));
  // A real paired phone may be using a separate desktop installation. Only this process may
  // listen on the fixture's adapter, and the fixture must never listen on any other interface.
  const own = rows.filter(row => row.OwningProcess === app.process.pid);
  if (rows.some(row => ["0.0.0.0", "::"].includes(row.LocalAddress)
      || (row.LocalAddress === hostOnlyAddress && row.OwningProcess !== app.process.pid))
      || own.length !== (running ? 1 : 0) || own.some(row => row.LocalAddress !== hostOnlyAddress)) {
    throw new Error("Unexpected listener on the disposable phone test adapter or process.");
  }
}

function runFixture(mode, values = {}) {
  const argumentsList = ["shell", "am", "instrument", "-w", "-e", "mode", mode];
  for (const [name, value] of Object.entries(values)) {
    argumentsList.push("-e", name, value);
  }
  argumentsList.push("app.peerspec.phone.fixture/.NearbyRunner");
  const result = device(...argumentsList).toString();
  if (!/^INSTRUMENTATION_CODE: -1\s*$/m.test(result)) {
    throw new Error("The emulator recovery fixture failed in " + mode + ".");
  }
}

// Read only this service on the isolated adapter. An ephemeral DNS client port requests a
// unicast reply so the test never needs a wildcard multicast listener or a DNS cache.
async function hostAdvertised(pin, timeoutMs = 12000) {
  const id = randomInt(1, 65536);
  const header = Buffer.alloc(12);
  header.writeUInt16BE(id);
  header.writeUInt16BE(1, 4);
  const labels = ["_peerspec-pc", "_tcp", "local"].flatMap(label => [
    Buffer.from([label.length]), Buffer.from(label),
  ]);
  const question = Buffer.concat([header, ...labels, Buffer.from([0, 0, 12, 0, 1])]);
  const socket = createSocket("udp4");
  try {
    await new Promise((resolve, reject) => {
      socket.once("error", reject);
      socket.bind(0, hostOnlyAddress, resolve);
    });
    socket.setMulticastInterface(hostOnlyAddress);
    socket.setMulticastTTL(1);
    return await new Promise((resolve, reject) => {
      const send = () => socket.send(question, 5353, "224.0.0.251");
      const retry = setInterval(send, 750);
      const timeout = setTimeout(() => finish(false), timeoutMs);
      function finish(found, error) {
        clearInterval(retry);
        clearTimeout(timeout);
        if (error) reject(error); else resolve(found);
      }
      socket.once("error", error => finish(false, error));
      socket.on("message", (reply, peer) => {
        if (peer.address === hostOnlyAddress && reply.length >= 12 && reply.readUInt16BE() === id
          && reply.includes(Buffer.from("pin=" + pin))) finish(true);
      });
      send();
    });
  } finally {
    socket.close();
  }
}

try {
  // The isolated Wi-Fi has no internet. Android otherwise prefers the emulator's cellular
  // network when Wi-Fi returns. This scenario exercises recovery on the default Wi-Fi route.
  if (mobileData === "1") device("shell", "svc", "data", "disable");
  device("shell", "cmd", "uimode", "night", "yes");
  device("shell", "settings", "put", "secure", keyboardSetting, "1");
  const fixtureFile = join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", "requirements.md");
  writeFileSync(fixtureFile, original);
  const evidenceFolder = join(dirname(fixtureFile), "evidence", "screens");
  mkdirSync(evidenceFolder, { recursive: true });
  writeFileSync(join(evidenceFolder, "notes.md"), [
    "# Nested evidence note", "",
    "| Specification |", "| --- |", "| [Read the requirements](../../requirements.md#saving-a-book) |",
  ].join("\n"));
  copyFileSync(join(REPOSITORY, "crates", "peer-spec-desktop", "icons", "128x128.png"),
    join(dirname(fixtureFile), "project-icon.png"));
  const designSource = "<main><table><tr><td>Reading list layout</td></tr></table>"
    + "<form><label>Hidden design form</label></form><script>document.title='Untrusted title'</script></main>";
  writeFileSync(join(dirname(fixtureFile), "reading-layout.html"), designSource);
  await addFixtureProject(app);
  const updated = original.replace("## Acceptance criteria", refinement + "\n\n## Acceptance criteria");
  await installFakeProvider(app, editReply, {
    models: [
      { id: "fixture", displayName: "Default fixture", efforts: ["high"], defaultEffort: "high" },
      { id: "phone-review", displayName: "Review model", efforts: ["medium", "high"], defaultEffort: "medium" },
      { id: "extended-review", displayName: longModelName, efforts: ["high"], defaultEffort: "high" },
    ],
    workspaceSteps: [{ write: { path: "requirements.md", contents: updated } }],
    approval: { command: "fixture-check", reason: "Verify the phone turn requests approval on the PC.", allowedText: "Unexpected approval.", deniedText: editReply },
    answers: [{ contains: followUp, finalText: answer, question: {
      id: "reader_permissions", header: "Permissions", question: "Which reader do you mean?",
      isOther: true, isSecret: false, options: [
        { label: "Invited reader", description: "A person invited by the owner." },
        { label: "List owner", description: "The person who created the list." },
      ],
    } }],
  });
  await invoke(app.window, "check_provider", { provider: "codex", operation_id: randomUUID() });
  await app.window.focusApplicationPage();
  await app.window.press(",", { ctrl: true });
  await app.window.waitForSelector(".settings-view");
  await app.window.clickByName("Remote control", { role: "option" });
  checkFixtureListener(false);
  await app.window.click("input[aria-label='Computer’s Wi-Fi address']");
  await app.window.press("a", { ctrl: true });
  await app.window.type(hostOnlyAddress);
  if (nearby) {
    device("shell", "wm", "user-rotation", "lock", "0");
    device("shell", "settings", "put", "system", "font_scale", "1.0");
    await app.window.clickByName("Turn on and pair", { role: "button" });
    await waitForPhoneStatus("the nearby pairing window", status => status.pairing_open);
    const status = await invoke(app.window, "phone_status");
    if (!status.pairing_open || status.address !== hostOnlyAddress) throw new Error("Discovery did not open on the host-only network.");
    checkFixtureListener(true);
    pcPin = status.host_pin;
    if (!await hostAdvertised(pcPin)) throw new Error("No matching PC advertisement on the host-only adapter.");
    if (connectionControls) await compareOnBothDevices(pcPin);
    else await checkNearbyPairingScreens(pcPin);
  } else {
    await app.window.clickByName("Use a pairing link", { role: "button" });
    await app.window.click(".phone-link-form input");
    await app.window.type(hostOnlyAddress);
    await app.window.clickByName("Create pairing link", { role: "button" });
    await app.window.waitForName("Copy link", { role: "button" });
    checkFixtureListener(true);
    // Type the invitation into the private pairing form without putting the token on the PC
    // clipboard, in test output, or in an exported Android intent.
    const uri = await invoke(app.window, "invite_phone");
    if (!/^peerspec:\/\/pair\?host=[\d.]+&port=\d+&pin=[a-f0-9]{64}#[a-f0-9]+$/.test(uri)) throw new Error("Invalid invitation format.");
    device("shell", "am", "start", "-n", "app.peerspec.phone/.MainActivity");
    await tap("Add connection", button("Add connection"));
    await tap("Use a pairing link", button("Use a pairing link"));
    await tap("unpaired computer details", n => n["content-desc"]?.endsWith("Connection details"));
    await findNode("the Connections dialog", button("Connections"));
    checkDeviceLabels();
    if (screenNodes().some(savedOptions)) throw new Error("An unpaired phone can manage a saved PC.");
    await tap("dismiss connection details", button("Done"));
    await tap("pairing link field", n => n.class === "android.widget.EditText" && n.package === "app.peerspec.phone");
    typeFixtureText(uri);
    await tap("Pair computer", button("Pair computer"));
    const pin = uri.match(/&pin=([a-f0-9]{16})/)[1].match(/.{4}/g).join(" ");
    await findNode("the computer fingerprint", n => n.text.includes(pin));
    device("shell", "input", "keyevent", "KEYCODE_BACK");
    await findNode("the pairing form after dismissing verification", button("Pair with a link"));
    await tap("verify the same invitation again", button("Pair computer"));
    await findNode("the fingerprint from the retained invitation", n => n.text.includes(pin));
    await app.window.waitForText(pin);
    await tap("Fingerprints match", button("Fingerprints match"));
  }
  let nearbySession = null;
  checkTabsHidden("while pairing");
  if (nearby) {
    const pending = await invoke(app.window, "phone_status");
    nearbySession = pending.pending.find(entry => entry.attempt_id)?.attempt_id ?? null;
    if (!nearbySession) throw new Error("The approved nearby request had no attempt identity.");
  }
  const approveLabel = nearby ? "Codes match" : "Approve phone";
  await app.window.waitForName(approveLabel, { role: "button", timeout: 30_000 });
  await app.window.screenshot("desktop-approval");
  await app.window.clickByName(approveLabel, { role: "button" });
  const configuredName = device("shell", "settings", "get", "global", "device_name").toString().trim();
  const emulatorName = configuredName && configuredName !== "null"
    ? configuredName : device("shell", "getprop", "ro.product.model").toString().trim();
  await waitForPhoneStatus("the emulator’s device name on the computer",
    status => status.paired.some(phone => phone.name === emulatorName));
  if (connectionControls) {
    await runConnectionControls();
    console.log("Android opened the computer chooser, cancelled and retried a connection, kept the grant through Disconnect, then self-unpaired.");
  } else {
  const specRow = n => /E2E-001|Reading lists/i.test(n.text || n["content-desc"]);
  const requirementsRow = n => /requirements/i.test(n.text || n["content-desc"]);
  await findNode("the initially selected Specifications tab", n => workbenchTab("Specifications")(n) && n.selected === "true");
  await tapTab("Discussions");
  await findNode("the discussion specification chooser", button("Choose a specification"));
  await tap("the specification for this discussion list", specRow);
  await findNode("the scoped discussion list", button("Start a conversation"));
  await findNode("the specification title on the discussion list", specRow);
  await findNode("the selected Discussions tab", n => workbenchTab("Discussions")(n) && n.selected === "true");
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the discussion chooser after leaving the list", button("Choose a specification"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the original catalog after leaving the chooser", button("Your specifications"));
  await tap("the fixture specification", specRow);
  await tap("the evidence folder", button("Expand evidence"));
  await tap("the nested screens folder", button("Expand evidence/screens"));
  await tap("open its file by the full path", button("evidence/screens/notes.md"));
  await findNode("the selected nested note", node => node.text.includes("Nested evidence note"));
  const linkCell = boundsOf(await findNode("the inventory document link", button("Read the requirements")));
  device("shell", "input", "tap", String(Math.floor(linkCell.left + linkCell.width / 5)),
    String(Math.floor(linkCell.top + linkCell.height / 2)));
  await findNode("the linked requirements", node => node.text.includes("A reader can save a book"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the note after following a link and going back", node => node.text.includes("Nested evidence note"));
  await tap("return to its expanded folders", button("Back to specification"));
  await findNode("the expanded screens folder", button("Collapse evidence/screens"));
  writeFileSync(join(output, "specification-file-tree.png"), device("exec-out", "screencap", "-p"));
  await tap("collapse evidence", button("Collapse evidence"));
  if (nearby && !await hostAdvertised(pcPin)) throw new Error("Discovery stopped when the owner approved the phone.");
  if (nearby) {
    // The production app has already finished this attempt. Remove its local endpoint and keep
    // only the exact authenticated finish receipt, as if the reply was lost during process death.
    await app.window.focusApplicationPage();
    await app.window.press(",", { ctrl: true });
    await app.window.waitForSelector(".settings-view");
    await app.window.clickByName("Remote control", { role: "option" });
    await app.window.clickByName("Stop remote control", { role: "button" });
    await app.window.waitForName("Start remote control", { role: "button" });
    await startFixtureListener();
    device("shell", "am", "force-stop", "app.peerspec.phone");
    runFixture("seed-recovery", { host: hostOnlyAddress, pin: pcPin, session: nearbySession });
    device("shell", "am", "start", "-n", "app.peerspec.phone/.MainActivity");
    await findNode("the catalog after recovery", button("Your specifications"));
    runFixture("assert-recovered", { host: hostOnlyAddress, pin: pcPin });
    device("shell", "am", "start", "-n", "app.peerspec.phone/.MainActivity");
    await tap("the recovered PC in the chooser after relaunch", connectToPc);
    await tap("the recovered specification", specRow);
    await app.window.clickByName("Back", { role: "button" });
    await app.window.focusApplicationPage();
  }
  await tap("the local project image", node => node.text === "project-icon.png");
  await findNode("the decoded project image", node => node.class === "android.widget.ImageView"
    && node["content-desc"] === "project-icon.png");
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("the design source", node => node.text === "reading-layout.html");
  await findNode("literal design markup", node => node.text.includes("&lt;main&gt;")
    && node.text.includes("Reading list layout"));
  await tap("open the passive HTML preview", button("Preview HTML"));
  await findNode("the rendered table cell inside the preview", button("Reading list layout"));
  writeFileSync(join(output, "html-preview.png"), device("exec-out", "screencap", "-p"));
  if (screenNodes().some(button("Hidden design form"))) throw new Error("The preview retained a form.");
  await tap("close the HTML preview", button("Close"));
  await tap("Back to specification", button("Back to specification"));
  if (nearby) {
    await openWhileOffline("requirements.md", requirementsRow, n => n.text.includes("Readers can collect books"));
    await tap("Back to specification", button("Back to specification"));
    await tap("Back to specifications", button("Back to specifications"));
    await findNode("the first recovered read in Continue reading", button("Continue reading"));
  }
  await tap("requirements.md", requirementsRow);
  await findNode("the specification text", n => n.text.includes("Readers can collect books"));
  device("shell", "svc", "wifi", "disable");
  try {
    await findNode("the offline monitor", button("Computer needs attention. Connection details"));
  } finally {
    device("shell", "svc", "wifi", "enable");
  }
  try {
    await findNode("the monitor to reconnect without pairing", button("Computer connected. Connection details"));
  } catch (error) {
    writeFileSync(join(output, "reader-reconnect-failed.png"), device("exec-out", "screencap", "-p"));
    throw error;
  }
  await findNode("the original document after Wi-Fi returns", n => n.text.includes("Readers can collect books"));
  if (screenNodes().some(n => /^Revision [a-f0-9]{6,}/i.test(n.text))) throw new Error("The reader exposes its internal revision.");
  writeFileSync(join(output, "reader.png"), device("exec-out", "screencap", "-p"));
  const readerText = n => n.class === "android.widget.TextView" && n.text.includes("Readers can collect books");
  // The earlier deep link has already moved the document. UI Automator clips both ends
  // of a tall TextView to its viewport, so measure from the actual top of the document.
  const viewport = boundsOf(await findNode("the document viewport", n => n.class === "android.widget.ScrollView"));
  const middle = String(Math.floor((viewport.left + viewport.right) / 2));
  device("shell", "input", "swipe", middle, String(viewport.top + 30), middle, String(viewport.bottom - 30), "380");
  const readerStart = boundsOf(await findNode("the start of the document", readerText));
  await tapDocumentAction("Outline");
  await findNode("the sharing section", button("Sharing permissions"));
  writeFileSync(join(output, "outline.png"), device("exec-out", "screencap", "-p"));
  await tap("the final section", button("Acceptance criteria"));
  const readerEnd = boundsOf(await findNode("the scrolled document", n =>
    readerText(n) && boundsOf(n).top < readerStart.top));
  await tapTab("Discussions");
  await findNode("the current specification's discussions", button("Start a conversation"));
  await tapTab("Specifications");
  await findNode("the same reading position after switching tabs", n => {
    if (!readerText(n)) return false;
    const position = boundsOf(n);
    return Math.abs(position.top - readerEnd.top) <= 1 && Math.abs(position.bottom - readerEnd.bottom) <= 1;
  });
  await tapDocumentAction("Discuss this document");
  await findNode("an empty document discussion draft", n => n.class === "android.widget.EditText"
    && !n.text.startsWith("About ") && !n.text.includes("requirements.md"));
  await findNode("disabled send until there is a message", n => button("Send request")(n) && n.enabled === "false");
  await tap("the composer", n => n.class === "android.widget.EditText");
  typeFixtureText(requestText);
  if (!/\bmInputShown=true\b/.test(device("shell", "dumpsys", "input_method").toString())) {
    throw new Error("The composer keyboard must be visible for the footer check.");
  }
  checkTabsHidden("above the composer keyboard");
  checkComposerFooter();
  writeFileSync(join(output, "composer-keyboard.png"), device("exec-out", "screencap", "-p"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("the model beside Send", modelPickerButton);
  await tap("the long model name", node => node.text?.startsWith(longModelName));
  await tap("apply the long model", button("Apply"));
  await findNode("the full accessible name after choosing the long model",
    node => modelPickerButton(node) && node["content-desc"].includes(longModelName));
  checkComposerFooter();
  await tap("the long model beside Send", modelPickerButton);
  await tap("restore the shorter model", button("Use PC setting"));
  await findNode("the shorter PC model",
    node => modelPickerButton(node) && node["content-desc"].includes("Default fixture"));
  checkComposerFooter();
  await tap("the recipient", button("Send to Your agent, answer only"));
  await findNode("read-only command policy", button("Auto-approval off · PC"));
  await tap("turn off Answer only for the edit", button("Answer only"));
  await tap("the conversation model picker", modelPickerButton);
  const reviewModel = button("Review model");
  await findNode("the review model", reviewModel);
  writeFileSync(join(output, "model-picker.png"), device("exec-out", "screencap", "-p"));
  await tap("the review model", reviewModel);
  await tap("high reasoning", button("high"));
  await tap("apply the conversation choice", button("Apply"));
  await tap("Send request", button("Send request"));
  // The fixture provider pauses for a command decision. Refuse it in the real desktop discussion.
  if (!nearby) await app.window.clickByName("Back", { role: "button" });
  await openFixtureDocument(app.window, "requirements.md", documentHeading);
  await openDiscussionRow(app.window, requestText);
  await app.window.waitForSelector(".agent-approval button:enabled", { timeout: 60_000 });
  const waitingStatus = boundsOf(await findNode("the outstanding PC decision", n => /review your agent.+request on your pc/i.test(n.text)));
  const transcript = boundsOf(await findNode("the transcript", n => n.class === "android.widget.ScrollView"));
  const replyBox = boundsOf(await findNode("the reply composer", n => n.class === "android.widget.EditText"));
  if (waitingStatus.top < transcript.bottom || waitingStatus.bottom > replyBox.top) {
    throw new Error("The PC decision status must remain visible between the transcript and the reply field.");
  }
  await app.window.clickByName("Deny", { role: "button" });
  await findNode("the PC agent's reply", n => n.text.includes(editReply));
  if (readFileSync(fixtureFile, "utf8") !== updated) throw new Error("The PC did not save the requested refinement.");
  await tap("the discussion actions", button("Conversation actions"));
  await tap("review changes on the phone", button("Review changes"));
  await tap("the edited file", button("requirements.md"));
  await findNode("the retained change on the phone", n => n.text.includes("+" + refinement));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the list of changes", button("requirements.md"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("the reply composer", n => n.class === "android.widget.EditText");
  typeFixtureText(followUp);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("the recipient", button("Send to Your agent"));
  await tap("turn on Answer only for the question", button("Answer only"));
  await tap("Send request", button("Send request"));
  await findNode("the agent’s question on Android", button("Which reader do you mean?"));
  writeFileSync(join(output, "agent-question.png"), device("exec-out", "screencap", "-p"));
  await tap("answer the agent on Android", node => node.class === "android.widget.RadioButton"
    && node.text.startsWith("Invited reader") && node.text.endsWith("A person invited by the owner."));
  await tap("submit the answer from Android", button("Send answers"));
  await findNode("the explanation in the same conversation", n => n.text.includes(answer));
  await tap("the saved conversation model", modelPickerButton);
  await findNode("the conversation choice recorded on the PC", n => reviewModel(n) && n.checked === "true");
  await findNode("the current reasoning level", n => n.text === "high" && n.checked === "true");
  await tap("medium reasoning for this draft", button("medium"));
  await tap("apply the new draft effort", button("Apply"));
  await tap("review the draft model choice", modelPickerButton);
  await findNode("the unsent draft effort", n => button("medium")(n) && n.checked === "true");
  await tap("discard the unsent override", button("Use PC setting"));
  const defaults = await invoke(app.window, "agent_configuration");
  if (defaults?.model?.model_id !== "fixture" || defaults.reasoning_effort !== "high") {
    throw new Error("Changing this conversation's model changed the PC defaults.");
  }
  if (readFileSync(fixtureFile, "utf8") !== updated) throw new Error("The explanation changed the fixture.");
  await tap("the recipient", button("Send to Your agent, answer only"));
  await tap("Chat", button("Chat"));
  await findNode("the Chat recipient", button("Send to Chat"));
  if (screenNodes().some(modelPickerButton)) throw new Error("Chat exposed an agent model selector.");
  const note = "A conversation note without an agent";
  const specification = await fixtureSpecification(app.window);
  const conversations = await invoke(app.window, "discussion_summaries", {
    specification_id: specification.id, scope: null, filter: "All", sort: "OldestCreated", cursor: null,
  });
  const conversation = conversations.items.find(item => item.title === requestText);
  if (!conversation) throw new Error("The fixture conversation was missing on the PC.");
  const snapshot = () => invoke(app.window, "conversation_snapshot", { conversation_id: conversation.id });
  const beforeChat = await snapshot();
  const uploaded = await attachChatDocument();
  await tap("the Chat composer", n => n.class === "android.widget.EditText");
  typeFixtureText(note);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("Send to Chat", button("Send request"));
  await findNode("the posted Chat message", button(note));
  await findNode("the saved attachment on the phone", node => node.text?.startsWith(uploaded.name + " · "));
  const page = await invoke(app.window, "message_page", { conversation_id: conversation.id, after: 0 });
  const files = page.messages.find(message => message.body === note)?.attachments;
  if (files?.length !== 1 || files[0].name !== uploaded.name || files[0].digest !== uploaded.digest) {
    throw new Error("The PC did not receive the original file name and bytes.");
  }
  if ((await snapshot()).latest_run_id !== beforeChat.latest_run_id) {
    throw new Error("Posting to Chat started another agent run on the PC.");
  }
  await tap("the recipient", button("Send to Chat"));
  await tap("Your agent", button("Your agent"));
  await findNode("the restored agent model selector", modelPickerButton);
  await findNode("the disabled send button after the draft clears",
    n => button("Send request")(n) && n.enabled === "false");
  const backToReader = boundsOf(await findNode("the return to document control", button("Back to document")));
  await findNode("the original conversation title after a reply", node => {
    if (node.text !== requestText) return false;
    const title = boundsOf(node);
    return title.top < backToReader.bottom && title.bottom > backToReader.top;
  });
  writeFileSync(join(output, "conversation.png"), device("exec-out", "screencap", "-p"));
  const normalModeWidth = boundsOf(await findNode("the recipient control", button("Send to Your agent, answer only"))).width;
  device("shell", "settings", "put", "system", "font_scale", "2.0");
  await tap("the mode with enlarged text",
    node => button("Send to Your agent, answer only")(node) && boundsOf(node).width > normalModeWidth);
  await tap("turn off Answer only", button("Answer only"));
  const largeModeWidth = boundsOf(await findNode("the enlarged recipient", button("Send to Your agent"))).width;
  checkComposerFooter();
  writeFileSync(join(output, "composer-large.png"), device("exec-out", "screencap", "-p"));
  device("shell", "settings", "put", "system", "font_scale", "1.0");
  await findNode("the composer after returning to ordinary text",
    node => button("Send to Your agent")(node) && boundsOf(node).width < largeModeWidth);
  const unsentReply = "Keep this question for later";
  await tap("the reply composer", n => n.class === "android.widget.EditText");
  typeFixtureText(unsentReply);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tapTab("Specifications");
  await findNode("the prior document with the saved edit", n => readerText(n) && n.text.includes(refinement));
  await tapTab("Discussions");
  const draft = n => n.class === "android.widget.EditText" && n.text === unsentReply;
  await findNode("the same thread and draft after switching tabs", draft);
  await tapTab("Discussions");
  await findNode("the draft after reselecting the active Discussions tab", draft);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the saved edit on the phone", n => n.text.includes(refinement));
  await findNode("the reader's original destination", button(nearby ? "Back to specifications" : "Back to specification"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  if (nearby) {
    await findNode("the catalog that opened Continue reading", button("Continue reading"));
    await tap("the fixture specification", specRow);
  }
  await tapTab("Discussions");
  const savedConversation = button("Conversation: " + requestText);
  await findNode("the conversation in the specification’s discussions", savedConversation);
  writeFileSync(join(output, "discussions.png"), device("exec-out", "screencap", "-p"));
  if (nearby) {
    await openWhileOffline("the saved conversation", savedConversation, n => n.text.includes(answer));
    await findNode("the unsent reply after the first thread read recovers",
      n => n.class === "android.widget.EditText" && n.text === unsentReply);
  } else {
    await tap("the saved conversation", savedConversation);
  }
  await findNode("Back to conversations when opened from the list", button("Back to conversations"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the original list after system Back", button("Start a conversation"));
  await tap("Back to specification", button("Back to specification"));
  await checkPagedDiscussionReturn(specification.id);
  await tap("Back to specifications", button("Back to specifications"));
  await findNode("Continue reading", button("Continue reading"));
  writeFileSync(join(output, "library.png"), device("exec-out", "screencap", "-p"));
  await tap("the computer details", button("Computer connected. Connection details"));
  await findNode("the named connected device", disconnectFromPc);
  checkDeviceLabels();
  writeFileSync(join(output, "connection-details.png"), device("exec-out", "screencap", "-p"));
  await tap("device options", savedOptions);
  await tap("manual address recovery", button("Change address…"));
  await tap("the PC address field", n => n.class === "android.widget.EditText");
  device("shell", "input", "keycombination", "113", "29");
  device("shell", "input", "text", hostOnlyAddress);
  await findNode("the complete four-octet address", n => n.class === "android.widget.EditText" && n.text === hostOnlyAddress);
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("Check address", button("Check address"));
  await findNode("the authenticated catalog after checking the address", button("Your specifications"));
  await tap("Find a specification", button("Find a specification"));
  const searchField = boundsOf(await findNode("the specification search field", n => n.class === "android.widget.EditText"));
  const closeSearch = boundsOf(await findNode("Close search", button("Close search")));
  const computer = boundsOf(await findNode("the computer status icon", button("Computer connected. Connection details")));
  if (searchField.left !== closeSearch.right || searchField.right !== computer.left) {
    throw new Error("The search field should fill the space between Back and the computer indicator.");
  }
  device("shell", "input", "text", "nomatchingtitle");
  await findNode("no matching specifications", button("No matching specifications"));
  device("shell", "input", "keycombination", "113", "29");
  device("shell", "input", "keyevent", "KEYCODE_DEL");
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await tap("resume the revised requirements", requirementsRow);
  await findNode("the saved edit", n => n.text.includes(refinement));
  device("shell", "cmd", "uimode", "night", "no");
  await findNode("the revised document in light appearance", n => n.text.includes(refinement));
  writeFileSync(join(output, "reader-light.png"), device("exec-out", "screencap", "-p"));
  device("shell", "settings", "put", "system", "font_scale", "1.3");
  await delay(1200);
  await findNode("the enlarged document controls", n => button("Discuss this document")(n) || button("Document actions")(n));
  await findNode("the enlarged document", n => n.text.includes(refinement));
  writeFileSync(join(output, "reader-large.png"), device("exec-out", "screencap", "-p"));
  device("shell", "input", "keyevent", "KEYCODE_BACK");
  await findNode("the catalog after resizing the resumed document", button("Continue reading"));
  if (nearby) {
    device("shell", "input", "keyevent", "KEYCODE_BACK");
    await tap("Add connection", button("Add connection"));
    await tap("Use a pairing link", button("Use a pairing link"));
    await findNode("the additional computer's link form", button("Pair with a link"));
    device("shell", "input", "keyevent", "KEYCODE_BACK");
    await findNode("Nearby with an existing pairing", button("Use a pairing link"));
    device("shell", "wm", "user-rotation", "lock", "1");
    await findNode("Nearby in landscape", node => {
      if (node.package !== "app.peerspec.phone" || node.class !== "android.widget.ScrollView") return false;
      const bounds = boundsOf(node);
      return bounds.width > bounds.height;
    });
    await findNode("Nearby after rotation with a saved PC", button("Use a pairing link"));
    device("shell", "wm", "user-rotation", "lock", "0");
    device("shell", "input", "keyevent", "KEYCODE_BACK");
    await tap("return to the saved catalog", connectToPc);
  }
  await tap("the resized document", requirementsRow);
  await findNode("the reopened document", n => n.text.includes(refinement));
  await app.window.focusApplicationPage();
  await app.window.press(",", { ctrl: true });
  await app.window.waitForSelector(".settings-view");
  await app.window.clickByName("Remote control", { role: "option" });
  await app.window.clickByName("Stop remote control", { role: "button" });
  await app.window.waitForName("Start remote control", { role: "button" });
  checkFixtureListener(false);
  if (nearby && await hostAdvertised(pcPin, 1800)) throw new Error("Stopping phone access left the PC advertised.");
  await startFixtureListener();
  await app.window.clickByName("Remove access", { role: "button" });
  await app.window.waitForName("Turn on and pair", { role: "button" });
  checkFixtureListener(false);
  await findNode("the disconnected monitor after revocation", button("Computer needs attention. Connection details"));
  await findNode("a recovery action after revocation", button("Retry"));
  console.log("Android paired, read the fixture, received the PC agent's reply, displayed the saved edit and lost access after revocation.");
  }
} finally {
  if (originalKeyboard === "null") device("shell", "settings", "delete", "secure", keyboardSetting);
  else device("shell", "settings", "put", "secure", keyboardSetting, originalKeyboard);
  if (mobileData === "1") device("shell", "svc", "data", "enable");
  if (nearby) device("shell", "am", "force-stop", "app.peerspec.phone");
  if (nearby) device("shell", "wm", "user-rotation", ...rotation.split(" "));
  device("shell", "cmd", "uimode", "night", originalNightMode);
  if (/^\d+(\.\d+)?$/.test(originalFontScale)) device("shell", "settings", "put", "system", "font_scale", originalFontScale);
  else device("shell", "settings", "delete", "system", "font_scale");
  await app.quit();
  app.removeRunDirectory();
}
