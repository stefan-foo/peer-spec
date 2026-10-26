import { type CSSProperties, useLayoutEffect, useRef, useState } from "react";

import type {
  AppliedResult,
  CookingRequest,
  DesignResult,
  DesignResults,
  DesignViewport,
  ResultPlace,
} from "../../generated/bindings";
import { type DrawnBox, drawnBox, regionBox } from "./designSelection";
import type { PlaceMark, PlaceReports } from "./PlaceOverlay";
import { AppliedBar, CookingMarker, ResultBar } from "./ResultBar";
import type { StagePlacement } from "./useStagePlacement";

/** The gap between a place and the bar under it, and the bar's margin from the stage's edges. */
const gap = 6;
const margin = 8;
/** How far right of a place's corner the cooking marker starts, clear of the place's number badge. */
const badgeClearance = 12;

/** The element offset of a place, when it is on an element. */
function placeOffset(place: ResultPlace): number | null {
  return typeof place === "object" && "Element" in place ? place.Element.offset : null;
}

/**
 * What a screen shows of its agent results (SPEC-024 design §18): the newest pending result (none
 * while a kept version is viewed), the older ones for the bar's menu, the automatically applied
 * edits until the next selection, the elements to outline and the places the frame measures for the
 * bar and the cooking markers.
 */
export function useShownResult(results: DesignResults, viewing: boolean, selectionKey: string | null) {
  const shown = viewing ? null : (results.results[0] ?? null);
  const older = viewing ? [] : results.results.slice(1);
  // The applied bar and its outlines show until the next selection (REQ-229.6).
  const appliedId = results.applied?.summary.proposal_id ?? null;
  const [seen, setSeen] = useState<{ selection: string | null; dismissed: ReadonlySet<string> }>(() => ({
    selection: selectionKey,
    dismissed: new Set(),
  }));
  if (seen.selection !== selectionKey) {
    setSeen({
      selection: selectionKey,
      dismissed: selectionKey !== null && appliedId !== null ? new Set([...seen.dismissed, appliedId]) : seen.dismissed,
    });
  }
  const { dismissed } = seen;
  const applied: AppliedResult | null =
    viewing || shown !== null || results.applied === null || dismissed.has(results.applied.summary.proposal_id)
      ? null
      : results.applied;
  const outlined = shown?.changed_elements ?? applied?.changed_elements ?? [];
  // A cooking request's place is in the saved design, so its marker shows only while that is shown.
  const cooking = viewing || shown !== null ? [] : results.cooking;
  const measured = [
    ...(shown === null ? [] : [placeOffset(shown.place)]),
    ...cooking.map((request) => placeOffset(request.place)),
  ].filter((offset): offset is number => offset !== null);
  const marks: PlaceMark[] = outlined.map((offset) => ({
    key: `result-${String(offset)}`,
    at: { offset },
    kind: "added",
    label: "Changed by your agent",
  }));
  const stillCooking = shown !== null && results.cooking.some((request) => request.conversation_id === shown.summary.conversation_id);
  return { shown, older, applied, cooking, stillCooking, marks, offsets: [...measured, ...outlined] };
}

/** Where a place is in the frame's CSS pixels, or `null` when it is not drawn at this size. */
function boxOf(place: ResultPlace, reports: PlaceReports, viewport: Pick<DesignViewport, "width" | "height">): DrawnBox | null {
  if (place === "Screen") return null;
  if ("Area" in place) return regionBox(place.Area.region, viewport);
  const report = reports.get(place.Element.offset);
  return report === undefined || !report.visible ? null : drawnBox(report.bounds);
}

/**
 * The results' controls over the design: the result bar (or the applied bar) under the request's
 * first place, kept inside the stage and clear of the floating Discussions panel, at the top of the
 * design when the place is not drawn; and a "Cooking" marker at the first place of each request the
 * agent cooks (D66).
 */
export function DesignResultLayer({
  cooking,
  stillCooking,
  shown,
  older,
  applied,
  reports,
  viewport,
  scale,
  placement,
  titleOf,
  onChanges,
  onDecided,
  variant,
  onVariant,
}: {
  cooking: readonly CookingRequest[];
  /** A turn of the shown result's discussion runs. */
  stillCooking: boolean;
  shown: DesignResult | null;
  older: readonly DesignResult[];
  applied: AppliedResult | null;
  reports: PlaceReports;
  viewport: Pick<DesignViewport, "width" | "height">;
  scale: number;
  placement: StagePlacement;
  titleOf: (conversationId: string) => string;
  onChanges: (conversationId: string) => void;
  onDecided: () => void;
  /** The alternative shown of a variation result; `null` for any other result. */
  variant: number | null;
  onVariant: (variant: number) => void;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const [barSize, setBarSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = bar.current;
    if (element === null) return;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      setBarSize((previous) => (previous.width === width && previous.height === height ? previous : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [shown, applied]);

  const { origin, stage, covered } = placement;
  const inStage = (box: DrawnBox) => ({
    left: origin.left + box.x * scale,
    top: origin.top + box.y * scale,
    bottom: origin.top + (box.y + box.height) * scale,
  });
  const barPlace = shown?.place ?? "Screen";
  const anchor = boxOf(barPlace, reports, viewport);
  const room = stage.width - covered;
  // The bar wraps its controls rather than run under the floating panel.
  const maxWidth = Math.max(0, room - 2 * margin);
  const barStyle = (): CSSProperties => {
    const maximumLeft = Math.max(margin, room - barSize.width - margin);
    const maximumTop = Math.max(margin, stage.height - barSize.height - margin);
    if (anchor === null) {
      // The top of the design, centred on it.
      const centre = origin.left + (viewport.width * scale) / 2 - barSize.width / 2;
      return {
        left: Math.min(Math.max(margin, centre), maximumLeft),
        top: Math.min(Math.max(margin, origin.top + margin), maximumTop),
        maxWidth,
      };
    }
    const at = inStage(anchor);
    const below = at.bottom + gap;
    const top = below + barSize.height <= stage.height - margin ? below : at.top - gap - barSize.height;
    return {
      left: Math.min(Math.max(margin, at.left), maximumLeft),
      top: Math.min(Math.max(margin, top), maximumTop),
      maxWidth,
    };
  };

  return (
    <>
      {cooking.map((request) => {
        const box = boxOf(request.place, reports, viewport);
        const at = box === null ? { left: origin.left + margin, top: origin.top + margin } : inStage(box);
        return (
          <CookingMarker
            key={request.conversation_id}
            // Beside the place's number badge on its top-left corner, not over it.
            style={{ left: Math.max(margin, at.left + badgeClearance), top: Math.max(margin + 9, at.top) }}
          />
        );
      })}
      {shown !== null && (
        <ResultBar
          key={shown.summary.proposal_id}
          result={shown}
          older={older}
          stillCooking={stillCooking}
          variant={variant}
          onVariant={onVariant}
          titleOf={titleOf}
          style={barStyle()}
          barRef={bar}
          onChanges={onChanges}
          onDecided={onDecided}
        />
      )}
      {applied !== null && <AppliedBar applied={applied} style={barStyle()} barRef={bar} onChanges={onChanges} />}
    </>
  );
}
