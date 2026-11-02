import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import type {
  ComposerPreferences,
  DesignPick,
  DesignPlaceInput,
  DiscussionVisibility,
  Draft,
  SubmitReceipt,
} from "../../generated/bindings";
import { readDraftAnchor } from "../../ipc/composer";
import { reattachDiscussionToElement, startDesignDiscussionDraft } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { emptyProjection, type Projection } from "../composer/mentionProjection";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useReattachRequest,
} from "../discussions/DiscussionsContext";
import {
  type DrawnBox,
  type FramePoint,
  type PlaceScreen,
  type SelectedPlace,
  areaPlace,
  elementOf,
  elementOffset,
  onScreenOf,
  pickedPlace,
  placeKey,
  pointPlace,
  screenPlace,
} from "./designSelection";
import type { DesignDraftControls } from "./useDesignDraft";

/** The element, point, area or whole screen the selection dialog is open on, with the composer it writes in. */
export interface DesignSelection {
  place: SelectedPlace;
  /**
   * The other screens' parts of an area drawn across screens (REQ-236.1), sent or kept before
   * `place`; empty for any other selection.
   */
  companions: readonly DesignPlaceInput[];
  /** The unposted inline discussion the dialog's field belongs to. */
  draft: Draft;
  /**
   * The element was selected again after an own change reloaded the design, not by a click: the
   * focus stays where the person is working (the properties panel, the text field).
   */
  restored: boolean;
}

/** The recipient and visibility a new design draft starts with: what the dialog's composer shows. */
export interface DraftChoices {
  preferences: ComposerPreferences;
  visibility: DiscussionVisibility;
}

/** One screen's part of an area drawn across screens (REQ-236.1): the box in that screen's CSS pixels. */
export interface AreaPart {
  screen: PlaceScreen;
  box: DrawnBox;
}

/**
 * What the surface gives the selection: the specification the places are made in, the screen a
 * pick lands on when it names none, and the draft the places are kept in. `scope` names what is
 * shown (a design and its revision, or a canvas and its screens' revisions): when it changes, an
 * open selection closes, since its element may be gone.
 */
export interface DesignSelectionContext {
  specificationId: string;
  scope: string;
  /** The single design a surface shows, or `null` on a canvas, where every pick names its screen. */
  screen: PlaceScreen | null;
  controls: DesignDraftControls;
  /** The keyboard focus moves into the application after a pick (design §6, D50). */
  onPicked: () => void;
  /** A double click on the selected element: Text edits it (REQ-180.1), or a canvas opens its screen. */
  onDoubleClick: () => void;
}

/**
 * The selection of a design or a canvas (SPEC-024 REQ-179.1, REQ-232.5, design §24): what a pick, a
 * Shift-click and a click on empty space do, and the dialog's composer. A click selects the
 * element and opens the dialog; Shift-click keeps the open selection as a place (Another place)
 * and selects the next one, on a canvas also on another screen, or takes a kept place out again;
 * clicking a kept place brings it back with its words. The dialog's field is an unposted inline
 * discussion on the element's screen, started when the dialog opens; a selection that is closed
 * with text keeps it, and the same element at the same revision reopens the same composer. An
 * area drawn with the Area tool is selected the same way (REQ-236.1); Shift held while drawing
 * adds it, and an area across screens keeps one region per screen. A whole screen (SCN-490) is
 * selected the same way too. A point pointed at with the pointing tool (SPEC-034 D8) always adds:
 * the open selection is kept as a place first, so each pin gets the next number. While a
 * discussion waits to be reattached, a pick attaches it (REQ-182.3).
 */
