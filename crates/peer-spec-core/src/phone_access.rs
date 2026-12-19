//! Explicit, owner-approved phone access to a running workbench over a private LAN address.
//!
//! The desktop starts a session explicitly or restores the owner's saved network choice. The listener authenticates
//! every connection with the same installation device identity used by LAN collaboration, then
//! keeps pairing and admitted-device state separate from specification collaboration. Legacy link
//! enrollment is limited to the explicitly selected source; discovery enrollment requires the
//! owner's short-lived Pair window and remains inside the selected private subnet. Already paired
//! keys may reconnect anywhere on that subnet. The persisted file contains only admitted public
//! pins, display labels, and optional remembered phone source addresses. A listener stop fences
//! new commands, and revocation is checked before each dispatch. Discovery approval remains
//! provisional until the same authenticated phone finishes its attempt.

mod transport;
mod images;
mod remembered;
mod work;
pub use remembered::RememberedPhoneNetwork;

#[path = "phone_access/pairing.rs"]
mod pairing;

#[path = "phone_access/advertiser.rs"]
mod advertiser;

#[path = "phone_access/api.rs"]
mod api;

#[cfg(test)]
pub(crate) use api::dispatch as dispatch_for_test;

use crate::agent::submission::{SubmissionAdmission, SubmissionAdmissionGuard};
use crate::collaboration::identity::{DeviceIdentity, KeyPin};
use crate::collaboration::pairing::{JoinMode, Nonce, PairingTranscript};
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::tls;
use crate::{Cancellation, Workbench, WorkbenchError};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PHONE_PORT: u16 = 37_841;
const INVITE_LIFETIME: Duration = Duration::from_secs(10 * 60);
const DISCOVERY_PAIRING_LIFETIME: Duration = Duration::from_secs(10 * 60);
const MAX_CONNECTIONS: usize = 8;
const MAX_NAME_BYTES: usize = 128;
const INVITE_TOKEN_BYTES: usize = 32;
const INVITE_TOKEN_TEXT_BYTES: usize = INVITE_TOKEN_BYTES * 2;
const PHONE_IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const PERSISTED_VERSION: u8 = 1;
const PERSISTED_FILE: &str = "phone-access.json";
const DISCOVERY_PHONE_NAME: &str = "Android phone";
#[cfg(debug_assertions)]
const E2E_CDP_PORT_VARIABLE: &str = "PEER_SPEC_E2E_CDP_PORT";

#[cfg(debug_assertions)]
fn debug_phone_event(message: impl std::fmt::Display) {
    if std::env::var_os(E2E_CDP_PORT_VARIABLE).is_some() {
        crate::diagnostics_log::warning("phone-access.debug", message);
    }
}

#[cfg(not(debug_assertions))]
fn debug_phone_event(_message: impl std::fmt::Display) {}

/// The stable port used by the explicit home-network listener.
pub const LISTENER_PORT: u16 = PHONE_PORT;

/// Device label shared by DNS-SD and the admitted phone's catalog. It never identifies a peer for TLS.
fn computer_name() -> Option<String> {
    ["COMPUTERNAME", "HOSTNAME"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|name| valid_computer_name(name))
}

fn valid_computer_name(name: &str) -> bool {
    // DNS-SD instance labels have a 63-byte limit. Return only names we can show verbatim.
    !name.is_empty()
        && name.len() <= 63
        && name == name.trim()
        && name.chars().any(char::is_alphanumeric)
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.' | '(' | ')'))
        && !name
            .split(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .any(|part| part.trim_matches('.').parse::<Ipv4Addr>().is_ok())
}

/// Current state of the explicit phone-access capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PhoneAccessState {
    Stopped,
    Running,
}

/// A pending device waiting for the person to approve it on the computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingPhone {
    pub pin: String,
    pub name: String,
    pub comparison_code: Option<String>,
    pub attempt_id: Option<String>,
}

/// A device admitted to this installation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PairedPhone {
    pub pin: String,
    pub name: String,
    pub phone_address: Option<String>,
}

/// A snapshot suitable for the desktop settings page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PhoneAccessStatus {
    pub state: PhoneAccessState,
    #[serde(default)]
    pub remembered_network: bool,
    /// The discovery daemon announced the phone endpoint on the selected interface at startup.
    #[serde(default)]
    pub advertising: bool,
    pub address: Option<String>,
    pub phone_address: Option<String>,
    pub port: Option<u16>,
    pub host_pin: Option<String>,
    pub pairing_open: bool,
    pub pending: Vec<PendingPhone>,
    pub paired: Vec<PairedPhone>,
}

/// One-time invitation information shown as a QR code or copied URI by the desktop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PhoneInvite {
    pub uri: String,
    pub host: String,
    pub port: u16,
    pub host_pin: String,
    pub expires_at_unix_seconds: u64,
}

/// Runtime owner for the phone listener. Construction and reads never start a socket.
#[derive(Default)]
pub struct PhoneAccess {
    inner: Arc<Mutex<Inner>>,
    lifecycle: Mutex<()>,
}

struct Inner {
    state: PhoneAccessState,
    trusted_route: Option<Arc<dyn Fn(Ipv4Addr) -> bool + Send + Sync>>,
    generation: u64,
    address: Option<Ipv4Addr>,
    phone_address: Option<Ipv4Addr>,
    port: Option<u16>,
    identity: Option<Arc<DeviceIdentity>>,
    workbench: Option<Arc<Workbench>>,
    stop: Option<Arc<AtomicBool>>,
    listener: Option<JoinHandle<()>>,
    workers: Vec<JoinHandle<()>>,
    pending: HashMap<KeyPin, PendingEntry>,
    paired: HashMap<KeyPin, PairedEntry>,
    /// Keys whose removal could not be durably confirmed remain denied for this process.
    revocation_pending: HashMap<KeyPin, PairedEntry>,
    invite: Option<Invitation>,
    discovery: Option<DiscoveryWindow>,
    advertising: bool,
    active_connections: usize,
    /// Only one above-normal request may occupy a large buffer, including during dispatch.
    upload_in_progress: bool,
    last_authorized_activity: Option<Instant>,
    /// Serializes admitted phone operations without extending the state lock across workbench
    /// reads or agent preparation.
    dispatch_gate: Arc<Mutex<()>>,
    active_cancellation: Option<Cancellation>,
    active_peer: Option<KeyPin>,
    /// Runtime lease identifiers prevent a request admitted before revocation from applying after
    /// the same device key is paired again in the current listener generation.
    admission_leases: HashMap<KeyPin, u64>,
    next_admission_lease: u64,
}

struct PhoneAdmission {
    state: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    lease: u64,
}

struct PhoneAdmissionGuard<'a> {
    _inner: MutexGuard<'a, Inner>,
}

impl SubmissionAdmission for PhoneAdmission {
    fn acquire(&self) -> Result<Box<dyn SubmissionAdmissionGuard + '_>, WorkbenchError> {
        if !trusted_route_is_current(&self.state) {
            return Err(WorkbenchError::Unavailable("The saved private network changed.".into()));
        }
        let inner = self
            .state
            .lock()
            .expect("phone access state is not poisoned");
        if !is_admitted(&inner, &self.stop, self.generation, self.peer, self.lease) {
            return Err(WorkbenchError::Unavailable("phone is not admitted".into()));
        }
        Ok(Box::new(PhoneAdmissionGuard { _inner: inner }))
    }
}

impl SubmissionAdmissionGuard for PhoneAdmissionGuard<'_> {}

impl Default for Inner {
    fn default() -> Self {
        Self {
            state: PhoneAccessState::Stopped,
            trusted_route: None,
            generation: 0,
            address: None,
            phone_address: None,
            port: None,
            identity: None,
            workbench: None,
            stop: None,
            listener: None,
            workers: Vec::new(),
            pending: HashMap::new(),
            paired: HashMap::new(),
            revocation_pending: HashMap::new(),
            invite: None,
            discovery: None,
            advertising: false,
            active_connections: 0,
            upload_in_progress: false,
            last_authorized_activity: None,
            dispatch_gate: Arc::new(Mutex::new(())),
            active_cancellation: None,
            active_peer: None,
            admission_leases: HashMap::new(),
            next_admission_lease: 1,
        }
    }
}

impl Inner {
    fn finished_pairing(&self, peer: KeyPin, attempt: WireUuid) -> bool {
        self.paired
            .get(&peer)
            .and_then(|entry| entry.finished_attempt)
            == Some(attempt)
    }
}

#[derive(Clone)]
struct PendingEntry {
    name: String,
    expires_at: Instant,
    comparison_code: Option<String>,
    attempt_id: Option<WireUuid>,
    phone_address: Option<Ipv4Addr>,
    owner_approved: bool,
}

/// The one explicit discovery pairing window. A source key claims its single transcript only
/// after a strict `pair_begin_v2`, so malformed traffic does not consume the owner-visible attempt.
struct DiscoveryWindow {
    expires_at: Instant,
    bound_peer: Option<KeyPin>,
    attempt_id: Option<WireUuid>,
}

#[derive(Clone)]
struct PairedEntry {
    name: String,
    phone_address: Option<Ipv4Addr>,
    // Allows the same authenticated phone to recover a lost finish reply after a restart.
    finished_attempt: Option<WireUuid>,
}

struct Invitation {
    mac_key: [u8; INVITE_TOKEN_BYTES],
    secret_tag: [u8; INVITE_TOKEN_BYTES],
    expires_at: Instant,
    bound_peer: Option<KeyPin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairRequest {
    #[serde(rename = "op")]
    _op: PairOperation,
    token: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PairOperation {
    Pair,
}

#[derive(Serialize, Deserialize)]
struct PersistedState {
    version: u8,
    devices: Vec<PersistedDevice>,
}

#[derive(Serialize, Deserialize)]
struct PersistedDevice {
    pin: KeyPin,
    name: String,
    #[serde(default)]
    phone_address: Option<Ipv4Addr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finished_attempt: Option<WireUuid>,
}

/// The live set of keys allowed to complete a phone TLS handshake. A weak state reference avoids
/// retaining the listener after shutdown. The enrollment configuration additionally admits an
/// unpaired key only during an active, single-use invitation or the explicitly opened discovery
/// window; the paired-only configuration also admits a verified discovery-pending key so it can
/// poll `pair_status`, finish, or cancel that same attempt. Every JSON operation still has its own
/// admission and generation fence.
#[derive(Debug)]
struct LivePhoneKeys {
    state: Weak<Mutex<Inner>>,
    allow_enrollment: bool,
}

impl tls::AdmittedKeys for LivePhoneKeys {
    fn admits(&self, pin: &KeyPin) -> bool {
        let Some(state) = self.state.upgrade() else {
            return false;
        };
        let inner = state.lock().expect("phone access state is not poisoned");
        if inner.state != PhoneAccessState::Running {
            return false;
        }
        if inner.revocation_pending.contains_key(pin) {
            return false;
        }
        if inner.paired.contains_key(pin) {
            return true;
        }
        if inner.pending.get(pin).is_some_and(|entry| {
            entry.comparison_code.is_some() && entry.expires_at > Instant::now()
        }) {
            return true;
        }
        if !self.allow_enrollment {
            return false;
        }
        let now = Instant::now();
        if inner.invite.as_ref().is_some_and(|invite| {
            invite.expires_at > now
                && (invite.bound_peer.is_none() || invite.bound_peer == Some(*pin))
        }) {
            return true;
        }
        inner.discovery.as_ref().is_some_and(|window| {
            window.expires_at > now
                && (window.bound_peer.is_none() || window.bound_peer == Some(*pin))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ipv4Subnet {
    network: u32,
    mask: u32,
}

impl Ipv4Subnet {
    fn contains(self, address: Ipv4Addr) -> bool {
        u32::from(address) & self.mask == self.network
    }
}

/// Resolves the real subnet for the selected bind address from OS interface records. The input
/// tuple is the small helper contract used by tests and by the `if-addrs` adapter.
fn subnet_for_bind_interface(
    bind_address: Ipv4Addr,
    interfaces: impl IntoIterator<Item = (Ipv4Addr, Ipv4Addr)>,
) -> Option<Ipv4Subnet> {
    for (address, netmask) in interfaces {
        if address == bind_address {
            if let Some(subnet) = subnet_from_mask(address, netmask) {
                return Some(subnet);
            }
        }
    }
    None
}

fn subnet_from_mask(address: Ipv4Addr, netmask: Ipv4Addr) -> Option<Ipv4Subnet> {
    if !address.is_private() {
        return None;
    }
    let mask = u32::from(netmask);
    let prefix = mask.leading_ones();
    if prefix == 0 || mask != u32::MAX << (32 - prefix) {
        return None;
    }
    let network = u32::from(address) & mask;
    let broadcast = network | !mask;
    if !Ipv4Addr::from(network).is_private() || !Ipv4Addr::from(broadcast).is_private() {
        return None;
    }
    Some(Ipv4Subnet { network, mask })
}

fn resolve_bind_subnet(bind_address: Ipv4Addr) -> Result<Ipv4Subnet, WorkbenchError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|_| {
        WorkbenchError::Unavailable(
            "Phone access could not inspect the computer's Wi-Fi network mask.".into(),
        )
    })?;
    let candidates = interfaces
        .into_iter()
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(address) => Some((address.ip, address.netmask)),
            if_addrs::IfAddr::V6(_) => None,
        });
    subnet_for_bind_interface(bind_address, candidates).ok_or_else(|| {
        WorkbenchError::Unavailable(
            "Phone access could not find a valid private IPv4 subnet for the selected address."
                .into(),
        )
    })
}

/// A UDP connect selects a route and source address in the OS without sending a packet.
/// Unicast follows the default route instead of the interface chosen for mDNS multicast.
fn default_route_source() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(1, 1, 1, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

fn suggested_address_from_interfaces(
    phone_address: Option<Ipv4Addr>,
    route_source: Option<Ipv4Addr>,
    interfaces: impl IntoIterator<Item = (Ipv4Addr, Ipv4Addr)>,
) -> Option<Ipv4Addr> {
    let mut candidates = Vec::new();
    for (address, netmask) in interfaces {
        let Some(subnet) = subnet_from_mask(address, netmask) else {
            continue;
        };
        let host = u32::from(address);
        if host == subnet.network || host == (subnet.network | !subnet.mask) {
            continue;
        }
        if !candidates.contains(&(address, subnet)) {
            candidates.push((address, subnet));
        }
    }

    if let Some(phone_address) = phone_address {
        candidates.retain(|(address, subnet)| {
            let phone = u32::from(phone_address);
            *address != phone_address
                && subnet.contains(phone_address)
                && phone != subnet.network
                && phone != (subnet.network | !subnet.mask)
        });
    } else if let Some(source) = route_source {
        if candidates.iter().any(|(address, _)| *address == source) {
            return Some(source);
        }
    }

    (candidates.len() == 1).then(|| candidates[0].0)
}

impl PhoneAccess {
    /// The live listener restored under an OS network guard. It is independent of preference I/O.
    pub fn trusted_listener_address(&self) -> Option<Ipv4Addr> {
        let inner = self.inner.lock().expect("phone access state is not poisoned");
        (inner.state == PhoneAccessState::Running && inner.trusted_route.is_some())
            .then_some(inner.address).flatten()
    }

    /// Suggests a private local address on the phone's directly attached subnet when known;
    /// otherwise uses the OS unicast default route or a sole valid private interface.
    /// Ambiguous selections require an explicit address from the owner.
    pub fn suggested_address(phone_address: Option<Ipv4Addr>) -> Result<Ipv4Addr, WorkbenchError> {
        if phone_address.is_some_and(|address| !address.is_private()) {
            return Err(WorkbenchError::InvalidInput(
                "Phone access requires a private IPv4 phone address.".into(),
            ));
        }
        let interfaces = if_addrs::get_if_addrs().map_err(|_| {
            WorkbenchError::Unavailable(
                "Phone access could not inspect the computer's network addresses.".into(),
            )
        })?;
        let candidates = interfaces.into_iter().filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(address) => Some((address.ip, address.netmask)),
            if_addrs::IfAddr::V6(_) => None,
        });
        let route_source = if phone_address.is_none() {
            default_route_source()
        } else {
            None
        };
        suggested_address_from_interfaces(phone_address, route_source, candidates)
            .ok_or_else(|| {
                WorkbenchError::Unavailable(
                    "Phone access could not select one private IPv4 network address. Choose the computer's Wi-Fi address."
                        .into(),
                )
            })
    }

    /// Returns a read-only snapshot. When stopped, the persisted admission list is read through
    /// the supplied workbench so settings can show paired devices after a restart.
    pub fn status(&self, workbench: &Workbench) -> Result<PhoneAccessStatus, WorkbenchError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .expect("phone access lifecycle is not poisoned");
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        if inner.state == PhoneAccessState::Stopped {
            inner.paired = load_paired(workbench.data_directory())?;
        }
        expire_pending(&mut inner);
        let mut status = status_snapshot(&inner);
        status.remembered_network = RememberedPhoneNetwork::load(workbench)?.is_some();
        Ok(status)
    }

