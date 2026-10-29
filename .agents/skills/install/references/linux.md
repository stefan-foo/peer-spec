# Linux

Read `docs/features/installation-and-upgrade.md` and inspect current packaging scripts before acting. At this skill's creation, the repository documents no completed Linux `.deb` packaging or equivalent Linux install script. The dependency gate rejects AppImage artifacts. Do not adapt the macOS script, stub platform code, invent a `package-linux` command, or install from an arbitrary raw executable.

If the repository now supplies a supported Linux package or install artifact, verify its provenance and requested source version, read its documented upgrade procedure, and discover the existing installation method, target, launch options and data directory. Preserve those choices. Build only through a documented supported workflow if a current artifact is needed.

Prepare and verify the artifact before gracefully quitting the app through its normal UI. Preserve unfinished work. Back up the existing application files to a unique `.build/application-backups/` location without changing user data, then use the matching supported upgrade mechanism. Do not uninstall first, switch installation methods, add dependencies, or invent a destination. Verify the replacement and launch from its installed path using the existing data-directory choice.

If the supported artifact, build procedure or existing target cannot be established, stop dependent installation work and name exactly what is missing. Ask for that artifact or target rather than fabricating commands. Report that installation has not been completed.
