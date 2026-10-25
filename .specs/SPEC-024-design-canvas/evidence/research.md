# SPEC-024 research: verified facts (2026-10-21/22)

What the specification relies on, where it was checked, and what is still unverified. "Verified" means read in
source at `main` (bb7614f5) or in the cited document on the date above; "unverified" items have a task that checks
them before they are relied on.

## 1. Image input per provider

| Provider | Accepts images | Shape | Gate | Repo today |
|---|---|---|---|---|
| Codex app-server | Yes | `turn/start` and `turn/steer` `input[]` item `{"type":"localImage","path":"<absolute>"}` (also `{"type":"image","url":"data:…"}`) | The installed Codex's generated schema (`codex app-server generate-json-schema`, `definitions.UserInput.oneOf`) lists `localImage` in Codex 0.160.0. The repo already gates `skill` items on that schema in `agent/providers/codex/prompt_protocol.rs:138-155`. No per-model vision flag was found in the schema. | `codex/thread.rs:135-146` sends one text item plus skill items; steering `codex/session.rs:468,707-710`; refinement `codex/refinement.rs:97-98`. |
| Claude Code (`-p --input-format stream-json`) | Yes | User line `message.content` with `{"type":"image","source":{"type":"base64","media_type":"image/png","data":"…"}}` blocks | None to query; documented as a streaming-input feature (code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode). A malformed image becomes a text note and the session continues. | `claude/turn.rs:370,1315` send text blocks only. |
| OpenCode (ACP) | Yes | ACP `session/prompt` block `{"type":"image","data":"<base64>","mimeType":"image/png"}` | OpenCode answers `initialize` with `promptCapabilities:{embeddedContext:true,image:true}` (opencode `packages/cli/src/acp/service.ts`, dev branch; the installed 1.19.3 was not run). | `acp/turn.rs:190,475` send text only; `acp/client.rs:39-43` reads only `protocolVersion` and `loadSession`, not `promptCapabilities` *(superseded: the client now reads the image capability, see the re-baseline)*. |
| ACP in general | Optional | Same block; `data` and `mimeType` required | `agentCapabilities.promptCapabilities.image`; clients must not send image blocks without it (agentclientprotocol.com/protocol/content, /prompt-turn). | As above. |

Limits that bound the screenshot: Anthropic vision accepts JPEG, PNG, GIF, WebP, at most 8000 × 8000 px, 10 MB per
image (5 MB on Bedrock and Google Cloud), and downsizes the long edge to 1568 px (2576 px on newer models)
(platform.claude.com/docs/en/build-with-claude/vision). Codex `localImage` limits are undocumented. The screenshot cap
of 3.75 MiB keeps the base64 form within 5 MB, the strictest of these; T4.1 re-checks the limits.

Fallback location: every provider can already read the run's **capture folder** (`<data>/agent-runs/<run>/capture`,
`agent/capture.rs:1270-1276`): Codex grants read of `:root` minus denied reads (`codex/policy.rs:646-671`), Claude
Code gets it through `--add-dir` (`claude/invocation.rs:14-15`), ACP's `FileAuthority` allows the repository, the
private copy and the capture (`acp/file_authority.rs:7-9`). A path in the data directory outside the capture is not
readable by ACP agents.

No image, attachment or paste-image code exists in `crates/` or the composer (`Composer.tsx:104` handles text
pastes only). *(Superseded: attachments exist since schema 37; see the re-baseline below.)*

**Unverified:** Codex `localImage` formats and size limit; what Codex does with a non-vision model; Claude Code's
raw CLI handling of image blocks (documented through the SDK only); OpenCode 1.19.3's capability answer. Task T4.1
probes them.

## 2. Window capture

- The desktop app runs **CEF (Chromium 152)** on Windows and Linux (`tauri-runtime-cef =3.0.0-alpha.5`,
  `cef-dll-sys =152.3.0`) and **WKWebView** through wry on macOS (`crates/peer-spec-desktop/Cargo.toml:39-49`,
  `src/web_engine.rs`). WebView2 and WebKitGTK are not used.
