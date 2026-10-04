# Settings and storage

Appearance, the Settings window, per-discussion choices and storage maintenance.

## Appearance

View → Appearance offers System, Light and Dark across native and rendered surfaces.

## Settings window and inline chat defaults

Peer Spec → Settings (⌘,) groups Appearance, Inline chat, Capabilities, Prompts and Diagnostics in one native window. The reader toolbar has no settings button; its document controls align to the right. Inline Chat saves defaults in `inline-chat-defaults.json`. Each discussion autosaves its own Comment/Ask/Agent mode, model and reasoning effort and restores them across navigation and app restarts. Changing one discussion does not change another or overwrite the defaults. New discussions inherit the last selected Comment/Ask/Agent mode in the current window, initially Comment, and use the model/effort defaults. Existing discussions retain their own selections. The schema-6 upgrade retains existing content and recovers each older discussion's last requested model/effort from run history; previously unsaved mode selections cannot be recovered and initially use Comment. Empty unposted composers remain transient. Quit waits for pending choice saves and reports failures.

## Immediate settings saves

Settings save independent choices immediately: appearance, discussion tab layout, provider capabilities, diagnostics and automatic approval. Related model/reasoning choices, worker defaults and prompt editors use **Save**. Settings labels align left; compact, equal-width menus align on the right in Settings, worker configuration and the prompt refiner. Worker drafts remain intact while switching settings pages. Changing a specification's agent mode in Settings → Agent edits saves one selection and applies it immediately when idle, or after existing work and review finish. It does not require restarting. Queues restore paused after an app launch and require explicit Resume. Run `scripts/test-native-proposals.sh --settings-feedback-only` for settings persistence and layout checks, and `--editing-coordination-only` for the mounted Activity and pending mode controls.

## Error notices

Errors use consistent nonmodal notices with selectable text, a muted accent and an accessible severity icon in light and dark appearances. Forms keep feedback beside their controls; application and external-opening failures use a dismissible workbench banner. Long banner messages scroll without displacing the reader, and drafts and recovery actions remain available. Warnings and informational diagnostics have distinct accents; diagram errors retain their source and repair action. Run `scripts/test-native-errors.sh` after building for focused native error presentation checks.

## Storage

Settings → **Storage** shows space used by agent run files, provider temporary files, saved source/images, discussions/history, Git worktrees and settings. **Clear temporary files…** asks for confirmation, removes finished-run working copies/scratch/debug logs and idle discovery/refinement files, and skips active work. Discussions, answers, drafts, saved run metadata, pending proposals and source history remain available after restart; new agent turns create fresh working files and retain their existing context. Removed input copies and diagnostics cannot be inspected afterward. Specification source, Git worktrees and provider-owned history outside the selected app data directory are retained. Sizes are summed file lengths, so actual freed disk space can differ. Validate with `scripts/test-core.sh -p peer-spec-core --lib storage_maintenance` and `scripts/test-native-storage.sh` after building the app.
