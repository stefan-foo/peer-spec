# Automatic worktree folders — 2026-10-02

New Git worktree no longer asks for a folder path. Rust allocates a unique `<repository-name>-<UUID>` folder under the active data directory's `worktrees` directory on explicit creation (`~/.peerspec/worktrees` normally). Branch selection, optional new branch/detached copy, specification subsets and existing-worktree opening retain their behavior. Native checkout failures use the existing error formatter instead of generated Swift enum descriptions.

The core and UniFFI destination argument is now optional: absence requests automatic allocation; supplied paths retain their validation. The complete build regenerated the matching Swift bindings. No database migration or new dependency is needed. Existing worktrees remain in place. Creation retains existing overlap/overwrite guards and recovery paths; managed worktrees use the existing confirmed deletion workflow.

Validation:

- `scripts/test-core.sh -p peer-spec-core repository::`: 20 tests passed. New tests cover independent automatic destinations, source preservation, persisted project identities/selections, deletion without losing app state or sibling worktrees, and refusal of unavailable/redirected managed storage.
- `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh`: release app, Rust formatting, regenerated bridge and local ad-hoc signature verification passed, with the installed Cargo directory on PATH.
- `scripts/test-native-repositories.sh`: all four workflow checks passed using automatic allocation through the production bridge. Covered selected specs, distinct source/history, restart, retained drafts, checkout guard/merge reconciliation and guarded deletion.
- `scripts/test-native-repositories.sh --ui-only`: passed with native window access. Inspected regular/light (1280 × 820) and compact/dark (900 × 600) checkout captures in `.build/git-ui-validation`; source/new-branch controls, spec selection and footer remain visible and aligned without a destination row. The initial sandboxed layout attempt could not attach its native sheet.
- Launched a separately identified copy of the rebuilt production bundle with disposable state. Selected `feature/theirs`, opened the new-worktree sheet, selected one spec and created the worktree without entering a path. The chosen spec opened in the renderer; the original project stayed on `feature/mine`. Git's worktree inventory confirmed the allocated destination under the fixture's `state/worktrees`. Help exposed the automatic-folder explanation in the native accessibility popover. No user repository was changed by this walkthrough.
- `git diff --check`: passed.

No real-provider execution or authenticated network fetch was run; neither is changed by this increment. Partial Git failures retain the existing inspection/reopen behavior and were not fault-injected in the GUI.
