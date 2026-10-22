// Steps for scenarios whose clicks would make the host start another application (a browser, an editor, the
// default application of a file): the commands are stubbed in the page and what reached them is recorded.

import { StepFailure } from "../window.mjs";

/** Tauri's isolation frame: every invoke passes through it as plain text before it is encrypted. */
export const ISOLATION_FRAME = "iframe#__tauri_isolation__";
export const EXTERNAL_COMMANDS = ["open_external_link", "open_document_externally"];
/** The stubbed `open_reference` answer: a file the host would open in an editor; nothing starts. */
const STUB_REFERENCE_TARGET = { OpenInEditor: { path: "README.md", line: 1 } };

/**
 * Keeps the commands that start another application from running and records what they were sent.
 * Tauri's invoke cannot be replaced (it is a read-only property), so the page's `fetch` answers
 * their IPC requests with null, and the isolation frame, which receives each invoke before it
 * encrypts it, records the command and its arguments.
 */
export async function stubExternalCommands(window, names = EXTERNAL_COMMANDS) {
  const commands = JSON.stringify(names);
  const stubbed = await window.evaluate(`(() => {
    const original = window.fetch;
    const wrapper = function (input, init) {
      const url = String(input instanceof Request ? input.url : input);
      if (${commands}.some((command) => url === "http://ipc.localhost/" + command)) {
        // open_reference answers a typed target (the reader reads it); the others' answers are not read.
        const body = url.endsWith("/open_reference") ? ${JSON.stringify(JSON.stringify(STUB_REFERENCE_TARGET))} : "null";
        return Promise.resolve(new Response(body, { status: 200, headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } }));
      }
      return original.apply(this, arguments);
    };
    window.fetch = wrapper;
    return window.fetch === wrapper;
  })()`);
  const recording = await window.evaluateInFrame(ISOLATION_FRAME, `(() => {
    window.__e2eInvocations ??= [];
    window.addEventListener("message", (event) => {
      const message = event.data;
      if (message !== null && typeof message === "object" && ${commands}.includes(message.cmd)) {
        window.__e2eInvocations.push({ command: message.cmd, args: message.payload });
      }
    });
    return true;
  })()`);
  if (!stubbed || !recording) {
    throw new StepFailure("The external commands cannot be stubbed and observed, so they would launch another application.");
  }
}

/** The commands recorded so far, each `{ command, args }`. */
export const invocations = (window) => window.evaluateInFrame(ISOLATION_FRAME, "window.__e2eInvocations");
