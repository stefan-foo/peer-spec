//! LAN collaboration (SPEC-009): sessions shared between PeerSpec installations on one network.
//!
//! The P0 protocol foundation and P1 optional-capability lifecycle. Session/discovery entry
//! points require an enabled Workbench and register ownership before startup; the Tauri
//! Settings commands persist only the capability choice, never start a content runtime:
//! - [`protocol`]: the version-1 control-protocol codec (SPEC-009 D5);
//! - [`discovery`]: DNS-SD advertisement and browsing of `_peerspec._tcp` (protocol §2.3, D7);
//! - [`identity`]: the user key, self-signed certificate and key pins, kept as an owner-only file
//!   in the data directory (protocol §2.1);
//! - [`tls`]: TLS 1.3 configurations whose verifiers pin device keys (protocol §2.2);
//! - [`transport`]: blocking connections with a whole-operation deadline and the `PSP1` Hello
//!   exchange over TLS (protocol §3);
//! - [`pairing`]: the Secured comparison code with its nonce commitment (protocol §2.5);
//! - [`invitation`]: invitation links and the host's single-use secrets (protocol §2.6);
//! - [`trust`]: known people, known hosts and the admission route (protocol §2.7, D9);
//! - [`enrollment`]: the pairing messages of the enrollment listener (protocol §2.4);
//! - [`group`]: connection-group attach messages and tokens (protocol §3);
//! - [`host`]: a hosted session's listeners, admission, groups, revocation and Stop sharing;
//! - [`guest`]: joining a session by invitation or discovery up to an open connection group.
//! - [`lifecycle`]: installation-local capability, ownership, generation fences and teardown;
//! - [`persistence`]: schema 17 and transaction-scoped trust adapters; schema 19 roles.
//! - [`attachment_notes`]: the attachments of shared messages on the wire (`attachments`).
//! - [`design_notes`]: the design requests of shared messages on the wire (`design`).
//! - [`share`]: the contracts between transport, the host share domain and the guest replica.
//! - [`hosting`]: the host share domain: Share, access, the event log, commands and schema 21.
//! - [`replica`]: the guest replica (join, record application, folder, outbox; schema 22;
//!   the linked checkout, schema 24).
//! - [`code_context`]: everyone's code context and the divergence rule (D16).
//! - [`local_code`]: this device's checkouts of a shared specification's repository, read by
//!   the code watches, from which another person's version is matched.
//! - [`presence`]: the in-memory presence interfaces read (SPEC-018 ADR-001) and the device's
//!   own key pin.
//!
//! Dependency direction: `protocol` depends on the crate's `digest-v2` encoder only; `discovery`
//! on `mdns-sd`; the other modules on `protocol`, `storage` (the user key file), `rustls`, `ring`
//! and `rcgen`; `host` and `guest` on the modules above except `discovery`. The future session
//! runtime, storage and interface bindings will depend on this module, never the reverse.
pub(crate) mod activity;
pub mod attachment_notes;
pub mod code_context;
pub mod design_notes;
pub mod discovery;
pub mod enrollment;
pub mod group;
pub mod guest;
pub mod host;
pub mod hosting;
pub mod identity;
pub mod invitation;
pub mod lifecycle;
pub mod local_code;
pub mod pairing;
pub mod persistence;
pub mod presence;
pub mod protocol;
pub mod replica;
pub mod share;
pub mod tls;
pub mod transport;
pub mod trust;

#[cfg(test)]
mod test_fixture;

impl crate::Workbench {
    /// Whether people besides this device's take part in `specification_id` now: this device
    /// shares it now, or it is a joined specification. Decides how a new message starts
    /// (SPEC-018 REQ-114.4). A paused or ended share is not collaborating.
    pub(crate) fn is_collaborating(
        &self,
        connection: &rusqlite::Connection,
        specification_id: &str,
    ) -> Result<bool, crate::WorkbenchError> {
        Ok(self.core.shares.hosts_now(specification_id)
            || matches!(
                replica::authority(connection, specification_id)?,
                replica::Authority::Replica { .. }
            ))
    }

    /// A reviewed group draft needs permission to post when it opens, even if the preview
    /// was prepared while this person still had a different role.
    pub(crate) fn can_start_group_draft(
        &self,
        connection: &rusqlite::Connection,
        specification_id: &str,
    ) -> Result<bool, crate::WorkbenchError> {
        Ok(self.core.shares.hosts_now(specification_id)
            || replica::can_post_to_group(connection, specification_id)?)
    }

    /// Sends this device's newly recorded outcome of `message_id` to the members of the shares it
    /// hosts now (`agent-requests`). In a replica the outbox follower reports it to the host
    /// instead, after the change notice.
    pub(crate) fn relay_agent_outcome(&self, message_id: &str) {
        self.core
            .shares
            .agent_outcome_recorded(&self.core, message_id);
    }
}
