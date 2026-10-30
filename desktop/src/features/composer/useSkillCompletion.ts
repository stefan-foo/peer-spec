import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { SkillCatalog } from "../../generated/bindings";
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
  /** The rows for the token, best first (for a catalog, the core's ranking). */
  matches: ReadonlyArray<CompletionItem>;
  selectedIndex: number;
  /** The token's catalog is being discovered. */
  loading: boolean;
  /** Entries of the token's catalog that could not be read, or why its discovery failed. */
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

/** The triggers whose rows come from a catalog the core discovers and ranks. */
export type CatalogTrigger = Extract<CompletionTrigger, "$" | "#" | "/">;

function isCatalogTrigger(trigger: CompletionTrigger): trigger is CatalogTrigger {
  return trigger === "$" || trigger === "#" || trigger === "/";
}

/** A discovered catalog: the core ranks it for each query; `diagnostic` names entries it could not read. */
export interface RankedCatalog {
  rank: (query: string) => Promise<ReadonlyArray<CompletionItem>>;
  diagnostic: string | null;
}

/** A catalog source beside skills: specification references or installed extension commands. */
export interface CatalogCompletionSource {
  trigger: CatalogTrigger;
  /** Discovers the catalog; `operationId` identifies a cancellable discovery. */
  discover: (operationId: string) => Promise<RankedCatalog>;
}

const noSources: ReadonlyArray<LocalCompletionSource> = [];
const noCatalogs: ReadonlyArray<CatalogCompletionSource> = [];

/**
 * The suggestions of one text input (a composer, or the refiner's instructions). `$` lists skills
 * and `#` or `/` the `catalogs` given for it: a catalog is discovered from its source when a token of its
 * trigger is typed (skill discovery starts the provider's metadata discovery, so it never happens
 * because a view rendered), and again after a failed discovery when the next token starts. Ranking
 * is the core's; the matches shown stay until the answer for the newest query arrives, and a
 * superseded answer is dropped. `local` adds the box's own sources (`@`, `/`), whose rows follow
 * the query at once. A new `sourceKey` (the composer's model moved to another provider) discards
 * the skills discovered for the previous one, cancelling a discovery still running. Slash commands
 * are read from the registry for each editing interaction and merged with the built-in commands.
 */
