# Features

| Guide | Topics |
| --- | --- |
| [Installation and upgrade](installation-and-upgrade.md) | Setup, updates and uninstalling PeerSpec |
| [Projects and catalog](projects-and-catalog.md) | Opening projects, finding specifications and archiving them |
| [Reader](reader.md) | Document tabs, search and keyboard shortcuts |
| [Designs](design.md) | HTML previews, design mode and network access |
| [Discussions](discussions.md) | Comments, drafts and notifications |
| [Agents and proposals](agent-and-proposals.md) | Provider setup, prompts, skills and reviewing edits |
| [Repositories](repositories.md) | Git branches and worktrees |
| [Collaboration](collaboration.md) | Sharing a specification, joining a session and assigning roles |
| [Remote control](phone-access.md) | Pairing an Android phone and switching between PCs |
| [Extensions](extensions.md) | File viewers, validators and agent tools |
| [Settings and storage](settings-and-storage.md) | Preferences, diagnostics and local data |

## Validation commands

Each guide lists focused checks for its area.

- From `desktop/`, run `npm run typecheck`, `npm run lint` or `npx vitest run <path>`.
- For desktop scenarios on Windows, run `pwsh scripts/run-desktop.ps1 -BuildOnly` followed by `node scripts/e2e/run.mjs <scenario>`. See the [scenario list](../../scripts/e2e/README.md).
- For core tests, run `pwsh scripts/test-core.ps1 -p <crate> <filter>` on Windows or `./scripts/test-core.sh -p <crate> <filter>` on macOS.
