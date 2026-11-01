import { useMemo } from "react";

import { SegmentedControl } from "../components";
import type { DocumentEntry } from "../generated/bindings";
import { readingRecords } from "../features/reader/readingRecords";
import { documentVariants } from "./documentTree";

interface DocumentVariantsProps {
  specificationId: string;
  documents: readonly DocumentEntry[];
  shownPath: string | null;
  onOpen: (path: string) => void;
}

/**
 * The variant switch of the document bar: when the shown file also exists at the same place in
 * sibling folders (an agent's proposals `p1-…`, `p2-…`, `p3-…`), one segment per folder, the shown
 * one selected, labelled with the folder name's first word when that tells them apart (the whole
 * name is the accessible name and tooltip). Choosing one opens that folder's file where the shown
 * one is read, for the documents whose reading position the reader keeps. Nothing is drawn
 * without variants.
 */
export function DocumentVariants({ specificationId, documents, shownPath, onOpen }: DocumentVariantsProps) {
  const variants = useMemo(() => documentVariants(documents, shownPath), [documents, shownPath]);
  if (variants === null || shownPath === null) return null;
  return (
    <SegmentedControl
      label="Same file in sibling folders"
      size="small"
      segments={variants.map((variant) => ({
        value: variant.path,
        label: variant.label,
        ...(variant.label === variant.folder ? {} : { fullLabel: variant.folder }),
      }))}
      value={shownPath}
      onChange={(path) => {
        if (path === shownPath) return;
        readingRecords.carryPosition({ specificationId, path: shownPath }, { specificationId, path });
        onOpen(path);
      }}
    />
  );
}
