# Features

User-facing behavior of the Tauri desktop app (Windows, Linux and macOS; one navigator, the document, and a Discussions panel), grouped by area. Each section names its focused validation command where one exists; run only the checks for the behavior you change.

- [Projects and catalog](projects-and-catalog.md) — The navigator, command palette and specification switcher, projects, specification discovery, catalog search, sorting, renaming and the specification archive.
- [Reader](reader.md) — The title and document bars, document tabs, overview track, review keys, reading positions, find and external opening.
- [Designs](design.md) — HTML designs in the reader: view only, design mode, sizes, full screen, Open in browser, network rules, blocked requests and untrusted projects.
- [Discussions](discussions.md) — The Discussions panel, comment anywhere, Home and project pages, composers, drafts, transcripts and notifications.
- [Agent and proposals](agent-and-proposals.md) — ChatGPT and other local agents, prompts, skills, refinement, diagram repair and proposal review.
- [Repositories](repositories.md) — Git branches and worktrees.
- [Settings and storage](settings-and-storage.md) — Appearance, the Settings page, reading and model settings, per-discussion choices, diagnostics, the data directory and storage maintenance.
- [Extensions](extensions.md) — Installing, turning on and off and uninstalling extensions in Settings, the file viewers they add, program extensions (validators, agent tools and notes).
- [Collaboration](collaboration.md) — The provider-independent capability switch and lifecycle, sharing a specification, joining one, people and roles, and attributed discussions.
- [Remote control](phone-access.md) — Switch between paired PCs, discuss a passage with screenshots and review work on the selected PC from your Android phone.
- [Installation and upgrade](installation-and-upgrade.md) — The Windows installer, installing a newer release over an existing one, and what uninstalling keeps.

## Validation commands

Choose checks for the changed behavior; these are not a checklist to run after every build.

Frontend checks run from `desktop/` (`npm run typecheck`, `npm run lint`, `npx vitest run <path>`) and on the real window with `pwsh scripts/run-desktop.ps1 -BuildOnly` followed by `node scripts/e2e/run.mjs <scenario>`. SPEC-015 scenarios: `navigator`, `toolbar`, `discussions-panel`, `discussions`, `comment-anywhere`, `review`, `reader`, `settings-page`, `settings`, `home`, `one-session`, `project-discussions`. Each feature file names the scenarios for its area. Core tests run with `pwsh scripts/test-core.ps1 -p <crate> <filter>` on Windows or `./scripts/test-core.sh -p <crate> <filter>` on macOS.
