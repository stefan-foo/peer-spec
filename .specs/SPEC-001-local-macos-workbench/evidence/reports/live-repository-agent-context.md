# Live repository agent context

Implemented 2026-09-14 after explicit user authorization for whole-repository inspection.

## Behavior and compatibility

- Rust resolves the nearest enclosing Git root (including a worktree .git file). Non-Git projects use the registered project root; an independent folder uses itself. Retained root and specification-directory identities are verified before capture and thread startup.
- App Server and threads start in the specification directory. The repository is a readable runtime workspace root. Codex owns global/project instruction discovery; Peer Spec does not enumerate or merge AGENTS.md files.
- Specification/discussion captures remain exact proposal bases. Live repository code, including untracked/uncommitted files, is readable but is not claimed to be immutable evidence. Source writes remain denied until the application's checked proposal acceptance.
- The instruction toggle and New agent context menu are removed. Model/reasoning selection remains. Every new action starts a fresh provider thread to refresh instructions; the captured discussion supplies continuity. Saved historical runs/captures are unchanged.
- AgentConfiguration/AgentSetup omit the obsolete instruction fields in core and FFI; generated Swift bindings were rebuilt. Existing configuration JSON ignores the old toggle while preserving model/effort/path. No SQL migration or historical manifest rewrite. Old pending admissions without repository identity cannot launch with the new policy and require a new action after normal interruption recovery.

## Validation

- Full core/FFI workspace suite passed through scripts/test-core.sh. Includes new repository-root, worktree-marker, non-Git project, replaced-directory and historical-settings regressions. Existing proposal/capture/persistence behavior passed.
- real_codex_reads_repository_and_loads_nested_instructions passed against the pinned installed Astra provider: the answer contained unpredictable code/root/nested markers, including uncommitted code outside the captured specification. Source remained unchanged.
- real_repository_profile_allows_reads_and_denies_writes_and_sibling_escape passed against real Codex App Server. thread/start explicitly reported the fixture root and nested AGENTS.md paths in instructionSources. Python read repository and captured evidence, could write managed scratch, and was denied repository/capture writes plus sibling, symlink-escape and unrelated system-temp reads.
- scripts/build-app.sh passed with regenerated bindings, release compilation, formatting and ad-hoc signing.
- scripts/test-native-conversations.sh passed with the matched bridge, including the prior overlay, posting, persistence, navigation and deletion regressions. No new manual native menu walkthrough is claimed.
- git diff --check passed.

## Investigation findings

The first sandbox probe found that :tmpdir deny also denied the intended managed scratch path because Transport explicitly sets TMPDIR to scratch. Automatic approval initially rejected removing that denial without sufficient scope evidence. A separately approved isolated probe then proved scratch writes while unrelated temp/sibling/link reads and source writes remained denied. The production correction was subsequently approved and verified with the same checks; :root denial and global /private/tmp and /private/var/tmp deny globs remain. No approval remains blocked.

A new non-Git discovery test initially omitted the README required for discovery; correcting its fixture made the registered-project case pass. No product fallback was introduced for that fixture error.
