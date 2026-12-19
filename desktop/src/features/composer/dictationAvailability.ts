import { useSyncExternalStore } from "react";

import { describeFailure } from "../../ipc/host";
import { type DictationSupport, localDictationSupport } from "./localDictation";

/** All composers and General settings in a window share the read of its local recognizers and pack. */
interface Availability {
  language: string;
  support: DictationSupport | null;
  checking: boolean;
  installStartedAt: number | null;
  failure: string | null;
}

const listeners = new Set<() => void>();
let downloadCheck: number | undefined;
let state: Availability = {
  language: "",
  support: null,
  checking: false,
  installStartedAt: null,
  failure: null,
};
const snapshot = () => state;

function update(patch: Partial<Availability>) {
  state = { ...state, ...patch };
  window.clearTimeout(downloadCheck);
  if (
    listeners.size > 0 &&
    !state.checking &&
    state.installStartedAt === null &&
    state.support?.pack === "downloading"
  )
    downloadCheck = window.setTimeout(refresh, 5_000);
  for (const listener of listeners) listener();
}

/** Reads installed languages only. Capture and installation are separate, explicit actions. */
export async function checkDictation(): Promise<void> {
  const language = navigator.language;
  if (state.language === language && (state.checking || state.installStartedAt !== null)) return;
  update({
    language,
    checking: true,
    installStartedAt: null,
    support: state.language === language ? state.support : null,
    failure: null,
  });
  const check = state;
  try {
    const support = await localDictationSupport(language);
    if (state === check) update({ support, checking: false });
  } catch (error) {
    if (state === check) update({ support: null, checking: false, failure: describeFailure(error) });
  }
}

/** Requests the browser pack for the displayed language under the Settings button's user activation. */
export async function installDictationPack(): Promise<void> {
  const pack = state.support?.pack;
  if (state.installStartedAt !== null || state.checking || typeof pack !== "object") return;
  update({ installStartedAt: Date.now(), failure: null });
  const request = state;
  try {
    if (!(await pack.install())) throw new Error("The speech pack could not be installed.");
  } catch (error) {
    if (state === request) update({ installStartedAt: null, failure: describeFailure(error) });
    return;
  }
  if (state === request) {
    update({ installStartedAt: null });
    await checkDictation();
  }
}

function refresh() {
  void checkDictation();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (listeners.size === 1) {
    window.addEventListener("focus", refresh);
    window.addEventListener("languagechange", refresh);
    refresh();
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      window.clearTimeout(downloadCheck);
      window.removeEventListener("focus", refresh);
      window.removeEventListener("languagechange", refresh);
    }
  };
}

export function useDictationAvailability(): Availability {
  return useSyncExternalStore(subscribe, snapshot);
}
