// Render the production styles in an installed Chrome, with no downloads or app state.
// CHROME overrides the platform path. This checks colours, not the native window's layout.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const chrome = process.env.CHROME || (process.platform === "darwin"
  ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  : process.platform === "win32" ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : "google-chrome");
const temporary = mkdtempSync(join(tmpdir(), "peerspec-reader-appearance-"));
const read = (path) => readFileSync(join(root, path), "utf8");

// Runs in the browser: resolve the real cascade, including host overrides and accessibility media queries.
function checkAppearance() {
  const failures = [];
  const check = (ok, message) => { if (!ok) failures.push(message); };
  const context = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgb = (colour) => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = colour;
    context.fillRect(0, 0, 1, 1);
    const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
    return [red, green, blue, alpha / 255];
  };
  const luminance = (colour) => rgb(colour).slice(0, 3).reduce((sum, channel, index) => {
    const value = channel / 255;
    return sum + (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4) * [0.2126, 0.7152, 0.0722][index];
  }, 0);
  const contrast = (foreground, background) => {
    const values = [luminance(foreground), luminance(background)].sort((a, b) => b - a);
    return (values[0] + 0.05) / (values[1] + 0.05);
  };
  const colour = (selector) => getComputedStyle(document.querySelector(selector)).color;
  const increasedContrast = matchMedia("(prefers-contrast: more), (forced-colors: active)").matches;
  const samples = [];
  for (const appearance of ["dark", "light", "dark"]) {
    document.documentElement.style.colorScheme = appearance;
    const background = getComputedStyle(document.body).backgroundColor;
    // Resolve CanvasText through a real element to compare against the engine's system colour.
    const system = colour("#system");
    if (!increasedContrast && appearance === "dark") {
      check(luminance(colour("p")) < luminance(colour("h1")), "Headings must be brighter than prose");
      check(luminance(colour("h1")) < luminance(system), "Headings must remain softer than system white");
      check(contrast(colour("p"), background) >= 7, "Dark prose must retain enhanced contrast");
    }
    if (appearance === "light" || increasedContrast) {
      check(colour("p") === system, "Light and increased-contrast prose must retain the system text colour");
    }
    for (const selector of ["p", "h1", "li", "td", "blockquote", "p code", "pre code", ".hljs-keyword", ".hljs-comment"]) {
      const element = document.querySelector(selector);
      // Composite every ancestor fill, including translucent code/table backgrounds.
      let canvas = [255, 255, 255];
      const ancestors = [];
      for (let node = element; node; node = node.parentElement) ancestors.unshift(node);
      for (const node of ancestors) {
        const channels = rgb(getComputedStyle(node).backgroundColor);
        const alpha = channels[3] ?? 1;
        canvas = canvas.map((channel, index) => channels[index] * alpha + channel * (1 - alpha));
      }
      const foreground = rgb(colour(selector));
      const alpha = foreground[3] ?? 1;
      const opaqueText = canvas.map((channel, index) => foreground[index] * alpha + channel * (1 - alpha));
      const ratio = contrast(`rgb(${opaqueText.join(",")})`, `rgb(${canvas.join(",")})`);
      check(ratio >= 4.5, `${appearance} ${selector} contrast ${ratio.toFixed(2)} is below 4.5`);
    }
    samples.push({ appearance, body: colour("p"), heading: colour("h1"), code: colour("pre code") });
  }
  document.body.innerHTML = `<pre id="result">${JSON.stringify({ failures, increasedContrast, samples })}</pre>`;
}

try {
  for (const host of ["native", "tauri"]) {
    const hostStyles = host === "tauri" ? read("renderer/hosts/tauri.html").match(/<style>([\s\S]*?)<\/style>/)[1] : "";
    const html = `<!doctype html><html><head><meta charset="utf-8"><style>${read("vendor/renderer/vendor/highlight.css")}\n${read("renderer/reader.css")}\n${hostStyles}</style></head>
      <body><main id="document"><h1>Reading a specification</h1><p>Prose with <code>inline code</code>.</p>
      <ul><li>A list item</li></ul><blockquote>A quoted passage</blockquote><table><tr><td>A table cell</td></tr></table>
      <pre><code class="hljs">Code <span class="hljs-keyword">const</span> <span class="hljs-comment">// comment</span></code></pre>
      <span id="system" style="color:CanvasText">System text</span></main><script>(${checkAppearance})();</script></body></html>`;
    const fixture = join(temporary, `${host}.html`);
    writeFileSync(fixture, html);
    for (const flag of [[], ["--force-dark-mode"], ["--force-high-contrast"]]) {
      const output = execFileSync(chrome, ["--headless=new", "--no-first-run", "--no-default-browser-check",
        `--user-data-dir=${join(temporary, "profile")}`, ...flag, "--dump-dom", pathToFileURL(fixture).href],
      { encoding: "utf8", timeout: 30_000, stdio: ["ignore", "pipe", "pipe"] });
      const result = JSON.parse(output.match(/<pre id="result">([^<]+)<\/pre>/)?.[1] ?? "null");
      assert.ok(result, "The browser did not complete the appearance checks");
      assert.deepEqual(result.failures, [], `${host}, ${flag[0] ?? "system light"}`);
      if (flag[0] === "--force-high-contrast") assert.equal(result.increasedContrast, true);
      console.log(`${host}, ${flag[0] ?? "system light"}: passed ${JSON.stringify(result.samples)}`);
    }
  }
} finally {
  rmSync(temporary, { recursive: true, force: true });
}