export function useDesignSelection(context: DesignSelectionContext) {
  const { specificationId, scope, screen, controls, onPicked, onDoubleClick } = context;
  const registry = useComposerRegistry();
  const { beginInlineDraft, forgetEmptyDraft, openDiscussion, cancelReattach } = useDiscussionActions();
  const { canComment } = useDiscussionScope();
  const { reload: reloadAnchors } = useDiscussionAnchors();
  const reattach = useReattachRequest();
  const [selection, setSelectionState] = useState<DesignSelection | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  // The selection as the picks in the queue see it: a pick starts before the render of the last one.
  const selectionNow = useRef<DesignSelection | null>(null);
  const setSelection = useCallback((next: DesignSelection | null) => {
    selectionNow.current = next;
    setSelectionState(next);
  }, []);
  // The composer started for each element of each revision, so it reopens with its text.
  const draftIds = useRef(new Map<string, string>());
  // The unsent words of the selection a reload closed (scope change), for the same place when the
  // reloaded design selects it again: a new revision starts a new composer, which takes them over.
  const carried = useRef<{
    specificationId: string;
    key: string;
    words: Projection;
    draft: Draft;
    draftKey: string;
  } | null>(null);
  // One pick is settled before the next starts.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef({ controls, screen, reattach, canComment });
  useLayoutEffect(() => {
    latest.current = { controls, screen, reattach, canComment };
  });

  const keyOf = useCallback(
    (place: SelectedPlace) => `${specificationId}\u0000${place.input.source_revision}\u0000${placeKey(place)}`,
    [specificationId],
  );

  const leave = useCallback(
    (left: DesignSelection | null) => {
      if (left !== null) forgetEmptyDraft(left.draft.id);
    },
    [forgetEmptyDraft],
  );

  /** Closes the dialog; text typed in it stays with the element. */
  const cancel = useCallback(() => {
    leave(selectionNow.current);
    setSelection(null);
  }, [leave, setSelection]);

  // Another design, or another revision of this one, has other elements. A pick that is still
  // being settled when that happens belongs to the old scope and must not land in the new one.
  const scopeGeneration = useRef(0);
  const forgetting = useRef(forgetEmptyDraft);
  useLayoutEffect(() => {
    forgetting.current = forgetEmptyDraft;
  });
  useEffect(() => {
    scopeGeneration.current += 1;
    const open = selectionNow.current;
    if (open !== null) {
      const words = registry.session(open.draft).getSnapshot().projection;
      carried.current =
        words.text.trim() === ""
          ? null
          : {
              specificationId: open.place.input.specification_id,
              key: placeKey(open.place),
              words,
              draft: open.draft,
              draftKey: keyOf(open.place),
            };
      forgetting.current(open.draft.id);
      setSelection(null);
    }
  }, [specificationId, scope, setSelection, registry, keyOf]);

  /** The number of the kept element place `place` is (same screen, node and element), or `null`. */
  const keptNumber = useCallback(
    (place: SelectedPlace): number | null => {
      const element = elementOf(place);
      if (element === null) return null;
      const kept = latest.current.controls.read()?.places.find(
        (candidate) =>
          candidate.specification_id === specificationId &&
          onScreenOf(candidate, element.input.screen_path, element.input.screen_node) &&
          elementOffset(candidate) === element.offset,
      );
      return kept?.number ?? null;
    },
    [specificationId],
  );

  /** The dialog composer's recipient and visibility, which a new design draft starts with. */
  const choicesOf = useCallback(
    (kept: DesignSelection): DraftChoices => {
      const snapshot = registry.session(kept.draft).getSnapshot();
      return {
        preferences: { ...snapshot.draft.composer_preferences, to: snapshot.to, model: snapshot.model },
        visibility: snapshot.draft.visibility,
      };
    },
    [registry],
  );

  /**
   * Keeps the other screens' parts of the open area as places before it (a send or Another
   * place), once: the open selection holds none afterwards. Resolves with whether they were kept.
   */
  const keepCompanions = useCallback(
    async (choices: DraftChoices): Promise<boolean> => {
      const open = selectionNow.current;
      if (open === null || open.companions.length === 0) return true;
      for (const companion of open.companions) {
        if (!(await latest.current.controls.keepPlace(companion, choices))) return false;
      }
      if (selectionNow.current?.draft.id === open.draft.id) setSelection({ ...open, companions: [] });
      return true;
    },
    [setSelection],
  );

  /** Keeps the open selection with the words typed so far as the next place, and closes the dialog. */
  const keepSelection = useCallback(
    async (kept: DesignSelection, stale: () => boolean): Promise<boolean> => {
      const session = registry.session(kept.draft);
      const snapshot = session.getSnapshot();
      const choices = choicesOf(kept);
      if (!(await keepCompanions(choices)) || stale()) return false;
      const saved = await latest.current.controls.keepPlace(
        { ...kept.place.input, words: snapshot.projection.text.trim() },
        choices,
      );
      if (!saved || stale()) return false;
      // The words moved to the place: the field is cleared, which forgets the unposted discussion.
      session.setProjection(emptyProjection);
      await session.save();
      if (stale()) return false;
      forgetEmptyDraft(kept.draft.id);
      draftIds.current.delete(keyOf(kept.place));
      setSelection(null);
      return true;
    },
    [registry, choicesOf, keepCompanions, forgetEmptyDraft, keyOf, setSelection],
  );

  const open = useCallback(
    async (
      place: SelectedPlace,
      words: string,
      stale: () => boolean,
      restored = false,
      companions: readonly DesignPlaceInput[] = [],
    ) => {
      // Only the place a reload selected again takes over the words of the closed selection.
      const earlier = carried.current;
      carried.current = null;
      const carry =
        restored && earlier?.specificationId === place.input.specification_id && earlier.key === placeKey(place)
          ? earlier
          : null;
      const key = keyOf(place);
      const draftId = draftIds.current.get(key) ?? crypto.randomUUID();
      draftIds.current.set(key, draftId);
      const draft = await startDesignDiscussionDraft(
        specificationId,
        draftId,
        place.input.screen_path,
        place.input.source_revision,
        place.input.target,
      );
      const anchor = await readDraftAnchor(draft.id);
      if (stale()) return;
      beginInlineDraft(draft, anchor);
      // The carried words keep their mentions.
      if (words !== "") registry.session(draft).setProjection({ text: words, mentions: [] });
      else if (carry !== null) registry.session(draft).setProjection(carry.words);
      setFailure(null);
      setSelection({ place, companions, draft, restored });
      if (carry !== null && carry.draft.id !== draft.id) {
        // The words moved to the new composer: the closed one is cleared, which forgets it.
        const closed = registry.session(carry.draft);
        closed.setProjection(emptyProjection);
        await closed.save();
        forgetEmptyDraft(carry.draft.id);
        draftIds.current.delete(carry.draftKey);
      }
    },
    [keyOf, specificationId, beginInlineDraft, forgetEmptyDraft, registry, setSelection],
  );

  /**
   * Selects `place`: a click, a drawn area or a chosen screen opens the dialog on it; with Shift it
   * adds the place (keeping the open selection), or takes a kept element out again (REQ-179.1). A
   * kept element comes back into the dialog with its words.
   */
  const choose = useCallback(
    async (
      place: SelectedPlace,
      gesture: { shift: boolean; double: boolean },
      stale: () => boolean,
      restored = false,
      companions: readonly DesignPlaceInput[] = [],
    ) => {
      const now = latest.current;
      if (!now.canComment) return;
      const current = selectionNow.current;
      const same = current !== null && placeKey(current.place) === placeKey(place);
      const kept = keptNumber(place);
      if (gesture.shift) {
        if (kept !== null) {
          await now.controls.takePlace(kept);
          return;
        }
        if (same) {
          cancel();
          return;
        }
        if (current !== null && !(await keepSelection(current, stale))) return;
        await open(place, "", stale, false, companions);
        return;
      }
      if (same) {
        if (gesture.double) onDoubleClick();
        return;
      }
      leave(current);
      const taken = kept === null ? null : await now.controls.takePlace(kept);
      await open(place, taken?.words ?? "", stale, restored, companions);
    },
    [keptNumber, cancel, keepSelection, open, onDoubleClick, leave],
  );

  const settle = useCallback((work: () => Promise<void>) => {
    queue.current = queue.current.then(work).catch((error: unknown) => {
      setFailure(describeFailure(error));
    });
  }, []);

  /** Runs `work` in the queue unless the scope changes first; `work` gets the staleness check. */
  const settleInScope = useCallback(
    (work: (stale: () => boolean) => Promise<void>) => {
      const generation = scopeGeneration.current;
      const stale = () => scopeGeneration.current !== generation;
      settle(async () => {
        if (!stale()) await work(stale);
      });
    },
    [settle],
  );

  /**
   * A click on an element in the design (`shift`: Shift-click), or the frame selecting it again
   * after an own change (`restored`). On a canvas `on` names the screen it was picked on.
   */
  const pick = useCallback(
    (picked: DesignPick, restored = false, on?: PlaceScreen) => {
      settleInScope(async (stale) => {
        // The screen named, else the surface's single design.
        const pickedOn = on ?? latest.current.screen;
        if (pickedOn === null) return;
        const now = latest.current;
        const place = pickedPlace(picked, specificationId, pickedOn);
        if (!restored) onPicked();
        if (now.reattach !== null && now.reattach.specificationId === specificationId) {
          await reattachDiscussionToElement(
            now.reattach.conversationId,
            crypto.randomUUID(),
            now.reattach.anchorVersion,
            pickedOn.path,
            pickedOn.revision,
            place.input.target,
          );
          if (stale()) return;
          cancelReattach();
          reloadAnchors();
          return;
        }
        await choose(place, picked, stale, restored);
      });
    },
    [settleInScope, specificationId, onPicked, cancelReattach, reloadAnchors, choose],
  );

  /**
   * An area drawn with the Area tool (REQ-236.1), in the frame's CSS pixels (`shift`: drawn with
   * Shift held, which keeps the open selection as a place first). On a canvas it may cover several
   * screens: the last part is the selection and the others go with it.
   */
  const selectArea = useCallback(
    (box: DrawnBox, shift: boolean, parts?: readonly AreaPart[]) => {
      settleInScope(async (stale) => {
        const pieces = parts ?? (latest.current.screen === null ? [] : [{ screen: latest.current.screen, box }]);
        const last = pieces.at(-1);
        if (last === undefined) return;
        const place = areaPlace(last.box, specificationId, last.screen);
        const companions = pieces.slice(0, -1).map((part) => areaPlace(part.box, specificationId, part.screen).input);
        onPicked();
        await choose(place, { shift, double: false }, stale, false, companions);
      });
    },
    [settleInScope, specificationId, onPicked, choose],
  );

  /**
   * A point pointed at with the pointing tool (SPEC-034 D8) at `at` (the frame's CSS pixels), on the
   * element the frame reported under it (`picked`). It adds a numbered pin: the open selection is
   * kept as a place first.
   */
  const selectPoint = useCallback(
    (picked: DesignPick, at: FramePoint) => {
      settleInScope(async (stale) => {
        const on = latest.current.screen;
        if (on === null) return;
        onPicked();
        await choose(pointPlace(picked, at, specificationId, on), { shift: true, double: false }, stale);
      });
    },
    [settleInScope, specificationId, onPicked, choose],
  );

  /** A screen chosen as a whole, with no element (SCN-490; `shift` adds it). */
  const selectScreen = useCallback(
    (on: PlaceScreen, shift: boolean) => {
      settleInScope(async (stale) => {
        onPicked();
        await choose(screenPlace(specificationId, on), { shift, double: false }, stale);
      });
    },
    [settleInScope, specificationId, onPicked, choose],
  );

  /**
   * A click on empty space clears the selection, unless Shift is held (REQ-179.1). It waits in the
   * queue behind a pick still being settled, so that pick cannot reopen the dialog afterwards.
   */
  const clear = useCallback(
    (shift: boolean) => {
      if (shift) return;
      settleInScope(() => {
        cancel();
        return Promise.resolve();
      });
    },
    [settleInScope, cancel],
  );

  /** Another place (the selection menu): the open selection becomes a kept place and the dialog closes. */
  const anotherPlace = useCallback(() => {
    settleInScope(async (stale) => {
      const current = selectionNow.current;
      if (current !== null) await keepSelection(current, stale);
    });
  }, [settleInScope, keepSelection]);

  /** The dialog's message was recorded: its discussion opens in the panel and the request's places are gone. */
  const posted = useCallback(
    (receipt: SubmitReceipt) => {
      const sent = selectionNow.current;
      if (sent !== null) draftIds.current.delete(keyOf(sent.place));
      setSelection(null);
      latest.current.controls.sent();
      openDiscussion(receipt.conversation_id);
    },
    [keyOf, openDiscussion, setSelection],
  );

  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);

  return {
    selection,
    failure,
    dismissFailure,
    pick,
    selectPoint,
    selectArea,
    selectScreen,
    clear,
    cancel,
    anotherPlace,
    keepCompanions,
    posted,
    /** A discussion of this specification waits for the element it is to be attached to. */
    reattachWaiting: reattach?.specificationId === specificationId,
  };
}

/** What the selection hook gives the surface. */
export type DesignSelectionControls = ReturnType<typeof useDesignSelection>;
