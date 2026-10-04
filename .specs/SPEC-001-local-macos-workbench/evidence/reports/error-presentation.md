# Error presentation — 2026-10-04

The user authorized consistent, restrained error feedback across the app, with no routine acknowledgement dialogs.

## Design basis

- [Apple: Writing](https://developer.apple.com/design/human-interface-guidelines/writing): place errors near their cause, use clear language and explain recovery.
- [Apple: Writing great alerts](https://developer.apple.com/videos/play/wwdc2017/813/): interruptions should merit immediate attention.
- [Nielsen Norman Group: Error-message guidelines](https://www.nngroup.com/articles/error-message-guidelines/): combine readable text with recognizable, accessible indicators; preserve input and distinguish severity.

The muted palette and subtle native border are this app's design choice. The message uses primary text color; the icon and border carry the accent. Color alone never identifies severity. Light/dark palettes and increased-contrast borders are supported.

## Implemented behavior

`InlineNotice` supplies wrapping, selectable native text and an accessible severity description. Agent, conversation, settings, project, Git and proposal feedback share it. Warning and informational diagnostics keep distinct severities. Existing recovery controls remain beside or below the message.

Application failures and external-opening failures use a dismissible, nonmodal banner. Long banner messages scroll within a bounded height. Opening/locating failures identify the attempted path. Core-originating failures use the existing typed diagnostic extractor rather than Swift's generic localized bridge message. Reader failures are presented explicitly even when the document inventory is empty.

Diagram failures use matching borders, primary text, an icon and a short heading. Exact source and the explicit repair action remain available. Native tree notices retain compact row sizing and full hover text.

Destructive confirmations, restart decisions and the existing unsaved-work quit decision remain in place. No dependencies, persisted formats, core error variants or provider contracts changed.

## Validation

- Complete offline Apple Silicon app build and ad-hoc signature verification passed.
- `scripts/test-native-reader.sh` passed, including exact diffs, renderer callbacks, selection/copy, appearance and refresh continuity. WebKit required execution outside the shell sandbox to reach macOS rendering services.
- The focused packaged-renderer `--diagram-repair-only` check passed.
- `scripts/test-native-proposals.sh --settings-feedback-only` passed, including failed settings writes, retry, draft isolation and restart failure handling.
- `scripts/test-native-errors.sh` passed: a real core failure stays nonmodal; dismissal preserves selection and input; the banner does not overlap the project header; a long error leaves the detached composer's submit control reachable.
- The rebuilt app was opened with a disposable data directory. Its actual Add Project sheet was exercised with a nonexistent folder and visually reviewed in light and dark appearances. Input and surrounding controls remained visible and usable.

The native regression driver mounts the production workbench and detached conversation views with production window configuration. The reviewed captures are retained as [workbench](../screenshots/error-presentation/workbench.png), [light/narrow](../screenshots/error-presentation/light-narrow.png), [dark/narrow](../screenshots/error-presentation/dark-narrow.png) and [detached conversation](../screenshots/error-presentation/conversation-editor.png). The regression caught an initial safe-area overlay on the native split view; the final banner occupies a separate layout row and exposes its dismissal as a native accessibility action.

This increment does not claim an exhaustive walkthrough of every provider failure or every form. VoiceOver interaction and the system's increased-contrast mode have not been manually exercised.
