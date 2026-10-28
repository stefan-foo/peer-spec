import type { RepositorySnapshot } from "../../generated/bindings";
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

/** The current branch and its configured upstream, based only on the latest snapshot. */
export function RepositoryRoute({ snapshot }: { snapshot: RepositorySnapshot }) {
  const counts = [
    snapshot.ahead > 0 ? `↑ ${String(snapshot.ahead)} ahead` : null,
    snapshot.behind > 0 ? `↓ ${String(snapshot.behind)} behind` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <div className="repository-route">
      <div className="repository-route-names">
        <strong>{checkoutName(snapshot)}</strong>
        <span aria-hidden="true">→</span>
        <span>{snapshot.upstream ?? "no remote branch"}</span>
      </div>
      <div className="repository-route-meta">
        {counts !== "" && (
          <span>
            {snapshot.ahead > 0 && snapshot.behind > 0 ? "Diverged · " : ""}
            {counts}
          </span>
        )}
        {snapshot.last_fetch !== null && <span>Fetched {exactGitTime(snapshot.last_fetch)}</span>}
      </div>
    </div>
  );
}
