//! LAN collaboration (SPEC-009): sessions shared between Peer Spec installations on one network.
//!
//! Only the dependency-free start of P0 exists (SPEC-009 D5): the version-1 control-protocol codec
//! in [`protocol`]. There is no transport, listener, discovery, identity, storage or session
//! runtime yet, and nothing in the crate calls this module.
//!
//! Dependency direction: depends on the crate's `digest-v2` encoder only; the future session
//! runtime, storage and interface bindings will depend on it, never the reverse.
pub mod protocol;
