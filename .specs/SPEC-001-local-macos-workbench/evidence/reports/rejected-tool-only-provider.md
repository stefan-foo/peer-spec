# Mock Responses tool-inventory probe

Date: 2026-09-13

## Result

The app-owned typed-tool design is **technically stronger than the schema-only review indicated**, but it still does not yield a literal dynamic-tools-only request.

Against a fixture-only loopback Responses endpoint, with every relevant supported feature disabled, no environment, empty MCP/app/plugin inventories, and one declared dynamic tool, the stable `codex-cli 0.154.0` request exposed exactly:

- built-in `request_user_input` function;
- built-in `skills` namespace with `list(authority, cursor?)` and `read(package, resource?, cursor?)`;
- app-owned `peer_probe` function.

No shell, exec, apply-patch, filesystem, browser, computer, web-search, image, MCP, app, plugin, workspace-dependency, or subagent tool appeared. Synthetic undeclared function calls to `exec_command`, `apply_patch`, and `browser_open` were logged by `codex_core::tools::router` as `unsupported call`; neither sentinel file was created. The declared `peer_probe` call emitted one `item/tool/call` request to the host, its fixture result was accepted, and the turn completed.

This was a fake-provider protocol test. It proves tool construction and routing for this exact binary/configuration; it does not prove behavior of a real model service.

## Skill correction

An isolated App Server copies its bundled system skills beneath its effective `CODEX_HOME`. The earlier static overrides referred to the host paths and therefore did not select the copied runtime entries.

The working sequence is:

1. Call `skills/list(forceReload=true)` after initialization.
2. For every returned skill, call `skills/config/write` with the returned full `.../SKILL.md` path and `enabled=false`.
3. Call `skills/list(forceReload=true)` again and require every entry to report `enabled=false` before starting a turn.

All six bundled system skills returned `effectiveEnabled=false`, the second list reported them disabled, and no skill-name/catalog marker appeared in the outbound model request. The `skills.list/read` namespace itself remained model-visible despite `features.skill_search=false` and all entries being disabled. It accepts logical authority/package/resource selectors rather than an arbitrary filesystem path, but it is still a built-in skill-access surface and there is no App Server control that removed it in this test.

## Stable release check

The newest public `openai/codex` stable release on 2026-09-13 is `rust-v0.154.0`: https://github.com/openai/codex/releases/tag/rust-v0.154.0

- Official macOS arm64 archive: `codex-aarch64-apple-darwin.tar.gz`
- Downloaded archive SHA-256: `344310a0a591c1b192e04feff304321a69907c9498baaac331ca7e16ebcef9d7`
- Extracted binary: `/private/tmp/peer-spec-m0-provider/codex-0.154.0/codex-aarch64-apple-darwin`
- Extracted binary SHA-256: `4f85982624b3898c8991cb80c0981b2aa71070e3537046c9a95950318a95afcc`
- Runtime version: `codex-cli 0.154.0`

The stable binary produced the same residual tool inventory as the installed `0.154.0-alpha.6.2` build. It also reproduced the original permission failure: explicit named-profile denial still allowed both read and write under `/tmp`/`/private/tmp`; wrapping it in outer Seatbelt still made inner `sandbox-exec` fail with exit 71.

## Architecture conclusion

For the proposed app-owned capture/read/write/patch boundary, the observed request has no unsafe generic executor. `request_user_input` is a host-mediated question callback. The residual `skills.list/read` surface prevents the stronger statement that only app-supplied tools are exposed and conflicts with a strict requirement to disable every built-in skill executor.

If the design can explicitly permit these two pinned harmless built-ins after documenting and testing their bounds, the app-owned tool boundary is viable for further review. If the requirement remains dynamic-tools-only, the smallest blocker is a supported way to remove the `skills` namespace and `request_user_input`, or to set Responses `tool_choice.allowed_tools` to only the app-owned IDs. App Server exposes neither control in its current thread/turn schema.

## Evidence

- Reproducer: `/private/tmp/peer-spec-m0-provider/mock_tool_inventory_probe.py`
- Sanitized stable capture: `/private/tmp/peer-spec-m0-provider/mock-tool-inventory-0.154.0.json`
- Stable summary: `/private/tmp/peer-spec-m0-provider/stable-0.154.0-provider-output.txt`
