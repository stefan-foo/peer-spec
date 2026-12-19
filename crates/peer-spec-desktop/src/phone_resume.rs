//! A remembered network is observed while the owning desktop workbench is open, including time
//! offline. The observer owns no enrollment authority. Stop and quit join it before final shutdown.

use crate::phone_network;
use peer_spec_core::phone_access::{PhoneAccess, RememberedPhoneNetwork};
use peer_spec_core::{Workbench, WorkbenchError};
use std::net::Ipv4Addr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Sole network observer for one durable opt-in. The host serializes its replacement with Stop.
pub(crate) struct PhoneResume {
    cancelled: Arc<AtomicBool>,
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl PhoneResume {
    pub(crate) fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| !worker.is_finished())
    }

    pub(crate) fn start(
        access: Arc<PhoneAccess>,
        workbench: Arc<Workbench>,
        network: RememberedPhoneNetwork,
        selected: Option<Ipv4Addr>,
    ) -> Result<Self, WorkbenchError> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let fence = Arc::clone(&cancelled);
        let guard: Arc<dyn Fn(Ipv4Addr) -> bool + Send + Sync> = Arc::new(move |address| {
            !fence.load(Ordering::Acquire) && phone_network::network_at(address) == Some(network)
        });
        if let Some(address) = selected {
            access.start_on_trusted_network(Arc::clone(&workbench), address, Arc::clone(&guard))?;
        }
        let (stop, receiving) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("phone-private-network".into())
            .spawn(move || {
                let mut retry = Duration::from_secs(2);
                loop {
                    let observation = match RememberedPhoneNetwork::load(&workbench) {
                        Ok(Some(choice)) if choice == network => {
                            Observation::Network(phone_network::address_on(network))
                        }
                        Ok(_) => Observation::Disarmed,
                        Err(_) => Observation::ReadFailed,
                    };
                    let Some(delay) = observation.apply(
                        access.trusted_listener_address(),
                        &mut retry,
                        || {
                            let _ = access.stop();
                        },
                        |address| {
                            let _ = access.start_on_trusted_network(
                                Arc::clone(&workbench),
                                address,
                                Arc::clone(&guard),
                            );
                        },
                    ) else {
                        break;
                    };
                    if receiving.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            cancelled,
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for PhoneResume {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Losing the saved choice disarms the monitor. A read failure suspends listening while
/// allowing temporary storage failures to recover without restarting PeerSpec.
#[derive(Clone, Copy)]
enum Observation {
    Disarmed,
    ReadFailed,
    Network(Option<Ipv4Addr>),
}

impl Observation {
    fn apply(
        self,
        bound: Option<Ipv4Addr>,
        retry: &mut Duration,
        stop: impl FnOnce(),
        start: impl FnOnce(Ipv4Addr),
    ) -> Option<Duration> {
        let desired = match self {
            Self::Network(address) => address,
            _ => None,
        };
        if bound != desired {
            if bound.is_some() {
                stop();
            }
            if let Some(address) = desired {
                start(address);
            }
        }
        match self {
            Self::Disarmed => None,
            Self::ReadFailed => {
                *retry = (*retry * 2).min(Duration::from_secs(30));
                Some(*retry)
            }
            Self::Network(_) => {
                *retry = Duration::from_secs(2);
                Some(*retry)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn unreadable_consent_stops_then_resumes_only_after_success_and_explicit_off_disarms() {
        let address = Ipv4Addr::new(192, 168, 44, 5);
        let bound = Cell::new(Some(address));
        let mut retry = Duration::from_secs(2);
        let mut step = |state: Observation| {
            state.apply(
                bound.get(),
                &mut retry,
                || bound.set(None),
                |next| bound.set(Some(next)),
            )
        };
        assert_eq!(step(Observation::ReadFailed), Some(Duration::from_secs(4)));
        assert_eq!(bound.get(), None);
        for _ in 0..12 {
            step(Observation::ReadFailed);
        }
        assert_eq!(step(Observation::ReadFailed), Some(Duration::from_secs(30)));
        assert_eq!(
            step(Observation::Network(None)),
            Some(Duration::from_secs(2))
        );
        assert_eq!(bound.get(), None);
        assert_eq!(
            step(Observation::Network(Some(address))),
            Some(Duration::from_secs(2))
        );
        assert_eq!(bound.get(), Some(address));
        assert_eq!(step(Observation::Disarmed), None);
        assert_eq!(bound.get(), None);
    }
}
