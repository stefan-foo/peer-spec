//! LAN collaboration (SPEC-009): sessions shared between Peer Spec installations on one network.
//!
//! Only the start of P0 exists (SPEC-009 D5, D7): the version-1 control-protocol codec in
//! [`protocol`] and local-network discovery in [`discovery`]. There is no transport, listener,
//! identity, storage or session runtime yet, and nothing in the crate calls this module.
//!
//! Dependency direction: depends on the crate's `digest-v2` encoder and, for discovery, `mdns-sd`;
//! the future session runtime, storage and interface bindings will depend on it, never the
//! reverse.
pub mod discovery;
pub mod protocol;
