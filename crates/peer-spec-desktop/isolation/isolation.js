"use strict";

// The Isolation hook (SPEC-008 D24). Tauri calls it with each IPC message of the main frame before encrypting
// it. It passes messages through unchanged: which commands a window may call is decided by the capabilities
// (capabilities/*.json), and the host validates every argument. The protection here is the encryption itself,
// which no other frame can produce because only this frame holds the launch key.
window.__TAURI_ISOLATION_HOOK__ = payload => payload;
