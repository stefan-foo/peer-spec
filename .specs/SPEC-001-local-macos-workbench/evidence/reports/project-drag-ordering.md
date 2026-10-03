# Manual project drag ordering — 2026-10-02

The native outline previously accepted only root gaps. A drop proposed on a project header or inside expanded specifications was rejected, making ordinary project drags difficult to place.

The outline coordinator now maps the upper/lower halves of project headers to insertion gaps before/after that project. Drops inside expanded project content map after the containing project. AppKit displays the corresponding root insertion indicator. Projects remain above the standalone specification section. Existing manual-rank persistence remains unchanged; no Rust, FFI or storage contract changes were needed.

Validation completed:

- The complete app build passed Rust formatting, binding generation, the Swift release build and ad-hoc signing verification, using Rust 1.98.1.
- The mounted production-workbench driver passed project drag admission, moves in both directions, expanded-descendant targets, standalone boundaries, unknown-project rejection, preference-save exclusion, search/automatic-sort exclusion and order restoration in a new workbench model.
- Pointer drags in a separate copy of the rebuilt application with disposable state moved Gamma above Alpha, below Alpha through its expanded specification area, and above collapsed Alpha. The complete sidebar and toolbar were inspected in the production 1280 × 820 window in dark appearance. Expanded/collapsed states and the standalone section retained their layout.
- `bash -n scripts/test-native-project-ordering.sh` and the focused whitespace check passed.

Run `scripts/test-native-project-ordering.sh` after building. Its `--setup-only` mode retains disposable project state under `.build` for a separate application walkthrough. AppKit execution requires the ordinary desktop session; the sandbox aborted before native startup, and the checks passed outside it. Concurrent unrelated source edits interrupted an earlier test compilation; the completed driver used the final ordering implementation.

Light appearance, pointer reordering at other window sizes, and pointer-driven cancellation were not separately exercised. The change adds no controls or geometry and retains AppKit's drag lifecycle.
