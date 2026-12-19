// Exercise the website script without a browser or a published release.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const script = await readFile(new URL("../website/release.js", import.meta.url), "utf8");
const baseURI = "https://example.test/peer-spec/";
const releaseDirectory = new URL("releases/1.2.3/", baseURI);
const windowsUrl = new URL("PeerSpec_1.2.3_x64-setup.exe", releaseDirectory).href;
const macosUrl = new URL("PeerSpec_1.2.3_aarch64.dmg", releaseDirectory).href;
const linuxUrl = new URL("peer-spec_1.2.3_amd64.deb", releaseDirectory).href;
const unpublished = "No installer for this release.";
const invalidInstaller = "Installer information is unavailable.";

function asset(url) {
  return { url, signature: "test-signature" };
}

function manifest(platforms = { "windows-x86_64-nsis": asset(windowsUrl) }) {
  return { version: "1.2.3", notes: "Fixed <em>this issue</em>.", platforms };
}

async function render(status, readManifest) {
  const heading = { hidden: true };
  const info = { hidden: false };
  const systems = { hidden: true };
  const notesText = {};
  const notes = {
    hidden: true,
    querySelector: (selector) => {
      assert.equal(selector, "p");
      return notesText;
    },
  };
  const elements = {
    "#release-heading": heading,
    "#release-info": info,
    "#release-notes": notes,
    ".systems": systems,
  };
  const platforms = {};
  for (const name of ["windows", "macos", "linux"]) {
    const status = { textContent: "Checking availability…" };
    const installer = { hidden: true };
    platforms[name] = { status, installer };
    elements[`[data-release-status="${name}"]`] = status;
    elements[`[data-release-installer="${name}"]`] = installer;
  }
  const requests = [];
  await runInNewContext(script, {
    URL,
    document: {
      baseURI,
      querySelector: (selector) => {
        assert.ok(elements[selector], `Unexpected selector: ${selector}`);
        return elements[selector];
      },
    },
    fetch: async (url, options) => {
      requests.push([url.href, options.cache, options.redirect]);
      return { status, ok: status === 200, json: readManifest };
    },
  });
  assert.deepEqual(requests, [[new URL("releases/latest.json", baseURI).href, "no-store", "error"]]);
  return { heading, info, systems, platforms, notes, notesText };
}

function assertUnavailable(platform, status) {
  assert.deepEqual(platform.installer, { hidden: true });
  assert.equal(platform.status.textContent, status);
}

test("a missing feed shows only the first-installer message", async () => {
  const { heading, info, systems, notes } = await render(404);
  assert.equal(heading.hidden, true);
  assert.equal(info.hidden, false);
  assert.equal(info.textContent, "The first public installer hasn’t been published yet.");
  assert.equal(systems.hidden, true);
  assert.equal(notes.hidden, true);
});

test("a Windows release shows its installer and displays release notes as text", async () => {
  const windows = asset(windowsUrl);
  const release = manifest({ "windows-x86_64-nsis": windows, "windows-x86_64": windows });
  const { heading, info, systems, platforms, notes, notesText } = await render(200, async () => release);
  assert.equal(heading.textContent, "PeerSpec 1.2.3");
  assert.equal(heading.hidden, false);
  assert.equal(info.hidden, true);
  assert.equal(systems.hidden, false);
  assert.deepEqual(platforms.windows.installer, { hidden: false, href: windowsUrl });
  assert.equal(platforms.windows.status.textContent, "x64 · Per-user installer");
  assertUnavailable(platforms.macos, unpublished);
  assertUnavailable(platforms.linux, unpublished);
  assert.equal(notes.hidden, false);
  assert.deepEqual(notesText, { textContent: release.notes });
});

