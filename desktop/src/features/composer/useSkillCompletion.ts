import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { AgentSkill, SkillCatalog } from "../../generated/bindings";
import { rankSkills } from "../../ipc/composer";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import type { CompletionItem, LocalCompletionSource } from "./completion";
import { type CompletionToken, type CompletionTrigger, findCompletionToken } from "./skillToken";

/**
 * What a text input's completion list shows and does (`conversations-review.md` §7; SPEC-018 design
 * §4.2): one list for every trigger.
 */
export interface Completion {
  /** The token at the caret the suggestions are for; `null` while there is none (or it was dismissed). */
  token: CompletionToken | null;
  /** The rows for the token, best first (for skills, the core's ranking). */
  matches: ReadonlyArray<CompletionItem>;
  selectedIndex: number;
  /** The skill catalog is being discovered. */
  loading: boolean;
  /** Skills that could not be read, or why discovery failed. */
  diagnostic: string | null;
  /** Follows the caret: finds the token at `caret` in `text`, unless `blocked` (an IME composes, or the caret is in a mention). */
  track: (text: string, caret: number, blocked: boolean) => void;
  /** Escape: hides the suggestions until the token changes. */
  dismiss: () => void;
  /** Moves the selection by `step`, wrapping. */
  move: (step: 1 | -1) => void;
  select: (index: number) => void;
}

const sameToken = (a: CompletionToken | null, b: CompletionToken | null): boolean =>
  a === b ||
  (a !== null &&
    b !== null &&
    a.trigger === b.trigger &&
    a.start === b.start &&
    a.end === b.end &&
    a.query === b.query);

/** Discovers the selectable skills as a cancellable operation under `operationId`. */
export type SkillCatalogSource = (operationId: string) => Promise<SkillCatalog>;

const noSources: ReadonlyArray<LocalCompletionSource> = [];

/**
 * The suggestions of one text input (a composer, or the refiner's instructions). `$` lists skills:
 * the catalog is discovered once from `source`, when the first `$` token is typed (discovery starts
 * the provider's metadata discovery, so it never happens because a view rendered), and again after
 * a failed discovery when the next token starts. Ranking is the core's (`rank_skills`); the matches
 * shown stay until the answer for the newest query arrives, and a superseded answer is dropped.
 * `local` adds the box's own sources (`@`, `/`), whose rows follow the query at once.
 */
export function useCompletion(
  source: SkillCatalogSource,
  local: ReadonlyArray<LocalCompletionSource> = noSources,
): Completion {
  const sourceRef = useRef(source);
  useEffect(() => {
    sourceRef.current = source;
  }, [source]);
  const triggers = useMemo<CompletionTrigger[]>(() => ["$", ...local.map((entry) => entry.trigger)], [local]);
  const [token, setToken] = useState<CompletionToken | null>(null);
  const [catalog, setCatalog] = useState<ReadonlyArray<AgentSkill> | null>(null);
  const [loading, setLoading] = useState(false);
  const [diagnostic, setDiagnostic] = useState<string | null>(null);
  const [skills, setSkills] = useState<ReadonlyArray<AgentSkill>>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const dismissed = useRef<CompletionToken | null>(null);
  const shown = useRef<CompletionToken | null>(null);
  const discovery = useRef<string | null>(null);
  const failed = useRef(false);
  const ranking = useRef(0);

  // Closing the composer cancels a discovery still running, which ends the provider child with it.
  useEffect(
    () => () => {
      if (discovery.current !== null) void cancelOperation(discovery.current).catch(() => undefined);
    },
    [],
  );

  const discover = useCallback(() => {
    if (discovery.current !== null || failed.current) return;
    const operation = newOperationId();
    discovery.current = operation;
    setLoading(true);
    setDiagnostic(null);
    sourceRef.current(operation).then(
      (result) => {
        discovery.current = null;
        setLoading(false);
        setCatalog(result.skills);
        setDiagnostic(result.diagnostics.length === 0 ? null : result.diagnostics.join("\n"));
      },
      (error: unknown) => {
        discovery.current = null;
        setLoading(false);
        if (failureCode(error) === "cancelled") return;
        failed.current = true;
        setDiagnostic(describeFailure(error));
      },
    );
  }, []);

  const skillQuery = token?.trigger === "$" ? token.query : null;
  useEffect(() => {
    if (skillQuery === null || catalog === null) return;
    const generation = ++ranking.current;
    rankSkills(catalog, skillQuery).then(
      (ranked) => {
        if (ranking.current !== generation) return;
        setSkills(ranked);
        setSelectedIndex(0);
      },
      (error: unknown) => {
        if (ranking.current !== generation) return;
        setDiagnostic(describeFailure(error));
        setSkills([]);
      },
    );
  }, [skillQuery, catalog]);

  const localSource = token === null ? undefined : local.find((entry) => entry.trigger === token.trigger);
  const localQuery = localSource === undefined || token === null ? null : token.query;
  const matches = useMemo<ReadonlyArray<CompletionItem>>(() => {
    if (localSource !== undefined && localQuery !== null) return localSource.items(localQuery);
    return skills.map((skill) => ({ kind: "skill", skill }) as const);
  }, [localSource, localQuery, skills]);
  const track = useCallback(
    (text: string, caret: number, blocked: boolean) => {
      const found = blocked ? null : findCompletionToken(text, caret, triggers);
      if (found === null) {
        // The next token starts afresh: Escape no longer applies, and a failed discovery may be retried.
        dismissed.current = null;
        failed.current = false;
        ranking.current += 1;
        shown.current = null;
        setToken(null);
        return;
      }
      if (sameToken(dismissed.current, found)) return;
      dismissed.current = null;
      if (sameToken(shown.current, found)) return;
      shown.current = found;
      setToken(found);
      // A local list starts on its first row whenever what was typed changes it; skills when ranked.
      if (found.trigger === "$") discover();
      else setSelectedIndex(0);
    },
    [discover, triggers],
  );

  const dismiss = useCallback(() => {
    dismissed.current = token;
    shown.current = null;
    setToken(null);
  }, [token]);

  const move = useCallback(
    (step: 1 | -1) => {
      if (matches.length === 0) return;
      setSelectedIndex((index) => (index + step + matches.length) % matches.length);
    },
    [matches.length],
  );

  const skillToken = token?.trigger === "$";
  return {
    token,
    matches,
    selectedIndex,
    loading: skillToken && loading,
    diagnostic: skillToken ? diagnostic : null,
    track,
    dismiss,
    move,
    select: setSelectedIndex,
  };
}
