// node drive.mjs <rendererDir> <vendorDir> <large|medium> [runs]
// Starts the server, launches an already installed Chrome headless (CHROME overrides its path; nothing is
// downloaded), drives it over the DevTools protocol (Node's built-in WebSocket), runs harness.__run and prints the
// median timings in milliseconds. WARM=1 renders a one-diagram document first, so Mermaid is already loaded.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { start } from "./server.mjs";

const [rendererDir, vendorDir, documentName = "large", runs = "3"] = process.argv.slice(2);
const port = 18000 + Math.floor(Math.random() * 1000);
const debugPort = port + 1000;
const server = await start(rendererDir, vendorDir, port);
const chromePath = process.env.CHROME || "C:/Program Files/Google/Chrome/Application/chrome.exe";
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "psperf-"));

async function once() {
  const chrome = spawn(chromePath, ["--headless=new", `--remote-debugging-port=${debugPort}`, `--user-data-dir=${profile}`,
    "--window-size=1400,1000", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "about:blank"], { stdio: "ignore" });
  let version = null;
  for (let attempt = 0; attempt < 100 && version === null; attempt++) {
    try { version = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json(); } catch { await new Promise(r => setTimeout(r, 100)); }
  }
  const page = version.find(target => target.type === "page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise(resolve => socket.addEventListener("open", resolve));
  let id = 0;
  const waiting = new Map();
  const consoleErrors = [];
  socket.addEventListener("message", event => {
    const message = JSON.parse(event.data);
    if (message.id && waiting.has(message.id)) { waiting.get(message.id)(message); waiting.delete(message.id); }
    if (message.method === "Runtime.exceptionThrown") consoleErrors.push(message.params.exceptionDetails.text);
  });
  const send = (method, params = {}) => new Promise(resolve => { const n = ++id; waiting.set(n, resolve); socket.send(JSON.stringify({ id: n, method, params })); });
  await send("Runtime.enable");
  await send("Page.enable");
  await send("Page.navigate", { url: `http://127.0.0.1:${port}/harness.html${process.env.WARM ? "#warm" : ""}` });
  await new Promise(r => setTimeout(r, 1500));
  const evaluation = await send("Runtime.evaluate", { expression: `__run(${JSON.stringify(documentName)})`, awaitPromise: true, returnByValue: true, timeout: 900000 });
  chrome.kill();
  await new Promise(r => setTimeout(r, 500));
  if (evaluation.result.exceptionDetails) return { error: evaluation.result.exceptionDetails };
  return evaluation.result.result.value;
}

const results = [];
for (let run = 0; run < Number(runs); run++) results.push(await once());
server.close();
const keys = Object.keys(results[0]).filter(key => typeof results[0][key] === "number");
const median = values => values.slice().sort((a, b) => a - b)[Math.floor(values.length / 2)];
const summary = Object.fromEntries(keys.map(key => [key, Math.round(median(results.map(result => result[key])))]));
console.log(JSON.stringify({ documentName, summary, runs: results.map(r => ({ ...r, long: r.long })) }, null, 1));