- CEF: `tauri_runtime_cef::WebviewCefExt` (`tauri_ext.rs:119-180`) offers `send_dev_tools_message`,
  `allocate_devtools_message_id` and `on_dev_tools_protocol`, so the host can send DevTools `Page.captureScreenshot`
  (with `clip`, `format` png/jpeg/webp, `quality`, `captureBeyondViewport`) in process, with no listener and no new
  crate. `Emulation.setDeviceMetricsOverride` sets a CSS size independent of the window.
- CEF hidden webviews stop painting (`set_visible(false)` calls `was_hidden`, tauri-runtime-cef `webview.rs:545`);
  the repo's e2e notes say a hidden page paints no frames (`scripts/e2e/app.mjs:266`). Off-screen rendering is not
  used by the runtime (`webview.rs:163`). The debug-only switches `--disable-backgrounding-occluded-windows` and
  `--disable-renderer-backgrounding` (`web_engine.rs:228-240`) exist because occluded windows stall captures.
- macOS: `WKWebView.takeSnapshot(with:completionHandler:)` with `WKSnapshotConfiguration.rect`; reaching it needs
  `objc2`, `objc2-web-kit`, `block2` and, to encode PNG, `objc2-app-kit` and `objc2-foundation`, all already in
  `Cargo.lock` through tauri-runtime-wry (approved as direct dependencies on 2026-10-22, D23).
- The only capture code today is the test-only DevTools path of `scripts/e2e/` over a debug-only port
  (`web_engine.rs:196-240`); it must not be reused in production.

**Unverified:** that `Page.captureScreenshot` of the main window includes an opaque-origin iframe's pixels and the
host overlay on CEF 152; that an off-screen, non-focused second window paints and captures while the main window
is minimised or covered; macOS snapshot behaviour. Task T4.1 probes them.

## 3. Content surface and frame security

- The shared renderer is served by the custom scheme `peerspec-renderer` (CEF: `http://peerspec-renderer.localhost`,
  macOS: `peerspec-renderer://localhost`) into `<iframe sandbox="allow-scripts">`, never `srcdoc`
  (`crates/peer-spec-desktop/src/content/mod.rs:1-22`, `lib.rs:352-353`). Every response carries a per-response CSP
  (`content/mod.rs:93-104`) naming explicit origins because `'self'` differs per engine for opaque frames.
- Per-response CSP and the opaque origin are proven on CEF/Windows by SPEC-008 proof P5
  (`.specs/SPEC-008-tauri-desktop/evidence/proof-p5-windows.md`).
- The window CSP (`crates/peer-spec-desktop/tauri.conf.json:20-40`) lists only the renderer origins in `frame-src`;
  the Isolation pattern is on and its origin is appended at runtime (`content/mod.rs:73-95`). Frames have no Tauri
  bridge; frame messages are validated in the core by `check_frame_message`.
- The asset protocol `peerspec-asset` serves only revision-bound specification images through the core's
  `read_asset` (`lib.rs:690`, image MIME types only).

## 4. Core facts

- `DocumentKind { Markdown, Image, Unsupported, SourceText }` (`domain.rs:60`); `.html` is `Unsupported`
  (`files.rs:275-297`). The text gate `Markdown | SourceText` is repeated in about ten places (`reader.rs:459`,
  `lib.rs:606`, `agent/workspace.rs:1161,1217`, `review.rs:505`, `references.rs:425`; lines as of 2026-10-25). For new-specification creation
  and specification references, `review/creation.rs:285-287`, `agent/new_specification.rs:176` and
  `spec_references.rs:500,522` accept `Markdown | SourceText` (`:500` is an exhaustive `match`), while
  `agent/new_specification.rs:94` and `spec_references.rs:446,536` are Markdown-only (corrected after the second
  review). `lib.rs:665` and `reader.rs:518` run a null-byte check for SourceText only. Text limit 2 MiB,
  asset limit 20 MiB (`files.rs:18-19`).
