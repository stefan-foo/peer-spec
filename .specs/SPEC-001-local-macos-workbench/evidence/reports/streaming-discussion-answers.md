# Streaming discussion answers

Validated on 2026-10-02.

## Change

The Rust output stream now exposes the decoded top-level answer while known commentary and final-answer items arrive. JSON framing, proposal fields and unknown phases remain private. Incomplete escapes, including surrogate pairs, wait for complete characters. The existing native provisional response area displays these previews; final validation and atomic answer/proposal publication remain unchanged. Pending previews flush at the existing 200 ms bound even when the provider pauses. Native polling remains 300 ms.

No dependency, database migration, provider schema or FFI format change was required.

## Executed validation

- `scripts/test-core.sh -p peer-spec-core agent::output --lib`: 24 passed. Covers character boundaries, Unicode/JSON escapes, reordered fields, nested proposal isolation, answer limits, final publication, invalid proposals and rollback.
- `scripts/test-core.sh -p peer-spec-core agent::runner --lib`: 9 passed. Includes a real JSONL child fixture that pauses after an incomplete answer, delayed turn acknowledgement, cancellation without message publication, remote stop fencing, steering and asynchronous questions.
- `CARGO_BIN="$HOME"/.cargo/bin/cargo ./scripts/build-app.sh`: passed, including formatting, generated bindings, release packaging and ad-hoc signature checks. Subsequent changes were limited to cancellation test coverage and documentation.
- `git diff --check`: passed.

## Native and real-provider check

Launched an isolated copy of the rebuilt production app and exact production binary/window configuration, with a launcher supplying a disposable data directory under `.build/streaming-validation`. Used the configured GPT-6-Sol model at low reasoning to request 50 numbered observations about rainbows, without tools or file changes.

Inspected the native window and accessibility tree during execution: the provisional response contained four complete observations and an unfinished fifth while the working indicator and stop control remained present. A later observation showed 45 complete items and an unfinished 46th before completion. The composer and neighboring discussion controls remained visible. After completion the provisional area disappeared, one formatted Codex message contained all 50 observations, and ordinary composer controls returned.

Read-only observation of the disposable run recorded 199 nonempty running previews (including the preparation placeholder), followed by successful completion with 4,261 answer characters and no error. The first answer character appeared approximately 50 seconds before completion. This is one observed run, not a latency guarantee.

The walkthrough covered a global discussion in dark appearance at the standard 1280×820 window size. Inline/detached windows and other appearances were not separately exercised; they retain the same unchanged provisional-response component. Partial output remains plain text until the validated final message uses the existing formatted renderer.
