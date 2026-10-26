import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import type {
  ComposerPreferences,
  DesignDraft,
  DesignDraftInput,
  DesignPlace,
  DesignPlaceInput,
  DesignViewport,
  DiscussionVisibility,
} from "../../generated/bindings";
import {
  clearDesignDraft,
  designLookAgain,
  openDesignDraft,
  relocateDesignDraft,
  saveDesignDraft,
  saveDesignLookAgain,
} from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { maximumPlaces } from "./designSelection";

/** What the person's unsent request on one design is made of, and the changes to it. */
export interface DesignDraftControls {
  /** The saved draft, or `null` while there is none (opening a design writes nothing). */
  draft: DesignDraft | null;
  /** The draft was read; before that the tray cannot say it has no places. */
  loaded: boolean;
  /** The saved draft right now, which a change that just finished has already moved on. */
  read: () => DesignDraft | null;
  /** Why the last read or change failed; a change that failed left the draft as it was. */
  failure: string | null;
  dismissFailure: () => void;
  /**
   * Keeps `place` (with its words) as the next place. The recipient and visibility are those of
   * the dialog's composer when the draft does not exist yet. Resolves with whether it was kept.
   */
  keepPlace: (
    place: DesignPlaceInput,
    choices: { preferences: ComposerPreferences; visibility: DiscussionVisibility },
  ) => Promise<boolean>;
  /**
   * The saved draft, made when there is none: a send names a draft even when no place was kept
   * (the open selection is its last place). Rejects with {@link DesignScopeChanged} when another
   * design was shown meanwhile.
   */
  ensure: (choices: { preferences: ComposerPreferences; visibility: DiscussionVisibility }) => Promise<DesignDraft>;
  /** Takes the place `number` out of the draft; resolves with it, or `null` when it was not there. */
  takePlace: (number: number) => Promise<DesignPlace | null>;
  /** Saves the note for the whole request. */
  setNote: (body: string) => Promise<boolean>;
  /** Discards the draft after the person confirmed (the tray's Clear). */
  clear: () => Promise<boolean>;
  /**
   * Whether the request looks again at your agent's result (REQ-185.5): the draft's own value, or
   * the person's default while there is no draft; `null` until the default was read.
   */
  lookAgain: boolean | null;
  /** Turns the look-again pass on or off for this request and as the person's default (D14). */
  setLookAgain: (on: boolean) => Promise<boolean>;
  /** The request was sent: the core deleted the draft. */
  sent: () => void;
}

/** The send's design was left before its draft was saved, so nothing is sent. */
export class DesignScopeChanged extends Error {
  constructor() {
    super("The design changed before the request was saved. Nothing was sent.");
    this.name = "DesignScopeChanged";
  }
}

/** The draft of one design, as the hook holds it; `key` names the design it was read for. */
interface DraftState {
  key: string;
  draft: DesignDraft | null;
  loaded: boolean;
  failure: string | null;
}

function inputOf(draft: DesignDraft, places: readonly DesignPlace[]): DesignDraftInput {
  return {
    body: draft.body,
    preferences: draft.preferences,
    visibility: draft.visibility,
    viewport: draft.viewport,
    look_again: draft.look_again,
    places: places.map((place) => ({
      target: place.target,
      specification_id: place.specification_id,
      screen_path: place.screen_path,
      screen_node: place.screen_node,
      source_revision: place.source_revision,
      words: place.words,
      details: place.details,
    })),
  };
}

/**
 * The durable design draft of one design or canvas (SPEC-024 REQ-178.3, REQ-232.5, design §8):
 * read when it is shown, changed one change at a time (each change builds on the saved head, so
 * no change conflicts with another of this window), and moved on when a screen changed on disk
 * (REQ-178.4): its places on that screen relocate to the screen's saved revision, and one the core
 * cannot find reads "Not found". A design's screen is itself (`path` at `revision`); a canvas
 * names its screens' saved revisions by design path in `screens`.
 */
