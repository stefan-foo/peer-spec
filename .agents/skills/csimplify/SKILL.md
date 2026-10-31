---
name: csimplify
description: Simplify recent implementation changes while preserving behavior, and remove code added during those changes only when later refinement clearly superseded it. Use for code cleanup or a simplification pass; preserve intentional API payloads, contract types, and unfinished integration work even when static tools report them unused.
---

# Simplify

Improve the current implementation's clarity, reuse, and efficiency. Prioritize removing obsolete implementation residue left by refinement, not minimizing line count or purging every unused symbol.

## Establish scope

- Follow applicable `AGENTS.md` and project conventions. Honor the user's specified files, change, branch, or focus.
- Otherwise inspect `git status --short`, staged and unstaged diffs, and relevant untracked source files. Use session context and relevant commit history to identify the implementation being refined, including newly added code in earlier commits that a later refinement bypassed.
- For a branch-wide pass, establish the intended base from repository evidence and use its merge base. Do not guess a base or use file modification time as proof of ownership. If no change scope can be established, request the scope before editing.
- Read relevant source, callers, tests, and active requirements or design before editing. Search beyond changed files to verify uses and existing equivalents; keep edits within the selected change and its necessary cleanup. Preserve unrelated local work.

## Review and simplify

Apply only concrete improvements supported by the current code:

- **Reuse:** use an existing helper when its responsibility and behavior match; remove duplicate implementation rather than introducing speculative abstractions.
- **Clarity:** reduce needless nesting, redundant state, intermediate steps, forwarding layers, and comments that only narrate the code or its edit history. Preserve useful boundaries, invariants, and explanations of non-obvious constraints.
- **Efficiency:** remove demonstrably redundant work when doing so preserves side effects, ordering, and failure handling. Do not add caching, concurrency, or lifecycle changes as speculative optimization.

Preserve the current implementation's behavior, including edge cases, validation, exceptions, public and serialized contracts, transactions, retries, security, logging, and metrics. The latest implementation is the baseline; deleted diff lines are historical context, not authorization to restore earlier behavior. Prefer readable, explicit code over dense expressions or fewer lines.

## Review test value

Review tests within the selected scope, especially unit tests, for the behavior they actually protect. Remove tests that provide no meaningful behavioral coverage; test quality cleanup does not require a superseding implementation under the production-code deletion gate below.

- Identify the domain rule, observable contract, failure handling, or regression each test protects. Remove tests that only repeat implementation details, trivial accessors or assignments, or standard language, library, or framework behavior without checking a meaningful application decision.
- Scrutinize tests of simple validation and exception checks. Keep them when they protect a relevant boundary, invariant, error contract, or regression; remove them when they merely confirm a directly delegated built-in guard and add no application-level assurance. A small test or an exception assertion is not by itself evidence of low value.
- Compare with stronger behavioral coverage. Remove redundant tests only when they add no distinct scenario, invariant, or useful failure diagnosis. Preserve coverage of relevant success, failure, and edge cases; improve a weak test when it is the only protection for meaningful behavior.

## Gate every production-code deletion

Remove code as superseded residue only when **all** of these are established:

1. **Origin:** it was introduced as part of the selected implementation, rather than unrelated pre-existing code.
2. **Replacement:** a concrete later implementation now fulfills its responsibility. Identify that replacement and use history, current callers, or the active design to explain why the old path became obsolete. Zero search results or an unused warning alone is insufficient.
3. **Reachability:** no supported path still needs it. Check direct references and applicable runtime mechanisms: reflection, dependency injection, framework scanning, annotations, configuration, registries, serializers, generated bindings, and consumers in other modules. Static analysis or a code graph is supporting evidence; verify coverage and runtime uses before deletion.
4. **Intent and compatibility:** it is obsolete implementation machinery, not an intentional contract, planned integration, compatibility path, or rollout requirement. Removing it preserves the current supported behavior.

Preserve API request and response payloads, DTOs, schemas, message and event types, persistence models, public exports, extension points, and intentionally added classes that still belong to the implementation, even with no local callers. Preserve code awaiting an unfinished task or external consumer. Contract retirement requires explicit authorization and compatibility evidence; it is outside an ordinary simplification pass.

For example, remove an old private mapper after a replacement takes over and all uses are verified; keep a new response payload with no local construction sites when it remains part of the API design. If deletion evidence is incomplete, retain the candidate, briefly report the missing evidence when material, and continue safe cleanup.

After a justified deletion, remove its now-orphaned imports, private helpers, registrations, and tests that exist solely for the obsolete path only under the same gate. Preserve behavioral tests of the replacement and current contracts. Regenerate affected generated files through the established workflow.

## Verify and report

- Review the resulting diff for behavior changes, contract loss, and accidental scope expansion. Check for dangling references after removals.
- Run the narrowest meaningful tests and required project checks. Add or adjust behavioral tests when needed to protect a relevant regression; do not add tests that merely assert a symbol was deleted.
- Report significant simplifications, each removed production component and its replacement evidence, test removals and why they add no meaningful coverage, validation actually run, and material retained candidates or blocked checks. If there is no justified improvement, say so without manufacturing edits.

Adapted from the [published simplify workflow](https://github.com/gtapps/simplify) and [Anthropic's code-simplifier](https://github.com/anthropics/claude-plugins-official/blob/main/plugins/code-simplifier/agents/code-simplifier.md), with conservative deletion rules for implementation refinement.
