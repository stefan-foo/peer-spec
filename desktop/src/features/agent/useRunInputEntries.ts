import { useCallback, useRef, useState } from "react";

import { agentRunInputEntry } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";

/** The text of a run's untrusted input entries, loaded one at a time when the person asks for it. */
export interface RunInputEntries {
  /** Entry names to their text, for the entries loaded so far. */
  texts: ReadonlyMap<string, string>;
  /** Entry names to why the last attempt failed; a new attempt clears it. */
  failures: ReadonlyMap<string, string>;
  /** Loads the entry's text once; asking again returns the same request. Rejects when the read fails. */
  load: (name: string) => Promise<string>;
}

/**
 * Loads the text of context entries of `runId`'s recorded input on demand (`agent_run_input_entry`).
 * Untrusted entries arrive without their text, so nothing is read until an entry is opened or the
 * whole input is copied. A failed read is forgotten, so opening the entry again tries again.
 */
export function useRunInputEntries(runId: string): RunInputEntries {
  const [texts, setTexts] = useState<ReadonlyMap<string, string>>(new Map());
  const [failures, setFailures] = useState<ReadonlyMap<string, string>>(new Map());
  const requests = useRef(new Map<string, Promise<string>>());

  const load = useCallback(
    (name: string): Promise<string> => {
      const known = requests.current.get(name);
      if (known !== undefined) return known;
      setFailures((previous) => without(previous, name));
      const request = agentRunInputEntry(runId, name).then(
        (text) => {
          setTexts((previous) => new Map(previous).set(name, text));
          return text;
        },
        (error: unknown) => {
          requests.current.delete(name);
          setFailures((previous) => new Map(previous).set(name, describeFailure(error)));
          throw error;
        },
      );
      requests.current.set(name, request);
      return request;
    },
    [runId],
  );

  return { texts, failures, load };
}

function without(map: ReadonlyMap<string, string>, name: string): ReadonlyMap<string, string> {
  if (!map.has(name)) return map;
  const next = new Map(map);
  next.delete(name);
  return next;
}
