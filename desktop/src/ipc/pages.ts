import { call } from "./host";

/**
 * Pages as PDF and on paper (SPEC-034 D9, `commands/pages.rs`): the host renders the shown design
 * or document in a window of its own, so the PDF and the print hold the page alone. The PDF's
 * bytes never come here; the host saves them with the native Save dialog.
 */

let unavailable: Promise<string | null> | null = null;

/**
 * Why pages cannot be saved as PDF or printed on this platform (macOS for now), or `null` where
 * they can. Asked once per window.
 */
export function pageExportUnavailable(): Promise<string | null> {
  unavailable ??= call<string | null>("page_export_unavailable").catch((error: unknown) => {
    unavailable = null;
    throw error;
  });
  return unavailable;
}

/** Saves the design view `viewId` of this window as an A4 PDF; cancellation writes nothing. */
export function exportDesignPdf(viewId: string): Promise<void> {
  return call("export_design_pdf", { view_id: viewId });
}

/** Prints the design view `viewId` of this window alone; resolves once the print dialog is shown. */
export function printDesign(viewId: string): Promise<void> {
  return call("print_design", { view_id: viewId });
}

/** Saves the saved document as the reader renders it, as an A4 PDF; cancellation writes nothing. */
export function exportDocumentPdf(specificationId: string, relativePath: string): Promise<void> {
  return call("export_document_pdf", { specification_id: specificationId, relative_path: relativePath });
}

/** Prints the saved document as the reader renders it; resolves once the print dialog is shown. */
export function printDocument(specificationId: string, relativePath: string): Promise<void> {
  return call("print_document", { specification_id: specificationId, relative_path: relativePath });
}
