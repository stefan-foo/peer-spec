# Peer Spec project instructions

Peer Spec is a specification authoring and review application. This directory is its project root. Read `README.md` and the active specification's requirements/design before changing code. Product implementation is not approved by the existence of a task plan; implement only the increment the user authorizes.

## Build the native app

- Build the complete Apple Silicon macOS app with `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`. The required toolchain is Rust 1.98.1, Swift 6 and the macOS Command Line Tools; the build runs offline from the checked-in locks and vendored inputs.
- The script checks Rust formatting, regenerates UniFFI Swift bindings, performs the Swift release build, packages resources and applies/verifies local ad-hoc signing. Its output is `.build/Peer Spec.app`.
- The script replaces only its generated/build output under `.build` and the ignored generated FFI staging paths. Preserve unrelated tracked working-tree changes.

## Engineering

- Follow the selected language's idioms and standard tooling. V1 uses a reusable Rust core with a Swift 6/SwiftUI/AppKit macOS UI. Keep domain rules, source/history, persistence and agent orchestration in Rust; Swift owns native presentation/platform integration and the contained web renderer only presents document/message content.
- Prefer small, cohesive modules with explicit responsibilities and dependencies. Put file authority, persistence and provider process behavior in their owning modules, not views. Do not introduce a framework, generic service container, event bus, abstract repository hierarchy or platform abstraction for hypothetical future work.
- Use value types and enums for finite state. Rust owns asynchronous core state with explicit ownership, bounded work and cancellation; Swift observable UI state is `@MainActor`. Do not silence concurrency problems with detached tasks, unchecked sendability, unsafe Send/Sync or force-unwrapping. Limit unsafe code to documented FFI/platform operations with an explicit safety contract.
- Use clear domain names and typed errors. Preserve invalid/missing states explicitly. Avoid vague Manager/Helper/Util types, catch-and-ignore failures, duplicated validation, implicit defaults and unrelated refactors.
- Keep contracts explicit: source bytes/identities, database versions, provider messages and later peer protocol changes need corresponding validation and compatibility work. Never infer successful disk writes, provider completion or authorship from timing alone.

## Documentation

- Add concise Rust rustdoc and Swift DocC `///` documentation to production types: structs, enums, traits, classes, actors and protocols. Explain their role, state ownership, lifecycle and relevant invariants; mention isolation when callers need to know it.
- Document public or non-obvious method contracts, side effects, errors and cancellation. Document module purpose and dependency direction at the module boundary.
- Do not narrate self-explanatory implementation line by line, repeat property names in comments or add boilerplate to trivial accessors. Inline comments explain a non-obvious reason or constraint.
- Follow [Swift API Design Guidelines](https://www.swift.org/documentation/api-design-guidelines/) for naming and clarity. The user's focused type/contract documentation policy controls comment density.

## Native UI

- For every macOS GUI change, consider Apple's Human Interface Guidelines and established macOS conventions for layout, control placement and sizing, spacing, visual hierarchy, animations and native look and feel. Evaluate the change in the context of the user's workflow, prioritizing clarity, efficiency, accessibility and continuity. Use these principles to resolve unspecified design choices; explicit user requirements take precedence.
- Use sentence case for user-facing labels, menus, buttons, headings and messages: “Last update time”, “Sort projects”, “Manual order”...
- Use platform controls, semantic text/colors, menus, keyboard shortcuts, focus behavior, file panels and accessibility. SwiftUI is the default; bridge AppKit only for a concrete missing desktop behavior.
- Document and message rendering may use WKWebView. Application navigation, project tree, settings, composers and decision controls remain native. Do not recreate them as a web app or import the old Tauri/IntelliJ UI.
- Preserve drafts and reading positions through navigation. No agent, scan outside configured roots, networking listener or destructive action starts because a view rendered.

## Delivery and validation

- Work in reviewable vertical increments. Finish and demonstrate one authorized increment, report validation and remaining risks, then stop before the next unapproved scope.
- Write focused behavioral tests for source safety, persistence, provider lifecycle, discovery/filtering and important UI flows. Do not add a test for every accessor or mirror implementation details.
- Run narrow meaningful checks first. Never claim a native UI, security or recovery property from a mockup, schema field or document lint result.
- New external dependencies require user authorization. The design's proposed dependency list is a review input, not installation authority. Keep exact resolved versions and licenses when installation is authorized.
- Use `rg --files --hidden -g '!.git'` for discovery. Preserve others' work. Never push without an explicit request. Do not modify the parent workspace or sibling projects as part of this project.
