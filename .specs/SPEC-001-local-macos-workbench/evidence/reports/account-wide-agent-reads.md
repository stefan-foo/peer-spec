# Account-wide agent reads

Validated 2026-10-02. The user authorized reading any local file accessible to their macOS account. Provider writes remain limited to managed scratch; reviewed proposal acceptance remains application-owned.

## Checks executed

- `scripts/test-core.sh -p peer-spec-core agent::policy::tests`: 8 unit tests passed; the real-provider test was run separately.
- `scripts/test-core.sh -p peer-spec-core --lib model_and_instruction_updates_preserve_context_but_repository_changes_do_not`: passed, including refusal to silently replace a saved restricted policy with the broader policy.
- `scripts/test-core.sh -p peer-spec-core --lib agent::runner::continuity_tests -- --skip model_and_instruction_updates_preserve_context_but_repository_changes_do_not`: 4 remaining continuity tests passed.
- `scripts/test-core.sh -p peer-spec-core --lib catalog_and_submission_follow_runtime_read_roots`: passed, including explicit selection of an external skill under the production read scope.
- `scripts/test-core.sh -p peer-spec-core --lib agent::policy::tests::real_profile_allows_external_reads_and_denies_writes -- --ignored --exact --nocapture`: passed against the bundled ChatGPT Codex 0.159.2 runtime, selected by putting `/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin` first on PATH. No model turn was started. The test verified external/symlink/temporary reads, denied writes outside scratch, scratch writes, disabled shell networking, repository instruction discovery and the returned runtime workspace roots.

- `scripts/build-app.sh`: complete Rust/Swift release build, formatting, generated bindings, bundle packaging and ad-hoc signature verification passed. Output: `.build/Peer Spec.app`.
- `git diff --check`: passed.

The real-provider test initially disconnected under the outer session sandbox. It passed with sandbox escalation. The default Homebrew executable reports 0.152.0; successful enforcement validation applies to the bundled runtime, not that older executable. No provider installation or user settings were changed.

Existing discussions need Start new agent context to adopt the new policy. No live model answer or GUI walkthrough was used to claim enforcement; the change is in Rust provider policy, with no native UI change.