    /// Change the durable opt-in while serializing it with pairing and revocation. A stopped
    /// preference may always be cleared, including when this PC is away from the saved network.
    pub fn remember_network(&self, workbench: &Workbench, choice: Option<RememberedPhoneNetwork>) -> Result<(), WorkbenchError> {
        let _lifecycle = self.lifecycle.lock().expect("phone access lifecycle is not poisoned");
        let inner = self.inner.lock().expect("phone access state is not poisoned");
        if choice.is_some() && (load_paired(workbench.data_directory())?.is_empty() || !inner.revocation_pending.is_empty()) {
            return Err(WorkbenchError::Conflict("Pair a phone before keeping Remote control enabled.".into()));
        }
        remembered::save(workbench.data_directory(), choice)
    }

    /// Starts the owner-approved listener on the requested private IPv4 interface. `Some` keeps
    /// the legacy exact-source link mode; `None` starts paired-only discovery mode, where a
    /// desktop Pair command must explicitly open the ten-minute discovery window.
    pub fn start(
        &self,
        workbench: Arc<Workbench>,
        bind_address: Ipv4Addr,
        phone_address: Option<Ipv4Addr>,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        self.start_on_route(workbench, bind_address, phone_address, None)
    }

    /// A remembered listener requires a saved phone and a live check of the selected Private network.
    pub fn start_on_trusted_network(
        &self, workbench: Arc<Workbench>, address: Ipv4Addr,
        guard: Arc<dyn Fn(Ipv4Addr) -> bool + Send + Sync>,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        self.start_on_route(workbench, address, None, Some(guard))
    }

    fn start_on_route(
        &self, workbench: Arc<Workbench>, bind_address: Ipv4Addr, phone_address: Option<Ipv4Addr>,
        trusted_route: Option<Arc<dyn Fn(Ipv4Addr) -> bool + Send + Sync>>,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .expect("phone access lifecycle is not poisoned");
        if !bind_address.is_private() || phone_address.is_some_and(|address| !address.is_private())
        {
            return Err(WorkbenchError::InvalidInput(
                "Phone access requires private IPv4 LAN addresses.".into(),
            ));
        }
        let subnet = resolve_bind_subnet(bind_address)?;
        if phone_address.is_some_and(|address| !subnet.contains(address)) {
            return Err(WorkbenchError::InvalidInput(
                "The selected phone address is not on the computer's private IPv4 subnet.".into(),
            ));
        }
        let (previous_generation, stale_listener, stale_workers) = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            if inner.state == PhoneAccessState::Running {
                return Err(WorkbenchError::Conflict(
                    "Phone access is already running.".into(),
                ));
            }
            (
                inner.generation,
                inner.listener.take(),
                std::mem::take(&mut inner.workers),
            )
        };
        if let Some(listener) = stale_listener {
            let _ = listener.join();
        }
        for worker in stale_workers {
            let _ = worker.join();
        }
        let identity = Arc::new(
            DeviceIdentity::load_or_create(workbench.data_directory())
                .map_err(|error| error.unavailable())?,
        );
        let state = Arc::clone(&self.inner);
        let paired_config = server_config(&identity, Arc::downgrade(&state), false)?;
        let enrollment_config = server_config(&identity, Arc::downgrade(&state), true)?;
        if let Some(check) = &trusted_route
            && (load_paired(workbench.data_directory())?.is_empty() || !check(bind_address)) {
            return Err(WorkbenchError::Unavailable("Waiting for the saved Private network and a paired phone.".into()));
        }
        let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(bind_address), PHONE_PORT))
            .map_err(|error| {
                WorkbenchError::Conflict(format!(
                    "Phone access could not use {bind_address}:{PHONE_PORT}: {error}"
                ))
            })?;
        listener
            .set_nonblocking(true)
            .map_err(WorkbenchError::from)?;
        let advertiser =
            match advertiser::PhoneAdvertiser::start(bind_address, identity.pin(), PHONE_PORT) {
                Ok(advertiser) => Some(advertiser),
                Err(error) => {
                    // TCP/manual pairing remains available when the local mDNS service is occupied
                    // or blocked by the OS firewall.  Never include the host pin in this diagnostic.
                    debug_phone_event(format_args!("phone discovery unavailable: {error}"));
                    None
                }
            };
        let stop = Arc::new(AtomicBool::new(false));
        let generation = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            if inner.state == PhoneAccessState::Running || inner.generation != previous_generation {
                return Err(WorkbenchError::Conflict(
                    "Phone access changed while starting.".into(),
                ));
            }
            // Revocation updates both storage and this state under the same lock, even while off.
            let paired = load_paired(workbench.data_directory())?;
            inner.generation = inner.generation.wrapping_add(1);
            inner.state = PhoneAccessState::Running;
            inner.address = Some(bind_address);
            inner.phone_address = phone_address;
            inner.port = Some(PHONE_PORT);
            inner.identity = Some(Arc::clone(&identity));
            inner.workbench = Some(Arc::clone(&workbench));
            inner.stop = Some(Arc::clone(&stop));
            inner.paired = paired;
            inner.admission_leases.clear();
            for pin in inner.paired.keys().copied().collect::<Vec<_>>() {
                let lease = allocate_admission_lease(&mut inner);
                inner.admission_leases.insert(pin, lease);
            }
            inner.pending.clear();
            inner.invite = None;
            inner.discovery = None;
            inner.advertising = advertiser.is_some();
            inner.active_connections = 0;
            inner.trusted_route = trusted_route;
            inner.last_authorized_activity = Some(Instant::now());
            inner.active_cancellation = None;
            inner.active_peer = None;
            inner.generation
        };
        let thread = match thread::Builder::new()
            .name("peer-spec-phone-access".into())
            .spawn(move || {
                // Withdrawing the mDNS record can block. The listener owns its lifetime so a
                // worker can acknowledge removal immediately, and desktop Stop still joins it.
                let _advertisement = advertiser;
                run_listener(
                    listener,
                    paired_config,
                    enrollment_config,
                    state,
                    stop,
                    generation,
                    phone_address,
                    subnet,
                )
            }) {
            Ok(thread) => thread,
            Err(error) => {
                let mut inner = self
                    .inner
                    .lock()
                    .expect("phone access state is not poisoned");
                inner.state = PhoneAccessState::Stopped;
                inner.workbench = None;
                inner.identity = None;
                inner.address = None;
                inner.phone_address = None;
                inner.port = None;
                inner.stop = None;
                inner.pending.clear();
                inner.invite = None;
                inner.discovery = None;
                inner.advertising = false;
                inner.active_connections = 0;
                inner.last_authorized_activity = None;
                inner.admission_leases.clear();
                cancel_active_request(&mut inner);
                return Err(WorkbenchError::Unavailable(format!(
                    "Phone access could not start: {error}"
                )));
            }
        };
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        inner.listener = Some(thread);
        Ok(status_snapshot(&inner))
    }

    /// Stops the listener and fences all future commands. Existing provider turns continue under
    /// the workbench's normal lifecycle and are not silently cancelled.
    pub fn stop(&self) -> Result<(), WorkbenchError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .expect("phone access lifecycle is not poisoned");
        let listener = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            stop_locked(&mut inner);
            inner.listener.take()
        };
        self.join_stopped(listener);
        Ok(())
    }

    /// Creates a ten-minute, single-use invitation for the currently selected legacy source.
    pub fn create_invite(&self) -> Result<PhoneInvite, WorkbenchError> {
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        if inner.state != PhoneAccessState::Running {
            return Err(WorkbenchError::Unavailable(
                "Turn on Phone access before creating an invitation.".into(),
            ));
        }
        if inner.phone_address.is_none() {
            return Err(WorkbenchError::Conflict(
                "This listener is in discovery mode; use Pair on the computer instead of a manual invitation."
                    .into(),
            ));
        }
        expire_pending(&mut inner);
        if inner.discovery.is_some() || !inner.pending.is_empty() {
            return Err(WorkbenchError::Conflict(
                "A phone is already waiting to pair.".into(),
            ));
        }
        let secret = random_hex(32).ok_or_else(|| {
            WorkbenchError::Unavailable(
                "The operating system could not create an invitation.".into(),
            )
        })?;
        let expires_at = Instant::now() + INVITE_LIFETIME;
        let expires_at_unix_seconds = unix_now().saturating_add(INVITE_LIFETIME.as_secs());
        let host = inner.address.expect("running phone access has an address");
        let port = inner.port.expect("running phone access has a port");
        let host_pin = inner
            .identity
            .as_ref()
            .expect("running phone access has an identity")
            .pin();
        let mut mac_key = [0; INVITE_TOKEN_BYTES];
        SystemRandom::new().fill(&mut mac_key).map_err(|_| {
            WorkbenchError::Unavailable(
                "The operating system could not create an invitation.".into(),
            )
        })?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut secret_tag = [0; INVITE_TOKEN_BYTES];
        secret_tag.copy_from_slice(hmac::sign(&key, secret.as_bytes()).as_ref());
        inner.invite = Some(Invitation {
            mac_key,
            secret_tag,
            expires_at,
            bound_peer: None,
        });
        inner.pending.clear();
        Ok(PhoneInvite {
            uri: format!("peerspec://pair?host={host}&port={port}&pin={host_pin}#{secret}"),
            host: host.to_string(),
            port,
            host_pin: host_pin.to_string(),
            expires_at_unix_seconds,
        })
    }

    /// Opens one explicit ten-minute nearby or QR pairing attempt on a discovery-mode listener.
    ///
    /// The first valid TLS peer claims the window, including a known phone that lost its
    /// saved computer. The owner must approve the fresh comparison in either case.
    pub fn open_discovery_pairing(&self) -> Result<(), WorkbenchError> {
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        expire_pending(&mut inner);
        if inner.state != PhoneAccessState::Running {
            return Err(WorkbenchError::Unavailable(
                "Turn on Phone access before opening discovery pairing.".into(),
            ));
        }
        if inner.phone_address.is_some() {
            return Err(WorkbenchError::Conflict(
                "Stop Phone access and restart in discovery mode before pairing a different phone."
                    .into(),
            ));
        }
        if inner.discovery.is_some()
            || inner
                .pending
                .values()
                .any(|entry| entry.comparison_code.is_some())
        {
            return Err(WorkbenchError::Conflict(
                "A discovery pairing attempt is already waiting for approval.".into(),
            ));
        }
        inner.discovery = Some(DiscoveryWindow {
            expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
            bound_peer: None,
            attempt_id: None,
        });
        Ok(())
    }

    /// Approves a pending phone by its displayed public-key pin and persists the admission.
    pub fn approve(&self, pin: KeyPin) -> Result<PhoneAccessStatus, WorkbenchError> {
        self.approve_with_attempt(pin, None)
    }

    /// Approves a pending phone and binds the action to the opaque discovery attempt id shown by
    /// the desktop.  Legacy invitation requests have no attempt id and must use [`Self::approve`].
    pub fn approve_with_attempt(
        &self,
        pin: KeyPin,
        attempt_id: Option<&str>,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        let pending = inner.pending.get(&pin).cloned().ok_or_else(|| {
            WorkbenchError::NotFound("That phone is no longer waiting for approval.".into())
        })?;
        let requested_attempt = attempt_id.map(WireUuid::parse).transpose().map_err(|_| {
            WorkbenchError::InvalidInput("The pairing attempt id is invalid.".into())
        })?;
        match (pending.attempt_id, requested_attempt) {
            (Some(_), None) => {
                return Err(WorkbenchError::Conflict(
                    "This discovery pairing requires its current attempt id.".into(),
                ));
            }
            (Some(expected), Some(actual)) if expected != actual => {
                return Err(WorkbenchError::Conflict(
                    "That discovery pairing attempt is no longer current.".into(),
                ));
            }
            (None, Some(_)) => {
                return Err(WorkbenchError::InvalidInput(
                    "The legacy invitation has no pairing attempt id.".into(),
                ));
            }
            _ => {}
        }
        if pending.expires_at <= Instant::now() {
            inner.pending.remove(&pin);
            if inner
                .invite
                .as_ref()
                .is_some_and(|invite| invite.bound_peer == Some(pin))
            {
                inner.invite = None;
            }
            if pending.comparison_code.is_some()
                && inner
                    .discovery
                    .as_ref()
                    .is_some_and(|window| window.bound_peer == Some(pin))
            {
                inner.discovery = None;
            }
            return Err(WorkbenchError::Conflict(
                "That phone's approval request expired.".into(),
            ));
        }
        if let Some(attempt) = pending.attempt_id {
            if pending.comparison_code.is_none() {
                return Err(WorkbenchError::Conflict(
                    "That discovery pairing has no comparison code.".into(),
                ));
            }
            let current = inner
                .pending
                .get_mut(&pin)
                .expect("pending phone was checked above");
            current.owner_approved = true;
            // The key remains provisional until the phone sends pair_finish on the same
            // authenticated attempt. This keeps a dismissed phone from becoming admitted.
            debug_assert_eq!(current.attempt_id, Some(attempt));
            return Ok(status_snapshot(&inner));
        }
        let workbench = inner
            .workbench
            .as_ref()
            .ok_or_else(|| WorkbenchError::Unavailable("Phone access is not running.".into()))?;
        let directory = workbench.data_directory().to_owned();
        let mut candidate = inner.paired.clone();
        candidate.insert(
            pin,
            PairedEntry {
                name: pending.name.clone(),
                phone_address: pending.phone_address.or(inner.phone_address),
                finished_attempt: None,
            },
        );
        persist_devices(&directory, &candidate)?;
        inner.pending.remove(&pin);
        inner.paired = candidate;
        let lease = allocate_admission_lease(&mut inner);
        inner.admission_leases.insert(pin, lease);
        if inner
            .invite
            .as_ref()
            .is_some_and(|invite| invite.bound_peer == Some(pin))
        {
            inner.invite = None;
        }
        Ok(status_snapshot(&inner))
    }

    /// Declines a pending phone without persisting its key.
    pub fn decline(&self, pin: KeyPin) -> Result<PhoneAccessStatus, WorkbenchError> {
        self.decline_with_attempt(pin, None)
    }

    /// Declines a pending phone, binding a discovery request to the current opaque attempt id.
    pub fn decline_with_attempt(
        &self,
        pin: KeyPin,
        attempt_id: Option<&str>,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        let mut inner = self
            .inner
            .lock()
            .expect("phone access state is not poisoned");
        let pending = inner.pending.get(&pin).cloned().ok_or_else(|| {
            WorkbenchError::NotFound("That phone is no longer waiting for approval.".into())
        })?;
        let requested_attempt = attempt_id.map(WireUuid::parse).transpose().map_err(|_| {
            WorkbenchError::InvalidInput("The pairing attempt id is invalid.".into())
        })?;
        match (pending.attempt_id, requested_attempt) {
            (Some(_), None) => {
                return Err(WorkbenchError::Conflict(
                    "This discovery pairing requires its current attempt id.".into(),
                ));
            }
            (Some(expected), Some(actual)) if expected != actual => {
                return Err(WorkbenchError::Conflict(
                    "That discovery pairing attempt is no longer current.".into(),
                ));
            }
            (None, Some(_)) => {
                return Err(WorkbenchError::InvalidInput(
                    "The legacy invitation has no pairing attempt id.".into(),
                ));
            }
            _ => {}
        }
        inner.pending.remove(&pin);
        if inner
            .invite
            .as_ref()
            .is_some_and(|invite| invite.bound_peer == Some(pin))
        {
            inner.invite = None;
        }
        if pending.comparison_code.is_some()
            && inner
                .discovery
                .as_ref()
                .is_some_and(|window| window.bound_peer == Some(pin))
        {
            inner.discovery = None;
        }
        Ok(status_snapshot(&inner))
    }

    /// Revokes an admitted phone and persists the new admission set. The workbench argument also
    /// makes revocation available while the listener is stopped.
    pub fn revoke(
        &self,
        workbench: &Workbench,
        pin: KeyPin,
    ) -> Result<PhoneAccessStatus, WorkbenchError> {
        let (status, generation, should_stop) = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            if inner.state == PhoneAccessState::Stopped {
                inner.paired = load_paired(workbench.data_directory())?;
            }
            revoke_device(&mut inner, workbench.data_directory(), pin)?;
            (
                status_snapshot(&inner),
                inner.generation,
                should_stop_after_revocation(&inner),
            )
        };
        if should_stop && self.stop_if_generation(generation)? {
            return self.status(workbench);
        }
        Ok(status)
    }

    fn stop_if_generation(&self, generation: u64) -> Result<bool, WorkbenchError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .expect("phone access lifecycle is not poisoned");
        let (stopped, listener) = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            if inner.generation != generation || !should_stop_after_revocation(&inner) {
                (false, None)
            } else {
                stop_locked(&mut inner);
                (true, inner.listener.take())
            }
        };
        if stopped {
            self.join_stopped(listener);
        }
        Ok(stopped)
    }

    fn join_stopped(&self, listener: Option<JoinHandle<()>>) {
        if let Some(join) = listener {
            let _ = join.join();
        }
        let workers = {
            let mut inner = self
                .inner
                .lock()
                .expect("phone access state is not poisoned");
            std::mem::take(&mut inner.workers)
        };
        for worker in workers {
            let _ = worker.join();
        }
    }
}

