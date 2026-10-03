# Automatic approval of agent changes

Validated on 2026-10-02 for the authorized saved auto-approval option.

Settings → Agent edits → Auto-approve agent changes saves immediately in the core-owned `agent-edits.json`. Each new Request edit captures its approval; Ask remains answer-only. Successful completed edits use the existing checked source journal and refresh the affected reader. Applied evidence stays collapsed in the transcript without Accept controls. Changed targets retain a visible failure and the answer/evidence; terminal replays never reapply files.

Executed checks:

- `scripts/test-core.sh -p peer-spec-core agent::output::tests --lib`: 15 passed; native fixture seeder excluded by its explicit ignored marker.
- `scripts/test-core.sh -p peer-spec-core preferences::tests --lib`: 5 passed.
- `scripts/test-core.sh -p peer-spec-core agent::capture::prompt_tests --lib`: 2 passed.
- `scripts/test-core.sh -p peer-spec-core review:: --lib`: 36 passed; 3 fixture seeders excluded.
- `scripts/build-app.sh` with Rust 1.98.1: complete offline Rust/Swift release build, regenerated UniFFI bindings, packaging, formatting and ad-hoc signature verification passed.
- `scripts/test-native-proposals.sh --agent-edits-only`: passed with disposable fixtures. Verified immediate toggle persistence, restart/other-settings independence, visible native help, accepted transcript without decisions, and reader refresh through the production completion callback. Desktop execution was necessary because sandboxed AppKit startup aborted.
- Actual rebuilt app inspection with a separately identified disposable QA bundle: Settings layout at its production 720×480 size; saved Revised document and collapsed Applied changes transcript at the production 1280×820 window size in dark appearance. Neighboring navigation, toolbar, discussion header and composer remained visible and unclipped. Native help text was also rendered in its visible popover by the mounted check.
- `git diff --check`: passed.

The native checks use synthetic successful terminal output and real core source application. No live provider/model invocation was selected. Light appearance and a resized discussion window were not separately exercised for this setting; its fixed Settings layout and existing transcript row layout are retained.

The new capture boolean defaults legacy evidence to explicit review. The approval file and UniFFI methods are additive; SQLite and provider output formats are unchanged. A crash before source preparation retains pending evidence for explicit review; prepared operations use existing source recovery. Direct provider writes, new-file editing and Keep/Undo are outside this increment.

## Per-session approval increment — 2026-10-02

The shared composer now offers Agent edit approval beside model selection: Use app setting, Review changes and Auto-approve changes. An optional session override is saved through existing composer preferences and restored by all editors. Explicit choices remain independent of app defaults and other sessions. Legacy preference JSON inherits the app setting; malformed approval values refuse capture. Native admission flushes unsaved preferences before entering Rust, and captures continue to retain their admitted approval.

Validation after this increment:

- `scripts/test-core.sh -p peer-spec-core agent::capture::prompt_tests --lib`: 3 passed, including both override directions, clearing to app defaults, immutable admitted approval and malformed session data.
- `scripts/test-core.sh -p peer-spec-core --test conversations composer_choices_follow_drafts_and_posted_discussions_across_restart`: 1 passed; draft/post/reply transfer, independent discussion choices, restart, later app-setting saves and failed-save preservation.
- `scripts/test-core.sh -p peer-spec-core agent::output::action_tests --lib`: 6 passed with synthetic providers, including admission boundaries and atomic output rules.
- `scripts/build-app.sh`: final complete release/FFI/Swift/package/sign verification passed. Bindings were regenerated from source.
- `scripts/test-native-conversations.sh --composer-preferences-only`: `NATIVE_COMPOSER_PREFERENCES_RESTART=PASS` and `NATIVE_NEW_DISCUSSION_MODE=PASS`. Tests include independent true/false session choices across restart, failed preference save/quit, retry, and clearing the override. The first attempt overlapped regenerated bindings and was discarded; the rerun after the final build passed.
- Actual rebuilt QA bundle with isolated retained fixtures: selected Auto-approve changes through the native composer menu, verified its SQLite preference, quit/reopened the app, and observed the restored selection. Inspected the complete global editor and inline reader/composer, including the compact width reached by its native resize action. The neighboring input/mode/refiner/send controls remain visible. The separate inline session inherited the default while the global session retained explicit auto-approval. Settings and its updated explanation were inspected; the native accessibility tree reported the open help popover, while the main-window screenshot omits that separate popover surface.
- `git diff --check`: passed.

No live provider turn was run for this increment. The QA provider/model choices were unavailable, so a loaded long-model/reasoning layout and detached-window visual walkthrough were not repeated. The approval control reuses the shared composer. Existing real app processes, active user agents and local user settings were not changed. Empty unposted composers retain the existing transient lifecycle; persistent choices begin with a retained draft/discussion. New explicit JSON overrides are readable by the matched rebuilt app; older strict-decoding binaries cannot load those rows.

## Effective approval selection and composer placement — 2026-10-02

The approval menu now offers only Review changes and Auto-approve changes. Its selection and accessibility value show the effective app preference until the user chooses a retained session override. The optional stored preference remains compatible with existing inherited sessions; selecting an override continues to affect future requests only. Refine is left-aligned below the input; approval, model and reasoning are grouped on the right beside Agent/Ask/Comment in the shared composer.

Validation for this focused update:

- Complete `scripts/build-app.sh` release build, Rust formatting, binding generation, packaging and signature checks passed with the installed Rust 1.98.1 toolchain.
- `scripts/test-native-conversations.sh --composer-preferences-only` passed both composer preference/restart and new-discussion mode checks. Added coverage verifies both effective inherited values and that changing app approval preserves independent explicit session overrides. Save failure, retry and restart checks remain in the same suite.
- Inspected the actual rebuilt app through an independently identified Composer Controls QA bundle with copied disposable state. The approval menu exposes exactly the two choices; selecting Review changes updated the session's visible value. A new Ask session displayed inherited Review changes. Full global and detached editors showed Refine on the left and approval/model beside the mode selector on the right. Inspected the main window at 1280×820 and its compact native resize (900×652), including neighboring transcript, input and send controls, without clipping. Comment mode continues to hide idle agent controls.
- `git diff --check` passed.

No live agent turn was run. The QA model catalog had no available models, so loaded model/reasoning widths, inline presentation, light appearance and an active refinement's Undo/cancel layout were not separately verified in this update. The shared composer implementation preserves their existing controls and behavior. No SQLite or FFI contract change was required.
