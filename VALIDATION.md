# Implementation verification

V1 M0–M5 was authorized on 2026-09-12. The current implementation evidence and unresolved gates are recorded in [M0 preflight](.specs/SPEC-001-local-macos-workbench/evidence/m0-preflight.md). As of 2026-09-13, M0 has passed native CLI startup/packaging, contained renderer checks, exact-source/storage primitives, the Rust/UniFFI/Swift runtime bridge with current static SQLite, and both shell/Python confinement matrices. Final integration isolation and real Astra Ask/Iterate shell/Python execution passed on the matched bundled Codex/code-mode-host runtime. M0 is complete; M1 native GUI/core work is in progress. No M1–M5 application milestone is complete. The historical planning checks below do not prove implementation.

# Planning verification

Updated 2026-09-12. **Planning and project organization only.** The user confirmed native SwiftUI/AppKit, a local macOS first delivery, then macOS LAN collaboration, then Windows/offline collaboration. Automatic project discovery/search is part of v1.

## Scope and preservation

The former combined specification is replaced by exactly three specification directories. Original REQ-001–034 and SCN-001–101 remain mapped to their current owning delivery; REQ-035–038 add project discovery/filtering, engineering documentation/modularity and the explicit native macOS pilot. SCN-102–112 define discovery/filtering cases. Local-only variants replace peer wording where a behavior belongs to the initial local app, as recorded in TRACEABILITY.md.

The three behavior manifests retain all 41 previously selected scenarios and add five catalog cases. They are proposed structured behavior context, not executable tests or a human-approved coverage claim. No generated projection or native test reference was invented. The original monolithic milestone checklist is superseded by v1 M0–M5 and future v2/v3 roadmaps, not marked completed.

Before cleanup, created and hash-verified a recovery archive of the original README and combined specification: `/private/tmp/peer-spec-pre-split-20260912-230759/planning.tar.gz`, with a companion file inventory. The archive contains 54 files. It is outside the project; old plugin/framework evidence, obsolete mockups/generator and historical investigation logs are not active implementation instructions.

## Evidence and prerequisites

- Read the current project inventory, requirements/design/ADRs/tasks and installed skill/phase instructions. The shared SDD controller SKILL.md is still missing; directly authorized restructuring and available phase references were used without claiming that missing workflow's completion.
- Read primary Swift/Apple, Swift Markdown and GRDB references while selecting native ownership and contained rendering. These are library/design references, not tested integrations.
- Read-only host check: `xcode-select -p` returns `/Library/Developer/CommandLineTools`; Swift reports 6.0.3 on arm64; `/Applications/Xcode.app` is absent. No native application was built.
- Historical Codex 0.152.0 evidence lacks the required restricted-read policy. No compatible build or specification-only writer confinement was proved in this turn. M0 must pin and demonstrate both profiles before dependent agent implementation is considered complete.
- A read-only design review identified and corrected overlapping discovery roots, missing-parent creation recovery, durable iteration batch/restart boundaries and v2 ownership of network contracts. The runtime compatibility prerequisite remains explicit.

## Checks for this split

`openspec_gwt lint .specs/SPEC-*/gwt.yaml` passed with no issues. `openspec_gwt gaps .specs/SPEC-*/gwt.yaml` exited successfully and reported only the expected 46 missing native-test links, because there is no application implementation. The three manifests contain the 41 retained selected cases plus five project-tree cases.

`python3 -B /private/tmp/check-peer-spec-split.py <project-root>` passed: 18 files, exactly three specification directories, 185 local links, two fragments, 38 uniquely owned requirements, 112 uniquely owned scenarios, and 46 selected GWT cases with all prior selected IDs retained. Code fences, whitespace, references and traceability checks passed. Active planning shrank from about 2 MiB to about 220 KiB; removed mockups and historical framework instructions are not claimed migrated application code. No application source, dependency installation, model turn, LAN listener/scan, native benchmark, commit or push is part of this change. Requirements/design approval and authorization for the first implementation increment remain pending the user's review.
