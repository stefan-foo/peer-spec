//! The host's warnings and errors, routed to the core's application log (SPEC-008 T5.6, DR-35).
//!
//! The host keeps no log file of its own: the core owns the one persistent, redacted, size-bounded
//! application log that diagnostics export bundles, and also echoes each entry to standard error.
//! Messages carry what failed and the OS or framework error, never document or discussion text.

use std::fmt::Display;

use peer_spec_core::{LogLevel, record_application_event};

/// Records a warning of the host's `component` (`desktop.window`, `desktop.menu`, ...).
pub(crate) fn warning(component: &str, message: impl Display) {
    record_application_event(LogLevel::Warning, component, &message.to_string());
}
