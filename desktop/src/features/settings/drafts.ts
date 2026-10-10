import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

import { describeFailure } from "../../ipc/host";

/**
 * Text drafts in Settings (comment prompts, refiner instructions) are not saved per keystroke: the
 * page keeps a draft, shows its footer, and registers with the dialog so the dialog can mark the
 * page's navigation row and ask before closing over unsaved text. This file holds that state; the
 * footer and the close guard that present it are `DraftFooter` and `DirtyGuard`.
 */

/** What a page with a draft lets the dialog do. */
export interface DraftHandle {
  dirty: boolean;
  /** Saves the draft; resolves `false` when it was not saved (the page then shows why). */
  save: () => Promise<boolean>;
  /** Discards the draft and shows the stored value again. */
  revert: () => void;
}

/** The dialog's view of every page that registered a draft. */
export interface DraftRegistry {
  /** The pages whose draft differs from what is stored. */
  dirtyIds: ReadonlySet<string>;
  /** Registers, replaces or (with `null`) removes the draft of page `id`. */
  update: (id: string, handle: DraftHandle | null) => void;
  /** Saves every dirty draft in order; resolves the first page that failed, or `null` when all saved. */
  saveAll: () => Promise<string | null>;
  /** Reverts every dirty draft. */
  discardAll: () => void;
}

/** Creates the registry the dialog owns and provides through {@link DraftRegistryContext}. */
export function useDraftRegistry(): DraftRegistry {
  const handles = useRef(new Map<string, DraftHandle>());
  const [dirtyIds, setDirtyIds] = useState<ReadonlySet<string>>(() => new Set());

  const update = useCallback((id: string, handle: DraftHandle | null): void => {
    if (handle === null) {
      handles.current.delete(id);
    } else {
      handles.current.set(id, handle);
    }
    const dirty = handle?.dirty === true;
    setDirtyIds((current) => {
      if (current.has(id) === dirty) return current;
      const next = new Set(current);
      if (dirty) {
        next.add(id);
      } else {
        next.delete(id);
      }
      return next;
    });
  }, []);

  const saveAll = useCallback(async (): Promise<string | null> => {
    for (const [id, handle] of handles.current) {
      if (handle.dirty && !(await handle.save())) return id;
    }
    return null;
  }, []);

  const discardAll = useCallback((): void => {
    for (const handle of handles.current.values()) {
      if (handle.dirty) handle.revert();
    }
  }, []);

  return useMemo(() => ({ dirtyIds, update, saveAll, discardAll }), [dirtyIds, update, saveAll, discardAll]);
}

/** Gives pages the registry of the dialog that shows them. */
export const DraftRegistryContext = createContext<DraftRegistry | null>(null);

/** Registers the page's draft with the dialog while the page is mounted. */
export function useDraft(id: string, handle: DraftHandle): void {
  const registry = useContext(DraftRegistryContext);
  if (registry === null) throw new Error("useDraft needs a DraftRegistryContext provider.");
  const { update } = registry;
  useEffect(() => {
    update(id, handle);
  });
  useEffect(
    () => () => {
      update(id, null);
    },
    [update, id],
  );
}

/** A text draft over one stored value, as {@link useDraftState} reports it. */
export interface DraftState<T> {
  /** What the editor shows: the draft, else the stored value (`null` until loaded). */
  value: T | null;
  dirty: boolean;
  saving: boolean;
  /** Why the last save failed; cleared by the next edit, save or revert. */
  failure: string | null;
  /** Sets the stored value after it was read. */
  load: (stored: T) => void;
  edit: (value: T) => void;
  revert: () => void;
  save: () => Promise<boolean>;
}

/**
 * The draft rule for text controls: edits stay in the draft until Save writes them, Revert returns
 * to the stored value, and a failed save keeps the draft and says why. A draft equal to the stored
 * value is not dirty. `write` persists the value and rejects when it was not saved.
 */
export function useDraftState<T>(
  write: (value: T) => Promise<void>,
  equals: (a: T, b: T) => boolean = Object.is,
): DraftState<T> {
  const [stored, setStored] = useState<T | null>(null);
  const [draft, setDraft] = useState<{ value: T } | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const dirty = draft !== null && stored !== null && !equals(draft.value, stored);

  const save = useCallback(async (): Promise<boolean> => {
    if (draft === null || !dirty) return true;
    setSaving(true);
    setFailure(null);
    try {
      await write(draft.value);
    } catch (error: unknown) {
      if (mounted.current) {
        setSaving(false);
        setFailure(describeFailure(error));
      }
      return false;
    }
    if (mounted.current) {
      setStored(draft.value);
      // An edit made while the write was in flight stays as the new draft.
      setDraft((current) => (current === draft ? null : current));
      setSaving(false);
    }
    return true;
  }, [draft, dirty, write]);

  const revert = useCallback((): void => {
    setDraft(null);
    setFailure(null);
  }, []);

  const edit = useCallback((value: T): void => {
    setDraft({ value });
    setFailure(null);
  }, []);

  return {
    value: draft === null ? stored : draft.value,
    dirty,
    saving,
    failure,
    load: setStored,
    edit,
    revert,
    save,
  };
}
