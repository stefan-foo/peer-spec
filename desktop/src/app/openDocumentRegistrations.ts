import type { OpenDocument } from "../generated/bindings";
import { entityKeys } from "./entityCache";

/** One window's displayed documents. Writes are serialized and coalesced so a slow navigation
 * update cannot overwrite a newer one. Multiple controls can display the same file. */
export class OpenDocumentRegistrations {
  private readonly documents = new Map<string, OpenDocument>();
  private pending = false;
  private writing = false;

  constructor(
    private readonly send: (documents: OpenDocument[]) => Promise<void>,
    private settled: ((error: unknown) => void) | null = null,
  ) {}

  /** Observes writes only while the owning window is mounted, including StrictMode replay. */
  observeSettlements(observer: (error: unknown) => void): () => void {
    this.settled = observer;
    return () => {
      if (this.settled === observer) this.settled = null;
    };
  }

  replace(control: string, document: OpenDocument | null): void {
    if (document === null) this.documents.delete(control);
    else this.documents.set(control, document);
    this.pending = true;
    void this.flush();
  }

  clear(): void {
    this.documents.clear();
    this.pending = true;
    void this.flush();
  }

  private async flush(): Promise<void> {
    if (this.writing) return;
    this.writing = true;
    while (this.pending) {
      this.pending = false;
      const unique = new Map<string, OpenDocument>();
      for (const document of this.documents.values()) {
        const key = entityKeys.document(document.specification_id, document.relative_path);
        if (!unique.has(key)) unique.set(key, document);
      }
      try {
        await this.send([...unique.values()]);
        this.settled?.(null);
      } catch (error: unknown) {
        this.settled?.(error);
      }
    }
    this.writing = false;
  }
}
