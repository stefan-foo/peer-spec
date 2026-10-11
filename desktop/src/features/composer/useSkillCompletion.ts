import { useCallback, useEffect, useRef, useState } from "react";

import type { AgentSkill, SkillCatalog } from "../../generated/bindings";
import { rankSkills } from "../../ipc/composer";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { type SkillToken, findSkillToken } from "./skillToken";

/** What a composer's skill completion shows and does (`conversations-review.md` §7). */
export interface SkillCompletion {
  /** The `$` token at the caret the suggestions are for; `null` while there is none (or it was dismissed). */
  token: SkillToken | null;
  /** The skills that match the token's query, best first (the core's ranking). */
  matches: ReadonlyArray<AgentSkill>;
  selectedIndex: number;
  /** The catalog is being discovered. */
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

const sameToken = (a: SkillToken | null, b: SkillToken | null): boolean =>
  a === b || (a !== null && b !== null && a.start === b.start && a.end === b.end && a.query === b.query);

/** Discovers the selectable skills as a cancellable operation under `operationId`. */
export type SkillCatalogSource = (operationId: string) => Promise<SkillCatalog>;

/**
 * The skill suggestions of one text input (a composer, or the refiner's instructions). The catalog
 * is discovered once from `source`, when the first `$` token is typed (discovery starts the
 * provider's metadata discovery, so it never happens because a view rendered), and again after a
 * failed discovery when the next token starts. Ranking is the core's (`rank_skills`); the matches
 * shown stay until the answer for the newest query arrives, and a superseded answer is dropped.
 */
export function useSkillCompletion(source: SkillCatalogSource): SkillCompletion {
  const sourceRef = useRef(source);
  useEffect(() => {
    sourceRef.current = source;
  }, [source]);
  const [token, setToken] = useState<SkillToken | null>(null);
  const [catalog, setCatalog] = useState<ReadonlyArray<AgentSkill> | null>(null);
  const [loading, setLoading] = useState(false);
  const [diagnostic, setDiagnostic] = useState<string | null>(null);
  const [matches, setMatches] = useState<ReadonlyArray<AgentSkill>>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const dismissed = useRef<SkillToken | null>(null);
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

  const query = token?.query ?? null;
  useEffect(() => {
    if (query === null || catalog === null) return;
    const generation = ++ranking.current;
    rankSkills(catalog, query).then(
      (ranked) => {
        if (ranking.current !== generation) return;
        setMatches(ranked);
        setSelectedIndex(0);
      },
      (error: unknown) => {
        if (ranking.current !== generation) return;
        setDiagnostic(describeFailure(error));
        setMatches([]);
      },
    );
  }, [query, catalog]);

  const track = useCallback(
    (text: string, caret: number, blocked: boolean) => {
      const found = blocked ? null : findSkillToken(text, caret);
      if (found === null) {
        // The next token starts afresh: Escape no longer applies, and a failed discovery may be retried.
        dismissed.current = null;
        failed.current = false;
        ranking.current += 1;
        setToken(null);
        return;
      }
      if (sameToken(dismissed.current, found)) return;
      dismissed.current = null;
      setToken((current) => (sameToken(current, found) ? current : found));
      discover();
    },
    [discover],
  );

  const dismiss = useCallback(() => {
    dismissed.current = token;
    setToken(null);
  }, [token]);

  const move = useCallback(
    (step: 1 | -1) => {
      if (matches.length === 0) return;
      setSelectedIndex((index) => (index + step + matches.length) % matches.length);
    },
    [matches.length],
  );

  return {
    token,
    matches,
    selectedIndex,
    loading,
    diagnostic,
    track,
    dismiss,
    move,
    select: setSelectedIndex,
  };
}
