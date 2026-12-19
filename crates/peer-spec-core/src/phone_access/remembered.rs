//! Explicit consent to restore a paired listener on one OS network and adapter.

use crate::{Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::{io::ErrorKind, path::Path};
use uuid::Uuid;

const FILE: &str = "phone-network.json";

/// Stable network and adapter identifiers supplied by the OS. Addresses and names do not identify trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RememberedPhoneNetwork {
    adapter: Uuid,
    network: Uuid,
}

impl RememberedPhoneNetwork {
    /// Reject absent identifiers even when the platform reports a nominally valid interface.
    pub fn new(adapter: u128, network: u128) -> Option<Self> {
        (adapter != 0 && network != 0).then(|| Self {
            adapter: Uuid::from_u128(adapter),
            network: Uuid::from_u128(network),
        })
    }

    /// A missing preference is the default after install or upgrade.
    pub fn load(workbench: &Workbench) -> Result<Option<Self>, WorkbenchError> {
        read(workbench.data_directory())
    }
}

fn read(directory: &Path) -> Result<Option<RememberedPhoneNetwork>, WorkbenchError> {
    let bytes = match std::fs::read(directory.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let choice: Option<RememberedPhoneNetwork> = serde_json::from_slice(&bytes).map_err(|_| {
        WorkbenchError::Storage("The saved Remote control network is unreadable.".into())
    })?;
    if choice.is_some_and(|value| value.adapter.is_nil() || value.network.is_nil()) {
        return Err(WorkbenchError::Storage(
            "The saved Remote control network is invalid.".into(),
        ));
    }
    Ok(choice)
}

pub(super) fn save(
    directory: &Path,
    choice: Option<RememberedPhoneNetwork>,
) -> Result<(), WorkbenchError> {
    if choice.is_none() && !directory.join(FILE).try_exists()? {
        return Ok(());
    }
    crate::storage::write_personal_settings(directory, FILE, &serde_json::to_vec(&choice)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_consent_is_explicit_durable_and_clearable() {
        let directory =
            std::env::temp_dir().join(format!("peerspec-remember-network-{}", Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        assert_eq!(read(&directory).unwrap(), None);
        let network = RememberedPhoneNetwork::new(1, 2).unwrap();
        save(&directory, Some(network)).unwrap();
        assert_eq!(read(&directory).unwrap(), Some(network));
        save(&directory, None).unwrap();
        assert_eq!(read(&directory).unwrap(), None);
        std::fs::write(directory.join(FILE), b"invalid").unwrap();
        assert!(read(&directory).is_err());
        save(&directory, None).unwrap();
        assert_eq!(read(&directory).unwrap(), None);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
