// Chrome DevTools protocol client over Node's built-in WebSocket: one connection to the browser
// endpoint, with flattened sessions for each attached target. No dependencies.

/** A protocol error answered by the browser, or a closed connection. */
export class CdpError extends Error {}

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
      for (const { reject, method } of this.#pending.values()) {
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
      this.#pending.set(id, { resolve, reject, method });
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
      if (message.error) {
        pending.reject(new CdpError(`${pending.method}: ${message.error.message}`));
      } else {
        pending.resolve(message.result);
      }
      return;
    }
    for (const listener of this.#listeners) listener(message.method, message.params, message.sessionId);
  }
}

/** Reads a JSON document of the DevTools HTTP endpoint on 127.0.0.1:`port`. */
export async function fetchJson(port, path) {
  const response = await fetch(`http://127.0.0.1:${port}${path}`);
  if (!response.ok) throw new CdpError(`GET ${path} answered ${response.status}.`);
  return response.json();
}
