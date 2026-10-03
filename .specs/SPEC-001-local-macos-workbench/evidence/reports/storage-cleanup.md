# Temporary storage cleanup — 2026-10-02

Settings → Storage shows summed regular-file sizes and reclaimable space for agent working files and provider temporary files. Saved source/images, the discussion/history database, worktrees and other settings/files are retained categories. An accessible help popover explains scope and filesystem size limitations. Confirmation names the loss of working copies, scratch and diagnostics; Cancel performs no cleanup.

Rust owns inventory and deletion. Terminal status, absent reservations and an acquired per-run OS lease are required before deleting a run folder. UUID-named orphan folders are eligible; unknown entries remain protected. Shared leases cover model discovery, skill discovery/validation and prompt refinement; an exclusive cleanup lease protects their scratch across app instances. Database records, immutable objects, source recovery journals, configuration and source/worktree folders are never deleted. Link targets are not traversed. Partial deletion failures remain visible and retryable.

Validation completed:

- `scripts/test-core.sh -p peer-spec-core --lib storage_maintenance`: six tests passed. Coverage includes retained human/agent messages, inline anchors, saved drafts, pending proposal preview/acceptance, accepted source evidence, restart and unavailable-specification archives; active statuses/reservations/live owners across instances; orphan/link/unknown-folder handling; cancellation, partial IO failure and retry; provider temporary-file leases and recreated directories.
- `scripts/test-core.sh -p peer-spec-core --lib persistent_context_resumes_after_run_working_files_are_cleared`: passed. The production continuity boundary resumes the original thread with new input after cleanup/reopen using a disposable JSONL provider. No real model turn was run.
- `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh` with the configured Rust bin directory on PATH: passed; complete Apple Silicon app packaged, generated bindings refreshed and ad-hoc signatures verified.
- `scripts/test-native-storage.sh`: passed. The production settings surface, async FFI sizes, visible help popover, confirmation/cancel, confirmed cleanup, completion/empty totals and discussion reopening were checked with disposable app data. Light and dark 720×480 settings and an expanded window were rendered and visually inspected. The focused driver compiles a stable source copy to tolerate concurrent authorized edits in this shared checkout.
- `git diff --check` and `bash -n scripts/test-native-storage.sh`: passed.

Local visual evidence is in `.build/storage-settings-light.png`, `.build/storage-settings-help.png`, `.build/storage-settings-dark-cleared.png` and `.build/storage-settings-expanded.png`. The rebuilt native app's actual Settings scene was also inspected with isolated preview data. No user-owned run files were cleared during validation.

Raw historical run input copies and debug logs are intentionally lost. Published proposals and saved discussion/source evidence remain usable. Provider-owned storage outside the selected app data directory is excluded. Cleanup cannot restore external source that is already missing and was never retained by the existing history workflow. Sizes are file lengths, not a claim of exact freed APFS blocks. This increment does not implement Delete local session or object-history pruning.
