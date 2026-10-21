# SPEC-024 tasks

Status: **Draft for review (2026-10-22), revised after the independent review. Not authorized.** Built after SPEC-021
(D13). Each increment is a vertical slice that is finished, validated and reported before the next starts.
Increments 2–4 may merge separately, but design mode is not part of a public release until increment 4 lands (D9:
screenshots from design mode's first release).

Commands (Windows, PowerShell 7, from the repository root unless noted):

- Core: `pwsh scripts/test-core.ps1 -p peer-spec-core -- <filter> [<filter> …]` (the script forwards its arguments
  to `cargo test`; several filters go after `--`). No `--lib`: the test run must build the `fake-codex` and
  `fake-claude` binaries the provider tests use. Invoke it as `pwsh scripts/test-core.ps1 …` (calling it with `&`
  drops the `--`). Host: `pwsh scripts/test-core.ps1 -p peer-spec-desktop -- <filter>`.
- Design protocol regeneration (after changing `design_protocol.rs`), in PowerShell:
  `$env:PEER_SPEC_UPDATE_DESIGN_PROTOCOL = '1'; pwsh scripts/test-core.ps1 -p peer-spec-core -- design_protocol; Remove-Item Env:PEER_SPEC_UPDATE_DESIGN_PROTOCOL`.
- Dependencies: `python scripts/dependency-gate.py`.
- Interface, from `desktop/`: `npm run typecheck`, `npm run lint`.
- e2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`; screenshots in
  `.build/e2e/<scenario>/`. Each new scenario gets a row in `scripts/e2e/README.md`. Checks that need the network
  (CDN and Google Fonts loading) report "skipped (offline)" instead of failing.
- macOS (not run here): `./scripts/test-core.sh -p peer-spec-core design`, `./scripts/test-core.sh -p peer-spec-core anchors`.

Finish all edits of a task before building; rebuild only after a failure or a relevant change. Frontend checks are
e2e, not unit tests, except where a component already has tests that the change touches.

## Increment 1 — View

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T1.1 | Core: `DocumentKind::Design` (`html`, `htm`), `DocumentKind::is_text()` replacing the byte-level gates listed in design §3 (Markdown-only filters stay), `read_document` for designs, proposal derivation and peer edits for designs. | REQ-172.1, .3, .4 | Core tests: kind mapping; read and revision of a design; derive a modified and an added `.html`; peer edit of a design; new-specification creation and spec references still exclude `.html` (`spec_references.rs:500` match arm); null bytes refused; 2 MiB limit. `… -- files:: review:: agent::workspace` |
| T1.2 | Core: `design/source_map.rs` tokenizer, element ranges, served copy (`data-ps-at`, probe insertion), `element_at`. | REQ-182.4, REQ-189.2, ADR-001 | Table tests over malformed and edge inputs (unclosed `p`, `<script>` with `</div>` inside, `>` in quoted attributes, SVG CDATA, BOM, CRLF, no `<head>`); served-copy round trip (removing the attributes and probe gives the original bytes). `… -- design::source_map` |
| T1.3 | Core + host: `design/views.rs` (registry; Live source now, the others wired in T5.1/T5.3), project-root resolution with skipped names (D18), guest scope (D29), trust (D24: no scripts, no probe), navigation answers (204) and the iframe `load` backstop, untrusted frames without `allow-scripts`, blocked accounting; `design_protocol.rs` with `ready`, `blocked`, `key`, `link`, generated `renderer/design/protocol.json`; `peerspec-design` scheme, per-response policy (REQ-173.2), window `frame-src` (`csp`, `devCsp`); minimal `renderer/design/probe.js`. | REQ-173, REQ-189.1, .3, .4, ADR-005 | Core tests: path normalisation (`..`, absolute, drive, backslash, percent-encoded), outside project, `.git` and `node_modules` refused, guest scope, untrusted policy, revision mismatch, ended view, message limits. Host test: policy string per engine origin, 204 for other HTML paths. e2e (in T1.5): a script navigation and, in an untrusted project, a link navigation are undone and listed; no false reload with the window minimised for 30 s (run with `PEER_SPEC_E2E_PRODUCTION_PAINTING=1`, T4.1's opt-out, added here). `… -- design::views design_protocol`; `… -p peer-spec-desktop -- content::design` |
| T1.4 | **Hostile-design proof** (before T1.5–T1.7 ship scripts): e2e scenario `design-hostile` with a design that tries every route in design §15 and reports results; the host asserts that no command was invoked; record the CEF renderer-process placement of the design frame (DevTools `SystemInfo.getProcessInfo` or the CEF process list). | REQ-189.5, D25, SCN-489 | `node scripts/e2e/run.mjs design-hostile`; evidence `evidence/t1.4-hostile-design-probe.md`. A failure stops increment 1 and goes to the user. |
| T1.5 | Desktop: `DesignSurface` (view only, scaled frame, reload on change), `DesignButton` split button in the pointer control's slot, design mode with the design bar holding the size control (D3 list re-checked and recorded in `evidence/device-sizes.md`), full screen, blocked-requests control, link handling, untrusted note with Trust…. Keymap: `toggle_design_full_screen` in `appCommands.ts` and `menu.rs`. | REQ-172.2, .5, REQ-173.4–.6, REQ-174, REQ-175, REQ-178.1 (sizes, full screen), D24 | e2e `design-view` (SCN-462, 463, 464, 465, 466, 467, 488): fixture `designs/checkout.html` with a local stylesheet, a project-level `brand/tokens.css`, a CDN script, a blocked `fetch` and a script navigation; screenshots at 1400 and 900 px, light and dark; no horizontal scroll; Esc order. |
| T1.6 | Core + host: `open_design_in_browser`: checked path, default web browser per OS (`Win32_UI_Shell` feature on the core's `windows-sys`), `ShellAction::OpenInBrowser` with `.html` fallback. Docs: unsandboxed note. | REQ-176, D27 | Core test of the checked path (only the design itself); host test of argument building for spaces and non-ASCII paths; manual check on Windows with an editor set as the `.html` handler: the browser opens (recorded in `evidence/t1.6-open-in-browser.md`). SCN-468. |
| T1.7 | Core: `design/standalone.rs` (embedding, limits, `fetch` parameter); add `ureq =3.4.2` (`default-features = false`, TLS and gzip only) and `webpki-roots =1.0.9` at runtime with the `deny.toml` and `supply-chain/policy.toml` exception (D26) and licence texts in `THIRD_PARTY_NOTICES.md`. Host: `save_design_standalone` with `rfd` save dialog, temp file and rename, cancellable operation; result notice. | REQ-177, D16, D23, D26 | Core tests with a fixture fetcher: local CSS/JS/image/font embedding, `url()` and `@import`, Google Fonts CSS → fonts, disallowed host and off-host redirect refused, limits, `</script` escaping, cancellation, a disk change during export keeps the first bytes (REQ-177.4). `python scripts/dependency-gate.py`; `cargo tree -e features -p peer-spec-core` shows no cookie or SOCKS features. e2e `design-standalone` (SCN-469 local part; remote fetches by core tests only). |
| T1.8 | Docs: `docs/features/reader.md` (Designs: view only, sizes, full screen, Open in browser, standalone, network rules, untrusted projects, the `data-ps-at` note), `docs/features/README.md`. | — | Read through; links resolve. |

## Increment 2 — Select

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T2.1 | Core: `AnchorKind::Element`, `ElementLandmarks` (scope, stand-in), capture and digest, `anchors/element.rs` relocation fallback, whole-design anchors, reattachment for elements. | REQ-182 | Core tests: same revision; moved element; repeated identical tags disambiguated by context; class renamed → landmark; two equal candidates → unattached; deleted → unattached; whole design follows the first start tag; reattach appends. `… -- anchors::` |
| T2.2 | Core: one storage upgrade with `design_drafts`, `design_requests`, `design_marks`, `evidence_images`, `design_checks` (design §8); `REFERENCE_QUERIES` entries; deletion with discussions. Note in this specification and the feature doc that older builds cannot open the upgraded store. | design §8 | Upgrade test from the previous schema with data preserved; maintenance keeps referenced objects and sweeps unreferenced ones; deleting a discussion removes its rows. `… -- storage:: storage_maintenance::` |
| T2.3 | Core: design drafts (`open`, `save`, `relocate`, `clear`), `submit_design_request` (identity rules, materialised inline draft, discussion anchors and submission rows through the existing `commit_submission`, model choice and refinement as `SubmitRequest`, mark 1 or whole design, generated body when empty, moves to the message, acting shared with `submit_and_act`), Discussions panel listing with "‹n› marks" and "Whole design", marks relocated on show; agent context `peerspec_design_request` (no images yet) and `peerspec_design_guide`; continuity tracking. | REQ-178.3–.4, REQ-179.5, REQ-181.2–.6, REQ-187.2, ADR-003 | Core tests: draft survives restart; stale revision refused; invalid offset refused; relocation flags not-found and send refuses it; replayed submission returns the receipt; same id with another digest refused; empty body posts the numbered list; the posted discussion has the same rows as one from `submit_and_act` (drafts, versions, anchors, submissions); visibility Only me kept; context entry shape pinned in a wire test; entry not repeated on the next turn. `… -- design::requests agent::capture agent::submission` |
| T2.4 | Core + probe: `hover`, `pick` (place reasons incl. clones and implied elements), `boxes`, `measure`, `setTool`, `setMarks`, `revertPreviews`; D15 styles, role and name; key forwarding (always Esc, F6, F11 and shortcuts; tool keys only with a tool). | REQ-179, REQ-189.1–.2, D15, D22 | Core message tests (bounds, unknown fields, place reasons). e2e below. |
| T2.5 | Desktop: Select tool, `MarkOverlay` (draft marks, open discussion numbers, other discussions' markers), `RequestBar` (Composer reuse, Chat/your agent, C and A, Clear with confirmation, "Not found" marks), `toggle_request_bar` (Ctrl/Cmd+J) in `appCommands.ts` and `menu.rs`, Done keeps the draft, numbers open the discussion, after-send revert, unattached state and reattach by element. | REQ-178, REQ-179, REQ-181, REQ-182.3 | e2e `design-select` (SCN-470, 471, 472, 475 including a restart), `design-request` (SCN-476 without the screenshot, SCN-477, SCN-482 and SCN-490 with fake-codex workspace steps), `design-forged-mark` (SCN-486). Ctrl+J, F6 and Esc with focus inside the design. |
| T2.6 | Docs: `discussions.md` (design discussions, marks, request bar, whole design), `agent-and-proposals.md` (what the agent receives). | — | Read through. |

## Increment 3 — Show

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T3.1 | Core: `custom_properties` from inline styles and linked project stylesheets; Text marks (old/new text) and tweaks validated in `save_design_draft`; context carries them. | REQ-180, D22 | Core tests: `:root` and `html` only, first 64, linked file outside the project ignored; text length bounds. |
| T3.2 | Probe + desktop: Text tool (plain-text editing of one element), `TweaksPopover` (colour, length, text editors; Reset), live preview, disabled states with reasons (none declared; scripts off). | REQ-180 | e2e `design-show` (SCN-473, 474), light and dark, popover inside the window at 900 px. |
| T3.3 | Docs: `reader.md` Text and Tweaks. | — | Read through. |

## Increment 4 — See

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T4.1 | **Probe (before T4.3–T4.6):** with the debug-only `PEER_SPEC_E2E_PRODUCTION_PAINTING=1` opt-out (added in T1.3, design §11), on Windows CEF with it: `Page.captureScreenshot` with a clip over the design frame includes the opaque frame's pixels, remote fonts and the host overlay; `clip.scale` gives the design's CSS size; an off-screen non-focused window paints and captures with the main window covered and minimised; `Emulation.setDeviceMetricsOverride` sizes it. Providers (deliberate real calls, small images): installed Codex accepts `localImage` and answers about the image; `claude -p --input-format stream-json` accepts a base64 image block; OpenCode reports `promptCapabilities.image`; image size limits observed. | research §1–2, Q9 | `evidence/t4.1-capture-probe.md`, `evidence/t4.1-provider-images.md` with commands, versions and outcomes; Q9 answered by the evidence or put to the user. |
| T4.2 | Core: `encoding.rs` (move the invitation codec, add the standard alphabet), `attach_design_draft_image` (signature, size, dimensions, idempotent replace), screenshot failure reason, images moved on send, `evidence_image` reader, asset protocol `/evidence/…` with window/specification check; window CSP `img-src` gains the asset origins. | REQ-183.2–.4 | Core tests: wrong signature, oversize, retry replaces, digest mismatch, unreferenced after delete → swept; invitation tests still pass. `… -- encoding design::requests collaboration::invitation` |
| T4.3 | Host: `design_capture` CEF `capture_design_request` (clip, scale, size policy, JPEG fallback, bounded wait, id allocation); macOS `takeSnapshot` best effort with the D23 crates (record licences). | REQ-183.1, .4, REQ-190, ADR-002 | Host tests for the size policy and DevTools message matching; e2e below. macOS: not run; command listed. |
| T4.4 | Core providers: capture copies `capture/images/`; Codex `localImage` gated on the schema; Claude Code base64 blocks; ACP `promptCapabilities.image` parsed and image blocks when true; path always named. Extend `fake-codex`, `fake-claude` and the ACP fake to record input items. | REQ-184, D9, SCN-478 | Core tests with fake programs: fake-codex receives `localImage` (and not when its schema lacks it), fake-claude receives an image block, an ACP fake with and without the capability; images not repeated on the next turn. `… -- agent::providers agent::capture` |
| T4.5 | Desktop: capture on send (with previews applied), thumbnail slot and full-size dialog, "No screenshot: ‹reason›" path. | REQ-181.2, REQ-183, D20, D21 | e2e `design-screenshot` (SCN-476 complete, SCN-487 via a debug-only capture failure switch); the thumbnail's size and a sampled colour match the window capture. |
| T4.6 | Collaboration: `SharedDesignRequest`, `Actor` additions for replication, `ObjectOffer` guest upload on the Objects path, disclosed evidence images, `PROTOCOL_MAJOR` 2, guest render scope. | REQ-188, D19, D29 | Core tests (`collaboration::`): upload verified, command with unknown digest refused, mismatched major refused at hello, roles as for Markdown. e2e `people-design` (SCN-485, 491) on the two-app harness (`people-steps.mjs`). |
| T4.7 | Docs: `discussions.md` screenshots, `agent-and-proposals.md` image delivery per provider, `collaboration.md` design discussions for guests. | — | Read through. |

## Increment 5 — Review and look-again

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T5.1 | Core: ProposalBefore/After views, `changed_elements`, `design_review_views` command. | REQ-186.2, .3 | Core tests: changed and removed elements for edits inside an element, attribute changes, inserted siblings; files outside the proposal fall back to live files. |
| T5.2 | Desktop: `RenderedReview` in `ChangeCard` and `FullReviewDialog` (Rendered: side by side with scroll sync, overlay with opacity, source), size default and change, outlines. | REQ-186 | e2e `design-review` (SCN-483: Reject, then a new proposal Accepted, then Revert; per-block accept in Source) with fake-codex workspace steps; screenshots at 1400 and 900 px. |
| T5.3 | Core: `Actor::PeerSpec` (storage name, bindings, wire test); `design/look_again.rs` (eligibility from the run's proposal and loaded paths, `design_checks` Check and Turn rows, notice, 30 s timeout, busy queue, cancellation on stop, start-up skip), admission held while a check is pending (follow-ups and new requests queue), `start_look_again_turn` in the same context, `[design] look_again` in the settings file (format note in the feature doc). | REQ-185, D14, ADR-004 | Core tests: eligible/ineligible runs; a follow-up and a new request sent while a check is pending queue and run after the look-again turn; no chaining, also after a simulated restart; queued follow-ups after the pass; timeout and busy → skipped message; stop cancels; look-again edits revise the pending proposal, and form a new one after the first was decided; a guest Editor's run checks on the guest (REQ-188.3). |
| T5.4 | Host: off-screen render and capture for the agent's copy per T4.1's outcome (or Q9's answer); capture window registered in `app_windows`. | REQ-185.1, .3, ADR-002 | e2e `design-look-again` (SCN-479, 480, 481), the minimised-window step run with `PEER_SPEC_E2E_PRODUCTION_PAINTING=1`. |
| T5.5 | Desktop: look-again switch in the request bar (your agent only), Peer Spec messages rendering. Docs: `agent-and-proposals.md` rendered review and look-again. | REQ-181.1, REQ-185.5–.6 | Covered by the e2e above; docs read through. |

## Increment 6 — Create

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T6.1 | Composer action **Design a screen**; design guide on the turn; the new `.html` arrives as an added file of an ordinary proposal and renders in its change card; opens rendered after acceptance. | REQ-187 | e2e `design-create` (SCN-484) with fake-codex adding a file. Docs: `agent-and-proposals.md`. |

## Verification pass (after increment 6)

| Task | Work | Validation |
|---|---|---|
| T7.1 | `/simplify` and `/code-review --fix` over the combined diff; delete replaced code (no legacy paths). | Review fixes committed with the branch. |
| T7.2 | Full e2e suite on Windows; Linux CEF build if available; record failures already stale on `main` separately. | `node scripts/e2e/run.mjs` |
| T7.3 | Update this specification's status, the tasks' Validated column, `.specs/README.md`; list what was not run (macOS, Linux if unavailable, real-provider image turns beyond T4.1). | — |

## Requirement coverage

| Requirement | Tasks |
|---|---|
| REQ-172 | T1.1, T1.5 |
| REQ-173 | T1.3, T1.5 |
| REQ-174, REQ-175 | T1.5 |
| REQ-176 | T1.6 |
| REQ-177 | T1.7 |
| REQ-178 | T1.5, T2.3, T2.5 |
| REQ-179 | T2.4, T2.5 |
| REQ-180 | T3.1, T3.2 |
| REQ-181 | T2.3, T2.5, T4.5, T5.5 |
| REQ-182 | T1.2, T2.1, T2.5 |
| REQ-183 | T4.2, T4.3, T4.5 |
| REQ-184 | T4.4 |
| REQ-185 | T5.3, T5.4, T5.5 |
| REQ-186 | T5.1, T5.2 |
| REQ-187 | T2.3, T6.1 |
| REQ-188 | T4.6, T5.3 |
| REQ-189 | T1.2, T1.3, T1.4, T2.4 |
| REQ-190 | T4.3, T7.3 |

## Dependencies between tasks

T1.1 → T1.2 → T1.3 → T1.4 → T1.5; T1.6 and T1.7 after T1.3. T2.1 and T2.2 before T2.3; T2.4 after T1.3; T2.5 after
T2.3 and T2.4. Increment 3 after increment 2. T4.1 first in increment 4; T4.2 before T4.3–T4.6. T5.1 before T5.2;
T5.3 needs T4.2 and T4.4; T5.4 needs T4.1. T6.1 after T2.3.
