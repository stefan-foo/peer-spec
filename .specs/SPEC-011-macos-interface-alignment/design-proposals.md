# Design proposals: macOS interface alignment

Status: **Review proposals, not an approved implementation design.** Requirements approval is pending. These recommendations make the requested designs concrete without advancing that gate. After review, record one selected approach in `design.md` before creating implementation tasks.

## Baseline and constraints

| Inspected source | Observed behavior and relevance |
| --- | --- |
| [WorkbenchView](../../macOS/PeerSpecApp/Features/Projects/WorkbenchView.swift) | A single trailing action group contains discussions, notifications, activity, external opening, a 150-point Read/Source picker, zoom controls and outline. The leading breadcrumb contains app, project, specification and document names. |
| [ReaderZoomControls](../../macOS/PeerSpecApp/Features/Reader/ReaderZoomControls.swift) | Three controls expose zoom out, current percentage/reset and zoom in; model zoom is bounded to 0.5–4. The component also serves the Touch Bar. |
| [PeerSpecCommands](../../macOS/PeerSpecApp/App/PeerSpecCommands.swift) | Standard creation/open/find/zoom shortcuts exist. Find commands are inserted after the sidebar group; several toolbar/overflow actions have no explicit main-menu equivalent. |
| [ProviderSettingsView](../../macOS/PeerSpecApp/Features/Agent/ProviderSettingsView.swift) | Section buttons use plain styling and a custom accent-opacity selected background. The parent retains worker drafts, explicit Save controls and immediate-save settings. |
| [AgentNotificationBell](../../macOS/PeerSpecApp/Features/Agent/AgentNotifications.swift) | Notification-popover visibility is local `@State`; menu invocation needs the same presentation state rather than a second inbox. |
| [EditingActivity](../../macOS/PeerSpecApp/Features/Agent/EditingActivity.swift) | Activity already uses native presentation state and an AppKit toolbar anchor for its popover. Preserve this dropdown and its job/review semantics. |
| [InlineNotice](../../macOS/PeerSpecApp/App/InlineNotice.swift) and [WorkbenchViewModel](../../macOS/PeerSpecApp/App/WorkbenchViewModel.swift) | Accessible nonmodal notices exist. `WorkbenchAlert` has a UUID per occurrence; many other owners expose failure strings. No explicit accessibility announcement call was found in native production source. |
| [NavigationControlsChecks](../../macOS/PeerSpecAppTests/NavigationControlsChecks.swift) | Existing checks protect a flexible title/controls separator, long-title expansion at wide widths, trailing alignment and focus-sensitive Find. Keep these behaviors; add narrow-window proof. |
| [ProposalReviewDriver](../../macOS/PeerSpecAppTests/ProposalReviewDriver.swift) and [ErrorPresentationDriver](../../macOS/PeerSpecAppTests/ErrorPresentationDriver.swift) | Existing mounted checks cover settings save/draft/restart behavior and production error-banner geometry. Settings tests currently activate button rows; adapt them to list selection. |

The production workbench uses a unified toolbar with its system window title hidden, a 1280 × 820 default and 900 × 600 minimum. Settings content is currently 720 × 480. Preserve these configurations in acceptance fixtures. All implementation remains in native presentation/platform integration; domain rules and durable state remain in Rust. The existing [native platform](../SPEC-001-local-macos-workbench/adrs/001-native-macos.md) and [shared core](../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md) records provide context; their recorded status is not changed by this proposal.

## Proposal 1: Compact zoom and deliberate toolbar grouping

**Recommended for Requirements 1 and 5.**

![Normal and narrow toolbar schematics](proposals/toolbar.svg)

- Keep the current leading breadcrumb, native sidebar toggle and flexible space. Let the breadcrumb expand at wide widths and truncate parent names first at narrow widths; preserve the document name and full-path help/accessibility label.
- Replace the toolbar's three zoom controls with one native percentage menu, for example **100% ▾**. Its menu contains Zoom out, Zoom in and Actual size; existing keyboard shortcuts remain. Keep the Touch Bar's existing three-control arrangement because its space and interaction are independent.
- Group discussions, notifications and activity as workspace actions; group Read/Source, zoom and outline as reader controls. Separate the groups visually using native toolbar spacing, without drawing custom toolbar backgrounds.
- Use distinct toolbar items where individual overflow is needed. Keep discussions and Read/Source directly reachable at the minimum supported width. The title must yield space before these controls become unusable.
- External opening remains available in the toolbar at normal widths and through File at every supported width. It and other secondary controls may enter system overflow when space is limited. Keep notification/activity anchors usable so their native popovers can open through toolbar and menu invocation; verify placement after overflow rather than assuming a custom view receives a valid anchor.
- Preserve selected-state feedback, tooltips, document-kind rules and unavailable-state disabling. The existing source-text mode policy is unchanged.

**Alternative evaluated:** retain all three zoom buttons and add toolbar customization. This preserves familiar clicks but adds preference/reset behavior and does not improve the default narrow layout. Defer customization. Removing zoom feedback or hiding primary actions would fail the requirements.

