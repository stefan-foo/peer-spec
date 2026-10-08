import { useEffect, useRef, useState } from "react";

import type { CatalogPresentation } from "../../generated/bindings";
import { hasHost } from "../../ipc/host";
import { lastSelectedSpecification, saveLastSelectedSpecification } from "../../ipc/windowSelection";
import { type CatalogSelection, activeSpecificationId } from "../projects/treeModel";

/**
 * The specification a window reopens on (REQ-076.2): the one it last showed, as long as the
 * catalog still lists it and its folder is available. Anything else (nothing saved, the
 * specification removed, archived or unavailable) is `null`: the window shows Home, which is not
 * an error and needs no message.
 */
export function restorableSpecification(
  saved: string | null,
  presentation: CatalogPresentation,
): string | null {
  if (saved === null) return null;
  const shown = [
    ...presentation.projects.flatMap((project) => project.specifications),
    ...presentation.standalone_specs,
  ];
  return shown.some((specification) => specification.id === saved && specification.available) ? saved : null;
}

/**
 * Whether the catalog still lists the specification in any place (a project, the opened ones or
 * the archive), available or not. A specification it does not list is gone.
 */
export function catalogListsSpecification(id: string, presentation: CatalogPresentation): boolean {
  return [
    ...presentation.projects.flatMap((project) => project.specifications),
    ...presentation.standalone_specs,
    ...presentation.archived,
  ].some((specification) => specification.id === id);
}

/**
 * Reopens the specification this window last showed, once the saved id is read and the catalog is
 * known, and from then on remembers the specification the window shows (Home when none). Nothing
 * is remembered before that decision, so the Home a window starts on cannot overwrite what it is
 * about to restore. A specification that is listed but cannot be shown now (its folder is briefly
 * unavailable, or it is archived) stays remembered until the person shows another one; only a
 * specification the catalog no longer lists is forgotten. The remembered value is a presentation
 * preference of the window kept by the host; a failure to read or write it leaves the window on
 * Home or unremembered, never blocks it.
 */
export function useStartSelection(
  presentation: CatalogPresentation | null,
  selection: CatalogSelection | null,
  onSelectionChange: (selection: CatalogSelection) => void,
): void {
  const [saved, setSaved] = useState<{ id: string | null } | null>(null);
  // Whether the restore decision was made; `remembered` is the value the host holds from then on.
  const decided = useRef(false);
  const remembered = useRef<string | null>(null);
  // The saved specification is listed but was not shown: keep it while the window stays on Home.
  const holdingSaved = useRef(false);

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    lastSelectedSpecification().then(
      (id) => {
        if (current) setSaved({ id });
      },
      () => {
        // The preference could not be read: start on Home, as when nothing is saved.
        if (current) setSaved({ id: null });
      },
    );
    return () => {
      current = false;
    };
  }, []);

  const shown = activeSpecificationId(selection);
  useEffect(() => {
    if (saved === null || presentation === null) return;
    if (!decided.current) {
      decided.current = true;
      remembered.current = saved.id;
      // A selection made before the catalog arrived is the person's and stays.
      const restored = selection === null ? restorableSpecification(saved.id, presentation) : null;
      if (restored !== null) {
        onSelectionChange({ kind: "specification", id: restored });
        return;
      }
      holdingSaved.current = saved.id !== null && catalogListsSpecification(saved.id, presentation);
    }
    if (holdingSaved.current) {
      if (shown === null) return;
      holdingSaved.current = false;
    }
    if (remembered.current === shown) return;
    remembered.current = shown;
    // Cosmetic: the host logs a failed write, and a lost value only means Home next time.
    saveLastSelectedSpecification(shown).catch(() => undefined);
  }, [saved, presentation, selection, shown, onSelectionChange]);
}
