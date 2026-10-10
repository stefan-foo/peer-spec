# Features

User-facing behavior of the current macOS build, grouped by area. Each section names its focused validation command where one exists; run only the checks for the behavior you change.

- [Projects and catalog](projects-and-catalog.md) — Projects, specification discovery, catalog search, sorting, renaming and the specification archive.
- [Reader](reader.md) — Document reading, find, external opening and the inline-discussion rail.
- [Discussions](discussions.md) — Global and inline discussions, composers, drafts, transcripts and notifications.
- [Agent and proposals](agent-and-proposals.md) — Codex integration, prompts, skills, refinement, diagram repair and proposal review/acceptance.
- [Repositories](repositories.md) — Git branches and worktrees.
- [Settings and storage](settings-and-storage.md) — Appearance, the Settings window, per-discussion choices and storage maintenance.
- [Collaboration](collaboration.md) — The provider-independent capability switch and lifecycle, sharing a specification, joining one, people and roles, and attributed discussions.
- [Installation and upgrade](installation-and-upgrade.md) — The Windows installer, installing a newer release over an existing one, and what uninstalling keeps.

## Validation commands

Choose checks for the changed behavior; these are not a checklist to run after every build. Use `./scripts/test-native-reader.sh` for bounded exact diffs and the real WebKit selection callback, `./scripts/test-native-conversations.sh` for conversation state/bridge checks and `./scripts/test-native-projects.sh` for project lifecycle and real FSEvents checks. `python3 scripts/test-identity-remount.py` verifies source/catalog/history through an actual disposable APFS remount. The tests use isolated local data; see [project and identity evidence](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/project-controls-identity.md) for the separate native control walkthrough and remaining acceptance work.