**Tradeoff:** pointer users take one additional menu-selection step to zoom; keyboard and pinch remain direct. The percentage menu releases space without removing a capability.

## Proposal 2: One operation behind each menu and control

**Recommended for Requirements 2 and 5.**

| Menu area | Proposed commands | Existing behavior to preserve |
| --- | --- | --- |
| File | Add specification…, Open specification…, Open folder…, Specification archive…, Open in configured editor/native app/browser; related Open with… and Reveal in Finder actions | Creation/open shortcuts, document-kind/default-browser policy, application picker and failure banner; opening remains explicit. |
| Edit → Find | Find…, Find in discussion…, Find next, Find previous | Command-F follows current focus; Control-F targets discussions; Command-G and Shift-Command-G remain. |
| View | Search projects and specifications, Refresh project, Show/Hide discussions, Notifications, Activity, Show/Hide outline | Existing selection/availability checks; notification count and selected state remain available in the toolbar. |
| Reader | Read, Source, Zoom in, Zoom out, Actual size | Existing menu and Command-1/2/Plus/Minus/0 mappings; retaining Reader avoids an unnecessary menu relocation. |
| Project | Rename…, Close project | Existing retained-data close and lifecycle safeguards. |

New view commands need no new shortcut in this increment. Retain existing shortcuts and expose them where already assigned. Use sentence case consistently in touched menus; this is the repository's explicit writing policy, not a claim that Apple mandates it for every menu type.

Use the existing `PeerSpecCommands` focused workbench model. Route external opening through the existing `ExternalEditor`/file-opening behavior rather than duplicating association lookup in Commands. Lift notification-popover visibility into workbench presentation state so its toolbar and menu commands open the same inbox. Activity should keep using its existing `EditingActivityPresentation` state.

A menu invocation must resolve the currently selected specification/document at activation time, obey the same enablement and report failure through the shared notice. A displayed menu is never consent to start a provider or apply source. Visibility-only state is session presentation state, not a new persisted preference. Popover anchoring when a toolbar item overflows requires native verification; keep a visible anchor or use the native overflow item's anchor instead of synthesizing screen coordinates.

**Alternative evaluated:** attach separate closures and duplicate popover content in menus. Reject because availability, drafts, inbox state and error behavior could diverge. A generic application command bus is unnecessary; small explicit native operations are sufficient.

## Proposal 3: Native single-selection Settings sidebar

**Recommended for Requirements 3 and 5.**

![Settings sidebar schematic](proposals/settings.svg)

Replace the plain-button stack with a SwiftUI `List(selection:)` using sidebar styling and the existing finite section enum as row identity. Keep SF Symbol labels and the current section order. Native controls own selection highlighting, keyboard traversal and active/inactive appearance; remove the custom selection fill.

Keep the selected section and all draft state in `ProviderSettingsView`, above the switch that renders section content. Selecting a row must not rebuild the settings owner, save a draft or change a provider/mode. Keep the scrollable content, aligned existing setting controls, info popovers and conditional Save footer. Initial selection remains Appearance. Do not replace the full settings form with a new architecture or make all settings save immediately.

Allow the navigation region to scroll vertically so all nine sections remain reachable in the current 480-point content height, including sections with the Save footer. Keep the approximate current 175-point sidebar width; use native row spacing and readable labels instead of hard-coded selection geometry. Actual active/inactive, contrast and keyboard behavior must be reviewed before accepting final dimensions.

**Alternative evaluated:** a tab bar containing all nine settings sections. Reject because the number of sections is better suited to a sidebar. Manually adding arrow-key handling to the button stack would retain custom selection and focus work already handled by the platform.

## Proposal 4: Announce a new failure, keep the notice

**Recommended for Requirements 4 and 5.**

There is no extra visible UI. Example: a failed explicit Settings save keeps its existing notice and Save button; VoiceOver announces **“Unable to save settings. The settings file could not be written.”** The actual concise reason must be derived from the real failure, not replace it with an invented diagnostic. Full paths, multi-line provider output and source content remain in the accessible/selectable notice rather than being recited automatically.

### Eligible occurrences

| Operation boundary | Announce | Stay silent |
| --- | --- | --- |
| Explicit project/specification/file action or configuration save | Newly visible failure in the active owning window/sheet | Initial loading of a retained error; per-keystroke field validation |
| Explicit send, retry, refine, provider action, Git action or source/review action | Newly reported failure while its editor/review presentation is active | Reopened terminal-run history, Activity job diagnostics or inactive/background-only errors |
| Reader load initiated by navigation | Newly failed selected-document load in the active workbench | Old failures re-rendered by appearance/navigation reconstruction |
| Diagram rendering, retained warning, informational diagnostic or progress update | None in this increment | Existing renderer/notice accessibility remains available on inspection |

