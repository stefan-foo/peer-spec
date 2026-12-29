# Extensions

Extensions add a viewer for files with a given suffix, such as `.hello.json`: an enabled extension draws those files in its own page instead of as source text. A program extension also brings a program for this computer: its viewer can ask the program (for example to analyse or simulate a model), and the program can check proposed changes to its files before they are accepted. They are managed in **Settings → Extensions**.

## Installing

**Install from file…** opens the system file dialog for an extension package (a `.zip`). PeerSpec reads the package without installing it and asks first: **Install <name>?** lists the version and publisher, the file suffixes it opens, its checksum, and **Not verified by PeerSpec. Extensions run third-party code inside PeerSpec.** Only install a package from a publisher you trust; the checksum lets you compare it with the one the author published. A package that breaks a rule (missing or invalid `plugin.toml`, an unsupported kind, a suffix a built-in format owns, a path that escapes the package, a size limit) is refused with the reason, and nothing is installed. Choosing a newer package of an installed extension says **Replaces version …** and replaces it on Install. A program extension's dialog also says **Runs a program on this computer.** and, when it has agent tools, **Gives agents tools.** A program extension without a program for this computer installs, but stays off with **This extension has no program for this computer.**

The dialog also lists project import actions and warns if a viewer can read and save private document data, including data from earlier versions. Check the publisher before accepting an update.

An installed extension starts on. It appears as one row with its name, version, publisher and description.

## Switch, menu and uninstall

