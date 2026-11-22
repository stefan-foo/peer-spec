// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";

import { endLocalDictation, recognizeLocalDictation } from "../../ipc/dictation";
import { localDictationSupport } from "./localDictation";

vi.mock("../../theme/platform", () => ({ currentPlatform: "windows" }));
vi.mock("../../ipc/dictation", () => ({ recognizeLocalDictation: vi.fn(), endLocalDictation: vi.fn() }));

class Speech {
  static available = vi.fn(() => Promise.resolve("available"));
  static install = vi.fn(() => Promise.resolve(true));
  static starts: Speech[] = [];
  private local = false;
  continuous = false;
  get processLocally() {
    return this.local;
  }
  set processLocally(value: boolean) {
    this.local = value;
  }
  onresult?: (event: { results: { isFinal: boolean; 0: { transcript: string } }[] }) => void;
  onend?: () => void;
  start() {
    Speech.starts.push(this);
  }
  stop() {
    this.onend?.();
  }
  abort() {
    this.onend?.();
  }
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
  Speech.starts = [];
});

it("enables local processing before listening and inserts only final words", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  const support = await localDictationSupport("en-US");
  expect(Speech.available).toHaveBeenCalledWith({ langs: ["en-US"], processLocally: true });
  if (support.kind !== "ready") throw new Error("No local speech");
  const recording = support.start();
  expect(Speech.starts).toHaveLength(1);
  const engine = Speech.starts[0];
  if (!engine) throw new Error("Recognition did not start");
  expect(engine.processLocally).toBe(true);
  expect(engine.continuous).toBe(true);
  engine.onresult?.({
    results: [
      { isFinal: true, 0: { transcript: "Hello" } },
      { isFinal: false, 0: { transcript: "wrong" } },
    ],
  });
  // Continuous recognition sends a cumulative result list for later phrases.
  engine.onresult?.({
    results: [
      { isFinal: true, 0: { transcript: "Hello" } },
      { isFinal: true, 0: { transcript: "again" } },
    ],
  });
  await recording.end(false);
  expect(await recording.result).toBe("Hello again");
  expect(recognizeLocalDictation).not.toHaveBeenCalled();
});

it("requires an explicit language-pack install and offers the installed Windows engine", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  Speech.available.mockResolvedValueOnce("downloadable");
  const support = await localDictationSupport("nl-NL");
  if (support.kind !== "install") throw new Error("No install choice");
  expect(Speech.install).not.toHaveBeenCalled();
  expect(Speech.starts).toHaveLength(0);
  expect(typeof support.windows).toBe("function");
  await support.install();
  expect(Speech.install).toHaveBeenCalledWith({ langs: ["nl-NL"], processLocally: true });
  expect(Speech.starts).toHaveLength(0);
});

it("never starts a browser engine that cannot guarantee local processing", async () => {
  const cloud = vi.fn();
  vi.stubGlobal("SpeechRecognition", cloud);
  vi.mocked(recognizeLocalDictation).mockResolvedValueOnce("offline");
  const support = await localDictationSupport("en-US");
  if (support.kind !== "ready") throw new Error("No Windows speech");
  const recording = support.start();
  expect(await recording.result).toBe("offline");
  const call = vi.mocked(recognizeLocalDictation).mock.calls[0];
  if (!call) throw new Error("Native recognition did not start");
  const [operation, locale] = call;
  expect(locale).toBe("en-US");
  await recording.end(true);
  expect(endLocalDictation).toHaveBeenCalledWith(operation, true);
  expect(cloud).not.toHaveBeenCalled();
});

it("keeps an explicit access denial visible", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  Speech.available.mockRejectedValueOnce(new Error("access denied"));
  await expect(localDictationSupport("en-US")).rejects.toThrow("access denied");
  expect(recognizeLocalDictation).not.toHaveBeenCalled();
});

it("refuses to start if the embedded engine ignores local-only mode", async () => {
  class IgnoresLocalMode extends Speech {
    override get processLocally() {
      return false;
    }
    override set processLocally(value: boolean) {
      expect(value).toBe(true);
    }
  }
  vi.stubGlobal("SpeechRecognition", IgnoresLocalMode);
  const support = await localDictationSupport("en-US");
  if (support.kind !== "ready") throw new Error("No speech constructor");
  expect(() => support.start()).toThrow("On-device speech recognition is unavailable");
  expect(Speech.starts).toHaveLength(0);
});

it("stops stalled capture after one minute and aborts if no final event arrives", async () => {
  vi.useFakeTimers();
  const abort = vi.fn();
  const stop = vi.fn();
  class Stalls extends Speech {
    override abort = abort;
    override stop = stop;
  }
  vi.stubGlobal("SpeechRecognition", Stalls);
  const support = await localDictationSupport("en-US");
  if (support.kind !== "ready") throw new Error("No speech constructor");
  const recording = support.start();
  const ended = expect(recording.result).rejects.toThrow("did not finish");
  vi.advanceTimersByTime(60_000);
  expect(stop).toHaveBeenCalledOnce();
  vi.advanceTimersByTime(5_000);
  expect(abort).toHaveBeenCalledOnce();
  await ended;
  expect(vi.getTimerCount()).toBe(0);
});
