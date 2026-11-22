// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";

import {
  availableWindowsDictationLanguage,
  endLocalDictation,
  recognizeLocalDictation,
} from "../../ipc/dictation";
import { localDictationSupport } from "./localDictation";

vi.mock("../../theme/platform", () => ({ currentPlatform: "windows" }));
vi.mock("../../ipc/dictation", () => ({
  availableWindowsDictationLanguage: vi.fn().mockResolvedValue(null),
  recognizeLocalDictation: vi.fn(),
  endLocalDictation: vi.fn(),
}));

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
  if (!support.recognizer) throw new Error("No local speech");
  const recording = support.recognizer.start();
  expect(availableWindowsDictationLanguage).not.toHaveBeenCalled();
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

it("keeps the microphone unavailable until a pack or a matching Windows engine is installed", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  Speech.available.mockResolvedValueOnce("downloadable");
  const support = await localDictationSupport("nl-NL");
  if (typeof support.pack !== "object") throw new Error("No install choice");
  expect(Speech.install).not.toHaveBeenCalled();
  expect(Speech.starts).toHaveLength(0);
  expect(support.recognizer).toBeNull();
  await support.pack.install();
  expect(Speech.install).toHaveBeenCalledWith({ langs: ["nl-NL"], processLocally: true });
  expect(Speech.starts).toHaveLength(0);
});

it("never starts a browser engine that cannot guarantee local processing", async () => {
  const cloud = vi.fn();
  vi.stubGlobal("SpeechRecognition", cloud);
  vi.mocked(recognizeLocalDictation).mockResolvedValueOnce("offline");
  vi.mocked(availableWindowsDictationLanguage).mockResolvedValueOnce("en-US");
  const support = await localDictationSupport("en-001");
  expect(availableWindowsDictationLanguage).toHaveBeenCalledWith("en-001");
  expect(support.recognizer).toMatchObject({ source: "windows", language: "en-US" });
  if (!support.recognizer) throw new Error("No Windows speech");
  expect(recognizeLocalDictation).not.toHaveBeenCalled();
  const recording = support.recognizer.start();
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

it("keeps dictation available through an installed Windows language while the browser pack is optional", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  Speech.available.mockResolvedValueOnce("downloadable");
  vi.mocked(availableWindowsDictationLanguage).mockResolvedValueOnce("en-US");
  const support = await localDictationSupport("en-001");
  expect(support.recognizer).toMatchObject({ source: "windows", language: "en-US" });
  expect(typeof support.pack).toBe("object");
  expect(recognizeLocalDictation).not.toHaveBeenCalled();
  expect(Speech.install).not.toHaveBeenCalled();
});

it("keeps the available pack installation actionable when Windows discovery fails", async () => {
  vi.stubGlobal("SpeechRecognition", Speech);
  Speech.available.mockResolvedValueOnce("downloadable");
  vi.mocked(availableWindowsDictationLanguage).mockRejectedValueOnce(
    new Error("Could not read installed languages."),
  );
  const support = await localDictationSupport("en-001");
  expect(support.windowsFailure).toBe("Could not read installed languages.");
  expect(support.recognizer).toBeNull();
  expect(typeof support.pack).toBe("object");
});

it("rejects an available browser pack whose engine ignores local-only mode, checking installed Windows speech instead", async () => {
  class IgnoresLocalMode extends Speech {
    override get processLocally() {
      return false;
    }
    override set processLocally(value: boolean) {
      expect(value).toBe(true);
    }
  }
  vi.stubGlobal("SpeechRecognition", IgnoresLocalMode);
  const unavailable = await localDictationSupport("en-US");
  expect(unavailable.recognizer).toBeNull();
  Speech.available.mockResolvedValueOnce("downloadable");
  const unusablePack = await localDictationSupport("en-US");
  expect(unusablePack.pack).toBe("unavailable");
  expect(Speech.install).not.toHaveBeenCalled();
  vi.mocked(availableWindowsDictationLanguage).mockResolvedValueOnce("en-US");
  const available = await localDictationSupport("en-001");
  expect(available.recognizer).toMatchObject({ source: "windows", language: "en-US" });
  expect(Speech.starts).toHaveLength(0);
  expect(recognizeLocalDictation).not.toHaveBeenCalled();
});

it("verifies the recording instance's local-only mode again before capturing", async () => {
  let acceptsLocal = true;
  class ChangesMode extends Speech {
    override get processLocally() {
      return acceptsLocal && super.processLocally;
    }
    override set processLocally(value: boolean) {
      super.processLocally = value;
    }
  }
  vi.stubGlobal("SpeechRecognition", ChangesMode);
  const support = await localDictationSupport("en-US");
  if (!support.recognizer) throw new Error("No speech constructor");
  acceptsLocal = false;
  expect(() => support.recognizer?.start()).toThrow("On-device speech recognition is unavailable");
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
  if (!support.recognizer) throw new Error("No speech constructor");
  const recording = support.recognizer.start();
  const ended = expect(recording.result).rejects.toThrow("did not finish");
  vi.advanceTimersByTime(60_000);
  expect(stop).toHaveBeenCalledOnce();
  vi.advanceTimersByTime(5_000);
  expect(abort).toHaveBeenCalledOnce();
  await ended;
  expect(vi.getTimerCount()).toBe(0);
});