- Anchors: `SourceAnchor { relative_path, original_revision, range: Utf8Range, kind: AnchorKind, selected_source,
  context, original_file_identity }` with `AnchorKind { Passage, WholeDiagram }` (`anchors.rs:188,229`), stored as
  JSON in `discussion_anchors.original_evidence` with a `digest-v2` evidence digest. Relocation is exact-quote based
  (`anchors/relocation.rs`), with a Markdown-block landmark fallback (`anchors/edited.rs`); no fuzzy scoring;
  outcome `Attached` or `Unattached`. Reattachment is append-only (`discussions/reattachment.rs`).
- Discussions: one anchor per draft (`start_inline_discussion_draft`, `discussions.rs:56-92`);
  `conversation_anchors(conversation_id, draft_id)`. Inline drafts are transient in memory until their text is
  non-empty and are deleted when it is cleared (`discussions.rs:139-200`, `conversations.rs:805-813`). Messages are
  text only; no attachments exist *(superseded, see the re-baseline)*. Message actors are `LocalHuman` and `Provider` only (`conversations/actor.rs:20-28`).
- Submissions: the interface chooses `submission_id` and an opaque `content_digest` (`agent/submission.rs:5-14`).
- Roles: a Commenter keeps asking their own agent; edits are refused (`conversations/visibility.rs:77-100`,
  `collaboration/hosting/authority.rs` matrix).
- Agent context: the inline anchor reaches the agent as the untrusted entry `peerspec_inline_source`
  (`agent/capture.rs:1787-1821`), delivered only when its digest changed (`agent/continuity.rs`).
- Runs: `agent/runner.rs::execute` → `finish` → `reconciliation::execute`; then `settle_follow_ups(run_id, …)`
  (`agent/follow_ups.rs:606`) posts the next queued follow-up. This is the hook for the look-again turn.
- Proposals derive only `Markdown | SourceText` files; others are `ExcludedReason::NotText`. `ProposalFile` carries
  `before_source`, `after_source` (UTF-8) and Markdown-only `after_html`.
- Storage: `SCHEMA_VERSION = 11 + UPGRADES.len()` = **36** today (last step `agent::upgrade_to_36`). Objects are
  content-addressed under `objects/`; `storage_maintenance.rs` `REFERENCE_QUERIES` (10 queries) keeps referenced
  objects. `captured_assets` is an unused baseline table.
- Collaboration: inline anchors travel as `SharedAnchor { source_revision, evidence }` (`collaboration/share.rs:304`);
  objects are fetched by digest over the object path, at most 16 MiB each (`collaboration/protocol/replication.rs`).
  Guests submit `CommandEnvelope`s (`collaboration/protocol/command.rs`); there is no guest-to-host object upload.
- SPEC-008 decisions that bound the frame: D24 (content-frame scripts packaged-only), D35 (CEF renderers run without
  Chromium's sandbox on Windows), D37 (passive bridge check accepted, no active probe), D39 (untrusted projects keep
  document rendering) — `.specs/SPEC-008-tauri-desktop/requirements.md:65,76,78,80`. P5 records that `window.ipc`
  exists in every CEF frame and is unusable only through the invoke and isolation keys.
- Guest replicas hold only the specification folder (`collaboration/replica/materialize.rs`); hosts serve only objects
  of disclosed manifests (`collaboration/hosting/authority.rs`); `PROTOCOL_MAJOR = 1` (`collaboration/protocol/hello.rs:21`).
- `ureq 3.4.2` depends on `webpki-roots 1.0.9` (CDLA-Permissive-2.0), allowed today only as a build-only exception
  (`deny.toml:56`, `supply-chain/policy.toml:40-48`); no native or platform certificate verifier is in the lock.
  D26 allows it at runtime.
- The e2e build always disables background and occlusion throttling (`web_engine.rs:226-240`,
  `scripts/e2e/app.mjs:265-269`); these are process-wide switches.
- HTTP: the core and the desktop host have no HTTP client. `ureq 3.4.2` is in `Cargo.lock` (used by the
  `download-cef` build tool); approved for the core on 2026-10-22 (D23). Licence MIT OR Apache-2.0.
- HTML parsing: `html5ever` is in the lock only through tauri-runtime-cef and dom_query; its tokenizer does not report
  byte offsets, so it would not give source ranges. The core has no HTML parser.