impl Drop for PhoneAccess {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Fences the listener immediately. Only a lifecycle owner takes and joins its thread handles.
fn stop_locked(inner: &mut Inner) {
    inner.trusted_route = None;
    cancel_active_request(inner);
    inner.state = PhoneAccessState::Stopped;
    inner.generation = inner.generation.wrapping_add(1);
    if let Some(stop) = inner.stop.take() {
        stop.store(true, Ordering::Release);
    }
    inner.workbench = None;
    inner.identity = None;
    inner.address = None;
    inner.phone_address = None;
    inner.port = None;
    inner.pending.clear();
    inner.invite = None;
    inner.discovery = None;
    inner.advertising = false;
    inner.last_authorized_activity = None;
    inner.admission_leases.clear();
}

fn should_stop_after_revocation(inner: &Inner) -> bool {
    let now = Instant::now();
    inner.state == PhoneAccessState::Running
        && inner.paired.is_empty()
        && !inner.invite.as_ref().is_some_and(|invite| invite.expires_at > now)
        && !inner.discovery.as_ref().is_some_and(|window| window.expires_at > now)
}

/// Persists withdrawal before reporting success. An uncertain write fences the key in memory
/// and keeps an entry visible to the desktop owner for a subsequent removal attempt.
fn revoke_device(
    inner: &mut Inner,
    directory: &std::path::Path,
    pin: KeyPin,
) -> Result<(), WorkbenchError> {
    let mut candidate = inner.paired.clone();
    let removed = candidate.remove(&pin);
    if removed.is_none() && !inner.revocation_pending.contains_key(&pin) {
        return Err(WorkbenchError::NotFound("That phone is not paired.".into()));
    }
    // Withdrawal also invalidates a same-key pairing, even during its nonce exchange.
    inner.pending.remove(&pin);
    if inner
        .discovery
        .as_ref()
        .is_some_and(|window| window.bound_peer == Some(pin))
    {
        inner.discovery = None;
    }
    if inner.active_peer == Some(pin) {
        if let Some(cancellation) = &inner.active_cancellation {
            cancellation.cancel();
        }
    }
    inner.admission_leases.remove(&pin);
    let persist = || {
        if candidate.is_empty() { remembered::save(directory, None)?; }
        persist_devices(directory, &candidate)
    };
    if let Err(error) = persist() {
        if let Some(entry) = removed {
            inner.revocation_pending.insert(pin, entry);
        }
        return Err(error);
    }
    inner.paired = candidate;
    inner.revocation_pending.remove(&pin);
    Ok(())
}

fn cancel_active_request(inner: &mut Inner) {
    if let Some(cancellation) = inner.active_cancellation.take() {
        cancellation.cancel();
    }
    inner.active_peer = None;
}

fn allocate_admission_lease(inner: &mut Inner) -> u64 {
    let lease = inner.next_admission_lease;
    inner.next_admission_lease = inner.next_admission_lease.wrapping_add(1).max(1);
    lease
}

fn status_snapshot(inner: &Inner) -> PhoneAccessStatus {
    let paired = inner
        .paired
        .iter()
        .chain(
            inner
                .revocation_pending
                .iter()
                .filter(|(pin, _)| !inner.paired.contains_key(*pin)),
        )
        .map(|(pin, entry)| PairedPhone {
            pin: pin.to_string(),
            name: safe_display_name(&entry.name),
            phone_address: entry.phone_address.map(|address| address.to_string()),
        })
        .collect();
    PhoneAccessStatus {
        state: inner.state,
        remembered_network: inner.trusted_route.is_some(),
        advertising: inner.advertising,
        address: inner.address.map(|address| address.to_string()),
        phone_address: inner.phone_address.map(|address| address.to_string()),
        port: inner.port,
        host_pin: inner
            .identity
            .as_ref()
            .map(|identity| identity.pin().to_string()),
        pairing_open: inner
            .invite
            .as_ref()
            .is_some_and(|invite| invite.expires_at > Instant::now())
            || inner
                .discovery
                .as_ref()
                .is_some_and(|window| window.expires_at > Instant::now()),
        pending: inner
            .pending
            .iter()
            .filter(|(_, entry)| !entry.owner_approved)
            .map(|(pin, entry)| PendingPhone {
                pin: pin.to_string(),
                name: safe_display_name(&entry.name),
                comparison_code: entry.comparison_code.clone(),
                attempt_id: entry.attempt_id.map(|attempt| attempt.to_string()),
            })
            .collect(),
        paired,
    }
}

fn expire_pending(inner: &mut Inner) {
    let now = Instant::now();
    if inner
        .discovery
        .as_ref()
        .is_some_and(|window| window.expires_at <= now)
    {
        inner.discovery = None;
    }
    let expired: Vec<KeyPin> = inner
        .pending
        .iter()
        .filter_map(|(pin, entry)| (entry.expires_at <= now).then_some(*pin))
        .collect();
    for pin in expired {
        inner.pending.remove(&pin);
        if inner
            .invite
            .as_ref()
            .is_some_and(|invite| invite.bound_peer == Some(pin))
        {
            inner.invite = None;
        }
    }
}

fn valid_device_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name == name.trim()
        && !name.chars().any(is_display_spoof_control)
}

fn is_display_spoof_control(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{00AD}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{0890}'..='\u{0891}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{E0001}'
                | '\u{E0020}'..='\u{E007F}'
        )
}

fn safe_display_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().any(is_display_spoof_control) {
        "Paired device".into()
    } else {
        trimmed.to_owned()
    }
}

fn invitation_token_matches(invite: &Invitation, token: &str) -> bool {
    // Shape checks do not depend on the secret. Every fixed-size lowercase-hex candidate reaches
    // ring's constant-time HMAC tag verification.
    if !is_lower_hex_token(token) {
        return false;
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, &invite.mac_key);
    hmac::verify(&key, token.as_bytes(), &invite.secret_tag).is_ok()
}

