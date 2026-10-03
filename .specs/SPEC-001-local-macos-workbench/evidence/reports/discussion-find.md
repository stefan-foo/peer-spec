# Find in discussions — 2026-10-02

Ctrl-F opens Find in the visible discussion. Command-F follows focus, including the composer, without redirecting an inline composer's search to its surrounding document. The native bar provides case-insensitive search, match position/count, previous/next navigation and wraparound. Escape closes Find before its discussion. Search covers all posted message pages; it preserves unsent input and does not start an agent. Formatted mode searches rendered message text, and source mode searches Markdown.

## Validation

- Complete release app build, Rust formatting, regenerated Swift bindings, packaging and ad-hoc signature verification passed. The final standard output is `.build/Peer Spec.app`.
- `scripts/test-native-transcript.sh --find-only --keep-find-fixture` passed pagination, rendered/source highlights, UTF-16 offsets following emoji, phrases spanning inline formatting, forward/backward wraparound, no results, latest-query cancellation, reopening, Escape, draft preservation and the unchanged document Find route.
- Final checks also mount the production `ReaderDiscussionOverlay` and `DetachedConversationWindow`, verify composer-focus routing and require the composer to remain fully inside the window's content layout. Their complete screenshots were inspected, along with the 900×600 main discussion layout.
- Concurrent unrelated source writes interrupted later compiler runs. The final focused driver therefore compiled a frozen native source copy under `.build` with Swift 6 strict concurrency and `-Onone`, then ran the same `--find-only` checks successfully. All Find production sources were compared byte-for-byte with the working checkout. The complete production app separately passed its release build.
- Actual rebuilt-app interaction with disposable data verified Ctrl-F, field focus, highlighted results, Return navigation to a later page and a match deep inside a long message, Command-F from the composer, reopening and Escape. Formatted and source presentations were visually inspected in the real toolbar/window configuration.

Final result:

```text
NATIVE_DISCUSSION_FIND_PAGINATION=PASS MATCH_NAVIGATION=PASS RENDERED_AND_SOURCE_HIGHLIGHT=PASS ESCAPE_AND_DRAFT=PASS INLINE_AND_DETACHED=PASS DOCUMENT_FIND=PASS
```

Find targets posted message bodies. Drafts, provisional agent output and proposal controls are outside its text scope. No persistence, FFI, provider, source-authority or dependency contract changes were introduced. Broader native suites and real-provider calls were not required for this presentation-only change.