## 5. Desktop facts

- Reader: `DocumentReader.tsx` loads by kind; `ContentSurface.tsx` hosts the frame; `ReaderControls.tsx` owns mode,
  zoom, find and `pointerMode` (`canPoint` only for Markdown in Read). `PointerModeControl.tsx` shows C (Chat) and
  A (your agent); `commentTarget.ts` defines `PointerMode = "chat" | "own_agent"`. Document keys C, A, Esc, J, K,
  [, ], R, Ctrl+Z are handled in `DocumentReader.tsx` (~820-860); review keys win.
- Sending: `start_inline_discussion_draft` → floating `CommentComposer` → `submit_and_act(SubmitRequest)`.
- Document bar (`app/DocumentBar.tsx`): tabs left; right: pointer control, Read | Source, zoom, View menu. A split
  default action exists as a pattern (`AgentRequestCard.tsx:41-77`: prominent `Button` + `MenuButton` menu half).
- Keymap: `app/appCommands.ts` with `menu.rs` in sync; **Ctrl+J is free**.
- Opening files: `tauri-plugin-opener` is called from Rust only (`external_launch.rs`, `ShellAction::{Open, OpenUrl,
  Reveal}`); `open_external_link` allows http, https and mailto. Native dialogs use `rfd` 0.17.2 directly; there is
  no save-file command yet.
- Cards: `review/ChangeCard.tsx` (text diff via `ProposalDiff.tsx`), `FullReviewDialog.tsx` (Changes, Before, After,
  Current as source text). Host slots in transcripts via `review/transcriptSlots.ts`.
- e2e: `scripts/e2e/` drives the real CEF window; scenarios `scenarios/<name>.scenario.mjs`; fake providers
  `fake-codex.exe`, `fake-claude.exe`; two-app sessions in `people-steps.mjs`; fixture `fixtures/reading-project`.

## 6. Round 2: other design tools and JSON Canvas (2026-10-24)

Checked in the cited documents on 2026-10-24; used for D30–D43. Drag and resize in Claude Design and v0 are known only
from third-party posts and are not relied on.

| Tool | Pointing at a part | Direct changes | Shared components |
|---|---|---|---|
| Figma Make | Point and edit: click an element, adjust it in a toolbar, prompt about it if you want | Properties depend on the element (for an image: replace, radius, delete) | Figma components and libraries |
| Claude Design | Inline comments on a spot instead of describing where | Text edited in place; Tweaks sliders Claude makes per project | A design system set up once from code or brand files, inherited by every project |
| v0 | Design mode: hover, click, a panel opens | Typography, colours, margin and padding, border, radius; applied back to code | — |
| Lovable | Visual edits: select a component | Text, colours, fonts; carried out by its agent | — |

