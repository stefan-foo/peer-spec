//! LAN collaboration (SPEC-009): sessions shared between Peer Spec installations on one network.
//!
//! What exists is the P0 foundation, with nothing in the crate calling it yet and no listener,
//! storage or session runtime:
//! - [`protocol`]: the version-1 control-protocol codec (SPEC-009 D5);
//! - [`discovery`]: DNS-SD advertisement and browsing of `_peerspec._tcp` (protocol §2.3, D7);
//! - [`identity`]: the installation's device key, self-signed certificate and key pins, kept in
//!   the OS credential store (D6, protocol §2.1);
//! - [`tls`]: TLS 1.3 configurations whose verifiers pin device keys (protocol §2.2);
//! - [`transport`]: blocking connections with a whole-operation deadline and the `PSP1` Hello
//!   exchange over TLS (protocol §3);
//! - [`pairing`]: the Secured comparison code with its nonce commitment (protocol §2.5);
//! - [`invitation`]: invitation links and the host's single-use secrets (protocol §2.6);
//! - [`trust`]: known people, known hosts and the admission route (protocol §2.7, D9).
//!
//! Dependency direction: `protocol` depends on the crate's `digest-v2` encoder only; `discovery`
//! on `mdns-sd`; the other modules on `protocol`, `platform` (credential store), `rustls`, `ring`
//! and `rcgen`. The future session runtime, storage and interface bindings will depend on this
//! module, never the reverse.
pub mod discovery;
pub mod identity;
pub mod invitation;
pub mod lifecycle;
pub mod persistence;
pub mod pairing;
pub mod protocol;
pub mod tls;
pub mod transport;
pub mod trust;
