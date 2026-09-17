# Edited discussion attachments — 2026-09-17

The user reported that editing a commented diagram removed its attachment and
prevented continuing the discussion in place. The exact-text resolver returned
`RemovedContent` before attempting any recovery when the selected bytes changed.

Rust now recovers edited selections through Markdown block correspondence.
Unique unchanged blocks delimit a replacement region containing exactly one old
and one new block of the same kind. A single-block document can establish this
correspondence without surrounding blocks. Whole-diagram anchors follow the
complete current Mermaid source; passage ranges map through character edits
inside the matched block. This uses the existing pulldown-cmark and similar
dependencies. No new dependencies, database migrations or FFI changes were added.

Original evidence, thread IDs and explicit human reattachment history stay
unchanged. Recovery is recomputed from retained evidence on reads, including
after restart. It does not grant source-write authority or resolve discussions.
Deleted targets, ambiguous replacement blocks, changed kinds and exhausted
budgets remain unattached. Recovery is not semantic matching and does not claim
to follow arbitrary multi-block rewrites or simultaneous moves and rewrites.

## Validation

- Focused anchor tests: 11 passed, covering changed text and diagrams, UTF-8,
  CRLF, deletion, ambiguous replacements, kind changes and deadline exhaustion,
  alongside the existing exact-text relocation regressions.
- Real SQLite/filesystem integration: a posted whole-diagram discussion survived
  two atomic saves and Workbench restarts. Both subsequent replies used the
  original thread. Original source evidence and attachment version stayed intact;
  no explicit reattachment events were fabricated.
- Full `scripts/test-core.sh`: 151 passed, 11 existing opt-in tests ignored.
- Complete offline `scripts/build-app.sh`: Rust release build, regenerated Swift
  bindings, Swift release build, app packaging and ad-hoc signature verification
  passed. Output: `.build/Peer Spec.app`.
- Rust formatting and `git diff --check` passed.
- Native interactive marker placement was not manually exercised. The existing
  reader consumes the returned current revision and byte range; no Swift UI or
  renderer implementation changes were required.
