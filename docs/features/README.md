# Features

User-facing behavior of the native macOS build and the Windows and Linux desktop app (redesigned by SPEC-015: one navigator, the document, and a Discussions panel), grouped by area. Sections say which app they describe. Each section names its focused validation command where one exists; run only the checks for the behavior you change.

- [Projects and catalog](projects-and-catalog.md) — The desktop navigator, command palette and specification switcher, projects, specification discovery, catalog search, sorting, renaming and the specification archive.
- [Reader](reader.md) — The desktop title and document bars, document tabs, overview track, review keys and reading positions; find, external opening and the macOS inline-discussion rail.
- [Discussions](discussions.md) — The desktop Discussions panel, comment anywhere, Home and project pages; on macOS global and inline discussions, composers, drafts, transcripts and notifications.
- [Agent and proposals](agent-and-proposals.md) — Codex integration, prompts, skills, refinement, diagram repair and proposal review/acceptance.
- [Repositories](repositories.md) — Git branches and worktrees.
- [Settings and storage](settings-and-storage.md) — Appearance, the Settings page (desktop) and window (macOS), reading and model settings, per-discussion choices and storage maintenance.
- [Collaboration](collaboration.md) — The provider-independent capability switch and lifecycle, sharing a specification, joining one, people and roles, and attributed discussions.
- [Installation and upgrade](installation-and-upgrade.md) — The Windows installer, installing a newer release over an existing one, and what uninstalling keeps.

## Validation commands

Choose checks for the changed behavior; these are not a checklist to run after every build. Use `./scripts/test-native-reader.sh` for bounded exact diffs and the real WebKit selection callback, `./scripts/test-native-conversations.sh` for conversation state/bridge checks and `./scripts/test-native-projects.sh` for project lifecycle and real FSEvents checks. `python3 scripts/test-identity-remount.py` verifies source/catalog/history through an actual disposable APFS remount. The tests use isolated local data; see [project and identity evidence](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/project-controls-identity.md) for the separate native control walkthrough and remaining acceptance work.

The desktop app's checks run from `desktop/` (`npm run typecheck`, `npm run lint`, `npx vitest run <path>`) and on the real window with `pwsh scripts/run-desktop.ps1 -BuildOnly` followed by `node scripts/e2e/run.mjs <scenario>`. SPEC-015 scenarios: `navigator`, `toolbar`, `discussions-panel`, `discussions`, `comment-anywhere`, `review`, `reader`, `settings-page`, `settings`, `home`, `one-session`, `project-discussions`. Each feature file names the scenarios for its area.
