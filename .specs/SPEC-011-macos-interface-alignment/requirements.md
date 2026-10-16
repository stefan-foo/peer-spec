# Requirements Document: macOS interface alignment

Status: **Proposed, not authorized, not started (2026-10-16).** Scope was confirmed on 2026-10-04; acceptance criteria were never approved and nothing is implemented. The scope below names the maintained Swift macOS app, which is no longer the delivery focus; re-scope for the Tauri desktop app (SPEC-008) before any work. See [README](README.md).

## Introduction

Peer Spec already uses SwiftUI/AppKit controls and nonmodal error notices. Its toolbar contains several competing controls, Settings navigation uses custom button selection, and newly appearing errors have labels but no explicit assistive announcements. This change makes these four native interactions consistent with macOS conventions while preserving the current authoring workflow.

Scope covers the maintained Swift macOS app: toolbar organization, equivalent menu-bar commands, native Settings navigation and announcements for newly occurring errors. It extends [SPEC-001](../SPEC-001-local-macos-workbench/requirements.md), especially REQ-016, REQ-017, REQ-032 and REQ-038. Electron UI changes, toolbar customization, general typography redesign, error restyling, additional notifications and destructive-action policy changes are outside this increment.

## Glossary

- **Announcement**: Feedback delivered by macOS to assistive technology, such as VoiceOver speech or braille; it creates no application dialog, notification or sound effect.
- **Failure occurrence**: One newly reported failed operation. Re-rendering, navigating back to retained diagnostics or restoring state does not create another occurrence; an explicitly retried operation can fail again with the same wording.
- **Owning presentation**: The window, sheet, popover or editor displaying the failed operation's feedback. Multiple views of the same occurrence share one announcement obligation.

## Requirements

### Requirement 1: Compact, adaptable toolbar

**User Story:** As an author, I want a clear toolbar at normal and narrow window sizes, so that navigation and reading actions remain easy to find.

#### Acceptance Criteria

1. WHEN a document is open at the supported minimum 900-point window width or default 1280-point width, THE toolbar SHALL keep discussion access and Read/Source selection directly accessible, preserve an identifiable current document title, and prevent overlapping or clipped controls.
2. WHEN available toolbar space decreases, THE app SHALL keep all existing toolbar actions reachable through native controls, system overflow or equivalent menu-bar commands without shrinking the reader, outline or composer below their existing supported layout constraints.
3. WHEN the user uses zoom controls, THE app SHALL retain Zoom in, Zoom out, Actual size and the visible current zoom value, with the existing Command-Plus, Command-Minus and Command-0 shortcuts and zoom bounds.
4. WHEN selections or document capabilities change, THE toolbar SHALL retain the corresponding existing enablement rules, selected-state feedback, accessible names and help; compacting the layout SHALL NOT activate an action.

### Requirement 2: Discoverable menu-bar commands

**User Story:** As a keyboard user, I want menu-bar equivalents for workbench controls, so that commands remain discoverable when a toolbar item is unavailable or overflows.

#### Acceptance Criteria

1. WHEN the workbench is available, THE menu bar SHALL expose discussion visibility, notifications, editing activity, external file opening, specification archive, Read/Source selection, zoom and outline visibility alongside existing project/specification commands.
2. WHEN a command appears in both a menu and an on-screen control, THE app SHALL execute the same operation with the same selection, availability, destination and authorization checks; opening notifications or activity SHALL NOT submit work or accept source changes.
3. WHEN the menu bar is opened, THE app SHALL group file/project operations, Find operations and view/presentation operations by responsibility; labels SHALL follow the repository's sentence-case convention and visibility commands SHALL describe the next action.
4. WHEN menu commands are invoked, THE app SHALL preserve established keyboard shortcuts and focus-sensitive Find behavior; a new shortcut SHALL NOT conflict with existing commands or text editing.

### Requirement 3: Native Settings navigation

**User Story:** As a user, I want Settings to navigate like a native macOS sidebar, so that pointer, keyboard and assistive access behave consistently.

#### Acceptance Criteria

1. WHEN Settings opens, THE app SHALL retain the current section names, order and initial Appearance section while exposing navigation as a native single-selection list with a recognizable selected row.
2. WHEN the navigation list has keyboard focus, THE user SHALL be able to move selection with the arrow keys; Tab and Shift-Tab SHALL move between navigation and controls according to macOS keyboard-access settings without overriding editing inside fields.
3. WHEN a Settings window becomes inactive or its appearance/contrast changes, THE navigation SHALL use native focus and selection treatment with readable labels and accessible selected-state information.
4. WHEN the selected section changes, THE app SHALL retain unsaved drafts, validation feedback, model choices and existing immediate-save versus explicit-Save behavior without submitting an agent request or changing the effective editing mode.

### Requirement 4: Noninterrupting error announcements

**User Story:** As a VoiceOver user, I want to learn that an operation failed without searching the screen, so that I can recover while retaining my input and focus.

#### Acceptance Criteria

1. WHEN a new operation failure becomes visible in the active owning presentation, THE app SHALL post one assistive announcement identifying the failed action and a concise reason, while retaining the full selectable visual diagnostic and existing recovery controls.
2. WHEN the same occurrence is rendered again, shown in another view, restored at launch or revisited through history, THE app SHALL NOT announce it again; WHEN an explicit retry fails again, THE app SHALL permit one new announcement even if its message is identical.
3. WHEN an announcement is posted, THE app SHALL preserve keyboard focus, text selection, drafts and reader position and SHALL use a priority that permits existing speech to finish; it SHALL NOT create a dialog, system notification or application sound.
4. WHILE the owning presentation is hidden or the app is inactive, THE app SHALL retain the visual failure without posting or accumulating announcements for later replay. Retained warnings, informational diagnostics, per-keystroke validation and ordinary progress updates SHALL NOT produce error announcements.
5. WHEN assistive announcements are unsupported or VoiceOver is disabled, THE operation's outcome, error visibility and recovery SHALL remain unchanged; announcement content SHALL NOT be written to new logs or persistent records.

### Requirement 5: Workflow continuity and native acceptance

**User Story:** As an author, I want native polish without losing working behavior, so that my documents, drafts and source decisions remain intact.

#### Acceptance Criteria

1. WHEN any changed control or menu action is used, THE app SHALL preserve source identities, persistence, provider permissions, review authorization, drafts and reading position except for the action's existing intended effect.
2. WHEN implementation is accepted, THE rebuilt app SHALL demonstrate the complete affected windows at 900 × 600 and 1280 × 820 points, including long titles, empty/unavailable selections, open outline/discussions, light/dark appearance, Increased Contrast and active/inactive Settings selection.
3. WHEN keyboard and announcement behavior is accepted, THE actual app SHALL demonstrate Full Keyboard Access, focus-sensitive Find, keyboard Settings navigation and VoiceOver failure/retry/revisit behavior; unit checks or drawings SHALL NOT be reported as proof of spoken output.
4. WHEN the change is delivered, THE evidence SHALL distinguish automated checks, actual native visual/accessibility checks and any unverified states; no new dependency, persistent schema or public Rust/FFI contract change SHALL be required.