export function useCompletion(
  source: SkillCatalogSource,
  local: ReadonlyArray<LocalCompletionSource> = noSources,
  catalogs: ReadonlyArray<CatalogCompletionSource> = noCatalogs,
  sourceKey = "",
): Completion {
  const sourceRef = useRef(source);
  const catalogsRef = useRef(catalogs);
  useEffect(() => {
    sourceRef.current = source;
    catalogsRef.current = catalogs;
  }, [source, catalogs]);
  const triggers = useMemo<CompletionTrigger[]>(
    () => ["$", ...catalogs.map((entry) => entry.trigger), ...local.map((entry) => entry.trigger)],
    [catalogs, local],
  );
  const [token, setToken] = useState<CompletionToken | null>(null);
  const [discovered, setDiscovered] = useState<Partial<Record<CatalogTrigger, RankedCatalog>>>({});
  const [loading, setLoading] = useState<Partial<Record<CatalogTrigger, boolean>>>({});
  const [diagnostics, setDiagnostics] = useState<Partial<Record<CatalogTrigger, string | null>>>({});
  const [ranked, setRanked] = useState<ReadonlyArray<CompletionItem>>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const dismissed = useRef<CompletionToken | null>(null);
  const shown = useRef<CompletionToken | null>(null);
  const discovery = useRef(new Map<CatalogTrigger, string>());
  const failed = useRef<Set<CatalogTrigger>>(new Set());
  const commandsDiscovered = useRef(false);
  const ranking = useRef(0);

  // Closing the composer cancels a discovery still running, which ends the provider child with it.
  useEffect(
    () => () => {
      for (const operation of discovery.current.values()) {
        void cancelOperation(operation).catch(() => undefined);
      }
    },
    [],
  );

  const discover = useCallback((trigger: CatalogTrigger) => {
    if (
      discovery.current.has(trigger) ||
      failed.current.has(trigger) ||
      (trigger === "/" && commandsDiscovered.current)
    )
      return;
    const discoverCatalog =
      trigger === "$"
        ? (operation: string) =>
            sourceRef.current(operation).then((result): RankedCatalog => ({
              rank: (query) =>
                rankSkills(result.skills, query).then((skills) =>
                  skills.map((skill) => ({ kind: "skill", skill }) as const),
                ),
              diagnostic: result.diagnostics.length === 0 ? null : result.diagnostics.join("\n"),
            }))
        : catalogsRef.current.find((entry) => entry.trigger === trigger)?.discover;
    if (discoverCatalog === undefined) return;
    const operation = newOperationId();
    discovery.current.set(trigger, operation);
    setLoading((current) => ({ ...current, [trigger]: true }));
    setDiagnostics((current) => ({ ...current, [trigger]: null }));
    discoverCatalog(operation).then(
      (catalog) => {
        // A discovery for a previous source key was dropped.
        if (discovery.current.get(trigger) !== operation) return;
        discovery.current.delete(trigger);
        if (trigger === "/") commandsDiscovered.current = true;
        setLoading((current) => ({ ...current, [trigger]: false }));
        setDiscovered((current) => ({ ...current, [trigger]: catalog }));
        setDiagnostics((current) => ({ ...current, [trigger]: catalog.diagnostic }));
      },
      (error: unknown) => {
        if (discovery.current.get(trigger) !== operation) return;
        discovery.current.delete(trigger);
        setLoading((current) => ({ ...current, [trigger]: false }));
        if (failureCode(error) === "cancelled") return;
        failed.current.add(trigger);
        setDiagnostics((current) => ({ ...current, [trigger]: describeFailure(error) }));
      },
    );
  }, []);

  // Another provider lists other skills: the discovered ones go, and an open `$` list discovers again.
  const discoveredFor = useRef(sourceKey);
  useEffect(() => {
    if (discoveredFor.current === sourceKey) return;
    discoveredFor.current = sourceKey;
    const running = discovery.current.get("$");
    if (running !== undefined) {
      discovery.current.delete("$");
      void cancelOperation(running).catch(() => undefined);
    }
    failed.current.delete("$");
    const forget = <T>(current: Partial<Record<CatalogTrigger, T>>) => {
      const next = { ...current };
      delete next.$;
      return next;
    };
    setDiscovered(forget);
    setLoading(forget);
    setDiagnostics(forget);
    // Rows ranked from the previous provider's skills must not stay selectable while the new ones load.
    setRanked([]);
    if (shown.current?.trigger === "$") discover("$");
  }, [sourceKey, discover]);

  const catalogTrigger =
    token !== null &&
    isCatalogTrigger(token.trigger) &&
    (token.trigger === "$" || catalogs.some((entry) => entry.trigger === token.trigger))
      ? token.trigger
      : null;
  const catalogQuery = catalogTrigger === null || token === null ? null : token.query;
  const catalog = catalogTrigger === null ? undefined : discovered[catalogTrigger];
  useEffect(() => {
    // Counted before the guard, so a ranking still running for another token's catalog is dropped too.
    const generation = ++ranking.current;
    if (catalogTrigger === null || catalogQuery === null || catalog === undefined) return;
    catalog.rank(catalogQuery).then(
      (items) => {
        if (ranking.current !== generation) return;
        setRanked(items);
        setSelectedIndex(0);
      },
      (error: unknown) => {
        if (ranking.current !== generation) return;
        setDiagnostics((current) => ({ ...current, [catalogTrigger]: describeFailure(error) }));
        setRanked([]);
      },
    );
  }, [catalogTrigger, catalogQuery, catalog]);

  const localSource = token === null ? undefined : local.find((entry) => entry.trigger === token.trigger);
  const localQuery = localSource === undefined || token === null ? null : token.query;
  // The rows shown belong to the token's own catalog: another catalog's last ranking is not shown.
  const [rankedFor, setRankedFor] = useState<CatalogTrigger | null>(null);
  if (catalogTrigger !== null && rankedFor !== catalogTrigger) {
    setRankedFor(catalogTrigger);
    setRanked([]);
  }
  const matches = useMemo<ReadonlyArray<CompletionItem>>(() => {
    if (localSource !== undefined && localQuery !== null) {
      const items = localSource.items(localQuery, token?.start);
      return catalogTrigger === "/" ? [...items, ...ranked] : items;
    }
    return ranked;
  }, [localSource, localQuery, ranked, catalogTrigger, token?.start]);
  const track = useCallback(
    (text: string, caret: number, blocked: boolean) => {
      const found = blocked ? null : findCompletionToken(text, caret, triggers);
      if (found === null) {
        // The next token starts afresh: Escape no longer applies, and a failed discovery may be retried.
        dismissed.current = null;
        failed.current.clear();
        // Extensions can be enabled or removed while this composer stays open. A fresh slash
        // token reads the registry again; this never starts an extension or a provider.
        if (commandsDiscovered.current || discovery.current.has("/")) {
          discovery.current.delete("/");
          commandsDiscovered.current = false;
          setDiscovered((current) => {
            if (current["/"] === undefined) return current;
            const next = { ...current };
            delete next["/"];
            return next;
          });
          setLoading((current) => ({ ...current, "/": false }));
          setRanked([]);
        }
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
      // A local list starts on its first row whenever what was typed changes it; a catalog when ranked.
      if (isCatalogTrigger(found.trigger)) {
        if (found.trigger === "/") setSelectedIndex(0);
        discover(found.trigger);
      } else setSelectedIndex(0);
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

  return {
    token,
    matches,
    selectedIndex,
    loading: catalogTrigger !== null && loading[catalogTrigger] === true,
    diagnostic: catalogTrigger === null ? null : (diagnostics[catalogTrigger] ?? null),
    track,
    dismiss,
    move,
    select: setSelectedIndex,
  };
}
