//! Model observations shared by the Settings catalog and the caches used by composers and turns.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};

/// Reserves an order before a provider read starts. Reads from different workbenches never mix,
/// but using the same sequence lets a scheduled catalog and a turn compare their observations.
pub(in crate::agent) fn next_read() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The latest completed observation for one program, configuration and (for Codex) directory.
pub(in crate::agent) struct ModelObservation<M> {
    pub read: u64,
    pub models: M,
}

/// Keeps the newest completed read for this key; even replacing an entry at capacity must
/// leave the other keys intact. A caller whose read was superseded receives the retained models.
pub(in crate::agent) fn record<K: Eq + Hash, M: Clone>(
    entries: &mut HashMap<K, ModelObservation<M>>,
    limit: usize,
    key: K,
    read: u64,
    models: M,
) -> M {
    if let Some(previous) = entries.get(&key) {
        if previous.read >= read {
            return previous.models.clone();
        }
    } else if entries.len() >= limit {
        entries.clear();
    }
    entries.insert(
        key,
        ModelObservation {
            read,
            models: models.clone(),
        },
    );
    models
}