The failure's owning operation creates a presentation-only occurrence identity at the point of reporting. Reuse `WorkbenchAlert.id` for workbench failures. Owners currently exposing strings need a transient occurrence identity alongside their existing failure state; message-text equality alone cannot distinguish a failed retry from a duplicate render. Core failure strings, serialized errors and histories remain unchanged.

The operation owner and active owning presentation jointly determine eligibility. A small `@MainActor` native announcement boundary posts the occurrence once, using Apple's assistive announcement API with medium priority. Prefer AppKit's documented `NSAccessibility.post(element:notification:userInfo:)` and `.announcementRequested` for its explicit target window and priority; this app already uses AppKit and requires no dependency. Do not use screen/layout-change notifications that move accessibility focus.

Deduplication belongs to the occurrence owner, not `InlineNotice.onAppear`: the same error can be rendered in workbench and Settings, or in reader and review. Mark each occurrence handled once; do not queue inactive/hidden occurrences for later delivery. Window activation, view reconstruction and restart cannot replay them. Clearing or replacing failure state releases the old occurrence; another completed failed retry receives a fresh identity. Do not introduce a durable store, timer-based debounce, global event bus or unbounded announcement history.

Keep `InlineNotice` a display component. Its severity, accessible full message, selectable text and recovery controls remain unchanged. Posting an announcement must never determine whether the failed operation is considered successful, whether a draft is retained, or whether Retry is enabled. Do not add logs of announcement text or provider/source content.

**Alternative evaluated:** automatically announce every error notice on appearance. Reject because retained diagnostics and duplicate presentations would speak repeatedly. System notifications or alerts add a different user interaction and violate the requested nonmodal workflow. High-priority speech would interrupt typing feedback and is unnecessary for this increment.

## Acceptance evidence and implementation dependencies

These are review obligations, not an approved task list.

| Area | Focused behavioral proof | Native inspection |
| --- | --- | --- |
| Toolbar/menu | Same operation and availability through controls/menus; zoom bounds; selected-document behavior; focus-sensitive Find; no providers started by presentation | Actual unified production toolbar at 900 × 600 and 1280 × 820, long names, unsupported/unavailable documents, overflow, popover anchors, open outline/discussions, light/dark |
| Settings | Section keyboard selection; drafts preserved across navigation; failed write/retry; immediate-save settings remain independent; restart gate unchanged | Native selected/focused/inactive row states, full keyboard access, nine sections reachable, footer and error visible, Increased Contrast |
| Announcements | One post per occurrence; duplicate render silent; same-message retry posts anew; inactive/history/initial state silent; no new persistence/logging; first responder and drafts unchanged | Actual VoiceOver output with failed save and reader/provider failure, revisit/retry, concurrent duplicate presentations, typing focus unchanged; VoiceOver off adds no UI or sound |

Reuse existing native test patterns. Extend `NavigationControlsChecks.swift`, `ProposalReviewDriver.swift`'s supported `--settings-feedback-only` mode and `ErrorPresentationDriver.swift` as relevant. Add a focused native mode for toolbar/menu/announcement checks when the selected design is approved; do not claim such a mode exists now. For announcement policy tests, a narrow posting seam can record eligibility and duplicate suppression, but only a real VoiceOver walkthrough proves speech behavior.

After implementation, run the complete app build once and the affected native modes. Use `scripts/test-native-proposals.sh --settings-feedback-only` and `scripts/test-native-errors.sh` for their relevant existing regressions. No Rust or live-model suite is justified by these presentation changes unless implementation unexpectedly changes those contracts.

Menu/presentation-state integration should precede the toolbar compacting that depends on menu access. Settings navigation is independent of that work. Announcement identities/policy precede owner integrations; one integration owner should own shared banner and window eligibility. Final verification uses the coherent rebuilt app, not isolated controls or these drawings.

## Research and approval boundaries

- [Apple: Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) supports deliberate item selection, familiar grouping and system overflow.
- [Apple: Menus](https://developer.apple.com/design/human-interface-guidelines/menus) and [Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos) support menu-bar command access and keyboard workflows.
- [Apple: Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection) describes native focused/unfocused selection and Full Keyboard Access.
- [Apple: VoiceOver](https://developer.apple.com/design/human-interface-guidelines/voiceover) recommends accessible labels and reporting visible changes.
- [Apple: announcementRequested](https://developer.apple.com/documentation/appkit/nsaccessibility-swift.struct/notification/announcementrequested) documents target, announcement text and priority; it has no effect when VoiceOver is disabled.
- [Apple: AccessibilityNotification.Announcement](https://developer.apple.com/documentation/accessibility/accessibilitynotification/announcement) describes announcement priorities and the interruption caused by high priority.

Sources consulted on 2026-10-04. Apple guidance informs the recommendations; the precise zoom menu, command grouping and announcement eligibility above are project proposals, not prescriptions quoted from Apple.

No new architecture ADR, schema migration, FFI regeneration or external dependency is proposed. The maintained Swift client is the selected scope; Electron remains a separate delivery specification. Requirements and final design approvals remain pending. No product code or acceptance result is created by this planning set.
