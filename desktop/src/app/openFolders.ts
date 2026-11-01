import { useCallback, useMemo } from "react";

import { enclosingFolders } from "./documentTree";
import { ValueStore, useStoreValue } from "./valueStore";

/** The open folders of each specification's document tree, by specification id. */
const store = new ValueStore<ReadonlyMap<string, ReadonlySet<string>>>(new Map());

const noFolders: ReadonlySet<string> = new Set();

function change(specificationId: string, update: (open: ReadonlySet<string>) => ReadonlySet<string>): void {
  store.update((all) => {
    const current = all.get(specificationId) ?? noFolders;
    const next = update(current);
    if (next === current) return all;
    return new Map(all).set(specificationId, next);
  });
}

/** The folders of one specification's tree that are open, and what changes them. */
export interface OpenFolders {
  open: ReadonlySet<string>;
  setOpen: (folder: string, open: boolean) => void;
  /** Opens or closes every one of `folders`. */
  setAllOpen: (folders: readonly string[], open: boolean) => void;
  /** Opens the folders holding `path`, so the file is in view; the other folders keep their state. */
  reveal: (path: string) => void;
}

/**
 * The open folders of `specificationId`'s document tree, shared by the Documents pop-up and the
 * navigator's Files view, so a folder opened in one is open in the other. Every folder starts
 * closed; the choice lasts while the window is open and is not saved.
 */
export function useOpenFolders(specificationId: string): OpenFolders {
  const open = useStoreValue(store, (all) => all.get(specificationId) ?? noFolders);
  const setOpen = useCallback(
    (folder: string, isOpen: boolean) => {
      change(specificationId, (current) => {
        if (current.has(folder) === isOpen) return current;
        const next = new Set(current);
        if (isOpen) next.add(folder);
        else next.delete(folder);
        return next;
      });
    },
    [specificationId],
  );
  const setAllOpen = useCallback(
    (folders: readonly string[], isOpen: boolean) => {
      change(specificationId, (current) => {
        const next = new Set(current);
        for (const folder of folders) {
          if (isOpen) next.add(folder);
          else next.delete(folder);
        }
        return next;
      });
    },
    [specificationId],
  );
  const reveal = useCallback(
    (path: string) => {
      change(specificationId, (current) => {
        const closed = enclosingFolders(path).filter((folder) => !current.has(folder));
        return closed.length === 0 ? current : new Set([...current, ...closed]);
      });
    },
    [specificationId],
  );
  return useMemo(() => ({ open, setOpen, setAllOpen, reveal }), [open, setOpen, setAllOpen, reveal]);
}
