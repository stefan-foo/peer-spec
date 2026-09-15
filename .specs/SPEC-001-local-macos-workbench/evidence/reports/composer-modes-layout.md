# Compact discussion modes and layout — 2026-09-15

## Changes

- Restored sender icons, timestamps, subtle separators and compact rows. Rendered messages use a transparent WebKit canvas inside a rounded native surface, with font-relative padding included in measured height.
- Moved Note/Discuss/Propose changes dropdown immediately beside Send. Note saves only; idle Discuss asks for an answer; idle Propose changes requests a reviewed edit. Both agent modes steer a running turn. Steering keeps that turn's original answer/edit contract.
- Capture the mode and active run identity at Send. Receipt-based admission and steering preserve the posted message and prevent duplicate posting or starting a replacement run after completion. Existing question forms continue to own waiting-for-answer input.
- Added right-edge drag resizing, keyboard and accessibility adjustment. Preserve preferred width in the reader instance; clamp to available width while maintaining source anchoring and automatic height.

## Validation

- Complete Apple Silicon release app build, generated bindings and ad-hoc signature verification passed.
- Native conversation driver passed, including width adjustment/clamping/restoration and Note submission remaining save-only after changing the selected mode during submission.
- Real WebKit renderer driver passed, including typography at 13, 20 and 28 px, widths 360 and 720 px, font-relative padding, transparent canvas, wrapping and measured content containment. Rendering needed macOS services outside the default sandbox.
- Isolated native visual pilot confirmed rounded padded message surface, sender icon and mode picker next to Send. Accessibility width increments visibly widened the card. Pointer drag handler is implemented; automated pointer interaction was interrupted by application-state changes, so no completed pointer-drag pilot is claimed.
- git diff --check passed. No live model turn was run for the new composer path. Existing provider lifecycle tests and native state tests do not constitute live acceptance of a mode-triggered turn.

Width and composer mode persist within the native reader/session lifetime, not across app restarts. Existing working-tree edits were retained. No dependencies were added and nothing was pushed.
