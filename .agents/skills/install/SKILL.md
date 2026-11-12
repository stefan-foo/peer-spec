---
name: install
description: Quickly reinstall the current Peer Spec app over its existing installation, using background commands where supported and including the newest plugins when requested.
---

# Install Peer Spec

Default to reinstalling the app only. Include plugins when the user requests them; do not add optional
kit downloads or runtime setup. Installation does not authorize source changes, commits, merges,
pushes, dependency additions or a remote update unless separately requested.

Read the repository instructions, `docs/features/installation-and-upgrade.md`, and only the target OS reference:

- Windows: [references/windows.md](references/windows.md)
- macOS: [references/macos.md](references/macos.md)
- Linux: [references/linux.md](references/linux.md)

## Fast path

Use deterministic commands directly. A special agent is unnecessary for the routine path. If a
bounded step benefits from delegation, give one inexpensive available agent the exact artifact,
checksum, destination, data-directory choice and remaining steps; do not make it rediscover the
repository, rebuild verified artifacts, or copy the whole conversation.

Discover the existing installation and launch/data-directory choices once. Reuse a successful build
when evidence ties it to the requested source and unchanged artifact bytes. File existence, version
labels and timestamps alone are insufficient. Reuse caches; build once only when needed. Do not
repeat unchanged dependency checks or rebuild between installation steps. Honor the user's native
Cargo job limit; concurrency limits do not impose a strict CPU-percentage cap.

On Windows, prefer `scripts/install-windows.ps1`: native silent NSIS replacement and, when requested,
the headless extension installer. These do not use mouse/keyboard control. Leave Peer Spec closed
afterwards by default so the user can keep working in other applications. Report startup as unverified
until it is actually checked. Do not open a GUI merely to repeat file or registry verification.

## Preserve work and recovery

Prepare and verify replacements before changing the installation. Peer Spec must quit normally;
never force-kill it or let an installer close active work. If Peer Spec or another installer is running,
report the specific prerequisite and stop that dependent step. Keep unrelated work moving. Respect
a user's pause of UI interactions; do not retry computer-use inputs while they work.

Keep a unique, verified program backup under `.build/application-backups/`. Preserve application
data, settings, shortcuts and launch arguments. Plugin updates must go through the Rust core's
inspect/install APIs, with explicitly approved package paths and checksums, preserving normal
enablement/replacement semantics. Never unzip plugins directly into the data directory or edit
`plugins.json`. Back up extension state and the database before opening the headless installer:
normal core startup may perform recovery or schema upgrades.

Use computer-use tooling only for a necessary UI step or an explicitly requested real-window check.
Routine background installs should not require the user to stop moving the mouse. Report artifact,
destination, backup, plugin results, launch status and any remaining step. Restoring program files
does not reverse database migrations.
