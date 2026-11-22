import { endLocalDictation, recognizeLocalDictation } from "../../ipc/dictation";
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

export type DictationSupport =
  | { kind: "ready"; start: () => DictationRecording }
  | { kind: "install"; install: () => Promise<boolean>; windows: (() => DictationRecording) | null }
  | { kind: "downloading"; windows: (() => DictationRecording) | null };

function browserRecording(recognition: LocalRecognition, language: string): DictationRecording {
  recognition.lang = language;
  recognition.continuous = false;
  recognition.interimResults = false;
  recognition.processLocally = true;
  // Read the host getter back: an embedded recognizer may reject the requested mode.
  if (!Object.is(true, recognition.processLocally))
    throw new Error("On-device speech recognition is unavailable.");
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
  const windows =
    currentPlatform === "windows"
      ? () => {
          const id = crypto.randomUUID();
          return {
            result: recognizeLocalDictation(id, language),
            end: (discard: boolean) => endLocalDictation(id, discard),
          };
        }
      : null;
  const api = host.SpeechRecognition ?? host.webkitSpeechRecognition;
  if (api?.available && api.install && "processLocally" in api.prototype) {
    const options: SpeechOptions = { langs: [language], processLocally: true };
    let availability: string;
    try {
      availability = await api.available(options);
    } catch (error) {
      if (windows && error instanceof DOMException && error.name === "NotSupportedError")
        return { kind: "ready", start: windows };
      throw error;
    }
    if (availability === "available")
      return { kind: "ready", start: () => browserRecording(new api(), language) };
    if (availability === "downloadable") {
      const install = api.install.bind(api);
      return { kind: "install", install: () => install(options), windows };
    }
    if (availability === "downloading") return { kind: "downloading", windows };
    if (availability !== "unavailable") throw new Error("Could not determine on-device speech availability.");
  }
  if (windows) return { kind: "ready", start: windows };
  throw new Error("On-device dictation is unavailable for " + language + " on this device.");
}
