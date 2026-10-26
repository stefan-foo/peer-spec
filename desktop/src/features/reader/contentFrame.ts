import rendererProtocol from "../../../../renderer/protocol.json";
import type { FrameMessage } from "../../generated/bindings";

/**
 * Messaging with the sandboxed content frame (SPEC-008 design §7.3). The frame runs the shared
 * renderer behind `renderer/hosts/tauri.js`; this side sends `call` envelopes of
 * `renderer/protocol.json` and receives the frame's envelopes. It holds no protocol rules: it
 * checks only that an envelope came from its frame's window, and the core judges the rest
 * (`check`, the `check_frame_message` command). Rejections and blocked loads become diagnostics.
 */

const versionKey = rendererProtocol.frame.versionKey;
const protocolVersion = rendererProtocol.protocolVersion;

/** What the frame reported or what went wrong, for the reader to show. */
export interface FrameDiagnostic {
  kind: "rejected" | "blocked" | "failed";
  message: string;
}

/** What a {@link ContentFrameChannel} tells its owner. */
export interface ContentFrameEvents {
  /** The frame's scripts loaded and it sees no Tauri bridge; calls can be sent. */
  ready: () => void;
  /** A renderer message of the current generation that the core accepted. */
  rendererMessage: (name: string, payload: unknown) => void;
  diagnostic: (diagnostic: FrameDiagnostic) => void;
}

/** The core's verdict on an envelope, for the generation the window shows. */
export type FrameMessageCheck = (message: unknown, generation: string) => Promise<FrameMessage>;

interface PendingCall {
  name: string;
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
}

function field(envelope: unknown, name: string): unknown {
  return typeof envelope === "object" && envelope !== null
    ? (envelope as Record<string, unknown>)[name]
    : undefined;
}

/**
 * The frames of every live channel. All of them post to this one window (the document and each
 * message of an open discussion card), so a channel leaves its siblings' envelopes to them.
 */
const liveFrames = new Set<() => Window | null>();

/**
 * The windows of every channel's frame, kept after the frame is closed or replaced: it can still have
 * envelopes in flight, which belong to no live channel but are not foreign.
 */
const openedFrames = new WeakSet<MessageEventSource>();

/**
 * The windows of design frames. A design frame posts its own protocol to this window, which the
 * design surface checks with the core; the document channels leave those envelopes alone.
 */
const designFrames = new WeakSet<MessageEventSource>();

/** Records `frame` as a design frame, whose envelopes no document channel judges. */
export function markDesignFrame(frame: Window): void {
  designFrames.add(frame);
}

function isContentFrame(source: MessageEventSource | null): boolean {
  if (source === null) return false;
  if (openedFrames.has(source) || designFrames.has(source)) return true;
  for (const frame of liveFrames) {
    if (frame() === source) return true;
  }
  return false;
}

/** One content frame's message channel; dispose it with the frame. */
export class ContentFrameChannel {
  private readonly frame: () => Window | null;
  private readonly check: FrameMessageCheck;
  private readonly events: ContentFrameEvents;
  private readonly pending = new Map<number, PendingCall>();
  private nextCallId = 1;
  private nextGeneration = 1;
  /** The renderer generation the window shows; renderer messages for others are superseded. */
  generation = "0";

  constructor(frame: () => Window | null, check: FrameMessageCheck, events: ContentFrameEvents) {
    this.frame = frame;
    this.check = check;
    this.events = events;
    liveFrames.add(frame);
    const opened = frame();
    if (opened !== null) openedFrames.add(opened);
  }

  /** Starts a new renderer generation and returns it, for a `render` call. */
  beginGeneration(): string {
    this.generation = String(this.nextGeneration++);
    return this.generation;
  }

  /** Calls host message `name` of the protocol in the frame; settles with the function's result. */
  call(name: string, args: Record<string, unknown>): Promise<unknown> {
    const target = this.frame();
    if (target === null) {
      return Promise.reject(new Error("The document view is not loaded."));
    }
    const id = this.nextCallId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { name, resolve, reject });
      // An opaque-origin frame cannot be named as a target origin; `source` checks protect replies.
      target.postMessage({ [versionKey]: protocolVersion, kind: "call", id, name, arguments: args }, "*");
    });
  }

  /** Handles one `message` event of the window. Messages of other windows that are not envelopes are ignored. */
  async receive(event: MessageEvent): Promise<void> {
    // A window that no longer exists (a frame removed after it posted) has no source to judge, and
    // nothing of it is processed; the reader re-renders cards and message frames routinely.
    if (event.source === null) return;
    const fromFrame = event.source === this.frame();
    if (!fromFrame) {
      // Tauri's isolation frame also posts to this window; only an envelope is ours to judge, and
      // another content frame's envelope belongs to that frame's channel.
      if (field(event.data, versionKey) !== undefined && !isContentFrame(event.source)) {
        this.events.diagnostic({
          kind: "rejected",
          message: "A message that did not come from the document view was rejected.",
        });
      }
      return;
    }
    // The frame element can be replaced under one channel; remember each window it showed.
    openedFrames.add(event.source);
    const generation = this.generation;
    let verdict: FrameMessage;
    try {
      verdict = await this.check(event.data, generation);
    } catch (error: unknown) {
      this.events.diagnostic({
        kind: "failed",
        message: `A document view message could not be checked: ${String(error)}`,
      });
      return;
    }
    if (verdict === "Ready") {
      this.events.ready();
    } else if ("CallResult" in verdict) {
      this.settle(verdict.CallResult.id, verdict.CallResult.ok, event.data);
    } else if ("RendererMessage" in verdict) {
      this.events.rendererMessage(verdict.RendererMessage.name, field(event.data, "payload"));
    } else if ("Violation" in verdict) {
      const { directive, blocked_uri } = verdict.Violation;
      this.events.diagnostic({
        kind: "blocked",
        message: `The document view blocked ${blocked_uri === "" ? "content" : blocked_uri} (${directive}).`,
      });
    } else if ("Rejected" in verdict) {
      const { name, reason } = verdict.Rejected;
      this.events.diagnostic({
        kind: "rejected",
        message: `A ${name ?? "document view"} message was rejected: ${reason}.`,
      });
      if (name !== null) {
        // Also on the renderer console, as the native reader does (S-10).
        this.call("reportRejectedMessage", { name, reason }).catch(() => undefined);
      }
    }
    // A superseded message belongs to an earlier render and needs nothing.
  }

  /** Rejects every call still waiting for the frame. */
  dispose(): void {
    liveFrames.delete(this.frame);
    for (const pending of this.pending.values()) {
      pending.reject(new Error("The document view closed."));
    }
    this.pending.clear();
  }

  private settle(id: number, ok: boolean, envelope: unknown): void {
    const pending = this.pending.get(id);
    if (pending === undefined) {
      this.events.diagnostic({
        kind: "rejected",
        message: `The document view answered a call it was not sent (${String(id)}).`,
      });
      return;
    }
    this.pending.delete(id);
    if (ok) {
      pending.resolve(field(envelope, "value"));
    } else {
      pending.reject(new Error(`${pending.name}: ${String(field(envelope, "error"))}`));
    }
  }
}
