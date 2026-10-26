import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { DesignPick, DesignViewport, Draft, SubmitReceipt } from "../../generated/bindings";
import { readDraftAnchor } from "../../ipc/composer";
import { reattachDiscussionToElement, startDesignDiscussionDraft } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { emptyProjection } from "../composer/mentionProjection";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useReattachRequest,
} from "../discussions/DiscussionsContext";
import { type DrawnBox, type SelectedPlace, areaPlace, elementOffset, pickedPlace, placeKey } from "./designSelection";
import type { DesignDraftControls } from "./useDesignDraft";

/** The element or area the selection dialog is open on, with the composer it writes in. */
export interface DesignSelection {
  place: SelectedPlace;
  /** The unposted inline discussion the dialog's field belongs to. */
  draft: Draft;
  /**
   * The element was selected again after an own change reloaded the design, not by a click: the
   * focus stays where the person is working (the properties panel, the text field).
   */
  restored: boolean;
}

/** What the surface gives the selection: the design it is made on and the draft the places are kept in. */
export interface DesignSelectionContext {
  specificationId: string;
  path: string;
  /** The saved revision shown. */
  revision: string;
  viewport: DesignViewport;
  controls: DesignDraftControls;
  /** The keyboard focus moves into the application after a pick (design §6, D50). */
  onPicked: () => void;
  /** A double click on the selected element: Text edits it (REQ-180.1). */
  onDoubleClick: () => void;
}

/**
 * The selection of a design (SPEC-024 REQ-179.1, design §24): what a pick, a Shift-click and a
 * click on empty space do, and the dialog's composer. A click selects the element and opens the
 * dialog; Shift-click keeps the open selection as a place (Another place) and selects the next
 * one, or takes a kept place out again; clicking a kept place brings it back with its words. The
 * dialog's field is an unposted inline discussion on the element, started when the dialog opens; a
 * selection that is closed with text keeps it, and the same element at the same revision reopens
 * the same composer. An area drawn with the Area tool is selected the same way (REQ-236.1); Shift
 * held while drawing adds it. While a discussion waits to be reattached, a pick attaches it (REQ-182.3).
 */
