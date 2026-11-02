import { Icon, IconButton } from "../../components";
import type { RepositorySnapshot } from "../../generated/bindings";
import { MiddleTruncatedName } from "./MiddleTruncatedName";
import { checkoutName } from "./repositoryModel";

/** Exact local date and time of a passive Git read; never a relative age. */
export function exactGitTime(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  return new Intl.DateTimeFormat(undefined, {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  }).format(date);
}

/**
 * The popover's first row: the checkout (its branch, `Detached at <sha>` or `No commits`), an orange
 * dot for local changes, its configured remote branch with the commits ahead and behind as of the
 * last fetch, the exact fetch time, and Fetch. It reads only the latest snapshot. The checkout's
 * folder is the tooltip.
 */
export function CurrentBranchHeader({
  snapshot,
  fetchDisabled,
  onFetch,
}: {
  snapshot: RepositorySnapshot;
  fetchDisabled: boolean;
  onFetch: () => void;
}) {
  const counts = [
    snapshot.ahead > 0 ? `↑${String(snapshot.ahead)}` : null,
    snapshot.behind > 0 ? `↓${String(snapshot.behind)}` : null,
  ]
    .filter(Boolean)
    .join(" ");
  const spoken = [
    snapshot.ahead > 0 ? `${String(snapshot.ahead)} ahead` : null,
    snapshot.behind > 0 ? `${String(snapshot.behind)} behind` : null,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <div className="repository-header" title={snapshot.root}>
      <div className="repository-header-text">
        <span className="repository-current-name">
          <MiddleTruncatedName text={checkoutName(snapshot)} />
          {snapshot.has_changes && (
            <span className="repository-changes-dot" role="img" aria-label="Local changes" />
          )}
        </span>
        <span className="repository-meta">
          <span className="repository-meta-upstream">{snapshot.upstream ?? "No remote branch"}</span>
          {counts !== "" && (
            <>
              <span aria-hidden="true">·</span>
              <span className="ps-visually-hidden">{spoken}</span>
              <span aria-hidden="true">{counts}</span>
            </>
          )}
          {snapshot.last_fetch !== null && (
            <>
              <span aria-hidden="true">·</span>
              <span>Fetched {exactGitTime(snapshot.last_fetch)}</span>
            </>
          )}
        </span>
      </div>
      <IconButton
        label="Fetch"
        icon={<Icon name="refresh" size={14} />}
        disabled={fetchDisabled}
        onClick={onFetch}
      />
    </div>
  );
}
