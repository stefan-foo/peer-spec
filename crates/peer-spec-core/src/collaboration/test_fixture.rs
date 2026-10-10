use crate::Workbench;
use std::ops::Deref;
use std::path::PathBuf;

/// An enabled, provider-free installation kept alive for a real collaboration test.
pub(super) struct Installation {
    workbench: Workbench,
    path: PathBuf,
}

impl Installation {
    pub(super) fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("peer-lan-installation-{}", uuid::Uuid::new_v4()));
        let workbench = Workbench::open(Some(path.to_str().unwrap()), "LAN test").unwrap();
        workbench.set_collaboration_enabled(true).unwrap();
        Self { workbench, path }
    }
}

impl Deref for Installation {
    type Target = Workbench;
    fn deref(&self) -> &Workbench {
        &self.workbench
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        self.workbench.close().unwrap();
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