fn is_lower_hex_token(token: &str) -> bool {
    token.len() == INVITE_TOKEN_TEXT_BYTES
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn idle_expired(inner: &Inner, now: Instant) -> bool {
    inner.trusted_route.is_none() && inner
        .last_authorized_activity
        .is_some_and(|last| now.duration_since(last) >= PHONE_IDLE_TIMEOUT)
}

fn source_matches(peer: SocketAddr, expected: Ipv4Addr) -> bool {
    matches!(peer.ip(), IpAddr::V4(address) if address == expected)
}

fn listener_config_for_source(
    peer: SocketAddr,
    selected_phone: Option<Ipv4Addr>,
    subnet: Ipv4Subnet,
    paired_config: &Arc<rustls::ServerConfig>,
    enrollment_config: &Arc<rustls::ServerConfig>,
) -> Option<Arc<rustls::ServerConfig>> {
    let IpAddr::V4(peer_address) = peer.ip() else {
        return None;
    };
    if !subnet.contains(peer_address) {
        return None;
    }
    if selected_phone.is_none()
        || selected_phone.is_some_and(|selected| source_matches(peer, selected))
    {
        Some(Arc::clone(enrollment_config))
    } else {
        Some(Arc::clone(paired_config))
    }
}

fn server_config(
    identity: &DeviceIdentity,
    state: Weak<Mutex<Inner>>,
    allow_enrollment: bool,
) -> Result<Arc<rustls::ServerConfig>, WorkbenchError> {
    let admitted = Arc::new(LivePhoneKeys {
        state,
        allow_enrollment,
    });
    let config = tls::data_listener_config(identity, admitted).map_err(|error| {
        WorkbenchError::Unavailable(format!("Phone TLS is unavailable: {error}"))
    })?;
    let mut config = Arc::try_unwrap(config).map_err(|_| {
        WorkbenchError::Unavailable("Phone TLS configuration could not be prepared.".into())
    })?;
    config.alpn_protocols = vec![transport::ALPN.to_vec()];
    Ok(Arc::new(config))
}

fn run_listener(
    listener: TcpListener,
    paired_config: Arc<rustls::ServerConfig>,
    enrollment_config: Arc<rustls::ServerConfig>,
    state: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    generation: u64,
    phone_address: Option<Ipv4Addr>,
    subnet: Ipv4Subnet,
) {
    while !stop.load(Ordering::Acquire) {
        let keep_running = {
            let mut inner = state.lock().expect("phone access state is not poisoned");
            expire_pending(&mut inner);
            if inner.generation != generation || inner.state != PhoneAccessState::Running {
                false
            } else if idle_expired(&inner, Instant::now()) {
                stop.store(true, Ordering::Release);
                inner.state = PhoneAccessState::Stopped;
                inner.generation = inner.generation.wrapping_add(1);
                inner.workbench = None;
                inner.identity = None;
                inner.address = None;
                inner.phone_address = None;
                inner.port = None;
                inner.stop = None;
                inner.pending.clear();
                inner.invite = None;
                inner.discovery = None;
                inner.advertising = false;
                inner.active_connections = 0;
                inner.last_authorized_activity = None;
                cancel_active_request(&mut inner);
                false
            } else {
                reap_finished_workers(&mut inner);
                true
            }
        };
        if !keep_running {
            break;
        }
        match listener.accept() {
            Ok((socket, peer_address)) => {
                let Some(child_config) = listener_config_for_source(
                    peer_address,
                    phone_address,
                    subnet,
                    &paired_config,
                    &enrollment_config,
                ) else {
                    debug_phone_event("connection source rejected");
                    continue;
                };
                let accepted = {
                    let mut inner = state.lock().expect("phone access state is not poisoned");
                    if inner.generation != generation
                        || inner.state != PhoneAccessState::Running
                        || inner.active_connections >= MAX_CONNECTIONS
                    {
                        false
                    } else {
                        inner.active_connections += 1;
                        true
                    }
                };
                if !accepted {
                    continue;
                }
                let child_state = Arc::clone(&state);
                let child_stop = Arc::clone(&stop);
                let worker = thread::Builder::new()
                    .name("peer-spec-phone-connection".into())
                    .spawn(move || {
                        handle_connection(
                            socket,
                            peer_address,
                            child_config,
                            child_state,
                            child_stop,
                            generation,
                        );
                    });
                let mut join_worker = None;
                match worker {
                    Ok(worker) => {
                        let mut inner = state.lock().expect("phone access state is not poisoned");
                        if inner.generation == generation
                            && inner.state == PhoneAccessState::Running
                        {
                            inner.workers.push(worker);
                        } else {
                            join_worker = Some(worker);
                        }
                    }
                    Err(_) => {
                        let mut inner = state.lock().expect("phone access state is not poisoned");
                        inner.active_connections = inner.active_connections.saturating_sub(1);
                    }
                }
                if let Some(worker) = join_worker {
                    let _ = worker.join();
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                debug_phone_event(format_args!("listener accept failed: {:?}", error.kind()));
                break;
            }
        }
    }
    let mut inner = state.lock().expect("phone access state is not poisoned");
    if inner.generation == generation && inner.state == PhoneAccessState::Running {
        inner.state = PhoneAccessState::Stopped;
        inner.workbench = None;
        inner.identity = None;
        inner.address = None;
        inner.phone_address = None;
        inner.port = None;
        inner.stop = None;
        inner.pending.clear();
        inner.invite = None;
        inner.discovery = None;
        inner.advertising = false;
        inner.active_connections = 0;
        inner.last_authorized_activity = None;
        inner.admission_leases.clear();
        cancel_active_request(&mut inner);
    }
}

fn reap_finished_workers(inner: &mut Inner) {
    let mut active = Vec::with_capacity(inner.workers.len());
    for worker in inner.workers.drain(..) {
        if worker.is_finished() {
            let _ = worker.join();
        } else {
            active.push(worker);
        }
    }
    inner.workers = active;
}

fn handle_connection(
    socket: std::net::TcpStream,
    source: SocketAddr,
    config: Arc<rustls::ServerConfig>,
    state: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    generation: u64,
) {
    // The cap is reserved before starting this worker. OS profile checks must never block the
    // listener, the admission mutex or the desktop controls.
    let mut slot = ConnectionSlot { state: &state, uploading: false };
    if !trusted_route_is_current(&state) { return; }
    // A socket cannot inherit a grant issued after its handshake started.
    let next_lease_at_handshake = state
        .lock()
        .expect("phone access state is not poisoned")
        .next_admission_lease;
    let result = match transport::Connection::accept(socket, config) {
        Ok(mut connection) => {
            let peer = connection.peer();
            let request = connection.read_request(|| {
                slot.admit_upload(&stop, generation, peer, next_lease_at_handshake)
            });
            request.and_then(|request| {
                if !trusted_route_is_current(&state) {
                    return connection.write_response(&error_response("network changed"));
                }
                if request.len() > transport::MAX_REQUEST_BYTES && !images::is_upload_frame(&request) {
                    return connection.write_response(&error_response("invalid request"));
                }
                let value = match serde_json::from_slice::<serde_json::Value>(&request) {
                    Ok(value) => value,
                    Err(_) => {
                        return connection.write_response(&error_response("invalid request"));
                    }
                };
                drop(request);
                if value.get("op").and_then(serde_json::Value::as_str) == Some("pair_begin_v2") {
                    handle_discovery_pairing(
                        &mut connection,
                        &state,
                        &stop,
                        generation,
                        peer,
                        source,
                        value,
                    )
                } else if value.get("op").and_then(serde_json::Value::as_str) == Some("unpair") {
                    let response = unpair_authenticated_phone(
                        &state, &stop, generation, peer, next_lease_at_handshake, value,
                    );
                    connection.write_response(&response)
                } else {
                    let response = dispatch_request(
                        &state, &stop, generation, peer, source, next_lease_at_handshake, value,
                    );
                    connection.write_response(&response)
                }
            })
        }
        Err(error) => {
            debug_phone_event(format_args!(
                "TLS accept failed: {}",
                error.diagnostic_category()
            ));
            Err(error)
        }
    };
    let _ = result;
}

/// Every listener worker releases its bounded slot, including on a changed network or TLS failure.
struct ConnectionSlot<'a> {
    state: &'a Mutex<Inner>,
    uploading: bool,
}

impl ConnectionSlot<'_> {
    /// Reserve before allocating a large request. Keep checking the same grant during transfer.
    fn admit_upload(
        &mut self,
        stop: &AtomicBool,
        generation: u64,
        peer: KeyPin,
        next_lease_at_handshake: u64,
    ) -> bool {
        let mut inner = self.state.lock().expect("phone access state is not poisoned");
        if (inner.upload_in_progress && !self.uploading)
            || socket_admission(&inner, stop, generation, peer, next_lease_at_handshake).is_none()
        {
            return false;
        }
        inner.upload_in_progress = true;
        self.uploading = true;
        true
    }
}

impl Drop for ConnectionSlot<'_> {
    fn drop(&mut self) {
        let mut inner = self.state.lock().expect("phone access state is not poisoned");
        if self.uploading {
            inner.upload_in_progress = false;
        }
        inner.active_connections = inner.active_connections.saturating_sub(1);
    }
}

/// Withdraws only the caller's current grant. Its final reply contains no workbench data
/// and can therefore be written on this socket after that grant has been withdrawn.
fn unpair_authenticated_phone(
    state: &Mutex<Inner>,
    stop: &AtomicBool,
    generation: u64,
    peer: KeyPin,
    next_lease_at_handshake: u64,
    request: serde_json::Value,
) -> Vec<u8> {
    if request != serde_json::json!({"op": "unpair"}) {
        return error_response("invalid request");
    }
    let mut inner = state.lock().expect("phone access state is not poisoned");
    if socket_admission(&inner, stop, generation, peer, next_lease_at_handshake).is_none() {
        return error_response("phone is not admitted");
    }
    let Some(workbench) = inner.workbench.as_ref().map(Arc::clone) else {
        return error_response("phone access is stopped");
    };
    if let Err(error) = revoke_device(&mut inner, workbench.data_directory(), peer) {
        return error_response(&safe_error(&error));
    }
    if should_stop_after_revocation(&inner) {
        stop_locked(&mut inner);
    }
    success_response(serde_json::json!({"unpaired": true}))
}

fn dispatch_request(
    state: &Arc<Mutex<Inner>>,
    stop: &Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    source: SocketAddr,
    next_lease_at_handshake: u64,
    request: serde_json::Value,
) -> Vec<u8> {
    let op = request.get("op").and_then(serde_json::Value::as_str);
    if op == Some("pair") {
        return pair_request(state, generation, peer, source, request);
    }
    if op == Some("pair_status") {
        return pair_status_request(state, stop, generation, peer, request);
    }
    if op == Some("pair_finish") {
        return pair_finish_request(state, stop, generation, peer, request);
    }
    if op == Some("pair_cancel") {
        return pair_cancel_request(state, stop, generation, peer, request);
    }
    let (workbench, dispatch_gate, admission_lease) = {
        let inner = state.lock().expect("phone access state is not poisoned");
        let Some(admission_lease) = socket_admission(&inner, stop, generation, peer, next_lease_at_handshake) else {
            return error_response("phone is not admitted");
        };
        let Some(workbench) = inner.workbench.as_ref() else {
            return error_response("phone access is stopped");
        };
        (
            Arc::clone(workbench),
            Arc::clone(&inner.dispatch_gate),
            admission_lease,
        )
    };
    // Preserve the previous serialized dispatch behavior without holding the state mutex while
    // filesystem inventory, document rendering, or agent preparation runs.
    let _dispatch = dispatch_gate
        .lock()
        .expect("phone dispatch gate is not poisoned");
    if !trusted_route_is_current(state) { return error_response("network changed"); }
    let cancellation = Cancellation::new();
    {
        let mut inner = state.lock().expect("phone access state is not poisoned");
        if !is_admitted(&inner, stop, generation, peer, admission_lease) {
            return error_response("phone is not admitted");
        }
        inner.active_peer = Some(peer);
        inner.active_cancellation = Some(cancellation.clone());
    }
    let admission = PhoneAdmission {
        state: Arc::clone(state),
        stop: Arc::clone(stop),
        generation,
        peer,
        lease: admission_lease,
    };
    let result = api::dispatch_with_admission(&workbench, request, &cancellation, Some(&admission));
    let same_network = trusted_route_is_current(state);
    let mut inner = state.lock().expect("phone access state is not poisoned");
    if inner.active_peer == Some(peer) {
        inner.active_peer = None;
        inner.active_cancellation = None;
    }
    if !same_network || !is_admitted(&inner, stop, generation, peer, admission_lease) {
        return error_response("phone is not admitted");
    }
    if result.is_ok() {
        inner.last_authorized_activity = Some(Instant::now());
    }
    drop(inner);
    match result {
        Ok(data) => success_response(data),
        Err(error) => error_response(&safe_error(&error)),
    }
}

fn socket_admission(
    inner: &Inner,
    stop: &AtomicBool,
    generation: u64,
    peer: KeyPin,
    next_lease_at_handshake: u64,
) -> Option<u64> {
    inner.admission_leases.get(&peer).copied().filter(|&lease| {
        lease < next_lease_at_handshake && is_admitted(inner, stop, generation, peer, lease)
    })
}

fn is_admitted(
    inner: &Inner,
    stop: &AtomicBool,
    generation: u64,
    peer: KeyPin,
    admission_lease: u64,
) -> bool {
    !stop.load(Ordering::Acquire)
        && inner.generation == generation
        && inner.state == PhoneAccessState::Running
        && !inner.revocation_pending.contains_key(&peer)
        && inner.paired.contains_key(&peer)
        && inner.admission_leases.get(&peer) == Some(&admission_lease)
}

fn trusted_route_is_current(state: &Mutex<Inner>) -> bool {
    let (address, guard) = {
        let inner = state.lock().expect("phone access state is not poisoned");
        (inner.address, inner.trusted_route.clone())
    };
    guard.is_none_or(|check| address.is_some_and(|address| check(address)))
}

/// Handles the two-message discovery pairing exchange on one already-authenticated TLS
/// connection.  The exporter is derived from that connection before it is closed and never leaves
/// this function.
fn handle_discovery_pairing(
    connection: &mut transport::Connection,
    state: &Arc<Mutex<Inner>>,
    stop: &Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    source: SocketAddr,
    request: serde_json::Value,
) -> Result<(), transport::TransportError> {
    let begin = match pairing::parse_begin(request) {
        Ok(begin) => begin,
        Err(_) => return connection.write_response(&error_response("pairing request is invalid")),
    };
    let session_id = WireUuid(uuid::Uuid::new_v4());
    let host_pin = {
        let mut inner = state.lock().expect("phone access state is not poisoned");
        expire_pending(&mut inner);
        if stop.load(Ordering::Acquire)
            || inner.generation != generation
            || inner.state != PhoneAccessState::Running
        {
            drop(inner);
            return connection.write_response(&error_response("phone access is stopped"));
        }
        if let Err(message) = bind_discovery_attempt(&mut inner, peer, session_id) {
            drop(inner);
            return connection.write_response(&error_response(message));
        }
        inner
            .identity
            .as_ref()
            .expect("running phone access has an identity")
            .pin()
    };
    let mut claim = DiscoveryClaim {
        state,
        generation,
        peer,
        session_id,
        delivered: false,
    };
    let epoch = WireUuid(uuid::Uuid::new_v4());
    let host_nonce = match Nonce::random() {
        Ok(nonce) => nonce,
        Err(_) => return connection.write_response(&error_response("pairing is unavailable")),
    };
    let exporter = match connection.pairing_exporter() {
        Ok(exporter) => exporter,
        Err(_) => return connection.write_response(&error_response("pairing is unavailable")),
    };
    connection.write_response(&success_response(pairing::begin_response(
        session_id, epoch, host_nonce,
    )))?;

    let bytes = connection.read_request(|| false)?;
    let reveal = match serde_json::from_slice(&bytes).and_then(pairing::parse_reveal) {
        Ok(reveal) => reveal,
        Err(_) => return connection.write_response(&error_response("pairing reveal is invalid")),
    };
    if begin.commit.verify_reveal(&reveal.guest_nonce).is_err() {
        connection.write_response(&error_response("pairing reveal is invalid"))?;
        return Ok(());
    }
    let code = PairingTranscript {
        session_id,
        authority_epoch: epoch,
        mode: JoinMode::Secured,
        host: host_pin,
        guest: peer,
        guest_nonce: reveal.guest_nonce,
        host_nonce,
    }
    .comparison_code(&exporter)
    .to_string();
    let mut inner = state.lock().expect("phone access state is not poisoned");
    expire_pending(&mut inner);
    if stop.load(Ordering::Acquire)
        || inner.generation != generation
        || inner.state != PhoneAccessState::Running
    {
        drop(inner);
        return connection.write_response(&error_response("phone access is stopped"));
    }
    let valid_window = inner.discovery.as_ref().is_some_and(|window| {
        window.bound_peer == Some(peer)
            && window.attempt_id == Some(session_id)
            && window.expires_at > Instant::now()
    });
    if !valid_window {
        drop(inner);
        return connection.write_response(&error_response("discovery pairing expired"));
    }
    if inner.pending.len() >= 5 {
        drop(inner);
        return connection
            .write_response(&error_response("too many phones are waiting for approval"));
    }
    let expires_at = inner
        .discovery
        .as_ref()
        .expect("validated discovery window")
        .expires_at;
    inner.pending.insert(
        peer,
        PendingEntry {
            name: DISCOVERY_PHONE_NAME.to_owned(),
            expires_at,
            comparison_code: Some(code),
            attempt_id: Some(session_id),
            phone_address: match source.ip() {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            },
            owner_approved: false,
        },
    );
    drop(inner);
    connection.write_response(&success_response(serde_json::json!({
        "state": "pending"
    })))?;
    claim.delivered = true;
    Ok(())
}

