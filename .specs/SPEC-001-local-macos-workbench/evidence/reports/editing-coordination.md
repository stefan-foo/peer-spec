# Specification editing coordination — implementation evidence

Date: 2026-10-03. The user authorized all four increments from the conflict analysis and specified independent coordination per specification. This report records the Rust/UniFFI/native implementation and checks that ran; it does not claim live-model effectiveness or throughput improvements.

## Delivered behavior

- Parallel sessions remain default. Sequential sessions and Single worker are independently selected for each specification, activate after app restart, and restore queues paused. Explicit Submit/Resume starts the eligible dispatcher; merely reading a view, changing a mode or selecting Fresh/Compact does not launch a provider.
- Immutable submissions retain exact instruction, origin/message version, refinement, model/reasoning, approval and conflict policy. Admission bounds are 100 unsettled jobs and 8 MiB per specification. Waiting/review jobs hold no provider slots; eligible specification heads share four slots fairly.
- Fresh capture follows verified predecessor source settlement. Partial acceptance blocks successors; No changes does not satisfy a declared saved-result prerequisite. Failures/rejections/cancellation pause work. Reorder, revision, cancellation and resume use expected versions; revisions retain original attribution and logical prerequisite links.
- Single worker excludes originating chat history and unrelated discussion exports. Personal Ask continuity remains separate. Only explicitly submitted text and selected refinement enter the worker instruction. Up to 20 retained source/job receipts are available in its checked context capture. Configuration, explicit fresh context, optional inactivity or 20 settled jobs rotate context. Supported compaction is correlated and bounded; uncertainty retains the pending fence.
- Clean merging is a separate captured opt-in. It prepares current-to-merged bytes using existing bounded correspondence, preserves proposal base/evidence, revalidates current authority and bytes, and retries once only before a journal/reservation exists. A fully satisfied eligible result records success without another source revision.
- Opted-in overlap reconciliation permits one fresh child turn in a separate context, linked to the original request/proposal and restricted to its affected files. Source operation evidence is retained without another chat’s private instructions. Compatible, NeedsClarification and InsufficientEvidence decisions determine application/review; missing authority, invalid text, exceeded bounds and recovery cannot authorize a model workaround.
- Native Agent activity exposes current/pending mode, queue, original instructions/chats, questions, updates, review and context options. Single worker submission preserves personal Ask controls; empty input cannot implicitly resubmit a selected older comment. Narrow composers wrap controls and retain the readable Submit button.

## Validation that ran

| Check | Result and scope |
| --- | --- |
| `scripts/test-core.sh -p peer-spec-core --lib agent::scheduling::tests` | 14 passed; one disposable native fixture seed deliberately ignored. Covers restart generations, frozen/idempotent admission, bounds/capacity, per-spec isolation, dependencies, fresh capture after review, partial acceptance, revision, merge/satisfied results, reconciliation scope/decision, cancellation, uncertain context and transactional schema upgrades. |
| `scripts/test-core.sh` | Full core/FFI workspace passed after final Rust edits: core unit tests 210 passed / 9 intentionally ignored; integration suites and FFI passed. Includes correlated compaction success/refusal tests and existing source/provider/persistence regressions. |
| `scripts/test-native-proposals.sh --editing-coordination-only` | Passed with actual production WorkbenchView/full-size toolbar configuration at 1280×820 and 900×600; inspector at initial size and 700×520; help opens; mode selection is per-spec and pending restart; reorder/revision retain input; explicit durable submission stays paused and leaves source unchanged. Loaded-model and narrow Submit containment checks pass. |
| `scripts/test-native-conversations.sh --composer-preferences-only` | `NATIVE_COMPOSER_PREFERENCES_RESTART=PASS`; `NATIVE_NEW_DISCUSSION_MODE=PASS`. |
| `scripts/test-native-proposals.sh --agent-edits-only` | `AUTOMATIC_EDIT_APPROVAL_SETTINGS_RESTART_TRANSCRIPT_AND_READER=PASS`. |
| `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh` | Complete Apple Silicon Rust/Swift release build, Rust formatting, generated UniFFI bindings, resources and local ad-hoc signing passed. Output: `.build/Peer Spec.app`. |
| Rebuilt application inspection | Actual production toolbar, worker composer, originating-chat navigation, native inspector/help and expanded Agent edits settings inspected using disposable paused state. Light and dark appearances inspected. No worker/model turn submitted during visual inspection. |
| `git diff --check` | Passed. |

Native execution initially stopped before window creation because sandboxed AppKit could not register with macOS; desktop-access retries were approved and passed. A first narrow-control check caught truncated submission text; the wrapping fix passed the final check. Native captures and actual app screenshots confirm the full neighboring layout. Existing deprecated accessibility API warnings remain in test drivers.

## Contracts, rollout and limits

Schema 9 transactionally upgrades schema 7/8 while retaining admissions, captures, owner tokens and source journals. Personal discussion and worker provider reservations are distinct; the shared limit remains four. Typed editing records/commands and Queued/Applying statuses require matched regenerated UniFFI/Swift builds. Older binaries refuse upgraded state; use another data directory to retain older-build state. Default scheduling and approval remain unchanged for existing users.

Restart the rebuilt app to load the new binary and activate a saved editing mode. Resume each paused specification explicitly. Mode activation fences obsolete instances; OS leases rather than timeouts establish ownership. Cancellation before source authority prevents automatic apply; a journalled operation settles/recovers and reports saved bytes. It cannot promise that Stop erased an already saved change.

These checks do not establish live-model reconciliation quality, real provider compaction completion, comparative latency/context quality, APFS remount recovery, shared LAN delegation or an Electron presentation. Real provider discovery supplied metadata only; no real model turn was selected. External editors and instances with different data directories can still modify the same source; final identity/byte checks remain necessary. A clean line merge or model Compatible decision does not prove arbitrary requirements agree.

## Visual evidence

Screenshots use synthetic specification/discussion data:

- [Actual worker composer, dark](../screenshots/editing-coordination/actual-worker-composer-dark.png)
- [Actual worker inspector, dark](../screenshots/editing-coordination/actual-worker-inspector-dark.png)
- [Actual worker inspector, light](../screenshots/editing-coordination/actual-worker-inspector-light.png)
- [Actual Agent edits settings, light](../screenshots/editing-coordination/actual-agent-settings-light.png)
- [Narrow mounted composer with loaded model and queued receipt](../screenshots/editing-coordination/mounted-worker-composer-narrow.png)
- [Narrow mounted inspector with retained revision history](../screenshots/editing-coordination/mounted-worker-inspector-narrow.png)