export function useDesignDraft(
  specificationId: string,
  path: string,
  revision: string,
  viewport: DesignViewport,
  screens?: ReadonlyMap<string, string>,
): DesignDraftControls {
  const scopeKey = `${specificationId}\u0000${path}`;
  const [state, setState] = useState<DraftState>({ key: scopeKey, draft: null, loaded: false, failure: null });
  // Another design shows its own draft; until it is read, none.
  const shown: DraftState =
    state.key === scopeKey ? state : { key: scopeKey, draft: null, loaded: false, failure: null };
  const { draft, loaded, failure } = shown;
  // The head every change builds on, and the end of the queue of changes.
  const head = useRef<DesignDraft | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const scope = useRef(scopeKey);
  // The revision each screen's places were last relocated to: a place the core cannot find keeps
  // its old revision, so it alone would ask again.
  const relocatedTo = useRef(new Map<string, string>());
  const latestViewport = useRef(viewport);
  useLayoutEffect(() => {
    latestViewport.current = viewport;
  });

  const adopt = useCallback((key: string, next: DesignDraft | null) => {
    head.current = next;
    setState((current) => ({ key, draft: next, loaded: true, failure: current.key === key ? current.failure : null }));
  }, []);
  const fail = useCallback((key: string, message: string | null) => {
    setState((current) => ({
      key,
      draft: current.key === key ? current.draft : null,
      loaded: current.key === key && current.loaded,
      failure: message,
    }));
  }, []);

  // The person's look-again default, which a new draft starts with (design §10).
  const [lookAgainDefault, setLookAgainDefault] = useState<boolean | null>(null);
  useEffect(() => {
    let active = true;
    designLookAgain().then(
      (preference) => {
        if (active) setLookAgainDefault(preference.look_again);
      },
      (error: unknown) => {
        if (active) fail(scope.current, `The look-again setting could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      active = false;
    };
  }, [fail]);
  /** The default a new draft starts with, read now when it was not read yet. */
  const newDraftLookAgain = useCallback(
    async () => lookAgainDefault ?? (await designLookAgain()).look_again,
    [lookAgainDefault],
  );

  // Another design shows its own draft.
  useEffect(() => {
    scope.current = scopeKey;
    relocatedTo.current = new Map();
    head.current = null;
    let active = true;
    queue.current = openDesignDraft(specificationId, path).then(
      (opened) => {
        if (active) adopt(scopeKey, opened);
      },
      (error: unknown) => {
        if (!active) return;
        adopt(scopeKey, null);
        fail(scopeKey, `The unsent request could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      active = false;
    };
  }, [specificationId, path, scopeKey, adopt, fail]);

  /** Runs `change` after the changes before it; it returns the head to adopt, or `undefined` for none. */
  const enqueue = useCallback(
    <T,>(change: (current: DesignDraft | null) => Promise<{ next: DesignDraft | null; result: T } | undefined>, fallback: T) => {
      const owner = scope.current;
      const run = queue.current.then(async (): Promise<T> => {
        if (scope.current !== owner) return fallback;
        try {
          const outcome = await change(head.current);
          if (outcome === undefined || scope.current !== owner) return fallback;
          adopt(owner, outcome.next);
          fail(owner, null);
          return outcome.result;
        } catch (error: unknown) {
          fail(owner, describeFailure(error));
          return fallback;
        }
      });
      queue.current = run;
      return run;
    },
    [adopt, fail],
  );

  // A screen changed on disk: its places follow it.
  useEffect(() => {
    if (!loaded || draft === null) return;
    const saved = screens ?? new Map([[path, revision]]);
    for (const [screen, screenRevision] of saved) {
      const stale = draft.places.some(
        (place) =>
          place.specification_id === specificationId &&
          place.screen_path === screen &&
          place.source_revision !== screenRevision,
      );
      if (!stale || relocatedTo.current.get(screen) === screenRevision) continue;
      relocatedTo.current.set(screen, screenRevision);
      void enqueue(async (current) => {
        if (current === null) return undefined;
        const relocated = await relocateDesignDraft(current.id, current.revision, specificationId, screen, screenRevision);
        return { next: relocated, result: true };
      }, false);
    }
  }, [loaded, draft, specificationId, path, revision, screens, enqueue]);

  const keepPlace = useCallback<DesignDraftControls["keepPlace"]>(
    (place, choices) =>
      enqueue(async (current) => {
        const places = current?.places ?? [];
        if (places.length >= maximumPlaces) {
          throw new Error(`A request holds at most ${String(maximumPlaces)} places.`);
        }
        const base: DesignDraftInput =
          current === null
            ? {
                body: "",
                preferences: choices.preferences,
                visibility: choices.visibility,
                viewport: latestViewport.current,
                look_again: await newDraftLookAgain(),
                places: [],
              }
            : inputOf(current, places);
        const saved = await saveDesignDraft(specificationId, path, current?.revision ?? null, {
          ...base,
          places: [...base.places, place],
        });
        return { next: saved, result: true };
      }, false),
    [enqueue, specificationId, path, newDraftLookAgain],
  );

  const ensure = useCallback<DesignDraftControls["ensure"]>(
    async (choices) => {
      const owner = scope.current;
      const saved = await enqueue<DesignDraft | null>(async (current) => {
        if (current !== null) return undefined;
        const created = await saveDesignDraft(specificationId, path, null, {
          body: "",
          preferences: choices.preferences,
          visibility: choices.visibility,
          viewport: latestViewport.current,
          look_again: await newDraftLookAgain(),
          places: [],
        });
        return { next: created, result: created };
      }, null);
      // Another design was shown meanwhile: `head` is its draft, which this send must not name.
      if (scope.current !== owner) throw new DesignScopeChanged();
      const ready = saved ?? head.current;
      if (ready === null) throw new Error("The unsent request could not be saved.");
      return ready;
    },
    [enqueue, specificationId, path, newDraftLookAgain],
  );

  const takePlace = useCallback<DesignDraftControls["takePlace"]>(
    (number) =>
      enqueue<DesignPlace | null>(async (current) => {
        const taken = current?.places.find((place) => place.number === number);
        if (current === null || taken === undefined) return undefined;
        const kept = current.places.filter((place) => place !== taken);
        const saved = await saveDesignDraft(specificationId, path, current.revision, inputOf(current, kept));
        return { next: saved, result: taken };
      }, null),
    [enqueue, specificationId, path],
  );

  const setNote = useCallback<DesignDraftControls["setNote"]>(
    (body) =>
      enqueue(async (current) => {
        if (current === null || current.body === body) return undefined;
        const saved = await saveDesignDraft(specificationId, path, current.revision, {
          ...inputOf(current, current.places),
          body,
        });
        return { next: saved, result: true };
      }, false),
    [enqueue, specificationId, path],
  );

  const clear = useCallback<DesignDraftControls["clear"]>(
    () =>
      enqueue(async (current) => {
        if (current === null) return undefined;
        await clearDesignDraft(current.id, current.revision);
        return { next: null, result: true };
      }, false),
    [enqueue],
  );

  const setLookAgain = useCallback<DesignDraftControls["setLookAgain"]>(
    (on) =>
      enqueue(async (current) => {
        await saveDesignLookAgain({ look_again: on });
        setLookAgainDefault(on);
        if (current === null || current.look_again === on) return { next: current, result: true };
        const saved = await saveDesignDraft(specificationId, path, current.revision, {
          ...inputOf(current, current.places),
          look_again: on,
        });
        return { next: saved, result: true };
      }, false),
    [enqueue, specificationId, path],
  );

  const sent = useCallback(() => {
    adopt(scope.current, null);
  }, [adopt]);

  const dismissFailure = useCallback(() => {
    fail(scope.current, null);
  }, [fail]);

  const read = useCallback(() => head.current, []);

  const lookAgain = draft?.look_again ?? lookAgainDefault;

  return {
    draft,
    loaded,
    read,
    failure,
    dismissFailure,
    keepPlace,
    ensure,
    takePlace,
    setNote,
    clear,
    sent,
    lookAgain,
    setLookAgain,
  };
}