test("desktop installers can be published independently, including alongside a macOS updater archive", async () => {
  const release = manifest({
    "darwin-aarch64": asset(macosUrl.replace(".dmg", ".app.tar.gz")),
    "darwin-aarch64-dmg": asset(macosUrl),
    "linux-x86_64": asset(linuxUrl),
  });
  const { platforms } = await render(200, async () => release);
  assertUnavailable(platforms.windows, unpublished);
  assert.deepEqual(platforms.macos.installer, { hidden: false, href: macosUrl });
  assert.deepEqual(platforms.linux.installer, { hidden: false, href: linuxUrl });
});

test("macOS updater archives and other package formats are not public installers", async () => {
  const release = manifest({
    "darwin-aarch64": asset(macosUrl.replace(".dmg", ".app.tar.gz")),
    "linux-x86_64": asset(linuxUrl.replace(".deb", ".AppImage")),
  });
  const { systems, platforms } = await render(200, async () => release);
  assert.equal(systems.hidden, false);
  assertUnavailable(platforms.macos, unpublished);
  assertUnavailable(platforms.linux, invalidInstaller);
});

test("a valid release with only an updater archive displays the version and one availability message", async () => {
  const release = manifest({ "darwin-aarch64": asset(macosUrl.replace(".dmg", ".app.tar.gz")) });
  const { heading, info, systems, notes } = await render(200, async () => release);
  assert.equal(heading.textContent, "PeerSpec 1.2.3");
  assert.equal(heading.hidden, false);
  assert.equal(info.hidden, false);
  assert.equal(info.textContent, "No public installers are available for this release.");
  assert.equal(systems.hidden, true);
  assert.equal(notes.hidden, false);
});

test("blank release notes stay hidden when an installer is available", async () => {
  const { platforms, notes } = await render(200, async () => ({ ...manifest(), notes: " \n " }));
  assert.equal(platforms.windows.installer.hidden, false);
  assert.equal(notes.hidden, true);
});

const invalidReleases = {
  "unavailable feed": [503],
  "malformed JSON": [200, async () => JSON.parse("invalid json")],
  "missing release version": [200, async () => ({ ...manifest(), version: "" })],
  "prerelease version": [200, async () => ({ ...manifest(), version: "1.2.3-rc.1" })],
  "malformed platforms": [200, async () => ({ ...manifest(), platforms: [] })],
};

for (const [name, args] of Object.entries(invalidReleases)) {
  test(`a failed feed shows only the retry message (${name})`, async () => {
    const { heading, info, systems, notes } = await render(...args);
    assert.equal(heading.hidden, true);
    assert.equal(info.hidden, false);
    assert.equal(info.textContent, "Release information is unavailable. Reload this page to check again.");
    assert.equal(systems.hidden, true);
    assert.equal(notes.hidden, true);
  });
}

const invalidAssets = {
  "missing installer signature": { url: windowsUrl },
  "malformed URL": asset("invalid URL"),
  "different origin": asset(windowsUrl.replace("example.test", "other.test")),
  "URL with credentials": asset(windowsUrl.replace("://", "://user@")),
  "unrelated path": asset(windowsUrl.replace("/releases/", "/releases-old/")),
  "different version": asset(windowsUrl.replace("/1.2.3/", "/1.2.2/")),
  "encoded path separator": asset(new URL("nested%2F" + windowsUrl.split("/").at(-1), releaseDirectory).href),
  "non-installer path": asset(windowsUrl.replace(".exe", ".zip")),
  "URL with a query": asset(windowsUrl + "?file=other.exe"),
  "URL with a fragment": asset(windowsUrl + "#other"),
};

for (const [name, windows] of Object.entries(invalidAssets)) {
  test(`an invalid installer leaves other platforms available (${name})`, async () => {
    const release = manifest({ "windows-x86_64-nsis": windows, "linux-x86_64": asset(linuxUrl) });
    const { heading, platforms } = await render(200, async () => release);
    assert.equal(heading.textContent, "PeerSpec 1.2.3");
    assertUnavailable(platforms.windows, invalidInstaller);
    assert.deepEqual(platforms.linux.installer, { hidden: false, href: linuxUrl });
  });
}
