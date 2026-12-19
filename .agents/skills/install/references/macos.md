# macOS

Read `scripts/run-desktop.sh` and `crates/peer-spec-desktop/tauri.package-macos.conf.json` for the current packaging contract. The supported local build requires an Apple Silicon Mac; do not invent an Intel build procedure.

- Build when needed from the repository root: `./scripts/run-desktop.sh --build-only`. Use `--skip-frontend` only when the existing frontend is known to include all requested changes.
- Source bundle: `.build/cargo-desktop-macos/aarch64-apple-darwin/debug/bundle/macos/PeerSpec.app`.
- Install as `/Applications/PeerSpec.app`. For an existing `/Applications/Peer Spec.app`, identify and back up that same bundle before replacing it under the new display name; preserve an explicitly chosen alternative. The installed filename may differ from the source filename. Keep the bundle identifier `local.peerspec.tauri`; do not rewrite the plist or signing identity to match the filename.
- This is an ad-hoc signed development app, not a notarized DMG.

Before replacement, verify the source with `/usr/bin/codesign --verify --deep --strict "$source_app"` and `python3 scripts/dependency-gate.py bundle "$source_app"`; confirm executable `Contents/MacOS/peer-spec-desktop` and `Contents/MacOS/peer-spec-probe`, plus the bundle identifier in `Contents/Info.plist`. Preserve the existing launch/data-directory choice: the app defaults to `~/.peerspec`, with `PEERSPEC_HOME` or `--data-directory` able to override it. Do not reset, archive or delete that data.

Stage a full bundle copy using `/usr/bin/ditto` to a unique sibling of the destination, preserving bundle metadata; verify the staged copy before quitting the existing app. Quit via its normal Quit command using computer-use tooling and confirm it has exited. If its UI requires a decision about unfinished work, preserve that work before proceeding.

Copy the old installed bundle with `/usr/bin/ditto` to a unique path such as `.build/application-backups/PeerSpec-<UTC timestamp>-<unique suffix>.app`. Verify that backup before replacing the target. Replace the destination with the verified staged bundle, retaining the backup. If replacement fails after moving aside the old bundle, restore it before continuing; never leave a partial bundle installed.

Verify the installed bundle's signature, identifier, executables and agreement with the staged source. Launch by exact installed path, for example `/usr/bin/open "/Applications/PeerSpec.app"`, preserving any established launch arguments or environment. Confirm the running executable comes from the installed bundle and inspect the real app window with computer-use tooling. Report startup problems without deleting data or selecting Start fresh.

A valid bundle has previously produced Launch Services `kLSNoExecutableErr` when `open` ran inside the shell sandbox, while the same launch succeeded outside it. Verify the actual bundle first. Only when evidence identifies sandbox blocking, request the narrowly scoped permission needed to retry the installed-path launch outside the sandbox; do not routinely bypass the sandbox or treat every launch error as a permission issue.
