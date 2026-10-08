import { createContext, type ReactNode, useContext, useEffect, useId, useMemo, useState } from "react";

import { InlineNotice } from "../components";
import type { OpenDocument } from "../generated/bindings";
import { setOpenDocuments } from "../ipc/documents";
import { describeFailure } from "../ipc/host";
import { OpenDocumentRegistrations } from "./openDocumentRegistrations";

const Context = createContext<{ registrations: OpenDocumentRegistrations; failure: string | null } | null>(
  null,
);

/** Owns the displayed files of one application window; the host releases them on destruction. */
export function OpenDocumentsProvider({ children }: { children: ReactNode }) {
  const [failure, setFailure] = useState<string | null>(null);
  const [registrations] = useState(() => new OpenDocumentRegistrations(setOpenDocuments));
  useEffect(() => {
    const unsubscribe = registrations.observeSettlements((error) => {
      setFailure(error === null ? null : describeFailure(error));
    });
    return () => {
      unsubscribe();
      registrations.clear();
    };
  }, [registrations]);
  const value = useMemo(() => ({ registrations, failure }), [registrations, failure]);
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

/** An actionable registration failure, shown with the window's other content notices. */
export function OpenDocumentNotice() {
  const failure = useContext(Context)?.failure;
  return failure === null || failure === undefined ? null : (
    <InlineNotice title="Document changes are not observed">{failure}</InlineNotice>
  );
}

/** Registers the saved revision a reader or shown discussion displays; navigation releases it. */
export function useOpenDocument(document: OpenDocument | null): void {
  const context = useContext(Context);
  if (context === null) throw new Error("useOpenDocument needs an OpenDocumentsProvider");
  const { registrations } = context;
  const id = useId();
  const specificationId = document?.specification_id;
  const path = document?.relative_path;
  const revision = document?.revision;
  useEffect(() => {
    registrations.replace(
      id,
      specificationId === undefined || path === undefined || revision === undefined
        ? null
        : { specification_id: specificationId, relative_path: path, revision },
    );
    return () => {
      registrations.replace(id, null);
    };
  }, [registrations, id, specificationId, path, revision]);
}
