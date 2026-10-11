# Active Activity on application launch — 2026-10-05

Activity starts active and automatically resumes eligible previously submitted editing work after native application setup and source discovery. Startup clears legacy manual, restart and shutdown pause reasons, including older pause rows without a reason. Existing intervention reasons stay retained; normal shutdown does not create a queue pause. No schema migration or dependency change is required.

The manual Pause command and native control are removed. Resume and Skip and resume remain available for intervention. The matched UniFFI contract replaces `pause_editing_queue` with `start_editing_queues`; bindings were regenerated through the app build. Opening storage or reading Activity remains passive. Queue ownership, fresh source capture, review settlement, required saved results and uncertain provider delivery retain their existing checks. Unowned active attempts become Interrupted and remain recovery-blocked rather than replayed. Expired confirmed session Stop intents settle before independent work advances.

Native observation includes the brief queue Running/provider Queued transition, so Activity continues refreshing through admission and shows later failure holds without manual refresh. Disposable core/native fixtures now install explicit intervention holds directly rather than relying on a product Pause API.

## Validation

- `scripts/test-core.sh -p peer-spec-core --lib scheduling_startup`: 3 regression tests passed across both ordered modes. Covered legacy pause variants, exact retained input, repeated startup calls, failure exclusion, retained error reasons, interrupted attempts, confirmed expired Stop intents and shutdown without a pause.
- `scripts/test-core.sh -p peer-spec-core --lib agent::scheduling::tests`: 47 passed, 2 fixture seed tests ignored. Existing admission, context, prerequisite, review, cancellation, ownership and migration checks passed.
- `scripts/test-core.sh -p peer-spec-ffi --lib`: 1 passed.
- `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh`: final complete release build, Rust formatting check, generated Swift bindings, resource packaging and ad-hoc signing verification passed.
- `scripts/test-native-proposals.sh --activity-startup-only`: passed against legacy paused queued submissions and an intentionally missing provider. Production startup dispatched the first retained admission, held its failure and retained its queued successor. Error recovery then observed the successor failure without manual refresh. Skipping both restored active Single worker Activity without Pause; idle Sequential Activity also lacked Pause. Source bytes remained unchanged.
- `scripts/test-native-conversations.sh --agent-send-only`: passed queue coalescing, queue badge reorder/cancellation, Ask warning and withdrawal, pending-chat updates, failed-save recovery, fast queue completion, both ordered session Stop/Continue flows, five-second expiry and draft preservation.
- `scripts/test-native-proposals.sh --activity-inline-only`: passed retained inline diff/navigation, source-decision exclusion, no provider turn, pending-mode refresh and active parallel-history exclusion from queue blockers.
- `git diff --check`: passed.

The shell sandbox could not connect GUI processes to macOS WindowServer; GUI checks were rerun outside that sandbox. One initial native assertion used SwiftUI Accessibility lookup for the AppKit settings button; it was corrected to the established native control lookup and the final test passed. An existing deprecated Accessibility setup warning remains unchanged. The separate manual verification bundle also emitted AttributeGraph cycle diagnostics during presentation changes; no visible failure was observed, and their origin was not investigated in this increment.

## Visual inspection

Inspected the rebuilt app through a separate verification bundle with disposable source/state and the real production window/toolbar. Confirmed active idle Activity and error-held Single worker Activity with retained source. The final mounted production-workbench check used the unified toolbar and full-size content configuration at 1280 × 820 in light appearance and 900 × 600 in dark appearance. Rendered popovers were inspected for header alignment, settings/context controls, error actions, retained request rows and empty/active states; no clipping or new truncation was observed.

- [Error-held Single worker in light appearance](../screenshots/startup-activity/activity-startup-error-light.png)
- [Recovered active Single worker in light appearance](../screenshots/startup-activity/activity-startup-worker-active-light.png)
- [Active Sequential at the narrow dark window size](../screenshots/startup-activity/activity-startup-active-dark-narrow.png)

No live-model editing quality, performance benchmark, broad workspace validation or new APFS-remount claim is made. Startup checks use deliberately missing providers, synthetic lifecycle outcomes and disposable local storage.
