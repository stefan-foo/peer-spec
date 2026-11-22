import { call } from "./host";

/** The language of a usable installed Windows dictation grammar, checked without recording. */
export function availableWindowsDictationLanguage(language: string): Promise<string | null> {
  return call("available_windows_dictation_language", { language });
}

/** Starts the calling window's offline microphone session and resolves with its final transcript. */
export function recognizeLocalDictation(operationId: string, language: string): Promise<string> {
  return call("recognize_local_dictation", { operation_id: operationId, language });
}

/** Stops microphone capture, finalizing the transcript or discarding it when leaving the composer. */
export function endLocalDictation(operationId: string, discard: boolean): Promise<void> {
  return call("end_local_dictation", { operation_id: operationId, discard });
}
