import { InlineNotice } from "../../components";
import type { CatalogPresentation } from "../../generated/bindings";
import { useReadingRecords } from "../reader/readingRecords";
import { HomeSection } from "./HomeSection";
import { continueLines } from "./homeModel";

/**
 * Continue (REQ-096.1, Q2): the specifications read most recently, each with the document it was
 * left at. Choosing one opens that document, at the position it was left. The list is the core's
 * reading history, kept current by the reader as documents are shown; nothing is drawn before the
 * first reading.
 */
export function ContinueSection({
  presentation,
  onOpenDocument,
}: {
  presentation: CatalogPresentation | null;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const readings = useReadingRecords();
  const lines = continueLines(readings.recent, presentation);
  if (lines.length === 0 && readings.failure === null) return null;
  return (
    <HomeSection
      title="Continue"
      notice={
        readings.failure === null ? undefined : (
          <InlineNotice title="Couldn't read recent specifications">{readings.failure}</InlineNotice>
        )
      }
    >
      {lines.map((line) => (
        <li key={line.specificationId} className="home-row">
          <button
            type="button"
            className="home-row-line"
            aria-label={`${line.title}, ${line.caption}`}
            onClick={() => {
              onOpenDocument(line.specificationId, line.path);
            }}
          >
            <span className="home-row-main">
              <span className="home-row-title" title={line.title}>
                {line.title}
              </span>
              <span className="home-row-caption" title={line.path}>
                {line.caption}
              </span>
            </span>
          </button>
        </li>
      ))}
    </HomeSection>
  );
}
