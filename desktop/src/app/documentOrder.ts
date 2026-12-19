import type { DocumentEntry } from "../generated/bindings";

/** One order for the tabs, both trees, keyboard cycling and review. Only top-level paths match. */
const labels = {
  "README.md": "README",
  "requirements.md": "Requirements",
  "proposal.md": "Proposal",
  "spec.md": "Spec",
  "plan.md": "Plan",
  "design.md": "Design",
  "tasks.md": "Tasks",
};

type DocumentName = keyof typeof labels;

function order(paths: ReadonlySet<string>): DocumentName[] {
  // Existing PeerSpec folders can also contain proposals. Keep their original tab set.
  return paths.has("requirements.md")
    ? ["README.md", "requirements.md", "design.md", "tasks.md"]
    : ["README.md", "proposal.md", "spec.md", "plan.md", "design.md", "tasks.md"];
}

/** Lead with the conventional Markdown documents, keeping inventory order for all others. */
export function sortTopLevel(documents: { path: string }[]): void {
  const names: readonly string[] = order(new Set(documents.map(({ path }) => path)));
  const rank = (path: string) => {
    const index = names.indexOf(path);
    return index < 0 ? names.length : index;
  };
  documents.sort((a, b) => rank(a.path) - rank(b.path));
}

/** Keep at most four tabs in mixed folders. More always opens the full inventory. */
export function quickDocuments(entries: readonly DocumentEntry[]): { path: string; label: string }[] {
  const paths = new Set(
    entries.filter((entry) => entry.kind === "Markdown").map((entry) => entry.relative_path),
  );
  return order(paths)
    .filter((path) => paths.has(path))
    .slice(0, 4)
    .map((path) => ({ path, label: labels[path] }));
}
