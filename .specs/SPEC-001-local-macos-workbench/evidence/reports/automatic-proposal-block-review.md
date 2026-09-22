# Automatic proposal publication and block review

Date: 2026-09-22

Completed proposing runs previously refreshed review through a mounted conversation editor or a reader session-list change. An unopened conversation could therefore retain no loaded proposal. Inline Accept also applied the whole immutable proposal, including other displayed blocks and files.

The workspace now observes active runs for retained discussions and reloads their shared conversation/review on confirmed completion. Reader and chat use the same core-defined blocks. Accept applies one block; Accept all applies the remaining proposal across its files. Rejection preserves accepted blocks. Resolve remains an independent discussion decision. Confirmed partial application reloads affected reader source, while application errors remain visible even if the preview can no longer be placed inline.

Each application retains its own source journal and remaining exact replacements. Original proposal evidence remains immutable. Schema 8 upgrades schema 7 transactionally, preserving journals and reservation references. Earlier schemas remain unsupported, and older builds cannot open upgraded state.

## Verification

- `scripts/test-core.sh -p peer-spec-core --lib review:: -- --test-threads=1`: passed focused source review checks, including single-block application, remaining-file acceptance after restart, rejection without reversal, stale/invalid block refusal, partial finalization recovery, and schema upgrade preservation.
- `scripts/test-core.sh`: passed the Rust workspace tests and FFI tests. Explicit real-provider and remount tests remained ignored.
- `scripts/test-native-proposals.sh`: passed mounted transcript/reader completion, block acceptance, Accept all, Resolve, rejection, current-source errors, collapsed history, and paged detached-review checks using disposable databases. The completion fixture exercises the real polling path without opening the conversation or launching a model turn.
- `scripts/test-native-reader.sh`: proposal diff and block placement checks passed. The WebKit callback stage initially failed because the shell sandbox denied macOS renderer services; the same compiled renderer callback driver passed outside that sandbox.
- `scripts/build-app.sh`: complete Apple Silicon application build, generated UniFFI bindings and ad-hoc signature verification passed.
- Rendered the complete workbench at 1280 × 820 and 900 × 600 in the native regression. Inspected the rebuilt app's actual reader and chat windows with their production toolbar in dark appearance. Source diffs, per-block Accept, Accept all, Reject and Resolve were visible and aligned. The app capture utility now includes standalone specifications and preserves an explicitly requested chat selection.

The native tests use synthetic completed-run evidence and real local source operations. No live provider/model request was needed for these presentation and acceptance changes. Light appearance and a fresh live model run were not separately exercised.