export function useDesignSelection(context: DesignSelectionContext) {
  const { specificationId, path, revision, viewport, controls, onPicked, onDoubleClick } = context;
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
  // One pick is settled before the next starts.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef({ controls, viewport, reattach, canComment });
  useLayoutEffect(() => {
    latest.current = { controls, viewport, reattach, canComment };
  });

  const keyOf = useCallback(
    (place: SelectedPlace) => `${specificationId}\u0000${path}\u0000${revision}\u0000${placeKey(place)}`,
    [specificationId, path, revision],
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
      forgetting.current(open.draft.id);
      setSelection(null);
    }
  }, [specificationId, path, revision, setSelection]);

  /** The number of the kept place at `offset` of this design, or `null`. */
  const keptNumber = useCallback(
    (offset: number): number | null => {
      const kept = latest.current.controls.read()?.places.find(
        (place) =>
          place.specification_id === specificationId &&
          place.screen_path === path &&
          elementOffset(place) === offset,
      );
      return kept?.number ?? null;
    },
    [specificationId, path],
  );

  /** Keeps the open selection with the words typed so far as the next place, and closes the dialog. */
  const keepSelection = useCallback(
    async (kept: DesignSelection, stale: () => boolean): Promise<boolean> => {
      const session = registry.session(kept.draft);
      const snapshot = session.getSnapshot();
      const saved = await latest.current.controls.keepPlace(
        { ...kept.place.input, words: snapshot.projection.text.trim() },
        {
          preferences: { ...snapshot.draft.composer_preferences, to: snapshot.to, model: snapshot.model },
          visibility: snapshot.draft.visibility,
        },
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
    [registry, forgetEmptyDraft, keyOf, setSelection],
  );

  const open = useCallback(
    async (place: SelectedPlace, words: string, stale: () => boolean, restored = false) => {
      const key = keyOf(place);
      const draftId = draftIds.current.get(key) ?? crypto.randomUUID();
      draftIds.current.set(key, draftId);
      const draft = await startDesignDiscussionDraft(specificationId, draftId, path, revision, place.input.target);
      const anchor = await readDraftAnchor(draft.id);
      if (stale()) return;
      beginInlineDraft(draft, anchor);
      if (words !== "") registry.session(draft).setProjection({ text: words, mentions: [] });
      setFailure(null);
      setSelection({ place, draft, restored });
    },
    [keyOf, specificationId, path, revision, beginInlineDraft, registry, setSelection],
  );

  /**
   * Selects `place`: a click or a drawn area opens the dialog on it; with Shift it adds the place
   * (keeping the open selection), or takes a kept element out again (REQ-179.1). A kept element
   * comes back into the dialog with its words.
   */
  const choose = useCallback(
    async (
      place: SelectedPlace,
      gesture: { shift: boolean; double: boolean },
      stale: () => boolean,
      restored = false,
    ) => {
      const now = latest.current;
      if (!now.canComment) return;
      const current = selectionNow.current;
      const same = current !== null && placeKey(current.place) === placeKey(place);
      const kept = place.kind === "area" ? null : keptNumber(place.offset);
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
        await open(place, "", stale);
        return;
      }
      if (same) {
        if (gesture.double) onDoubleClick();
        return;
      }
      leave(current);
      const taken = kept === null ? null : await now.controls.takePlace(kept);
      await open(place, taken?.words ?? "", stale, restored);
    },
    [keptNumber, cancel, keepSelection, open, onDoubleClick, leave],
  );

  const settle = useCallback((work: () => Promise<void>) => {
    queue.current = queue.current.then(work).catch((error: unknown) => {
      setFailure(describeFailure(error));
    });
  }, []);

  /**
   * A click on an element in the design (`shift`: Shift-click), or the frame selecting it again
   * after an own change (`restored`).
   */
  const pick = useCallback(
    (picked: DesignPick, restored = false) => {
      const generation = scopeGeneration.current;
      const stale = () => scopeGeneration.current !== generation;
      settle(async () => {
        if (stale()) return;
        const now = latest.current;
        const place = pickedPlace(picked, specificationId, path, revision, now.viewport);
        if (!restored) onPicked();
        if (now.reattach !== null && now.reattach.specificationId === specificationId) {
          await reattachDiscussionToElement(
            now.reattach.conversationId,
            crypto.randomUUID(),
            now.reattach.anchorVersion,
            path,
            revision,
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
    [settle, specificationId, path, revision, onPicked, cancelReattach, reloadAnchors, choose],
  );

  /**
   * An area drawn over the design with the Area tool (REQ-236.1), in the frame's CSS pixels
   * (`shift`: drawn with Shift held, which keeps the open selection as a place first).
   */
  const selectArea = useCallback(
    (box: DrawnBox, shift: boolean) => {
      const generation = scopeGeneration.current;
      const stale = () => scopeGeneration.current !== generation;
      settle(async () => {
        if (stale()) return;
        const place = areaPlace(box, specificationId, path, revision, latest.current.viewport);
        onPicked();
        await choose(place, { shift, double: false }, stale);
      });
    },
    [settle, specificationId, path, revision, onPicked, choose],
  );

  /** A click on empty space clears the selection, unless Shift is held (REQ-179.1). */
  const clear = useCallback(
    (shift: boolean) => {
      if (!shift) cancel();
    },
    [cancel],
  );

  /** Another place (the tool strip): the open selection becomes a kept place and the dialog closes. */
  const anotherPlace = useCallback(() => {
    const generation = scopeGeneration.current;
    const stale = () => scopeGeneration.current !== generation;
    settle(async () => {
      const current = selectionNow.current;
      if (current !== null && !stale()) await keepSelection(current, stale);
    });
  }, [settle, keepSelection]);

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
    selectArea,
    clear,
    cancel,
    anotherPlace,
    posted,
    /** A discussion of this specification waits for the element it is to be attached to. */
    reattachWaiting: reattach?.specificationId === specificationId,
  };
}

/** What the selection hook gives the surface. */
export type DesignSelectionControls = ReturnType<typeof useDesignSelection>;
