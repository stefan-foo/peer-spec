---
name: install
description: Build when needed and install the current Peer Spec desktop app over the user's existing installation, preserving app data and installation preferences.
---

# Install Peer Spec

Install the version requested by the user. Installation does not authorize commits, merges, pushes, dependency additions, or unrelated product changes. Follow any separately authorized implementation workflow for Git work.

Determine the target operating system and read only its reference:

- macOS: [references/macos.md](references/macos.md)
- Windows: [references/windows.md](references/windows.md)
- Linux: [references/linux.md](references/linux.md)

Read the current repository instructions and `docs/features/installation-and-upgrade.md`. Reuse a successfully verified artifact when session evidence establishes that it includes the requested source changes; existence, version labels and timestamps alone do not establish this. Otherwise finish source edits, then build once with the platform's repository script. Reuse build caches. Do not add external dependencies without approval.

Discover the existing installation and preserve its path, user data location, launch arguments and preferences. Prepare and verify the replacement before closing the app or changing the installation. Use computer-use tooling for UI interactions. Quit through the normal application flow; preserve unsaved work and active operations, and pause dependent installation work if they prevent safe shutdown. Do not force-kill the app.

Keep a recoverable copy of replaced program files under `.build/application-backups/` with a unique name before replacement; leave application data untouched. Use the platform's supported upgrade mechanism. Verify the installed files and launch from the installed location, preserving the existing data-directory choice. Report the installed artifact, destination, backup, launch result and any unverified behavior. A launch that opens existing data may perform schema upgrades; restoring an old executable does not roll back those upgrades.