Sources: [Figma Make point and edit](https://help.figma.com/hc/en-us/articles/31304485164695);
[Claude Design, get started](https://support.claude.com/en/articles/14604416-get-started-with-claude-design) and
[design system setup](https://support.claude.com/en/articles/14604397-set-up-your-design-system-in-claude-design);
[v0 design mode](https://v0.app/docs/design-mode); [Lovable visual edits](https://docs.lovable.dev/features/design).

**JSON Canvas 1.0** ([spec](https://jsoncanvas.org/spec/1.0/), MIT): a top-level object with optional `nodes` and
`edges` arrays. Every node has `id`, `type` (`text`, `file`, `link`, `group`), integer `x`, `y`, `width`, `height` and
optional `color`; `file` nodes have `file` (a path) and optional `subpath` (starting with `#`); `group` nodes have
optional `label`, `background` and `backgroundStyle`. Nodes are listed in z-order, first at the bottom. Edges have
`id`, `fromNode`, `toNode`, optional `fromSide`/`toSide` (`top`, `right`, `bottom`, `left`), `fromEnd`/`toEnd`
(`none`, `arrow`), `color` and `label`. The specification says nothing about unknown keys; whether Obsidian keeps them when it saves is
**unverified** (T6.1 tests our own round trip only).

**Key order.** `serde_json::Map` is a `BTreeMap` unless the `preserve_order` feature is enabled; the workspace does
not enable it (checked in `Cargo.toml` and `crates/peer-spec-core/Cargo.toml`, 2026-10-24), so a rewritten canvas has
sorted keys (Q11).

## 7. How other tools keep history (2026-10-25)

Used for D48 and ADR-009.

| Tool | Where | Limit | Clearing |
|---|---|---|---|
| IntelliJ IDEA Local History | Binary files in a `LocalHistory` folder of the IDE's system directory (`%LOCALAPPDATA%\JetBrains\<product><version>` on Windows) | 5 working days by default (days on which the file changed), configurable in Advanced Settings; also a maximum size | Wiped when a new IDE version is installed; not a substitute for version control |
| VS Code local history (Timeline) | `Code/User/History` in the user data folder (per a third-party guide) | `workbench.localHistory.maxFileEntries`, default 50 per file (1.66 release notes) | Not checked |
| Eclipse local history | Workspace metadata | Preferences for days to keep, entries per file and maximum file size | Not checked |
| Miro board history | Server | Saved every hour with changes and at the end of a session; versions kept 90 days | — |
| Figma version history | Server | Starter plan shows the last 30 days; paid plans the full history | — |

Sources: [IntelliJ Local History](https://www.jetbrains.com/help/idea/local-history.html);
[VS Code 1.66 release notes](https://code.visualstudio.com/updates/v1_66);
[VS Code history location](https://bobbyhadz.com/blog/view-vscode-local-history);
[Eclipse local history preferences](https://help.eclipse.org/latest/topic/org.eclipse.platform.doc.user/tasks/tasks-88.htm);
[Miro board history](https://help.miro.com/hc/articles/360021668819);
[Figma forum on the 30-day limit](https://forum.figma.com/ask-the-community-7/does-it-reset-after-30-days-on-free-plan-in-figjam-36969).

## 8. Re-baseline after the second review (2026-10-25)

Facts checked in the source on 2026-10-25 that replace older statements above:

- **Attachments exist** (schema 37, `attachments.rs`): `attachments` records with `draft_attachments`,
  `message_attachments` and `follow_up_attachments` links, removed by triggers with their holder; magic-byte
  validation in `inspect`; limits `MAX_IMAGE_BYTES` 3.75 MiB, `MAX_IMAGE_SIDE` 8000, `MAX_ATTACHMENTS` 10 and
  `MAX_TOTAL_BYTES` 32 MiB per holder; objects kept through `REFERENCED_ATTACHMENTS`. Guests are refused attachments
  (`attachments.rs:580-605`, `JoinedSharedDiscussion`); collaboration sends attachment notes beside messages
  (`collaboration/attachment_notes.rs`) behind the `attachments` hello capability.
- **Delivery to providers** (`agent/capture/attachments.rs`, `image_inputs`): Codex `localImage` where the model's
  input modalities list `image` (`codex/policy.rs:49`, `Unknown` for an older Codex); Claude Code base64 image blocks
  (`claude/turn.rs:335`); ACP reads `promptCapabilities.image` (`acp/client.rs:57,221`) and refuses a turn with
  images unless it is `Supported` (`acp/turn.rs:233`). A base64 codec exists (`base64.rs`, standard and URL-safe).
- The composer reports the selected model's image input (`agent/composer.rs`, `selected_image_input`).
- Schema version 40 at the time of writing; `source_operations.proposal_id` is `NOT NULL`
  (`review/persistence.rs:30-38`) and `source_reservations.operation_id` references it; `creation_operations`
  (`storage.rs:250`) keeps no object digests.
- Personal preferences on this device live in `preferences.rs` (for example `agent_edit_preferences`).
- `accept_review` (`review.rs:1256`) refuses a proposal whose file changed without a reviewed preview;
  `accept_reviewed_proposal` (`review.rs:162`) accepts through the refreshed preview.
- `settle_follow_ups` is at `agent/follow_ups.rs:694`; `DocumentReader.tsx:875` uses Ctrl+Z to cancel a held review
  decision; the Edit menu's predefined Undo is at `menu.rs:247`.