fn bind_discovery_attempt(
    inner: &mut Inner,
    peer: KeyPin,
    attempt_id: WireUuid,
) -> Result<(), &'static str> {
    if inner.revocation_pending.contains_key(&peer) {
        return Err("phone is not admitted");
    }
    let Some(window) = inner.discovery.as_mut() else {
        return Err("discovery pairing is not open");
    };
    if window.expires_at <= Instant::now() {
        return Err("discovery pairing expired");
    }
    if window.bound_peer.is_some() || window.attempt_id.is_some() {
        return Err("discovery pairing is in use");
    }
    window.bound_peer = Some(peer);
    window.attempt_id = Some(attempt_id);
    Ok(())
}

/// Owns the claimed pairing window until the phone receives its comparison response. A failed
/// exchange consumes the window; only a new action on the PC opens another transcript.
struct DiscoveryClaim<'a> {
    state: &'a Mutex<Inner>,
    generation: u64,
    peer: KeyPin,
    session_id: WireUuid,
    delivered: bool,
}

impl Drop for DiscoveryClaim<'_> {
    fn drop(&mut self) {
        if self.delivered {
            return;
        }
        let mut inner = self
            .state
            .lock()
            .expect("phone access state is not poisoned");
        if inner.generation == self.generation
            && inner.discovery.as_ref().is_some_and(|window| {
                window.bound_peer == Some(self.peer) && window.attempt_id == Some(self.session_id)
            })
        {
            inner.discovery = None;
            if inner
                .pending
                .get(&self.peer)
                .is_some_and(|pending| pending.attempt_id == Some(self.session_id))
            {
                inner.pending.remove(&self.peer);
            }
        }
    }
}

fn pair_status_request(
    state: &Arc<Mutex<Inner>>,
    stop: &Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    request: serde_json::Value,
) -> Vec<u8> {
    let status = match pairing::parse_status(request) {
        Ok(status) => status,
        Err(_) => return error_response("pair status request is invalid"),
    };
    let mut inner = state.lock().expect("phone access state is not poisoned");
    expire_pending(&mut inner);
    if stop.load(Ordering::Acquire)
        || inner.generation != generation
        || inner.state != PhoneAccessState::Running
    {
        return error_response("phone access is stopped");
    }
    if inner.revocation_pending.contains_key(&peer) {
        return error_response("phone is not admitted");
    }
    if inner.finished_pairing(peer, status.session_id) {
        return success_response(serde_json::json!({"state": "approved"}));
    }
    if inner.pending.get(&peer).is_some_and(|pending| {
        pending.comparison_code.is_some() && pending.attempt_id == Some(status.session_id)
    }) {
        let owner_approved = inner
            .pending
            .get(&peer)
            .is_some_and(|pending| pending.owner_approved);
        return success_response(serde_json::json!({
            "state": if owner_approved { "ready" } else { "pending" }
        }));
    }
    error_response("pairing attempt is not available")
}

fn pair_finish_request(
    state: &Arc<Mutex<Inner>>,
    stop: &Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    request: serde_json::Value,
) -> Vec<u8> {
    let status = match pairing::parse_finish(request) {
        Ok(status) if status.name.as_deref().is_none_or(valid_device_name) => status,
        Ok(_) => return error_response("phone name is invalid"),
        Err(_) => return error_response("pair finish request is invalid"),
    };
    let mut inner = state.lock().expect("phone access state is not poisoned");
    expire_pending(&mut inner);
    if stop.load(Ordering::Acquire)
        || inner.generation != generation
        || inner.state != PhoneAccessState::Running
    {
        return error_response("phone access is stopped");
    }
    if inner.revocation_pending.contains_key(&peer) {
        return error_response("phone is not admitted");
    }
    if inner.finished_pairing(peer, status.session_id) {
        return success_response(serde_json::json!({"state": "approved"}));
    }
    let Some(pending) = inner.pending.get(&peer).cloned() else {
        return error_response("pairing attempt is not available");
    };
    if pending.attempt_id != Some(status.session_id) || pending.comparison_code.is_none() {
        return error_response("pairing attempt is not available");
    }
    if !pending.owner_approved {
        return error_response("pairing is waiting for approval on the computer");
    }
    let Some(workbench) = inner.workbench.as_ref() else {
        return error_response("phone access is stopped");
    };
    let directory = workbench.data_directory().to_owned();
    let mut candidate = inner.paired.clone();
    candidate.insert(
        peer,
        PairedEntry {
            name: status.name.unwrap_or_else(|| {
                inner.paired.get(&peer).map_or(pending.name, |entry| entry.name.clone())
            }),
            phone_address: pending.phone_address.or(inner.phone_address),
            finished_attempt: Some(status.session_id),
        },
    );
    if let Err(error) = persist_devices(&directory, &candidate) {
        return error_response(&safe_error(&error));
    }
    if inner.active_peer == Some(peer) {
        cancel_active_request(&mut inner);
    }
    inner.pending.remove(&peer);
    inner.paired = candidate;
    let lease = allocate_admission_lease(&mut inner);
    inner.admission_leases.insert(peer, lease);
    if inner.discovery.as_ref().is_some_and(|window| {
        window.bound_peer == Some(peer) && window.attempt_id == Some(status.session_id)
    }) {
        inner.discovery = None;
    }
    success_response(serde_json::json!({"state": "approved"}))
}

fn pair_cancel_request(
    state: &Arc<Mutex<Inner>>,
    stop: &Arc<AtomicBool>,
    generation: u64,
    peer: KeyPin,
    request: serde_json::Value,
) -> Vec<u8> {
    let status = match pairing::parse_cancel(request) {
        Ok(status) => status,
        Err(_) => return error_response("pair cancel request is invalid"),
    };
    let mut inner = state.lock().expect("phone access state is not poisoned");
    expire_pending(&mut inner);
    if stop.load(Ordering::Acquire)
        || inner.generation != generation
        || inner.state != PhoneAccessState::Running
    {
        return error_response("phone access is stopped");
    }
    if inner.revocation_pending.contains_key(&peer) {
        return error_response("phone is not admitted");
    }
    if inner.finished_pairing(peer, status.session_id) {
        return error_response("pairing is already approved");
    }
    let Some(pending) = inner.pending.get(&peer).cloned() else {
        return error_response("pairing attempt is not available");
    };
    if pending.attempt_id != Some(status.session_id) || pending.comparison_code.is_none() {
        return error_response("pairing attempt is not available");
    }
    inner.pending.remove(&peer);
    if inner.discovery.as_ref().is_some_and(|window| {
        window.bound_peer == Some(peer) && window.attempt_id == Some(status.session_id)
    }) {
        inner.discovery = None;
    }
    success_response(serde_json::json!({"state": "cancelled"}))
}

fn pair_request(
    state: &Arc<Mutex<Inner>>,
    generation: u64,
    peer: KeyPin,
    source: SocketAddr,
    request: serde_json::Value,
) -> Vec<u8> {
    let PairRequest { token, name, .. } = match serde_json::from_value(request) {
        Ok(request) => request,
        Err(_) => return error_response("pairing request is invalid"),
    };
    if !valid_device_name(&name) {
        return error_response("phone name is invalid");
    }
    if !is_lower_hex_token(&token) {
        return error_response("pairing token is invalid");
    }
    let mut inner = state.lock().expect("phone access state is not poisoned");
    if inner.generation != generation || inner.state != PhoneAccessState::Running {
        return error_response("phone access is stopped");
    }
    if inner.revocation_pending.contains_key(&peer) {
        return error_response("phone is not admitted");
    }
    if let Some(paired) = inner.paired.get(&peer) {
        let paired_name = safe_display_name(&paired.name);
        inner.last_authorized_activity = Some(Instant::now());
        return success_response(serde_json::json!({
            "state": "approved",
            "pin": peer.to_string(),
            "name": paired_name,
        }));
    }
    let Some(invite) = inner.invite.as_ref() else {
        return error_response("invitation is not available");
    };
    if invite.expires_at <= Instant::now() {
        inner.invite = None;
        return error_response("invitation expired");
    }
    if !invitation_token_matches(invite, &token) {
        return error_response("invitation is invalid");
    }
    let invite_expires_at = invite.expires_at;
    if let Some(existing) = inner.pending.get(&peer).cloned() {
        if existing.expires_at <= Instant::now() {
            inner.pending.remove(&peer);
            if inner
                .invite
                .as_ref()
                .is_some_and(|invite| invite.bound_peer == Some(peer))
            {
                inner.invite = None;
            }
        } else {
            return success_response(serde_json::json!({
                "state": "pending",
                "pin": peer.to_string(),
            }));
        }
    }
    if let Some(bound_peer) = inner.invite.as_ref().and_then(|invite| invite.bound_peer)
        && bound_peer != peer
    {
        return error_response("invitation is already in use");
    }
    if inner.pending.len() >= 5 {
        return error_response("too many phones are waiting for approval");
    }
    if let Some(invite) = inner.invite.as_mut() {
        invite.bound_peer = Some(peer);
    }
    inner.pending.insert(
        peer,
        PendingEntry {
            name,
            expires_at: invite_expires_at,
            comparison_code: None,
            attempt_id: None,
            phone_address: match source.ip() {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            },
            owner_approved: false,
        },
    );
    success_response(serde_json::json!({
        "state": "pending",
        "pin": peer.to_string(),
    }))
}

/// The complete response, shared by transcript sizing and the final transport check.
#[derive(Serialize)]
struct Success<'a> {
    ok: bool,
    data: &'a serde_json::Value,
}

/// Count encoded bytes, including JSON string escapes, without allocating an encoded copy.
fn encoded_size(value: &impl Serialize) -> serde_json::Result<usize> {
    /// Discards serialized bytes while retaining their exact wire length.
    #[derive(Default)]
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count::default();
    serde_json::to_writer(&mut count, value)?;
    Ok(count.0)
}

fn success_response(data: serde_json::Value) -> Vec<u8> {
    let response = Success {
        ok: true,
        data: &data,
    };
    // A valid desktop value can exceed a phone frame. Return a protocol error instead of
    // failing the socket write and making the phone retry an apparent connection loss.
    match encoded_size(&response) {
        Ok(size) if size > transport::MAX_RESPONSE_BYTES => error_response("limit reached"),
        Ok(_) => serde_json::to_vec(&response)
            .unwrap_or_else(|_| error_response("response unavailable")),
        Err(_) => error_response("response unavailable"),
    }
}

fn error_response(error: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "ok": false, "error": error }))
        .unwrap_or_else(|_| br#"{"ok":false,"error":"response unavailable"}"#.to_vec())
}

fn safe_error(error: &WorkbenchError) -> String {
    match error {
        WorkbenchError::InvalidInput(_) => "invalid request".into(),
        WorkbenchError::NotFound(_) => "not found".into(),
        WorkbenchError::Unavailable(_) => "unavailable".into(),
        WorkbenchError::Conflict(_) => "conflict".into(),
        WorkbenchError::Limit(_) => "limit reached".into(),
        WorkbenchError::Closed(_) => "workbench closed".into(),
        _ => "request failed".into(),
    }
}

fn load_paired(
    directory: &std::path::Path,
) -> Result<HashMap<KeyPin, PairedEntry>, WorkbenchError> {
    let path = directory.join(PERSISTED_FILE);
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(error.into()),
    };
    let state: PersistedState = serde_json::from_slice(&bytes)
        .map_err(|_| WorkbenchError::Storage("Phone access state is unreadable.".into()))?;
    if state.version != PERSISTED_VERSION {
        return Err(WorkbenchError::Storage(
            "Phone access state is from another version.".into(),
        ));
    }
    let mut paired = HashMap::with_capacity(state.devices.len());
    for device in state.devices {
        if device.name.trim().is_empty() || device.name.len() > MAX_NAME_BYTES {
            return Err(WorkbenchError::Storage(
                "Phone access state contains an invalid device name.".into(),
            ));
        }
        if paired
            .insert(
                device.pin,
                PairedEntry {
                    name: safe_display_name(&device.name),
                    phone_address: device.phone_address,
                    finished_attempt: device.finished_attempt,
                },
            )
            .is_some()
        {
            return Err(WorkbenchError::Storage(
                "Phone access state contains duplicate devices.".into(),
            ));
        }
    }
    Ok(paired)
}

