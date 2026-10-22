//! Attachment objects of a replica: fetched from the host the first time something needs them.
//!
//! A message's attachment metadata arrives with the host's notes
//! ([`crate::collaboration::attachment_notes`]); its bytes stay on the host until
//! [`crate::Workbench::attachment_object`] asks for them. The caller registers a request in the
//! link's [`AttachmentWants`] and wakes the link; the link lists the request among the sink's
//! missing objects, fetches it through the object path, and the sink installs the bytes only after
//! checking their digest against the digest and size of a replica message's attachment
//! ([`store`]). The caller waits for the object file, the host's refusal, or its deadline; every
//! waiter of the same digest shares the request and is woken by the link when it settles.
//!
//! Dependency direction: uses `runtime` (the live status), `sink` and the object store.
use super::sink::{Sink, failure};
use crate::collaboration::protocol::scalar::{Sha256Digest, WireUuid};
use crate::collaboration::share::ReplicaFailure;
use crate::execution::recover_lock;
use crate::{CoreState, WorkbenchError, files};
use rusqlite::OptionalExtension;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// The longest [`fetch_attachment`] waits for the host to send an object: generous for a 20 MB
/// file on a LAN, short enough for an interface route to answer.
pub const ATTACHMENT_FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// How far a request for one attachment object got, other than its arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    /// Asked for; the link fetches it.
    Requested,
    /// The host answered that it does not serve this object, or the bytes were refused.
    Refused,
}

/// The attachment objects callers wait for, by digest (lowercase hex). In memory only: a request
/// is lost with its link, and the caller's wait ends with it. Callers asking for the same digest
/// share one request; whatever settles it ([`Self::done`], [`Self::refuse`]) wakes them all.
#[derive(Default)]
pub(super) struct AttachmentWants {
    wanted: Mutex<HashMap<String, Want>>,
    settled: Condvar,
}

impl AttachmentWants {
    /// Asks for `digest` and waits until `object` is a file, the host refuses the object, or
    /// `timeout` has passed. `wake` tells the link there is something to fetch.
    fn wait(
        &self,
        digest: &str,
        object: &Path,
        timeout: Duration,
        wake: impl Fn(),
    ) -> Result<(), WorkbenchError> {
        let deadline = Instant::now() + timeout;
        // A refusal another waiter has not seen yet stands; it is forgotten by whoever sees it.
        recover_lock(&self.wanted)
            .entry(digest.to_owned())
            .or_insert(Want::Requested);
        // Outside the lock: the link takes it to list what to fetch.
        wake();
        let mut wanted = recover_lock(&self.wanted);
        loop {
            if object.is_file() {
                wanted.remove(digest);
                return Ok(());
            }
            if wanted.get(digest) == Some(&Want::Refused) {
                wanted.remove(digest);
                return Err(WorkbenchError::NotFound(
                    "The host no longer has this attachment.".into(),
                ));
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                // The request stays: a transfer in progress finishes, and asking again finds it.
                return Err(WorkbenchError::Unavailable(
                    "The host did not send this attachment in time. Try again.".into(),
                ));
            };
            wanted = self
                .settled
                .wait_timeout(wanted, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }

    fn requested(&self) -> Vec<String> {
        recover_lock(&self.wanted)
            .iter()
            .filter(|(_, want)| **want == Want::Requested)
            .map(|(digest, _)| digest.clone())
            .collect()
    }

    /// The host will not send `digest` (no effect on an object nobody asked for).
    pub(super) fn refuse(&self, digest: &str) {
        if let Some(want) = recover_lock(&self.wanted).get_mut(digest) {
            *want = Want::Refused;
            self.settled.notify_all();
        }
    }

    /// The object is stored, or nobody needs it: forgets the request and wakes its waiters.
    fn done(&self, digest: &str) {
        recover_lock(&self.wanted).remove(digest);
        self.settled.notify_all();
    }
}

/// The requested attachment objects the object store does not hold yet.
pub(super) fn missing(sink: &Sink) -> Vec<Sha256Digest> {
    let mut missing = Vec::new();
    for digest in sink.status.attachments.requested() {
        let stored = crate::storage::object_path(sink.core.directory(), &digest)
            .is_ok_and(|path| path.is_file());
        match Sha256Digest::parse(&digest) {
            Ok(parsed) if !stored => missing.push(parsed),
            _ => sink.status.attachments.done(&digest),
        }
    }
    missing
}

/// Installs a fetched attachment object after checking that its digest is the bytes' own and
/// that a replica message lists an attachment with this digest and size.
pub(super) fn store(
    sink: &Sink,
    digest: &Sha256Digest,
    bytes: &[u8],
) -> Result<(), ReplicaFailure> {
    let digest = digest.to_string();
    if files::digest(bytes) != digest {
        return Err(ReplicaFailure::Invalid);
    }
    let size: Option<i64> = sink
        .core
        .reads()
        .map_err(failure)?
        .query_row(
            "SELECT a.bytes FROM attachments a
             JOIN message_attachments l ON l.attachment_id=a.id WHERE a.digest=?1 LIMIT 1",
            [&digest],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| failure(error.into()))?;
    if size != i64::try_from(bytes.len()).ok() {
        return Err(ReplicaFailure::Invalid);
    }
    sink.core
        .objects()
        .install(&digest, bytes)
        .map_err(|_| ReplicaFailure::Storage)?;
    sink.status.attachments.done(&digest);
    Ok(())
}

/// Makes the object of attachment `digest` present in the object store by fetching it from the
/// host of the replica message that lists it, waiting at most [`ATTACHMENT_FETCH_TIMEOUT`].
///
/// Errors: `NotFound` when no replica message lists the digest or the host does not serve it
/// (the interface answers 404); `Unavailable` when the replica's link is not running or the host
/// did not send the object in time (503; asking again retries).
pub(crate) fn fetch_attachment(core: &CoreState, digest: &str) -> Result<(), WorkbenchError> {
    let session: Option<String> = core
        .reads()?
        .query_row(
            "SELECT b.session FROM attachments a
             JOIN message_attachments l ON l.attachment_id=a.id
             JOIN messages m ON m.id=l.message_id
             JOIN conversations c ON c.id=m.conversation_id
             JOIN replica_bindings b
               ON b.specification_id=c.specification_id OR b.project_id=c.project_id
             WHERE a.digest=?1 LIMIT 1",
            [digest],
            |row| row.get(0),
        )
        .optional()?;
    let session = session
        .and_then(|session| WireUuid::parse(&session).ok())
        .ok_or_else(|| WorkbenchError::NotFound("The attachment's file is missing.".into()))?;
    let replicas = core.replicas();
    let status = replicas
        .status(session)
        .filter(|_| replicas.is_running(session))
        .ok_or_else(|| {
            WorkbenchError::Unavailable(
                "The host is not connected, so this attachment can't be loaded now.".into(),
            )
        })?;
    wait_for_object(
        &status.attachments,
        core.directory(),
        digest,
        ATTACHMENT_FETCH_TIMEOUT,
        || replicas.wake(session),
    )
}

/// Requests `digest` in `wants`, calls `wake` so the link fetches it, and waits for the object
/// file until `timeout`.
pub(super) fn wait_for_object(
    wants: &AttachmentWants,
    directory: &Path,
    digest: &str,
    timeout: Duration,
    wake: impl Fn(),
) -> Result<(), WorkbenchError> {
    wants.wait(
        digest,
        &crate::storage::object_path(directory, digest)?,
        timeout,
        wake,
    )
}
