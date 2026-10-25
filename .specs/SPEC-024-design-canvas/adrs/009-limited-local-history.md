# ADR-009 — History is a limited, clearable local history on the host

Status: **Proposed (2026-10-24), revised 2026-10-25.** Follows D46–D49.

## Context

The user wants Miro-like version history for designs and canvases (see earlier versions, restore one, undo and redo),
limited and clearable, for the whole app later, and not something guests can use to revert the host's files. Editors
keep such history apart from version control: IntelliJ's Local History keeps 5 working days by default, has a size
limit and lives in the IDE's system directory; VS Code keeps 50 entries per file in its user data folder; Eclipse sets
days, entries per file and file size. Miro keeps hourly board versions for 90 days and Figma's free plan shows 30 days
(research §7). Peer Spec's proposals are permanent evidence.

## Decision

A separate **local history** table on each device records a version entry for every own change and every accepted
agent change of a text document: who, when, a summary and the before and after objects. Per document it keeps the
last 5 days on which the document changed and at most 100 entries; the store stays within 256 MiB. Clear history
empties one document or all and frees the stored copies nothing else uses; it never touches files, discussions,
change cards or proposals. History previews an
entry's bytes and **Restore this version** writes them as a new own change. Undo and redo walk the person's own
entries while the file is unchanged since. Local history is never replicated; guests have no Version history, Undo or
Restore. The panel is called Version history, apart from the agent's Edit history.

## Alternatives

- **History read from accepted proposals** (this ADR's first version): no new store, but it cannot be limited or
  cleared, and own changes would have to become permanent proposals.
- **Snapshots on a timer** (Miro): misses changes between snapshots and stores whole states that did not change.
- **Shared history** (every member sees the host's): needs replication and rules for who may clear it for others;
  the user chose per device, and guests do not need it.
- **Git history as the version list**: only committed states, depends on the repository (SPEC-029, SPEC-030).

## Consequences

- Versions older than the limits are gone; Git and agent proposals remain the long-term record.
- Edits made outside the app appear as a jump between versions.
- Showing History for Markdown and other documents needs only an entry point and its own specification; the store
  already records them.