fn persist_devices(
    directory: &std::path::Path,
    paired: &HashMap<KeyPin, PairedEntry>,
) -> Result<(), WorkbenchError> {
    let persisted = PersistedState {
        version: PERSISTED_VERSION,
        devices: paired
            .iter()
            .map(|(pin, entry)| PersistedDevice {
                pin: *pin,
                name: safe_display_name(&entry.name),
                phone_address: entry.phone_address,
                finished_attempt: entry.finished_attempt,
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&persisted)?;
    crate::storage::write_personal_settings(directory, PERSISTED_FILE, &bytes)
}

fn random_hex(bytes: usize) -> Option<String> {
    let mut value = vec![0; bytes];
    SystemRandom::new().fill(&mut value).ok()?;
    let mut result = String::with_capacity(bytes * 2);
    for byte in value {
        result.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        result.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    Some(result)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{ClientConfig, ClientConnection};
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};

    fn scratch_directory(label: &str) -> std::path::PathBuf {
        let path = crate::platform::fixtures::system_temp_dir().join(format!(
            "peer-phone-access-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn computer_name_is_safe_for_the_catalog_and_discovery() {
        for name in ["DESKTOP-EXAMPLE", "Studio PC", "Büro-PC"] {
            assert!(valid_computer_name(name));
        }
        for name in ["", "  Laptop", "Studio\u{202e}PC", "127.0.0.1", "PC (10.0.0.1)", "fe80::1"] {
            assert!(!valid_computer_name(name));
        }
        assert!(!valid_computer_name(&"é".repeat(32)));
    }

    #[test]
    fn qr_pairing_needs_an_explicit_window_even_without_an_advertisement() {
        let access = PhoneAccess::default();
        assert!(access.open_discovery_pairing().is_err());
        {
            let mut inner = access.inner.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            assert!(!status_snapshot(&inner).pairing_open);
            assert!(!status_snapshot(&inner).advertising);
        }
        access.open_discovery_pairing().unwrap();
        let status = status_snapshot(&access.inner.lock().unwrap());
        assert!(status.pairing_open);
        assert!(!status.advertising);
        assert!(status.paired.is_empty());
        assert!(access.open_discovery_pairing().is_err());
    }

    #[test]
    fn invitation_secret_is_random_lowercase_hex() {
        let first = random_hex(32).unwrap();
        let second = random_hex(32).unwrap();
        assert_eq!(first.len(), 64);
        assert!(
            first
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        );
        assert_ne!(first, second);
    }

    #[test]
    fn pairing_shape_and_device_name_reject_spoofing_inputs() {
        let valid = serde_json::json!({
            "op": "pair",
            "token": "a".repeat(INVITE_TOKEN_TEXT_BYTES),
            "name": "Телефон بالعربية",
        });
        assert!(serde_json::from_value::<PairRequest>(valid).is_ok());
        assert!(
            serde_json::from_value::<PairRequest>(serde_json::json!({
                "op": "pair",
                "token": "a".repeat(INVITE_TOKEN_TEXT_BYTES),
                "name": "bedside",
                "unexpected": true,
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<PairRequest>(serde_json::json!({
                "op": "pair",
                "token": "a".repeat(INVITE_TOKEN_TEXT_BYTES),
            }))
            .is_err()
        );

        assert!(valid_device_name("bedside phone"));
        assert!(valid_device_name("Телефон بالعربية"));
        assert!(!valid_device_name(" bedside"));
        assert!(!valid_device_name("bedside "));
        assert!(!valid_device_name("bedside\u{0000}"));
        assert!(!valid_device_name("bedside\u{202E}phone"));
        assert!(!valid_device_name("bedside\u{2028}phone"));
        assert!(!valid_device_name("bedside\u{2029}phone"));
    }

    #[test]
    fn discovery_attempt_is_single_and_status_is_bound_to_its_session() {
        let peer = KeyPin::from([3; 32]);
        let attempt = WireUuid(uuid::Uuid::new_v4());
        let other_attempt = WireUuid(uuid::Uuid::new_v4());
        let mut inner = Inner::default();
        inner.state = PhoneAccessState::Running;
        inner.generation = 7;
        inner.discovery = Some(DiscoveryWindow {
            expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
            bound_peer: None,
            attempt_id: None,
        });
        assert!(bind_discovery_attempt(&mut inner, peer, attempt).is_ok());
        assert!(bind_discovery_attempt(&mut inner, peer, other_attempt).is_err());

        inner.pending.insert(
            peer,
            PendingEntry {
                name: DISCOVERY_PHONE_NAME.into(),
                expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
                comparison_code: Some("123 456".into()),
                attempt_id: Some(attempt),
                phone_address: Some(Ipv4Addr::new(192, 168, 1, 42)),
                owner_approved: false,
            },
        );
        let state = Arc::new(Mutex::new(inner));
        let pending = pair_status_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            7,
            peer,
            serde_json::json!({"op":"pair_status", "session_id":attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&pending).unwrap()["data"]["state"],
            "pending"
        );
        let stale = pair_status_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            7,
            peer,
            serde_json::json!({"op":"pair_status", "session_id":other_attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&stale).unwrap()["ok"],
            false
        );
    }

    #[test]
    fn abandoned_pairing_consumes_only_its_own_window() {
        let peer = KeyPin::from([14; 32]);
        let attempt = WireUuid(uuid::Uuid::new_v4());
        let stale = WireUuid(uuid::Uuid::new_v4());
        let state = Mutex::new(Inner {
            state: PhoneAccessState::Running,
            generation: 1,
            discovery: Some(DiscoveryWindow {
                expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
                bound_peer: Some(peer),
                attempt_id: Some(attempt),
            }),
            ..Inner::default()
        });
        for (session_id, still_open) in [(stale, true), (attempt, false)] {
            drop(DiscoveryClaim {
                state: &state,
                generation: 1,
                peer,
                session_id,
                delivered: false,
            });
            assert_eq!(state.lock().unwrap().discovery.is_some(), still_open);
        }
    }

    #[test]
    fn owner_approval_is_provisional_until_phone_finishes_same_attempt() {
        let directory = scratch_directory("discovery-finish");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let peer = KeyPin::from([13; 32]);
        let attempt = WireUuid(uuid::Uuid::new_v4());
        let mut inner = Inner::default();
        inner.state = PhoneAccessState::Running;
        inner.generation = 1;
        inner.workbench = Some(Arc::clone(&workbench));
        inner.discovery = Some(DiscoveryWindow {
            expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
            bound_peer: Some(peer),
            attempt_id: Some(attempt),
        });
        inner.pending.insert(
            peer,
            PendingEntry {
                name: DISCOVERY_PHONE_NAME.into(),
                expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
                comparison_code: Some("123 456".into()),
                attempt_id: Some(attempt),
                phone_address: None,
                owner_approved: false,
            },
        );
        let state = Arc::new(Mutex::new(inner));
        let access = PhoneAccess {
            inner: Arc::clone(&state),
            lifecycle: Mutex::new(()),
        };
        let attempt_text = attempt.to_string();
        let snapshot = access
            .approve_with_attempt(peer, Some(&attempt_text))
            .unwrap();
        assert!(snapshot.pending.is_empty());
        assert!(snapshot.pairing_open);
        assert!(state.lock().unwrap().paired.is_empty());
        let ready = pair_status_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            1,
            peer,
            serde_json::json!({"op":"pair_status", "session_id":attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&ready).unwrap()["data"]["state"],
            "ready"
        );

        let invalid_name = pair_finish_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            1,
            peer,
            serde_json::json!({"op":"pair_finish", "session_id":attempt, "name":"Pixel\nApprove"}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&invalid_name).unwrap()["ok"],
            false
        );
        assert!(state.lock().unwrap().paired.is_empty());
        let approved = pair_finish_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            1,
            peer,
            serde_json::json!({"op":"pair_finish", "session_id":attempt, "name":"Living room Pixel"}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&approved).unwrap()["data"]["state"],
            "approved"
        );
        assert_eq!(load_paired(&directory).unwrap()[&peer].name, "Living room Pixel");
        // A lost final reply is recoverable after the host reloads its trusted device file.
        let restarted = Arc::new(Mutex::new(Inner {
            paired: load_paired(&directory).unwrap(),
            generation: 2,
            state: PhoneAccessState::Running,
            ..Inner::default()
        }));
        let replay = pair_finish_request(
            &restarted,
            &Arc::new(AtomicBool::new(false)),
            2,
            peer,
            serde_json::json!({"op":"pair_finish", "session_id":attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&replay).unwrap()["data"]["state"],
            "approved"
        );

        drop(access);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn phone_cancellation_requires_the_current_attempt_and_never_revokes_a_grant() {
        let peer = KeyPin::from([14; 32]);
        let attempt = WireUuid(uuid::Uuid::new_v4());
        let stale_attempt = WireUuid(uuid::Uuid::new_v4());
        let prior_finish = WireUuid(uuid::Uuid::new_v4());
        let mut inner = Inner::default();
        inner.state = PhoneAccessState::Running;
        inner.generation = 1;
        inner.paired.insert(
            peer,
            PairedEntry {
                name: DISCOVERY_PHONE_NAME.into(),
                phone_address: None,
                finished_attempt: Some(prior_finish),
            },
        );
        inner.discovery = Some(DiscoveryWindow {
            expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
            bound_peer: Some(peer),
            attempt_id: Some(attempt),
        });
        inner.pending.insert(
            peer,
            PendingEntry {
                name: DISCOVERY_PHONE_NAME.into(),
                expires_at: Instant::now() + DISCOVERY_PAIRING_LIFETIME,
                comparison_code: Some("123 456".into()),
                attempt_id: Some(attempt),
                phone_address: None,
                owner_approved: true,
            },
        );
        let state = Arc::new(Mutex::new(inner));
        let denied = pair_cancel_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            1,
            peer,
            serde_json::json!({"op":"pair_cancel", "session_id":stale_attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&denied).unwrap()["ok"],
            false
        );
        assert!(state.lock().unwrap().pending.contains_key(&peer));
        let cancelled = pair_cancel_request(
            &state,
            &Arc::new(AtomicBool::new(false)),
            1,
            peer,
            serde_json::json!({"op":"pair_cancel", "session_id":attempt}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&cancelled).unwrap()["data"]["state"],
            "cancelled"
        );
        let inner = state.lock().unwrap();
        assert!(inner.pending.is_empty());
        assert!(inner.discovery.is_none());
        assert!(inner.finished_pairing(peer, prior_finish));
    }

    #[test]
    fn invitation_token_verification_requires_lowercase_hex_wire_text() {
        let token = "a".repeat(INVITE_TOKEN_TEXT_BYTES);
        let mut mac_key = [0; INVITE_TOKEN_BYTES];
        SystemRandom::new().fill(&mut mac_key).unwrap();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut secret_tag = [0; INVITE_TOKEN_BYTES];
        secret_tag.copy_from_slice(hmac::sign(&key, token.as_bytes()).as_ref());
        let invite = Invitation {
            mac_key,
            secret_tag,
            expires_at: Instant::now() + INVITE_LIFETIME,
            bound_peer: None,
        };

        assert!(is_lower_hex_token(&token));
        assert!(!is_lower_hex_token(&"A".repeat(INVITE_TOKEN_TEXT_BYTES)));
        assert!(!is_lower_hex_token(&"g".repeat(INVITE_TOKEN_TEXT_BYTES)));
        assert!(invitation_token_matches(&invite, &token));
        assert!(!invitation_token_matches(
            &invite,
            &"A".repeat(INVITE_TOKEN_TEXT_BYTES)
        ));
        assert!(!invitation_token_matches(
            &invite,
            &"g".repeat(INVITE_TOKEN_TEXT_BYTES)
        ));
        assert!(!invitation_token_matches(
            &invite,
            &token[..token.len() - 1]
        ));
        assert!(!invitation_token_matches(
            &invite,
            &format!("{}b", &token[..token.len() - 1])
        ));
    }

    #[test]
    fn listener_accepts_only_the_selected_phone_source() {
        let allowed = Ipv4Addr::new(192, 168, 1, 42);
        assert!(source_matches(SocketAddr::from((allowed, 51_234)), allowed));
        assert!(!source_matches(
            SocketAddr::from((Ipv4Addr::new(192, 168, 1, 43), 51_234)),
            allowed
        ));
        assert!(!source_matches(
            SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 51_234)),
            allowed
        ));
    }

    #[test]
    fn bind_interface_subnet_requires_a_real_contiguous_private_mask() {
        let bind = Ipv4Addr::new(192, 168, 1, 10);
        let subnet = subnet_for_bind_interface(
            bind,
            [
                (bind, Ipv4Addr::new(255, 255, 255, 0)),
                (
                    Ipv4Addr::new(192, 168, 1, 11),
                    Ipv4Addr::new(255, 255, 255, 0),
                ),
            ],
        )
        .unwrap();
        assert!(subnet.contains(Ipv4Addr::new(192, 168, 1, 42)));
        assert!(!subnet.contains(Ipv4Addr::new(192, 168, 2, 42)));
        assert!(subnet_for_bind_interface(bind, [(bind, Ipv4Addr::new(255, 0, 255, 0))]).is_none());
        assert!(subnet_for_bind_interface(bind, [(bind, Ipv4Addr::UNSPECIFIED)]).is_none());
        assert!(
            subnet_for_bind_interface(
                bind,
                [(
                    Ipv4Addr::new(192, 168, 1, 11),
                    Ipv4Addr::new(255, 255, 255, 0)
                )]
            )
            .is_none()
        );
    }

    #[test]
    fn suggested_phone_address_uses_unicast_route_instead_of_multicast_adapter() {
        let hotspot = Ipv4Addr::new(10, 189, 36, 165);
        let virtual_adapter = Ipv4Addr::new(192, 168, 137, 1);
        let interfaces = [
            (virtual_adapter, Ipv4Addr::new(255, 255, 255, 0)),
            (hotspot, Ipv4Addr::new(255, 255, 255, 0)),
        ];
        assert_eq!(
            suggested_address_from_interfaces(None, Some(hotspot), interfaces),
            Some(hotspot)
        );
        assert_eq!(
            suggested_address_from_interfaces(None, Some(Ipv4Addr::new(10, 0, 0, 1)), interfaces),
            None
        );
        assert_eq!(suggested_address_from_interfaces(None, None, interfaces), None);
    }

    #[test]
    fn known_phone_selects_only_its_directly_attached_usable_subnet() {
        let hotspot = Ipv4Addr::new(10, 189, 36, 165);
        let virtual_adapter = Ipv4Addr::new(192, 168, 137, 1);
        let interfaces = [
            (virtual_adapter, Ipv4Addr::new(255, 255, 255, 0)),
            (hotspot, Ipv4Addr::new(255, 255, 255, 0)),
        ];
        assert_eq!(
            suggested_address_from_interfaces(
                Some(Ipv4Addr::new(10, 189, 36, 1)),
                Some(virtual_adapter),
                interfaces,
            ),
            Some(hotspot)
        );
        assert_eq!(
            suggested_address_from_interfaces(Some(hotspot), Some(hotspot), interfaces),
            None
        );
        assert_eq!(
            suggested_address_from_interfaces(
                Some(Ipv4Addr::new(10, 189, 36, 255)),
                Some(hotspot),
                interfaces,
            ),
            None
        );
        assert_eq!(
            suggested_address_from_interfaces(
                None,
                None,
                [(hotspot, Ipv4Addr::new(255, 255, 255, 0))]
            ),
            Some(hotspot)
        );
    }

    #[test]
    fn dhcp_source_uses_paired_tls_even_while_enrollment_is_active() {
        let host = Arc::new(DeviceIdentity::ephemeral());
        let paired_phone = Arc::new(DeviceIdentity::ephemeral());
        let unpaired_phone = Arc::new(DeviceIdentity::ephemeral());
        let state = Arc::new(Mutex::new(Inner::default()));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.invite = Some(test_invitation());
            inner.paired.insert(
                paired_phone.pin(),
                PairedEntry {
                    name: "paired".into(),
                    finished_attempt: None,
                    phone_address: Some(Ipv4Addr::new(192, 168, 1, 42)),
                },
            );
        }
        let paired_config = server_config(&host, Arc::downgrade(&state), false).unwrap();
        let enrollment_config = server_config(&host, Arc::downgrade(&state), true).unwrap();
        let paired_phone_config = client_config(&paired_phone, host.pin());
        let unpaired_phone_config = client_config(&unpaired_phone, host.pin());
        let subnet = subnet_for_bind_interface(
            Ipv4Addr::new(192, 168, 1, 10),
            [(
                Ipv4Addr::new(192, 168, 1, 10),
                Ipv4Addr::new(255, 255, 255, 0),
            )],
        )
        .unwrap();

        let dhcp_config = listener_config_for_source(
            SocketAddr::from((Ipv4Addr::new(192, 168, 1, 87), 51_234)),
            Some(Ipv4Addr::new(192, 168, 1, 42)),
            subnet,
            &paired_config,
            &enrollment_config,
        )
        .unwrap();
        assert!(tls_handshake_succeeds(
            Arc::clone(&dhcp_config),
            Arc::clone(&paired_phone_config)
        ));
        assert!(!tls_handshake_succeeds(dhcp_config, unpaired_phone_config));

        let selected_config = listener_config_for_source(
            SocketAddr::from((Ipv4Addr::new(192, 168, 1, 42), 51_234)),
            Some(Ipv4Addr::new(192, 168, 1, 42)),
            subnet,
            &paired_config,
            &enrollment_config,
        )
        .unwrap();
        assert!(tls_handshake_succeeds(
            selected_config,
            client_config(&unpaired_phone, host.pin())
        ));

        assert!(
            listener_config_for_source(
                SocketAddr::from((Ipv4Addr::new(192, 168, 2, 87), 51_234)),
                Some(Ipv4Addr::new(192, 168, 1, 42)),
                subnet,
                &paired_config,
                &enrollment_config,
            )
            .is_none()
        );
    }

    #[test]
    fn stale_paired_credential_is_refused_on_a_new_same_subnet_source() {
        let host = Arc::new(DeviceIdentity::ephemeral());
        let stale = Arc::new(DeviceIdentity::ephemeral());
        let current = Arc::new(DeviceIdentity::ephemeral());
        let state = Arc::new(Mutex::new(Inner::default()));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.paired.insert(
                current.pin(),
                PairedEntry {
                    name: "current".into(),
                    finished_attempt: None,
                    phone_address: None,
                },
            );
        }
        let paired_config = server_config(&host, Arc::downgrade(&state), false).unwrap();
        let enrollment_config = server_config(&host, Arc::downgrade(&state), true).unwrap();
        let subnet = subnet_for_bind_interface(
            Ipv4Addr::new(192, 168, 1, 10),
            [(
                Ipv4Addr::new(192, 168, 1, 10),
                Ipv4Addr::new(255, 255, 255, 0),
            )],
        )
        .unwrap();
        let config = listener_config_for_source(
            SocketAddr::from((Ipv4Addr::new(192, 168, 1, 87), 51_234)),
            Some(Ipv4Addr::new(192, 168, 1, 42)),
            subnet,
            &paired_config,
            &enrollment_config,
        )
        .unwrap();
        assert!(!tls_handshake_succeeds(
            config,
            client_config(&stale, host.pin())
        ));
    }

    #[test]
    fn listener_idle_expiry_uses_authorized_activity_only() {
        let now = Instant::now();
        let mut inner = Inner::default();
        inner.last_authorized_activity = Some(now - PHONE_IDLE_TIMEOUT);
        assert!(idle_expired(&inner, now));
        inner.last_authorized_activity = Some(now);
        assert!(!idle_expired(&inner, now));
        inner.last_authorized_activity = None;
        assert!(!idle_expired(&inner, now));
    }

    #[test]
    fn stopping_phone_access_cancels_the_active_request_without_waiting_for_dispatch() {
        let peer = KeyPin::from([3; 32]);
        let cancellation = Cancellation::new();
        let mut inner = Inner::default();
        inner.state = PhoneAccessState::Running;
        inner.active_peer = Some(peer);
        inner.active_cancellation = Some(cancellation.clone());

        stop_locked(&mut inner);

        assert!(cancellation.is_cancelled());
        assert_eq!(inner.active_peer, None);
        assert!(inner.active_cancellation.is_none());
    }

    #[test]
    fn phone_large_upload_requires_a_current_grant_and_exclusive_slot() {
        let peer = KeyPin::from([5; 32]);
        let state = Mutex::new(Inner::default());
        let stop = AtomicBool::new(false);
        let mut first = ConnectionSlot { state: &state, uploading: false };
        let mut second = ConnectionSlot { state: &state, uploading: false };
        assert!(!first.admit_upload(&stop, 3, peer, 12));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 3;
            inner.active_connections = 2;
            inner.paired.insert(peer, PairedEntry {
                name: "test phone".into(),
                phone_address: None,
                finished_attempt: None,
            });
            inner.admission_leases.insert(peer, 11);
        }
        assert!(!first.admit_upload(&stop, 3, peer, 11));
        assert!(first.admit_upload(&stop, 3, peer, 12));
        assert!(!second.admit_upload(&stop, 3, peer, 12));
        drop(first);
        assert!(second.admit_upload(&stop, 3, peer, 12));
        state.lock().unwrap().admission_leases.remove(&peer);
        assert!(!second.admit_upload(&stop, 3, peer, 12));
    }

    #[test]
    fn phone_admission_guard_holds_state_lock_until_commit_scope_ends() {
        let peer = KeyPin::from([5; 32]);
        let state = Arc::new(Mutex::new(Inner::default()));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 3;
            inner.paired.insert(
                peer,
                PairedEntry {
                    name: "bedside".into(),
                    phone_address: None,
                    finished_attempt: None,
                },
            );
            inner.admission_leases.insert(peer, 11);
        }
        let admission = PhoneAdmission {
            state: Arc::clone(&state),
            stop,
            generation: 3,
            peer,
            lease: 11,
        };
        let guard = admission.acquire().unwrap();
        assert!(matches!(
            state.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        drop(guard);
        assert!(state.try_lock().is_ok());
    }

    #[test]
    fn remembered_access_stays_idle_on_trusted_network_and_refuses_a_changed_route_at_commit() {
        let peer = KeyPin::from([7; 32]);
        let allowed = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&allowed);
        let state = Arc::new(Mutex::new(Inner::default()));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.address = Some(Ipv4Addr::new(192, 168, 1, 7));
            inner.trusted_route = Some(Arc::new(move |_| flag.load(Ordering::Acquire)));
            inner.last_authorized_activity = Some(Instant::now() - PHONE_IDLE_TIMEOUT);
            inner.paired.insert(peer, PairedEntry {
                name: "Phone".into(), phone_address: None, finished_attempt: None,
            });
            inner.admission_leases.insert(peer, 1);
            assert!(!idle_expired(&inner, Instant::now()));
        }
        let admission = PhoneAdmission { state, stop: Arc::new(AtomicBool::new(false)), generation: 0, peer, lease: 1 };
        assert!(admission.acquire().is_ok());
        allowed.store(false, Ordering::Release);
        assert!(admission.acquire().is_err());
    }

    #[test]
    fn shutdown_holds_lifecycle_until_old_listener_and_workers_are_joined() {
        const WAIT: Duration = Duration::from_secs(5);
        for listener in [true, false] {
            let access = PhoneAccess::default();
            let stop = Arc::new(AtomicBool::new(false));
            let (reached, shutdown_started) = std::sync::mpsc::channel();
            let (release, released) = std::sync::mpsc::channel();
            let resource_stop = Arc::clone(&stop);
            let resource = thread::spawn(move || {
                let deadline = Instant::now() + WAIT;
                while !resource_stop.load(Ordering::Acquire) && Instant::now() < deadline {
                    thread::yield_now();
                }
                if resource_stop.load(Ordering::Acquire) {
                    let _ = reached.send(());
                    let _ = released.recv_timeout(WAIT);
                }
            });
            {
                let mut inner = access.inner.lock().unwrap();
                inner.state = PhoneAccessState::Running;
                inner.stop = Some(stop);
                if listener {
                    inner.listener = Some(resource);
                } else {
                    inner.workers.push(resource);
                }
            }
            thread::scope(|scope| {
                let stopping = scope.spawn(|| access.stop());
                let signalled = shutdown_started.recv_timeout(WAIT).is_ok();
                let exclusive = matches!(
                    access.lifecycle.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                );
                // Release before asserting so the scoped shutdown thread can always finish.
                let _ = release.send(());
                stopping.join().unwrap().unwrap();
                assert!(signalled && exclusive);
            });
            assert_eq!(
                access.inner.lock().unwrap().state,
                PhoneAccessState::Stopped
            );
            assert!(access.lifecycle.try_lock().is_ok());
        }
    }

    #[test]
    fn rejected_authorized_request_does_not_refresh_idle_timer() {
        let directory = scratch_directory("idle-request");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let peer = KeyPin::from([9; 32]);
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(Inner::default()));
        let before = Instant::now() - Duration::from_secs(1);
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.workbench = Some(Arc::clone(&workbench));
            inner.paired.insert(
                peer,
                PairedEntry {
                    name: "bedside".into(),
                    finished_attempt: None,
                    phone_address: None,
                },
            );
            let lease = allocate_admission_lease(&mut inner);
            inner.admission_leases.insert(peer, lease);
            inner.last_authorized_activity = Some(before);
        }

        let response = dispatch_request(
            &state,
            &stop,
            1,
            peer,
            SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            u64::MAX,
            serde_json::json!({"op":"unsupported"}),
        );

        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&response).unwrap()["ok"],
            false
        );
        assert_eq!(state.lock().unwrap().last_authorized_activity, Some(before));

        let access = PhoneAccess {
            inner: Arc::clone(&state),
            lifecycle: Mutex::new(()),
        };
        drop(access);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn expired_pending_devices_release_the_single_use_invitation() {
        let pin = KeyPin::from([4; 32]);
        let token = "a".repeat(INVITE_TOKEN_TEXT_BYTES);
        let mut mac_key = [0; INVITE_TOKEN_BYTES];
        SystemRandom::new().fill(&mut mac_key).unwrap();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut secret_tag = [0; INVITE_TOKEN_BYTES];
        secret_tag.copy_from_slice(hmac::sign(&key, token.as_bytes()).as_ref());
        let mut inner = Inner::default();
        inner.pending.insert(
            pin,
            PendingEntry {
                name: "bedside".into(),
                expires_at: Instant::now() - Duration::from_secs(1),
                comparison_code: None,
                attempt_id: None,
                phone_address: None,
                owner_approved: false,
            },
        );
        inner.invite = Some(Invitation {
            mac_key,
            secret_tag,
            expires_at: Instant::now() + INVITE_LIFETIME,
            bound_peer: Some(pin),
        });

        expire_pending(&mut inner);

        assert!(inner.pending.is_empty());
        assert!(inner.invite.is_none());
    }

    #[test]
    fn paired_devices_round_trip_through_the_owner_only_store() {
        let directory = scratch_directory("persist");
        let pin = KeyPin::from([8; 32]);
        let state = Arc::new(Mutex::new(Inner::default()));
        state.lock().unwrap().paired.insert(
            pin,
            PairedEntry {
                name: "bedside".into(),
                finished_attempt: None,
                phone_address: Some(Ipv4Addr::new(192, 168, 1, 42)),
            },
        );

        let paired = state.lock().unwrap().paired.clone();
        persist_devices(&directory, &paired).unwrap();
        let loaded = load_paired(&directory).unwrap();
        assert_eq!(
            loaded.get(&pin).map(|entry| entry.name.as_str()),
            Some("bedside")
        );
        assert_eq!(
            loaded.get(&pin).and_then(|entry| entry.phone_address),
            Some(Ipv4Addr::new(192, 168, 1, 42))
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn old_paired_devices_without_a_phone_address_still_load() {
        let directory = scratch_directory("persist-old");
        let pin = KeyPin::from([7; 32]);
        let mut state = serde_json::to_value(PersistedState {
            version: PERSISTED_VERSION,
            devices: vec![PersistedDevice {
                pin,
                name: "bedside".into(),
                finished_attempt: None,
                phone_address: None,
            }],
        })
        .unwrap();
        state["devices"][0]
            .as_object_mut()
            .unwrap()
            .remove("phone_address");
        std::fs::write(
            directory.join(PERSISTED_FILE),
            serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();

        let loaded = load_paired(&directory).unwrap();
        assert_eq!(loaded.get(&pin).and_then(|entry| entry.phone_address), None);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn unsafe_persisted_device_labels_are_replaced_without_rejecting_the_grant() {
        let directory = scratch_directory("persist-unsafe-label");
        let pin = KeyPin::from([6; 32]);
        let state = PersistedState {
            version: PERSISTED_VERSION,
            devices: vec![PersistedDevice {
                pin,
                name: "phone\u{202E}evil".into(),
                finished_attempt: None,
                phone_address: None,
            }],
        };
        std::fs::write(
            directory.join(PERSISTED_FILE),
            serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();

        let loaded = load_paired(&directory).unwrap();
        assert_eq!(
            loaded.get(&pin).map(|entry| entry.name.as_str()),
            Some("Paired device")
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn successful_mtls_request_is_refused_after_revocation() {
        let directory = scratch_directory("transport");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let host = Arc::new(DeviceIdentity::ephemeral());
        let client = Arc::new(DeviceIdentity::ephemeral());
        let state = Arc::new(Mutex::new(Inner::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let token = "a".repeat(INVITE_TOKEN_TEXT_BYTES);
        let mut mac_key = [0; INVITE_TOKEN_BYTES];
        SystemRandom::new().fill(&mut mac_key).unwrap();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut secret_tag = [0; INVITE_TOKEN_BYTES];
        secret_tag.copy_from_slice(hmac::sign(&key, token.as_bytes()).as_ref());
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.identity = Some(Arc::clone(&host));
            inner.workbench = Some(Arc::clone(&workbench));
            inner.stop = Some(Arc::clone(&stop));
            inner.invite = Some(Invitation {
                mac_key,
                secret_tag,
                expires_at: Instant::now() + INVITE_LIFETIME,
                bound_peer: None,
            });
        }
        let server = server_config(&host, Arc::downgrade(&state), true).unwrap();
        let client_config = client_config(&client, host.pin());

        let pending = request_once(
            Arc::clone(&server),
            Arc::clone(&client_config),
            Arc::clone(&state),
            Arc::clone(&stop),
            serde_json::json!({"op":"pair","token":token,"name":"bedside"}),
        );
        assert_eq!(pending["ok"], true);
        assert_eq!(pending["data"]["state"], "pending");

        let access = PhoneAccess {
            inner: Arc::clone(&state),
            lifecycle: Mutex::new(()),
        };
        access.approve(client.pin()).unwrap();
        let catalog = request_once(
            Arc::clone(&server),
            Arc::clone(&client_config),
            Arc::clone(&state),
            Arc::clone(&stop),
            serde_json::json!({"op":"catalog"}),
        );
        assert_eq!(catalog["ok"], true);
        assert_eq!(
            catalog["data"].get("computer_name"),
            Some(&serde_json::json!(computer_name()))
        );

        access.revoke(&workbench, client.pin()).unwrap();
        assert!(!tls_handshake_succeeds(server, Arc::clone(&client_config)));
        let denied = dispatch_request(
            &state,
            &stop,
            1,
            client.pin(),
            SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            u64::MAX,
            serde_json::json!({"op":"catalog"}),
        );
        let denied: serde_json::Value = serde_json::from_slice(&denied).unwrap();
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["error"], "phone is not admitted");

        drop(access);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn known_phone_lost_its_saved_computer_and_pairs_again_only_with_fresh_approval() {
        use crate::collaboration::pairing::NonceCommitment;

        let directory = scratch_directory("pair-again");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let host = Arc::new(DeviceIdentity::ephemeral());
        let phone = DeviceIdentity::ephemeral();
        let peer = phone.pin();
        let previous = WireUuid(uuid::Uuid::new_v4());
        let stop = Arc::new(AtomicBool::new(false));
        let access = PhoneAccess::default();
        {
            let mut inner = access.inner.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.identity = Some(Arc::clone(&host));
            inner.workbench = Some(Arc::clone(&workbench));
            inner.stop = Some(Arc::clone(&stop));
            inner.paired.insert(
                peer,
                PairedEntry {
                    name: "My phone".into(),
                    phone_address: None,
                    finished_attempt: Some(previous),
                },
            );
            let lease = allocate_admission_lease(&mut inner);
            inner.admission_leases.insert(peer, lease);
        }
        let server = server_config(&host, Arc::downgrade(&access.inner), true).unwrap();
        let client = client_config(&phone, host.pin());
        let finish = |attempt: &str| {
            request_once(
                Arc::clone(&server),
                Arc::clone(&client),
                Arc::clone(&access.inner),
                Arc::clone(&stop),
                serde_json::json!({"op": "pair_finish", "session_id": attempt}),
            )
        };
        let begin = || {
            let nonce = Nonce::random().unwrap();
            with_client(
                Arc::clone(&server),
                Arc::clone(&client),
                Arc::clone(&access.inner),
                Arc::clone(&stop),
                |tls, socket| {
                    let offer = client_exchange(tls, socket, serde_json::json!({
                        "op": "pair_begin_v2", "commit": NonceCommitment::of(&nonce),
                    }));
                    if offer["ok"] == true {
                        let pending = client_exchange(tls, socket, serde_json::json!({
                            "op": "pair_reveal", "guest_nonce": nonce,
                        }));
                        assert_eq!(pending["data"]["state"], "pending");
                    }
                    offer
                },
            )
        };
        assert_eq!(begin()["error"], "discovery pairing is not open");
        access.open_discovery_pairing().unwrap();
        let offer = begin();
        let attempt = offer["data"]["session_id"].as_str().unwrap();
        let snapshot = access.status(&workbench).unwrap();
        assert!(snapshot.pending[0].comparison_code.is_some());
        assert_eq!(finish(attempt)["ok"], false);
        let previous = previous.to_string();
        assert!(access.approve_with_attempt(peer, Some(&previous)).is_err());
        access.approve_with_attempt(peer, Some(attempt)).unwrap();
        assert_eq!(finish(attempt)["data"]["state"], "approved");
        let saved = load_paired(&directory).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[&peer].name, "My phone");
        assert_eq!(
            saved[&peer].finished_attempt,
            Some(WireUuid::parse(attempt).unwrap())
        );
        assert_eq!(finish(&previous)["ok"], false);

        access.open_discovery_pairing().unwrap();
        let offer = begin();
        let withdrawn = offer["data"]["session_id"].as_str().unwrap();
        access.approve_with_attempt(peer, Some(withdrawn)).unwrap();
        access.revoke(&workbench, peer).unwrap();
        assert!(!tls_handshake_succeeds(server, client));
        let inner = access.inner.lock().unwrap();
        assert!(inner.discovery.is_none());
        assert!(inner.pending.is_empty());
        assert!(load_paired(&directory).unwrap().is_empty());
        drop(inner);

        drop(access);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn phone_unpair_withdraws_only_the_current_tls_peer_and_acknowledges_the_last_removal() {
        let directory = scratch_directory("self-unpair");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let host = DeviceIdentity::ephemeral();
        let first = DeviceIdentity::ephemeral();
        let second = DeviceIdentity::ephemeral();
        let state = Arc::new(Mutex::new(Inner::default()));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut inner = state.lock().unwrap();
            inner.generation = 1;
            inner.state = PhoneAccessState::Running;
            inner.workbench = Some(Arc::clone(&workbench));
            inner.stop = Some(Arc::clone(&stop));
            for (phone, name) in [(&first, "First"), (&second, "Second")] {
                inner.paired.insert(
                    phone.pin(),
                    PairedEntry {
                        name: name.into(),
                        phone_address: None,
                        finished_attempt: None,
                    },
                );
                let lease = allocate_admission_lease(&mut inner);
                inner.admission_leases.insert(phone.pin(), lease);
            }
            persist_devices(&directory, &inner.paired).unwrap();
        }
        let server = server_config(&host, Arc::downgrade(&state), false).unwrap();
        let send = |phone: &DeviceIdentity, request| {
            request_once(
                Arc::clone(&server),
                client_config(phone, host.pin()),
                Arc::clone(&state),
                Arc::clone(&stop),
                request,
            )
        };
        let unpair = serde_json::json!({"op":"unpair"});
        let ack = serde_json::json!({"ok":true, "data":{"unpaired":true}});
        let targeted = send(&first, serde_json::json!({"op":"unpair", "pin":second.pin()}));
        assert_eq!(targeted["ok"], false);
        let earlier_handshake = {
            let mut inner = state.lock().unwrap();
            let boundary = inner.next_admission_lease;
            let replacement = allocate_admission_lease(&mut inner);
            inner.admission_leases.insert(first.pin(), replacement);
            boundary
        };
        let stale = unpair_authenticated_phone(
            &state, &stop, 1, first.pin(), earlier_handshake, unpair.clone(),
        );
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&stale).unwrap()["ok"], false);
        let read_on_old_connection = dispatch_request(
            &state, &stop, 1, first.pin(), SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            earlier_handshake, serde_json::json!({"op": "catalog"}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&read_on_old_connection).unwrap()["error"],
            "phone is not admitted",
        );
        assert_eq!(load_paired(&directory).unwrap().len(), 2);

        assert_eq!(send(&first, unpair.clone()), ack);
        let remaining = load_paired(&directory).unwrap();
        assert_eq!(remaining.len(), 1);
        assert!(remaining.contains_key(&second.pin()));
        assert!(!tls_handshake_succeeds(
            Arc::clone(&server),
            client_config(&first, host.pin())
        ));
        assert_eq!(send(&second, serde_json::json!({"op":"catalog"}))["ok"], true);
        assert_eq!(send(&second, unpair), ack);
        assert!(load_paired(&directory).unwrap().is_empty());
        assert!(stop.load(Ordering::Acquire));
        assert_eq!(state.lock().unwrap().state, PhoneAccessState::Stopped);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_revocation_denies_key_across_listener_reload_until_retry() {
        let directory = scratch_directory("revoke-failure");
        let workbench = Arc::new(Workbench::new(directory.to_str().unwrap()).unwrap());
        let pin = KeyPin::from([0x42; 32]);
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(Inner::default()));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
            inner.workbench = Some(Arc::clone(&workbench));
            inner.stop = Some(Arc::clone(&stop));
            inner.paired.insert(
                pin,
                PairedEntry {
                    name: "bedside".into(),
                    phone_address: None,
                    finished_attempt: None,
                },
            );
            inner.admission_leases.insert(pin, 1);
        }
        let access = PhoneAccess {
            inner: Arc::clone(&state),
            lifecycle: Mutex::new(()),
        };
        // An existing directory at the fixed file name makes publication fail before rename.
        std::fs::create_dir(directory.join(PERSISTED_FILE)).unwrap();
        let result = unpair_authenticated_phone(
            &state, &stop, 1, pin, 2, serde_json::json!({"op":"unpair"}),
        );
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&result).unwrap()["ok"], false);
        assert!(access.revoke(&workbench, pin).is_err());
        {
            let inner = state.lock().unwrap();
            assert!(inner.paired.contains_key(&pin)); // Still listed so removal can be retried.
            assert!(inner.revocation_pending.contains_key(&pin));
            assert!(!is_admitted(&inner, &stop, 1, pin, 1));
        }
        let verifier = LivePhoneKeys {
            state: Arc::downgrade(&state),
            allow_enrollment: true,
        };
        assert!(!tls::AdmittedKeys::admits(&verifier, &pin));

        std::fs::remove_dir(directory.join(PERSISTED_FILE)).unwrap();
        let original = state.lock().unwrap().paired.clone();
        persist_devices(&directory, &original).unwrap();
        access.stop().unwrap();
        {
            let mut inner = state.lock().unwrap();
            inner.paired = load_paired(&directory).unwrap();
            assert!(inner.revocation_pending.contains_key(&pin));
            inner.state = PhoneAccessState::Running;
            inner.generation = 3;
            inner.stop = Some(Arc::new(AtomicBool::new(false)));
        }
        assert!(!tls::AdmittedKeys::admits(&verifier, &pin));
        access.revoke(&workbench, pin).unwrap();
        assert!(!load_paired(&directory).unwrap().contains_key(&pin));
        assert!(!state.lock().unwrap().revocation_pending.contains_key(&pin));

        // A final directory-sync error may instead occur after the renamed file is visible.
        // The key must still appear for retry until another durable write succeeds.
        state
            .lock()
            .unwrap()
            .revocation_pending
            .insert(pin, original.get(&pin).unwrap().clone());
        assert_eq!(access.status(&workbench).unwrap().paired.len(), 1);
        access.revoke(&workbench, pin).unwrap();
        assert!(state.lock().unwrap().revocation_pending.is_empty());
        drop(access);
        workbench.close().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn unpaired_key_is_rejected_during_the_tls_handshake() {
        let host = Arc::new(DeviceIdentity::ephemeral());
        let client = Arc::new(DeviceIdentity::ephemeral());
        let state = Arc::new(Mutex::new(Inner::default()));
        {
            let mut inner = state.lock().unwrap();
            inner.state = PhoneAccessState::Running;
            inner.generation = 1;
        }
        let server = server_config(&host, Arc::downgrade(&state), false).unwrap();
        let client_config = client_config(&client, host.pin());
        assert!(!tls_handshake_succeeds(server, client_config));
    }

    fn client_config(identity: &DeviceIdentity, host: KeyPin) -> Arc<ClientConfig> {
        let config = tls::guest_config(identity, tls::HostKeyExpectation::Pinned(host)).unwrap();
        let mut config = Arc::try_unwrap(config).unwrap();
        config.alpn_protocols = vec![transport::ALPN.to_vec()];
        Arc::new(config)
    }

    fn test_invitation() -> Invitation {
        let mut mac_key = [0; INVITE_TOKEN_BYTES];
        SystemRandom::new().fill(&mut mac_key).unwrap();
        let token = "a".repeat(INVITE_TOKEN_TEXT_BYTES);
        let key = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut secret_tag = [0; INVITE_TOKEN_BYTES];
        secret_tag.copy_from_slice(hmac::sign(&key, token.as_bytes()).as_ref());
        Invitation {
            mac_key,
            secret_tag,
            expires_at: Instant::now() + INVITE_LIFETIME,
            bound_peer: None,
        }
    }

    fn request_once(
        server_config: Arc<rustls::ServerConfig>,
        client_config: Arc<ClientConfig>,
        state: Arc<Mutex<Inner>>,
        stop: Arc<AtomicBool>,
        request: serde_json::Value,
    ) -> serde_json::Value {
        with_client(server_config, client_config, state, stop, |tls, socket| {
            client_exchange(tls, socket, request)
        })
    }

    fn with_client<T>(
        server_config: Arc<rustls::ServerConfig>,
        client_config: Arc<ClientConfig>,
        state: Arc<Mutex<Inner>>,
        stop: Arc<AtomicBool>,
        exchange: impl FnOnce(&mut ClientConnection, &mut TcpStream) -> T,
    ) -> T {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server_thread = std::thread::spawn(move || {
            let (socket, source) = listener.accept().unwrap();
            handle_connection(socket, source, server_config, state, stop, 1);
        });

        let mut socket = TcpStream::connect(address).unwrap();
        let mut connection = ClientConnection::new(client_config, tls::server_name()).unwrap();
        while connection.is_handshaking() {
            connection.complete_io(&mut socket).unwrap();
        }
        let response = exchange(&mut connection, &mut socket);
        drop(socket);
        server_thread.join().unwrap();
        response
    }

    fn tls_handshake_succeeds(
        server_config: Arc<rustls::ServerConfig>,
        client_config: Arc<ClientConfig>,
    ) -> bool {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server_thread = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            transport::Connection::accept(socket, server_config).is_ok()
        });

        let mut socket = TcpStream::connect(address).unwrap();
        let mut connection = ClientConnection::new(client_config, tls::server_name()).unwrap();
        let mut client_completed = true;
        while connection.is_handshaking() {
            if connection.complete_io(&mut socket).is_err() {
                client_completed = false;
                break;
            }
        }
        let server_completed = server_thread.join().unwrap();
        client_completed && server_completed
    }

    fn client_exchange(
        connection: &mut ClientConnection,
        socket: &mut TcpStream,
        request: serde_json::Value,
    ) -> serde_json::Value {
        let body = serde_json::to_vec(&request).unwrap();
        let mut frame = (body.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&body);
        connection.writer().write_all(&frame).unwrap();
        while connection.wants_write() {
            connection.complete_io(socket).unwrap();
        }
        let mut prefix = [0; 4];
        read_client(connection, socket, &mut prefix);
        let size = u32::from_be_bytes(prefix) as usize;
        let mut response = vec![0; size];
        read_client(connection, socket, &mut response);
        serde_json::from_slice(&response).unwrap()
    }

    fn read_client(connection: &mut ClientConnection, socket: &mut TcpStream, buffer: &mut [u8]) {
        let mut offset = 0;
        while offset < buffer.len() {
            match connection.reader().read(&mut buffer[offset..]) {
                Ok(0) => panic!("phone server closed before its response"),
                Ok(read) => offset += read,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    connection.complete_io(socket).unwrap();
                }
                Err(error) => panic!("phone response read failed: {error}"),
            }
        }
    }
}
