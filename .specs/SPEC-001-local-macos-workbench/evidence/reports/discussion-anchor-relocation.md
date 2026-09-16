# Discussion anchor relocation — 2026-09-16

Implemented in Rust's `anchors` and discussion evidence loading. Same-path
atomic saves remain eligible inside the verified specification root. Changed
paths still require original file identity. Source-write identity checks are
unchanged. Matching keeps original anchors and explicit reattachment versions
immutable; no database or FFI record migration is required.

Unique exact selections survive nearby edits, shifted offsets and moves.
Repeated quotes require distinguishing unchanged context or a bounded Patience
diff whose unique equal spans map every occurrence in order. A changed count
of previously repeated quotes remains uncertain. Candidate search is capped;
the additive Rust `UnattachedReason::RelocationLimit` reports exhaustion without
claiming an exact occurrence count. The FFI attachment record still carries a
reason string. Whole-diagram matches remain complete Mermaid blocks.

Standalone `capture_source_anchor` / `capture_source_anchor_utf16` now retain
the immutable source object so public resolution can validate full original
evidence too. Empty inline composers keep their existing memory-only behavior;
their source becomes durable only with meaningful draft text. Existing stored
discussions already retain their original source objects and need no upgrade.

## Validation

- Core library: 91 passed, 5 existing opt-in provider/native fixture tests ignored.
- Conversation integration: 14 passed.
- Workbench integration: 11 passed.
- Regression cases cover edits before/after selections, moved passages, nearby
  context changes, atomic replacement, duplicate disambiguation, deleted
  duplicates, overlapping matches, UTF-8/emoji, CRLF surrounding text, rewritten
  selections, repeated-input limits and Mermaid block validity.
- Real SQLite/source proposal acceptance followed by Workbench restart keeps
  the unchanged passage at its shifted byte range and preserves original evidence.
- Rust formatting and `git diff --check` passed.
- Complete offline Apple Silicon app build, regenerated UniFFI bindings, Swift
  release build and ad-hoc signature verification passed. Output:
  `.build/Peer Spec.app`.
- Native interactive discussion placement was not manually exercised in this
  increment. The existing reader refresh path reloads attachment metadata.

## Dependency evidence

Pinned `similar` 3.2.0, Apache-2.0, with only `std` and `text`. Its selected
runtime dependency tree has no children; the downloaded crate declares no build
script and its source search found no `unsafe` code. Cargo also locks optional
`bstr` 1.13.1, which is not in the selected runtime tree. Both exact versions
are covered by refreshed metadata, notices and OSV evidence under `vendor`.
The 120-package OSV batch returned no advisory IDs on 2026-09-16; this is a
point-in-time advisory check, not a permanent security guarantee. Offline
license verification passed for all 120 locked registry packages.

The notice generator now reuses fallback license text only for the same
package/version/archive checksum, allowing unrelated lockfile additions while
preserving the audit binding.

## Limits

Matching does not automatically attach rewritten selected text, infer uncertain
renames or use fuzzy semantic similarity. Budget exhaustion remains unattached.
The model treats a verified same-specification path as document continuity
across atomic replacement; it never grants filesystem write authority from
that correspondence. No new source history or automatic resolution is recorded.