- The row's switch turns the extension on or off at once, and the open document is redrawn as soon as it changes: off shows the file's source text again, on shows the viewer. Turning an extension on is refused, naming the other extension, when that one is on and opens the same suffix; only one enabled extension can open a suffix, and the longest suffix wins.
- An extension whose files are missing or damaged stays listed with the problem and is never used.
- **… → Uninstall…** removes the package and its preferences. The documents remain readable as source. PeerSpec [sets private records and files aside](installation-and-upgrade.md#backing-up-extension-data) on this device. Reinstalling the extension does not restore access.

## What a viewer does and cannot do

Open a matching file from the Documents pop-up to use its viewer. PeerSpec gives this page the saved document text and the current theme. A viewer can read files you select and request the actions PeerSpec allows for this document. Its sandbox blocks directory browsing, direct network requests and access to the PeerSpec window. A program extension can also use its installed program. Markdown and images open in PeerSpec's built-in reader.

An extension may offer a [project import](projects-and-catalog.md#import-with-an-extension). Review the resulting document before sharing it.

Until the viewer says it is ready, a loading line covers its frame. A viewer that has not said so after 15 seconds is covered by "‹extension› didn’t start" with **Retry**, which loads the viewer again; if the viewer says ready later, the cover goes away.

## Private document data

An extension can keep notes and file copies on this device for one document in a trusted project or a joined specification. Each member keeps their own data. Sharing a folder or sending its document does not transfer those files or notes. The extension can still include selected information in an import or draft, so inspect what you share.

On uninstall, PeerSpec separates saved data from the active installation and retires outstanding saves for that installation. Installing the same package again starts with empty notes.

This storage is available while reading the document, outside review previews. A copy can be up to 32 MiB. Each extension can retain up to 512 files totaling 512 MiB. Notes have a separate limit of 8 MiB per document, 512 records and 128 MiB on disk. Clearing notes leaves the files in place.

## Reviewing a draft or a link

In viewers that support pointing, choose **A** and select a passage or element to discuss with your agent. **Esc** leaves pointing mode. A viewer with private data must still show its proposed message for review.

If you can comment, a viewer can suggest a message about a passage. Check the recipient, passage, text and any pictures. **Open draft** leaves the message in the composer for you to edit and send. If a draft is already open, return to Discussions to finish it or choose **Discard draft** and confirm. This removes the unsent message, attachments and context from all windows. Changes saved since the confirmation opened prevent deletion. Leaving an empty comment releases its place. A private question keeps its audience even if you edit it in another window.

- **Private question** opens a discussion visible only to you. Expand **Agent context** to see the instructions. Sending shares the question and its context with your agent.
- **Group message** is visible to everyone in the shared discussion after you post. It carries no private agent instructions. The host can include pictures. Joined members can prepare text-only group messages.

For a link, PeerSpec checks the selected address against the document and displays the host and full destination. Only a complete HTTPS link without account details is eligible. **Open link** opens it in your browser.

## Showing a generated image in the file manager

An extension can offer **Show in folder** for a generated raster image. This can reveal the original file even when the image is too large to send inline. The viewer supplies only the render-job ID; its installed
program resolves the file and PeerSpec checks the enabled viewer, current source and local
image before revealing it. Missing output, unfinished renders, paths outside that job's cache,
network files, links and directories are refused with an error. Previewing a proposed change
does not enable this action. Older hosts do not advertise it.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugins::artifacts`;
`node --test sdk/plugins/viewer.test.mjs sdk/plugins/package.test.mjs`; from `desktop/`,
`npx vitest run src/features/reader/pluginViewerMessages.test.ts src/features/reader/PluginViewerFrame.test.ts`.

## Asking your agent from a viewer

When background requests are available, a viewer can offer **Ask** for the selected element. The request goes directly to your own agent without opening a composer or the Discussions panel. A viewer with private document data must use a [reviewed draft](#reviewing-a-draft-or-a-link) instead.

- **Which discussion.** A request continues the viewer's ongoing discussion of the document: the newest open discussion that the viewer's requests started there. When there is none (or the viewer asks for a new one), a new discussion starts, anchored to the selected element, with your own agent and its default model. A local turn edits the file in place. PeerSpec remembers which discussions a viewer started, across restarts; archiving or deleting a discussion ends it as the ongoing one.
- **An empty document.** A viewer can ask about a document that has no text yet. The request is about the document as a whole. The document reference reaches the agent as context, including its extension's tools. In a document with text a request needs a selected element.
- **Follow-ups.** Send another request while the agent works to queue it in the same discussion. The existing follow-up controls let you edit or remove it. Its original selected passage stays attached, and the viewer stays Cooking while the follow-up waits. Repeating a request after a lost reply does not queue it twice.
- **Readable context.** New requests and unsent drafts opened by pointing show the person's words and a short selection label. Record IDs, camera data and exact source passages are retained separately for the agent, including when a follow-up is edited, taken back or delivered. They are not pasted into the message body. Opening an unsent draft does not start the agent. These attachments stay on the sender's device: other participants in a shared discussion see the clean request and the discussion's original anchor, but not later per-message selection labels. Existing authored messages stay unchanged. This uses the transactional schema 51 → 52 upgrade; older builds cannot open upgraded state.
- **What the viewer shows.** The viewer is told each of its discussions' state: **Cooking** while a turn runs or waits, then how the turn ended (done, failed or stopped) and what became of the newest change: applied, ready (waiting for Keep or Discard when the discussion reviews changes first), kept, discarded or undone. A discussion you archive or delete, or one pushed off the viewer's list of its eight newest, is taken out of the viewer. Opening the discussion in the panel is your choice, for example with the viewer's chip.
- **Undo, Keep and Discard.** PeerSpec tells the viewer which of these the newest change allows: **Undo** for an applied or kept change, **Keep** or **Discard** for one that waits. A change that touches other files too, or a file you edited after the turn, is decided in the discussion, and the viewer says so.
- **When nothing is sent.** The viewer shows why: the document changed since it drew it ("Select the element again"), the request is empty or longer than 4000 characters, no agent is set up, or another request of the viewer started its discussion at the same moment (ask again). Nothing is left behind: no unsent draft appears in the discussion or the Discussions panel.

## Changing the document from a viewer

A viewer of a program extension that asks for it in its manifest (`edits = true`) can change the file it shows at once, as your own change, for example a **Rename** or **Add step** control in its toolbar. The extension's program works out the new text; no agent turn runs and no discussion or change card is created. A viewer whose manifest does not ask for it never changes the file.

- **Your own change.** The change is written immediately and kept in **Version history** like any edit you make in PeerSpec, with the summary the extension gave (or "Changed in ‹extension›"). The viewer can offer **Undo**, which undoes that change as Undo in the app does; it undoes only changes of the document it shows.
- **When it is offered.** Only when the viewer's manifest asks for it and the document takes your own changes now: not on a guest's copy of a shared specification, not while an agent's result for the file is on screen, and not on the review page.
- **When nothing is written.** The viewer shows why: the document changed since it drew it (it gets the new text and can try again), the program reported an error or answered something that is not a change, or the program did not answer in time. Extension checks of proposed files apply to agent changes, not to your own.

## Full screen

A viewer can fill the window as a design does: **View → Full screen** (F11; Ctrl+Cmd+F on macOS), or the viewer's own control. The navigator, the document bar and the docked Discussions panel are hidden, without closing the panel or collapsing an expanded thread; the Discussions panel can still be shown and closed (Ctrl+Shift+D) and floats over the viewer. Escape leaves full screen, also while the viewer has the keyboard, and the panel comes back as it was. Showing another document leaves full screen.

## Preview in the review page

When an agent changes a file an extension draws, the review page offers **Preview** for it, next to **Changes**, **Before** and **After**: the extension's own viewer draws the file's before and after side by side (one side for an added or deleted file). Each viewer runs in review mode: it receives that version's text, cannot save, edit or ask your agent anything, and its requests go to the extension's program with that version's text. They are answered only for the request methods the extension lists as `preview_methods` in its `[[contributes.viewers]]` entry (all read-only); any other request, such as starting a render or changing the extension's settings, gets an error. A viewer that makes requests and lists none has no Preview; a viewer without requests always has one. The review page still starts at **Changes**; the program runs only when you choose Preview. See [Preview of extension files](agent-and-proposals.md#preview-of-extension-files-desktop).

## Programs and checks

A program extension's program runs only when its viewer asks it something about the file shown or when a proposal changes one of the files it checks; never just to draw a view. Each run gets the file's saved text, an empty folder that is removed afterwards and 10 seconds. A program that fails, answers something else or takes too long is reported as "<name> did not answer".

PeerSpec checks the file after your agent's change and reports errors. For pending proposals, errors block acceptance. When an agent changes a file an enabled program extension checks:

- For a local in-place turn, the change is already in the file. After the turn the extension checks the changed files, and the change shows the first error, for example **Problems found in this change: The extension found 3 problems in sample.hello.json. Line 12: …** **Undo** takes the change back.
- For a pending proposal, the extension checks the proposed text first. Any error it reports, or no answer, blocks Accept with the reason, for example **Cannot apply this suggestion: The extension found 3 problems in sample.hello.json. Line 12: …** The suggestion stays pending.

Warnings alone never count. The answer for the same text is kept until the app quits.

Extensions are part of the app's personal settings: they apply to every project and are not shared with collaborators.

## Writing an extension

See [`sdk/plugins/README.md`](../../sdk/plugins/README.md) for the manifest, the messages, theming, packaging and limits, and [`examples/plugins/hello-viewer`](../../examples/plugins/hello-viewer) for a working sample that opens `.hello.json` files.

## Validation

- macOS viewer navigation (extension HTML pages are admitted through WebKit's subframe guard;
  other origins and malformed addresses remain refused): `./scripts/test-core.sh -p peer-spec-desktop --lib app_windows::tests`
- Core (packages, install, registry, claims, assets, program requests): `pwsh scripts/test-core.ps1 -p peer-spec-core plugins`; the check before accepting: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib review::preview`; automatic fixes: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib agent::corrections`
- Project imports and device data run under `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugin_import` and `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugins::private_state`. From `desktop/`, use `npx vitest run src/features/projects/PluginImportDialog.test.ts src/features/reader/viewerDraftImage.test.ts`.
- Viewer asks, queued requests, private context and unsent viewer drafts: core `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugins::asks`, capture `pwsh scripts/test-core.ps1 -p peer-spec-core --lib private_viewer_context`, migration `pwsh scripts/test-core.ps1 -p peer-spec-core --lib schema_52_upgrade`; from `desktop/`, `npx vitest run src/features/reader/pluginViewerMessages.test.ts src/features/reader/PluginViewerFrame.test.ts src/features/reader/DocumentReader.test.ts src/features/composer/ViewerContextChips.test.ts src/features/discussions/PassageHeader.test.ts`; SDK `node --test sdk/plugins/viewer.test.mjs`. In the real window, `node scripts/e2e/run.mjs extension-ask` checks queueing during a held turn, readable chips, unsent drafts, full screen, and light/dark/narrow layouts after `pwsh scripts/run-desktop.ps1 -BuildOnly` (needs `fake-codex.exe`; screenshots in `.build/e2e/extension-ask/`).
- Changing the document from a viewer: core `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugins::edits` and the manifest opt-in `pwsh scripts/test-core.ps1 -p peer-spec-core --lib plugins::manifest` (macOS: `./scripts/test-core.sh -p peer-spec-core plugins::edits`); from `desktop/`, `npm run typecheck`. No real-window scenario yet.
- Viewer loading cover and Retry: from `desktop/`, `npx vitest run src/features/reader/PluginViewerFrame.test.ts`; in the real window, `node scripts/e2e/run.mjs extensions` shows that a viewer which does say ready is not left covered.
- Real window (install the packaged sample, open a `.hello.json` document in its viewer, turn it off, uninstall; light and dark screenshots in `.build/e2e/extensions/`): `node scripts/e2e/run.mjs extensions` after `pwsh scripts/run-desktop.ps1 -BuildOnly`. The native file dialog cannot be driven, so the scenario answers that one host request itself; every other command is the real one.
- Diagram chat context and copy feedback: from `desktop/`, `npx vitest run src/features/reader/PointerModeControl.test.ts src/features/reader/PluginViewerFrame.test.ts src/features/reader/pluginViewerMessages.test.ts src/features/reader/DocumentReader.test.ts`.
- Interface: from `desktop/`, `npm run typecheck` and `npx vitest run src/features/settings src/features/reader`

- Extension commands, activation and continuity (macOS): `./scripts/test-core.sh -p peer-spec-core extension_commands`, `./scripts/test-core.sh -p peer-spec-core agent::extensions`, `./scripts/test-core.sh -p peer-spec-core extension_tool_changes`, `./scripts/test-core.sh -p peer-spec-core an_extension_`; SDK manifest rules: `node --test sdk/plugins/package.test.mjs`. Frontend completion, projection and restoration: from `desktop/`, `npm run typecheck` and `npx vitest run src/features/composer`.
