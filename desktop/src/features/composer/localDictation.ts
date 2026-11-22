import {
  availableWindowsDictationLanguage,
  endLocalDictation,
  recognizeLocalDictation,
} from "../../ipc/dictation";
import { describeFailure } from "../../ipc/host";
import { currentPlatform } from "../../theme/platform";

type SpeechOptions = { langs: string[]; processLocally: true };
type SpeechResult = { isFinal: boolean; 0?: { transcript: string } };

interface LocalRecognition {
  processLocally: boolean;
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((event: { results: ArrayLike<SpeechResult> }) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

interface SpeechConstructor {
  new (): LocalRecognition;
  available?: (options: SpeechOptions) => Promise<string>;
  install?: (options: SpeechOptions) => Promise<boolean>;
}

export interface DictationRecording {
  result: Promise<string>;
  end: (discard: boolean) => Promise<void>;
}

export interface DictationSupport {
  recognizer: { source: "browser" | "windows"; language: string; start: () => DictationRecording } | null;
  pack: "installed" | "downloading" | "unavailable" | { install: () => Promise<boolean> };
  windowsFailure: string | null;
}

/** Some embedded engines expose the property but ignore it. Read it back before trusting local mode. */
function enableLocalMode(recognition: LocalRecognition): boolean {
  try {
    recognition.processLocally = true;
  } catch (error) {
    if (error instanceof TypeError || (error instanceof DOMException && error.name === "NotSupportedError"))
      return false;
    throw error;
  }
  return Object.is(true, recognition.processLocally);
}

function browserRecording(recognition: LocalRecognition, language: string): DictationRecording {
  recognition.lang = language;
  recognition.continuous = true;
  recognition.interimResults = false;
  if (!enableLocalMode(recognition)) throw new Error("On-device speech recognition is unavailable.");
  let end!: (discard: boolean) => void;
  const result = new Promise<string>((resolve, reject) => {
    let transcript = "";
    let finished = false;
    let finalizing: number | undefined;
    const deadline = window.setTimeout(() => {
      end(false);
    }, 60_000);
    const settle = (error?: Error) => {
      if (finished) return;
      finished = true;
      window.clearTimeout(deadline);
      window.clearTimeout(finalizing);
      recognition.onend = null;
      recognition.onerror = null;
      recognition.onresult = null;
      if (error) reject(error);
      else resolve(transcript);
    };
    end = (discard) => {
      if (finished) return;
      try {
        if (discard) {
          transcript = "";
          settle();
          recognition.abort();
        } else if (finalizing === undefined) {
          finalizing = window.setTimeout(() => {
            settle(new Error("On-device dictation did not finish. Try dictating again."));
            recognition.abort();
          }, 5_000);
          recognition.stop();
        }
      } catch (error) {
        settle(error instanceof Error ? error : new Error("On-device dictation could not stop."));
      }
    };
    recognition.onresult = (event) => {
      transcript = Array.from(event.results)
        .filter((result) => result.isFinal)
        .map((result) => result[0]?.transcript.trim())
        .filter(Boolean)
        .join(" ");
    };
    recognition.onend = () => {
      settle();
    };
    recognition.onerror = ({ error }) => {
      if (error === "no-speech") settle();
      else if (error === "not-allowed" || error === "service-not-allowed")
        settle(
          new Error("Microphone or on-device speech access was denied. Check your microphone permissions."),
        );
      else if (error === "audio-capture")
        settle(new Error("No microphone is available. Check the input device."));
      else settle(new Error("On-device dictation failed (" + error + ")."));
    };
    try {
      recognition.start();
    } catch (error) {
      settle(error instanceof Error ? error : new Error("On-device dictation could not start."));
    }
  });
  return {
    result,
    end: (discard) => {
      end(discard);
      return Promise.resolve();
    },
  };
}

export async function localDictationSupport(language: string): Promise<DictationSupport> {
  const host = window as Window & {
    SpeechRecognition?: SpeechConstructor;
    webkitSpeechRecognition?: SpeechConstructor;
  };
  let pack: DictationSupport["pack"] = "unavailable";
  const api = host.SpeechRecognition ?? host.webkitSpeechRecognition;
  if (api?.available && "processLocally" in api.prototype) {
    const options: SpeechOptions = { langs: [language], processLocally: true };
    let availability: string;
    try {
      availability = await api.available(options);
      if (["available", "downloadable", "downloading"].includes(availability) && !enableLocalMode(new api()))
        availability = "unavailable";
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "NotSupportedError")) throw error;
      availability = "unavailable";
    }
    if (availability === "available")
      return {
        recognizer: { source: "browser", language, start: () => browserRecording(new api(), language) },
        pack: "installed",
        windowsFailure: null,
      };
    if (availability === "downloadable") {
      if (api.install) {
        const install = api.install.bind(api);
        pack = { install: () => install(options) };
      }
    } else if (availability === "downloading") pack = "downloading";
    else if (availability !== "unavailable")
      throw new Error("Could not determine on-device speech availability.");
  }
  if (currentPlatform === "windows") {
    try {
      const installed = await availableWindowsDictationLanguage(language);
      if (installed !== null) {
        const start = () => {
          const id = crypto.randomUUID();
          return {
            result: recognizeLocalDictation(id, installed),
            end: (discard: boolean) => endLocalDictation(id, discard),
          };
        };
        return { recognizer: { source: "windows", language: installed, start }, pack, windowsFailure: null };
      }
    } catch (error) {
      return { recognizer: null, pack, windowsFailure: describeFailure(error) };
    }
  }
  return { recognizer: null, pack, windowsFailure: null };
}
