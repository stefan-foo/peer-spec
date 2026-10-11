import type { ConflictPolicy, EditingMode } from "../../generated/bindings";

/**
 * The choices of the Agent edits page as values over `EditingOptions`, so the page only presents
 * them. The core owns the options and their validation.
 */

/** The conflict handling choices in Swift's order and wording. */
export const conflictChoices: ReadonlyArray<{ value: ConflictPolicy; label: string }> = [
  { value: "CurrentBehavior", label: "Review changed targets" },
  { value: "CleanMerge", label: "Merge independent changes" },
  { value: "ReconcileOverlap", label: "Merge and reconcile overlap" },
];

/** The explanations behind the info icons of the options, shared by Settings and Activity. */
export const conflictInfo = {
  title: "About conflict handling",
  details:
    "Applies to future requests. Clean merging preserves unambiguous independent line changes. Reconciliation permits one additional model turn for overlap and requires a compatibility decision. Automatic source application still requires each request's separate Auto-approve selection. A clean text merge does not prove that requirements agree.",
};

/**
 * The agent modes a new specification can start in (REQ-094.5, D2, D16): the core's `SingleWorker`
 * is the third, shown as One session. The Single worker context options are not offered.
 */
export const defaultModeChoices: ReadonlyArray<{ value: EditingMode; label: string }> = [
  { value: "ParallelSessions", label: "At the same time" },
  { value: "SequentialSessions", label: "One at a time" },
  { value: "SingleWorker", label: "One session" },
];
