//! DNS-SD advertisement for the owner-controlled phone listener.
//!
//! The instance name identifies the computer to nearby phones. The TXT record carries the protocol
//! version and public key pin. Advertising is restricted to the selected private IPv4 interface.

use crate::collaboration::identity::KeyPin;
use mdns_sd::{DaemonEvent, IfKind, MDNS_PORT, ServiceDaemon, ServiceInfo};
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

const SERVICE_TYPE: &str = "_peerspec-pc._tcp.local.";
const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(3);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);

/// An owner-approved phone-access advertisement.
pub(crate) struct PhoneAdvertiser {
    daemon: ServiceDaemon,
    fullname: Option<String>,
}

impl PhoneAdvertiser {
    /// Advertises the host pin and phone endpoint on exactly `bind_address`.
    pub(crate) fn start(
        bind_address: Ipv4Addr,
        host_pin: KeyPin,
        port: u16,
    ) -> Result<Self, String> {
        Self::start_on_mdns_port(bind_address, host_pin, port, MDNS_PORT)
    }

    fn start_on_mdns_port(
        bind_address: Ipv4Addr,
        host_pin: KeyPin,
        port: u16,
        mdns_port: u16,
    ) -> Result<Self, String> {
        let mut advertiser = Self {
            daemon: ServiceDaemon::new_with_port(mdns_port).map_err(|error| error.to_string())?,
            fullname: None,
        };
        let daemon = &advertiser.daemon;
        let interface = IfKind::Addr(IpAddr::V4(bind_address));
        daemon
            .disable_interface(IfKind::All)
            .map_err(|error| error.to_string())?;
        wait_for_command(daemon)?;
        daemon
            .enable_interface(interface.clone())
            .map_err(|error| error.to_string())?;
        wait_for_command(daemon)?;

        let host = format!("peerspec-{}.local.", uuid::Uuid::new_v4().simple());
        let pin = host_pin.to_string();
        let properties = [("v", "1"), ("pin", pin.as_str())];
        let computer = super::computer_name();
        let mut service = ServiceInfo::new(
            SERVICE_TYPE,
            &instance_name(computer.as_deref(), host_pin),
            &host,
            IpAddr::V4(bind_address),
            port,
            &properties[..],
        )
        .map_err(|error| error.to_string())?;
        service.set_interfaces(vec![interface]);
        let fullname = service.get_fullname().to_owned();
        let events = daemon.monitor().map_err(|error| error.to_string())?;
        daemon
            .register(service)
            .map_err(|error| error.to_string())?;
        advertiser.fullname = Some(fullname);
        // Registration only queues work. This daemon owns one service on one interface, so its
        // first announcement also covers the instance renaming DNS-SD performs on a collision.
        let deadline = Instant::now() + ANNOUNCE_TIMEOUT;
        while let Ok(event) = events.recv_deadline(deadline) {
            match event {
                DaemonEvent::Announce(..) => return Ok(advertiser),
                DaemonEvent::Error(error) => return Err(error.to_string()),
                _ => {}
            }
        }
        Err("The selected interface did not announce the phone service.".into())
    }
}

impl Drop for PhoneAdvertiser {
    fn drop(&mut self) {
        if let Some(name) = &self.fullname
            && let Ok(reply) = self.daemon.unregister(name)
        {
            let _ = reply.recv_timeout(STOP_TIMEOUT);
        }
        if let Ok(reply) = self.daemon.shutdown() {
            let _ = reply.recv_timeout(STOP_TIMEOUT);
        }
    }
}

fn wait_for_command(daemon: &ServiceDaemon) -> Result<(), String> {
    daemon
        .status()
        .map_err(|error| error.to_string())?
        .recv_timeout(STOP_TIMEOUT)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn instance_name(computer: Option<&str>, host_pin: KeyPin) -> String {
    computer.map(str::to_owned).unwrap_or_else(|| {
        let pin = host_pin.to_string();
        format!("PeerSpec {}", &pin[..6])
    })
}

#[cfg(test)]
mod tests {
    use super::{PhoneAdvertiser, instance_name};
    use crate::collaboration::identity::KeyPin;

    #[test]
    fn advertisement_instance_has_a_bounded_safe_fallback() {
        let pin = KeyPin::from([0xab; 32]);
        assert_eq!(instance_name(None, pin), "PeerSpec ababab");
        assert_eq!(instance_name(Some("Studio-PC"), pin), "Studio-PC");
    }

    #[test]
    fn advertiser_starts_and_stops_on_loopback() {
        let advertiser = PhoneAdvertiser::start_on_mdns_port(
            std::net::Ipv4Addr::LOCALHOST,
            KeyPin::from([0x11; 32]),
            37_841,
            5_454,
        )
        .expect("loopback mDNS advertisement should start");
        drop(advertiser);
    }

    #[test]
    fn absent_interface_cannot_report_an_active_advertisement() {
        let advertiser = PhoneAdvertiser::start_on_mdns_port(
            std::net::Ipv4Addr::new(192, 0, 2, 1),
            KeyPin::from([0x22; 32]),
            37_841,
            5_455,
        );
        assert!(advertiser.is_err());
    }
}
