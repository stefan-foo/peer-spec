# Extensions

Extensions add a viewer for files with a given suffix, such as `.hello.json`: an enabled extension draws those files in its own page instead of as source text. A program extension also brings a program for this computer: its viewer can ask the program (for example to analyse or simulate a model), and the program can check proposed changes to its files before they are accepted. They are managed in **Settings → Extensions**.

## Installing

**Install from file…** opens the system file dialog for an extension package (a `.zip`). Peer Spec reads the package without installing it and asks first: **Install <name>?** lists the version and publisher, the file suffixes it opens, its checksum, and **Not verified by Peer Spec. Extensions run third-party code inside Peer Spec.** Only install a package from a publisher you trust; the checksum lets you compare it with the one the author published. A package that breaks a rule (missing or invalid `plugin.toml`, an unsupported kind, a suffix a built-in format owns, a path that escapes the package, a size limit) is refused with the reason, and nothing is installed. Choosing a newer package of an installed extension says **Replaces version …** and replaces it on Install. A program extension's dialog also says **Runs a program on this computer.** and, when it has agent tools, **Gives agents tools.** A program extension without a program for this computer installs, but stays off with **This extension has no program for this computer.**

An installed extension starts on. It appears as one row with its name, version, publisher and description.

## Switch, menu and uninstall

- The row's switch turns the extension on or off at once, and the open document is redrawn as soon as it changes: off shows the file's source text again, on shows the viewer. Turning an extension on is refused, naming the other extension, when that one is on and opens the same suffix; only one enabled extension can open a suffix, and the longest suffix wins.
- An extension whose files are missing or damaged stays listed with the problem and is never used.
- The **…** menu's **Uninstall…** asks, then removes the extension and its files. Documents it drew read as source text again.

## What a viewer does and cannot do

A file whose name ends with a suffix an enabled extension opens is listed in the Documents pop-up like any other file and is shown in the extension's viewer. The viewer is a page in a sandboxed frame with no access to Peer Spec: it receives the saved text of the file and whether Peer Spec is light or dark, and is sent the text again when the file changes. It cannot edit or save the file, read other files, use the network, or touch the Peer Spec window; its scripts and styles come only from its own package. While a viewer shows a file, in-document find and the source view are not used for it. Markdown and image files are always shown by Peer Spec itself.

Until the viewer says it is ready, a loading line covers its frame. A viewer that has not said so after 15 seconds is covered by "‹extension› didn’t start" with **Retry**, which loads the viewer again; if the viewer says ready later, the cover goes away.

## Preview in the review page

When an agent changes a file an extension draws, the review page offers **Preview** for it, next to **Changes**, **Before** and **After**: the extension's own viewer draws the file's before and after side by side (one side for an added or deleted file). Each viewer runs in review mode: it receives that version's text, cannot save, edit or ask your agent anything, and its requests go to the extension's program with that version's text. They are answered only for the request methods the extension lists as `preview_methods` in its `[[contributes.viewers]]` entry (all read-only); any other request, such as starting a render or changing the extension's settings, gets an error. A viewer that makes requests and lists none has no Preview; a viewer without requests always has one. The review page still starts at **Changes**; the program runs only when you choose Preview. See [Preview of extension files](agent-and-proposals.md#preview-of-extension-files-desktop).

## Programs and checks

A program extension's program runs only when its viewer asks it something about the file shown or when a proposal changes one of the files it checks; never just to draw a view. Each run gets the file's saved text, an empty folder that is removed afterwards and 10 seconds. A program that fails, answers something else or takes too long is reported as "<name> did not answer".

Peer Spec checks the file after your agent's change and reports errors; with **Review first** errors block acceptance. When an agent changes a file an enabled program extension checks:

- With **Apply directly** (and at **Full access**) the change is already in the file. After the turn the extension checks the changed files, and the change shows the first error, for example **Problems found in this change: The extension found 3 problems in sample.hello.json. Line 12: …** **Undo** takes the change back.
- With **Review first** the extension checks the proposed text first. Any error it reports, or no answer, blocks Accept with the reason, for example **Cannot apply this suggestion: The extension found 3 problems in sample.hello.json. Line 12: …** The suggestion stays pending.

Warnings alone never count. The answer for the same text is kept until the app quits.

Extensions are part of the app's personal settings: they apply to every project and are not shared with collaborators.

## Writing an extension

See [`sdk/plugins/README.md`](../../sdk/plugins/README.md) for the manifest, the messages, theming, packaging and limits, and [`examples/plugins/hello-viewer`](../../examples/plugins/hello-viewer) for a working sample that opens `.hello.json` files.

## Validation

- macOS viewer navigation (extension HTML pages are admitted through WebKit's subframe guard;
  other origins and malformed addresses remain refused): `./scripts/test-core.sh -p peer-spec-desktop --lib app_windows::tests`
- Core (packages, install, registry, claims, assets, program requests): `pwsh scripts/test-core.ps1 -p peer-spec-core plugins`; the check before accepting: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib review::preview`; automatic fixes: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib agent::corrections`
- Viewer loading cover and Retry: from `desktop/`, `npx vitest run src/features/reader/PluginViewerFrame.test.ts`; in the real window, `node scripts/e2e/run.mjs extensions` shows that a viewer which does say ready is not left covered.
- Real window (install the packaged sample, open a `.hello.json` document in its viewer, turn it off, uninstall; light and dark screenshots in `.build/e2e/extensions/`): `node scripts/e2e/run.mjs extensions` after `pwsh scripts/run-desktop.ps1 -BuildOnly`. The native file dialog cannot be driven, so the scenario answers that one host request itself; every other command is the real one.
- Diagram chat context and copy feedback: from `desktop/`, `npx vitest run src/features/reader/PointerModeControl.test.ts src/features/reader/PluginViewerFrame.test.ts src/features/reader/pluginViewerMessages.test.ts src/features/reader/DocumentReader.test.ts`.
- Interface: from `desktop/`, `npm run typecheck` and `npx vitest run src/features/settings src/features/reader`

- Extension commands, activation and continuity (macOS): `./scripts/test-core.sh -p peer-spec-core extension_commands`, `./scripts/test-core.sh -p peer-spec-core agent::extensions`, `./scripts/test-core.sh -p peer-spec-core extension_tool_changes`, `./scripts/test-core.sh -p peer-spec-core an_extension_`; SDK manifest rules: `node --test sdk/plugins/package.test.mjs`. Frontend completion, projection and restoration: from `desktop/`, `npm run typecheck` and `npx vitest run src/features/composer`.
