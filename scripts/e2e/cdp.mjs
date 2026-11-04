// Chrome DevTools protocol client over Node's built-in WebSocket: one connection to the browser
// endpoint, with flattened sessions for each attached target. No dependencies.

/** A protocol error answered by the browser, a command left unanswered, or a closed connection. */
export class CdpError extends Error {}

/**
 * How long a command may wait for its answer. Evaluations that await page promises, input that
 * waits for the renderer and screenshots that wait for a frame all answer well within it; a
 * command that does not is reported by name instead of hanging the run.
 */
const COMMAND_TIMEOUT_MS = 30_000;

/** One WebSocket connection to Chromium's browser endpoint (`/json/version`). */
export class CdpConnection {
  #socket;
  #nextId = 1;
  #pending = new Map();
  #listeners = new Set();

  constructor(socket) {
    this.#socket = socket;
    socket.addEventListener("message", (event) => this.#receive(JSON.parse(event.data)));
    socket.addEventListener("close", () => {
      for (const { reject, method, timer } of this.#pending.values()) {
        clearTimeout(timer);
        reject(new CdpError(`The DevTools connection closed before ${method} was answered.`));
      }
      this.#pending.clear();
    });
  }

  /** Opens the browser-level WebSocket of the DevTools server on 127.0.0.1:`port`. */
  static async connect(port) {
    const version = await fetchJson(port, "/json/version");
    const socket = new WebSocket(version.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", () => reject(new CdpError("Could not open the DevTools WebSocket.")), {
        once: true,
      });
    });
    return new CdpConnection(socket);
  }

  /** Sends `method` to the browser, or to the target of `sessionId`, and returns its result. */
  send(method, params = {}, sessionId = undefined) {
    const id = this.#nextId++;
    const message = { id, method, params };
    if (sessionId !== undefined) message.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        reject(new CdpError(`${method} was not answered within ${COMMAND_TIMEOUT_MS} ms.`));
      }, COMMAND_TIMEOUT_MS);
      this.#pending.set(id, { resolve, reject, method, timer, sessionId });
      this.#socket.send(JSON.stringify(message));
    });
  }

  /** Calls `listener(method, params, sessionId)` for every event; returns a function that stops it. */
  onEvent(listener) {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  close() {
    this.#socket.close();
  }

  #receive(message) {
    if (message.id !== undefined) {
      const pending = this.#pending.get(message.id);
      if (pending === undefined) return;
      this.#pending.delete(message.id);
      clearTimeout(pending.timer);
      if (message.error) {
        pending.reject(new CdpError(`${pending.method}: ${message.error.message}`));
      } else {
        pending.resolve(message.result);
      }
      return;
    }
    if (message.method === "Target.detachedFromTarget") this.#rejectSession(message.params.sessionId);
    for (const listener of this.#listeners) listener(message.method, message.params, message.sessionId);
  }

  /** A detached session never answers what it was still asked (a frame that reloaded in another process). */
  #rejectSession(sessionId) {
    for (const [id, { reject, method, timer, sessionId: target }] of this.#pending) {
      if (target !== sessionId) continue;
      clearTimeout(timer);
      this.#pending.delete(id);
      reject(new CdpError(`${method}: its session detached before answering.`));
    }
  }
}

/** Reads a JSON document of the DevTools HTTP endpoint on 127.0.0.1:`port`. */
export async function fetchJson(port, path) {
  const response = await fetch(`http://127.0.0.1:${port}${path}`);
  if (!response.ok) throw new CdpError(`GET ${path} answered ${response.status}.`);
  return response.json();
}
