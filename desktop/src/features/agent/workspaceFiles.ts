import type { AgentRun, ExcludedReason, WorkspaceNote } from "../../generated/bindings";

/** The reasons of a file that no suggestion was derived from; a file changed outside the specification is a row of its turn change's card (SPEC-035 D5). */
export type SuggestionExclusion = Exclude<ExcludedReason, { OutsideSpecification: unknown }>;

/** Why the turn's suggestion left a workspace file out (SPEC-016 A12). */
export function excludedReasonText(reason: SuggestionExclusion): string {
  switch (reason) {
    case "Link":
      return "Left out: links are not collected";
    case "NotText":
      return "Left out: only text files are collected";
    case "TooLarge":
      return "Left out: larger than 2 MiB";
    case "SkippedFolder":
      return "Left out: this folder is never collected";
    case "InvalidPath":
      return "Left out: this name cannot be used in a specification";
    case "Unreadable":
      return "Left out: this entry could not be read";
    case "FileFolderSwap":
      return "Left out: a file and a folder swapped places";
    case "OutsideCreationFolder":
      return "Left out: outside the specification folder";
  }
}

/** The wording of a file the synchronization before the turn discarded: an edit in the agent's copy no suggestion holds. */
export const discardedText = "Not kept: changed in the agent’s copy without a suggestion";

/** The heading of the list, which opens as a disclosure under the work line. */
export const notIncludedHeading = "Not included in the suggestion";

/** One file of the list with the reason it is not part of the suggestion. */
export interface NotIncludedFile {
  path: string;
  reason: string;
}

/** A notice about the agent's copy that the person should know before reading the result. */
export interface WorkspaceNotice {
  severity: "warning" | "information";
  text: string;
}

/** What a turn's workspace left out or lost, from the run's record. */
export interface WorkspaceResult {
  files: NotIncludedFile[];
  notices: WorkspaceNotice[];
}

function noticeOf(note: WorkspaceNote): WorkspaceNotice[] {
  switch (note.kind) {
    case "Recreated":
      return [
        {
          severity: "warning",
          text: "The agent’s copy was missing and was made again; earlier unreviewed edits in it are lost",
        },
      ];
    case "NotReapplied":
      return [
        ...note.blocking.map((file) => ({
          severity: "warning" as const,
          text: `Not carried over: ${file} changed in the specification`,
        })),
        ...note.skipped.map((file) => ({
          severity: "warning" as const,
          text: `Not carried over because another file could not be: ${file}`,
        })),
      ];
    default:
      // The other notes inform the agent's next instructions; the review surfaces show the rest.
      return [];
  }
}

/** The files left out and discarded and the copy's notices, or `null` when there is nothing to show. */
export function workspaceResult(run: AgentRun): WorkspaceResult | null {
  const files: NotIncludedFile[] = [
    ...(run.excluded_files ?? []).flatMap((file) =>
      typeof file.reason === "string"
        ? [{ path: file.relative_path, reason: excludedReasonText(file.reason) }]
        : [],
    ),
    ...(run.discarded_files ?? []).map((path) => ({ path, reason: discardedText })),
  ];
  const notices = (run.workspace_notes ?? []).flatMap(noticeOf);
  return files.length === 0 && notices.length === 0 ? null : { files, notices };
}
