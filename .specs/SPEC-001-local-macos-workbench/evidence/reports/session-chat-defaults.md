# Session chat choices and provider defaults — 2026-09-15

Mode now belongs to the shared native AgentSettings instance alongside model/reasoning, so moving between discussions retains all three choices. Model discovery preserves an existing session selection. Saved default model/reasoning lives separately in core-owned inline-chat-defaults.json; per-run configuration cannot overwrite it. The optional file preserves compatibility with existing configurations and does not change SQLite.

Provider Settings uses native left navigation for Inline Chat, Capabilities, Prompts and Diagnostics. Explicitly saving defaults applies them to the current session and subsequent app starts. Temporary mode/model selections are shared within the session; mode starts as Note after restart.

Core persistence tests passed (2 tests), including restart, appearance independence and rejected invalid data. Native conversation driver passed, including shared session mode/model/reasoning checks. An initial complete build passed; final build retry stopped at formatting checks in concurrently edited reader.rs and references.rs. Those unrelated edits were left untouched. No live provider turn or settings accessibility walkthrough is claimed for this increment. No dependencies were added and no push was made.
