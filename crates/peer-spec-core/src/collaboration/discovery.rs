//! Local-network discovery of LAN collaboration sessions (SPEC-009 `protocol.md` section 2.3,
//! REQ-018, decisions D6 and D7): DNS-SD service `_peerspec._tcp` over multicast DNS, implemented
//! with `mdns-sd` on its own `std` thread (no async runtime).
//!
//! A host advertises one session with [`Advertisement::start`] while Visible nearby is on; a guest
//! browses with [`Browser::start`] while its Join workflow is open. Neither is ever started at
//! launch, while Collaboration is disabled, or in the background. The caller owns the handle;
//! stopping or dropping it withdraws the advertisement or ends the search, and the library's one
//! thread is confirmed gone before `stop` returns. This module starts no thread of its own.
//!
//! What a listing carries is exactly the TXT record of `protocol.md` section 2.3 (`v`, `sid`, `n`,
//! `m`) plus the instance name (the session label) and the SRV port and address records (the
//! enrollment endpoint hints). No path, key pin, hash, repository name, secret, member or history
//! is ever put in an advertisement, and none is read from one. Every listing is **untrusted**: it
//! proves nothing about who advertises it and grants nothing. The guest chooses a listing, then
//! pairing (REQ-084) establishes identity over TLS; the `sid` only lets a guest match a remembered
//! host, and a pin is never taken from discovery.
//!
//! Foreign TXT records and DNS names are parsed strictly ([`TxtRecord::parse`],
//! [`SessionLabel::parse_instance`]): oversized, non-UTF-8, duplicate, unknown, missing or
//! malformed fields and unknown protocol majors make the listing ignored with a typed
//! [`IgnoreReason`]. Nothing here panics on peer input.
//!
//! Interfaces. [`InterfacePolicy`] decides which operating-system interfaces take part. The
//! default admits only non-loopback addresses that are private or link-local and whose interface
//! name does not look like a VPN, tunnel or virtual switch, so a VPN or a WAN-facing interface is
//! never used automatically; naming interfaces is the caller's explicit choice. `mdns-sd` binds
//! its multicast socket to all addresses and joins the multicast group on every interface when
//! its thread starts; this module disables all interfaces and enables only the admitted ones
//! before any query or announcement is made, so no packet leaves an unselected interface, but
//! the group join on unselected interfaces during that first instant is the library's.
//!
//! What cannot be known. [`NetworkStatus`] reports whether multicast could be joined on at least
//! one admitted interface; it distinguishes "no eligible interface" from "an interface was
//! eligible but the join failed" (no multicast route, permission or socket error). It cannot see a
//! firewall that silently drops inbound multicast (Windows Defender Firewall, a macOS Local
//! Network denial, an access point isolating clients): in that case the status is `Ready` and the
//! browser finds nothing. "Nothing found" and "blocked" are therefore different statuses only
//! where the operating system reports the failure; the invitation link is the fallback (REQ-018.4).
//! The library also collapses duplicate TXT keys (first wins, RFC 6763 section 6.4) before this
//! module sees them, so duplicate rejection applies to the entries given to [`TxtRecord::parse`].
//!
//! Dependency direction: depends on `mdns-sd`, `uuid` and the protocol scalars of
//! [`super::protocol`]; the future session runtime will depend on this module, never the reverse.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::num::NonZeroU16;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mdns_sd::{
    DaemonEvent, DaemonStatus, IfKind, IfPredicate, Receiver, RecvTimeoutError, ResolvedService,
    ScopedIp, ServiceDaemon, ServiceEvent, ServiceInfo,
};

use super::lifecycle::{
    CollaborationFailure, CollaborationGateError, CollaborationResource, RegisteredResource,
};
use super::protocol::hello::PROTOCOL_MAJOR;
use super::protocol::scalar::WireUuid;
use crate::Workbench;

/// The DNS-SD service type browsed and advertised.
pub const SERVICE_TYPE: &str = "_peerspec._tcp.local.";
/// What follows the instance label in a resolved service name.
const INSTANCE_SUFFIX: &str = "._peerspec._tcp.local.";

/// Longest label this module advertises: a DNS label is at most 63 bytes and four bytes stay
/// free for the ` (2)` suffix `mdns-sd` appends when two hosts claim one name.
pub const LABEL_MAX_BYTES: usize = 59;
/// Longest label accepted from a peer: the DNS label limit.
pub const FOREIGN_LABEL_MAX_BYTES: usize = 63;
/// Longest display identity (`n`) in bytes.
pub const DISPLAY_IDENTITY_MAX_BYTES: usize = 64;
/// Most listings the browser keeps; further new listings are refused until some are withdrawn.
pub const MAX_DISCOVERED_SESSIONS: usize = 64;
/// Most endpoints kept per listing.
pub const MAX_ENDPOINTS: usize = 8;
/// Most TXT entries read from one record.
pub const MAX_TXT_ENTRIES: usize = 8;
/// A TXT entry (`key=value`) is at most this long on the wire (RFC 6763 section 6.1).
const MAX_TXT_ENTRY_BYTES: usize = 255;
/// Most digits of the protocol major in `v`.
const MAJOR_MAX_DIGITS: usize = 5;
/// Most library events handled by one [`Browser::poll`].
const EVENTS_PER_POLL: usize = 128;
/// Most monitor events handled by one status refresh.
const MONITOR_EVENTS_PER_REFRESH: usize = 256;
/// Longest wait of one [`Browser::poll`]; longer requests are shortened to this.
pub const MAX_POLL_WAIT: Duration = Duration::from_secs(5);
/// How long a command barrier or a shutdown confirmation is awaited.
const DAEMON_REPLY_TIMEOUT: Duration = Duration::from_secs(3);
/// Longest library error text kept in a [`DiscoveryError`].
const DETAIL_MAX_BYTES: usize = 200;

const KEY_MAJOR: &str = "v";
const KEY_SESSION: &str = "sid";
const KEY_HOST: &str = "n";
const KEY_MODE: &str = "m";
const TXT_KEYS: [&str; 4] = [KEY_MAJOR, KEY_SESSION, KEY_HOST, KEY_MODE];

// ---------------------------------------------------------------------------------------------
// Bounded display text
// ---------------------------------------------------------------------------------------------

/// Why a label or display identity was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    /// Empty after removing what cannot be displayed.
    Empty,
    /// Longer than its bound in UTF-8 bytes.
    TooLong { limit: usize },
    /// Not in canonical form: control, bidirectional or invisible formatting characters, leading,
    /// trailing or repeated whitespace (and, for a label, `.` or `\`).
    NotCanonical,
}

impl fmt::Display for TextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("empty text"),
            Self::TooLong { limit } => write!(formatter, "text longer than {limit} bytes"),
            Self::NotCanonical => formatter.write_str("text is not in canonical form"),
        }
    }
}

impl std::error::Error for TextError {}

/// Characters never shown from a peer or a person: controls and the invisible, line-separating and
/// bidirectional formatting characters that can disguise a name.
fn is_undisplayable(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

/// The canonical form of `raw`: whitespace runs become one space, undisplayable characters are
/// dropped, trailing and leading whitespace is removed, `.` and `\` become `-` when
/// `label_rules` is set, and the text is cut at a character boundary to `max_bytes`.
fn canonical_text(raw: &str, max_bytes: usize, label_rules: bool) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for c in raw.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if is_undisplayable(c) {
            continue;
        }
        let c = if label_rules && matches!(c, '.' | '\\') {
            '-'
        } else {
            c
        };
        let needed = usize::from(pending_space) + c.len_utf8();
        if out.len() + needed > max_bytes {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(c);
    }
    out
}

/// Makes a person's or this installation's text canonical, cutting it to `max_bytes`.
fn sanitize_text(raw: &str, max_bytes: usize, label_rules: bool) -> Result<String, TextError> {
    let text = canonical_text(raw, max_bytes, label_rules);
    if text.is_empty() {
        Err(TextError::Empty)
    } else {
        Ok(text)
    }
}

/// Accepts a peer's text only when it is already canonical and within bounds.
fn parse_text(raw: &str, max_bytes: usize, label_rules: bool) -> Result<String, TextError> {
    if raw.len() > max_bytes {
        return Err(TextError::TooLong { limit: max_bytes });
    }
    let text = canonical_text(raw, max_bytes, label_rules);
    if text.is_empty() {
        Err(TextError::Empty)
    } else if text != raw {
        Err(TextError::NotCanonical)
    } else {
        Ok(text)
    }
}

/// The host-approved public label of a session: the DNS-SD instance name. It is a label for
/// people, never an identifier, and never trusted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionLabel(String);

impl SessionLabel {
    /// Makes `raw` a valid label: removes undisplayable characters, collapses whitespace, replaces
    /// `.` and `\` with `-` and cuts it to [`LABEL_MAX_BYTES`]. Fails only when nothing is left.
    pub fn sanitize(raw: &str) -> Result<Self, TextError> {
        sanitize_text(raw, LABEL_MAX_BYTES, true).map(Self)
    }

    /// Accepts the instance name of a foreign listing only if it is already canonical and at most
    /// [`FOREIGN_LABEL_MAX_BYTES`] long.
    pub fn parse_instance(raw: &str) -> Result<Self, TextError> {
        parse_text(raw, FOREIGN_LABEL_MAX_BYTES, true).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The host display identity (`n`): a label the person chooses, shown while pairing. It is never
/// an identifier and never trusted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DisplayIdentity(String);

impl DisplayIdentity {
    /// Makes `raw` valid: removes undisplayable characters, collapses whitespace and cuts it to
    /// [`DISPLAY_IDENTITY_MAX_BYTES`]. Fails only when nothing is left.
    pub fn sanitize(raw: &str) -> Result<Self, TextError> {
        sanitize_text(raw, DISPLAY_IDENTITY_MAX_BYTES, false).map(Self)
    }

    /// Accepts a foreign `n` value only if it is already canonical and within its bound.
    pub fn parse(raw: &str) -> Result<Self, TextError> {
        parse_text(raw, DISPLAY_IDENTITY_MAX_BYTES, false).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// ---------------------------------------------------------------------------------------------
// The TXT record
// ---------------------------------------------------------------------------------------------

/// The join mode a listing claims (`m`): an unauthenticated hint. The authoritative mode arrives
/// over the pairing connection and is bound into the comparison code (REQ-084.4), so a listing
/// that understates it removes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JoinModeHint {
    Secured,
    Open,
}

impl JoinModeHint {
    const fn txt_value(self) -> &'static str {
        match self {
            Self::Secured => "s",
            Self::Open => "o",
        }
    }
}

/// Why a foreign listing was not shown. Carries only fixed names and one bounded number, so it can
/// be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    /// More than [`MAX_TXT_ENTRIES`] entries, or an entry longer than 255 bytes.
    TxtTooLarge,
    /// A key appears twice (compared case-insensitively).
    DuplicateKey,
    /// A key outside `v`, `sid`, `n`, `m`.
    UnknownKey,
    /// A required key is absent.
    MissingKey(&'static str),
    /// A value is not valid UTF-8.
    ValueNotUtf8(&'static str),
    /// A value is longer than its bound.
    ValueTooLong(&'static str),
    /// A value is absent or not in the key's canonical form.
    InvalidValue(&'static str),
    /// The protocol major is not [`PROTOCOL_MAJOR`]; nothing else of the record is read.
    UnsupportedMajor(u64),
    /// The instance name is not a canonical session label of this service type.
    InvalidInstanceName,
    /// The service type is not [`SERVICE_TYPE`].
    WrongServiceType,
    /// The SRV port is zero.
    InvalidPort,
    /// No address is a usable unicast endpoint.
    NoUsableEndpoint,
}

impl fmt::Display for IgnoreReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TxtTooLarge => formatter.write_str("TXT record too large"),
            Self::DuplicateKey => formatter.write_str("duplicate TXT key"),
            Self::UnknownKey => formatter.write_str("unknown TXT key"),
            Self::MissingKey(key) => write!(formatter, "missing TXT key {key}"),
            Self::ValueNotUtf8(key) => write!(formatter, "TXT value of {key} is not UTF-8"),
            Self::ValueTooLong(key) => write!(formatter, "TXT value of {key} is too long"),
            Self::InvalidValue(key) => write!(formatter, "invalid TXT value of {key}"),
            Self::UnsupportedMajor(major) => {
                write!(formatter, "unsupported protocol major {major}")
            }
            Self::InvalidInstanceName => formatter.write_str("invalid instance name"),
            Self::WrongServiceType => formatter.write_str("wrong service type"),
            Self::InvalidPort => formatter.write_str("zero port"),
            Self::NoUsableEndpoint => formatter.write_str("no usable endpoint address"),
        }
    }
}

impl std::error::Error for IgnoreReason {}

/// The TXT record of one advertisement: exactly the keys `v`, `sid`, `n` and `m` of
/// `protocol.md` section 2.3, and no others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxtRecord {
    protocol_major: u64,
    pub session_id: WireUuid,
    pub host: DisplayIdentity,
    pub join_mode: JoinModeHint,
}

impl TxtRecord {
    /// A record for this installation's protocol major.
    pub fn new(session_id: WireUuid, host: DisplayIdentity, join_mode: JoinModeHint) -> Self {
        Self {
            protocol_major: PROTOCOL_MAJOR,
            session_id,
            host,
            join_mode,
        }
    }

    /// The protocol major of the record; always [`PROTOCOL_MAJOR`] for a parsed record.
    pub const fn protocol_major(&self) -> u64 {
        self.protocol_major
    }

    /// The `key=value` entries in wire order. Keys are lowercase; every entry fits 255 bytes.
    pub fn encode(&self) -> [(&'static str, String); 4] {
        [
            (KEY_MAJOR, self.protocol_major.to_string()),
            (KEY_SESSION, self.session_id.to_string()),
            (KEY_HOST, self.host.as_str().to_owned()),
            (KEY_MODE, self.join_mode.txt_value().to_owned()),
        ]
    }

    /// Strictly parses the entries of a foreign TXT record (`None` is a key without a value).
    ///
    /// The protocol major is read first: an unknown major is refused with
    /// [`IgnoreReason::UnsupportedMajor`] whatever else the record holds, because a later major
    /// may change the other keys. Keys match case-insensitively, as DNS-SD defines.
    pub fn parse<'a>(
        entries: impl IntoIterator<Item = (&'a str, Option<&'a [u8]>)>,
    ) -> Result<Self, IgnoreReason> {
        let mut slots: [Option<Option<&[u8]>>; 4] = [None; 4];
        let mut count = 0_usize;
        let (mut unknown, mut duplicate) = (false, false);
        for (key, value) in entries {
            count += 1;
            if count > MAX_TXT_ENTRIES
                || key.len() + value.map_or(0, |bytes| bytes.len() + 1) > MAX_TXT_ENTRY_BYTES
            {
                return Err(IgnoreReason::TxtTooLarge);
            }
            match TXT_KEYS
                .iter()
                .position(|known| known.eq_ignore_ascii_case(key))
            {
                None => unknown = true,
                Some(slot) if slots[slot].is_some() => duplicate = true,
                Some(slot) => slots[slot] = Some(value),
            }
        }

        if let Some(value) = slots[0] {
            let major = parse_major(value)?;
            if major != PROTOCOL_MAJOR {
                return Err(IgnoreReason::UnsupportedMajor(major));
            }
        }
        if unknown {
            return Err(IgnoreReason::UnknownKey);
        }
        if duplicate {
            return Err(IgnoreReason::DuplicateKey);
        }
        let [major, session, host, mode] = slots;
        let (Some(_), Some(session), Some(host), Some(mode)) = (major, session, host, mode) else {
            let missing = TXT_KEYS
                .iter()
                .zip(slots)
                .find_map(|(key, slot)| slot.is_none().then_some(*key));
            return Err(IgnoreReason::MissingKey(missing.unwrap_or(KEY_MAJOR)));
        };

        let session_id = WireUuid::parse(utf8_value(KEY_SESSION, session, 36)?)
            .map_err(|_| IgnoreReason::InvalidValue(KEY_SESSION))?;
        let host = DisplayIdentity::parse(utf8_value(KEY_HOST, host, DISPLAY_IDENTITY_MAX_BYTES)?)
            .map_err(|_| IgnoreReason::InvalidValue(KEY_HOST))?;
        let join_mode = match utf8_value(KEY_MODE, mode, 1)? {
            "s" => JoinModeHint::Secured,
            "o" => JoinModeHint::Open,
            _ => return Err(IgnoreReason::InvalidValue(KEY_MODE)),
        };
        Ok(Self::new(session_id, host, join_mode))
    }
}

/// A canonical decimal protocol major of at most [`MAJOR_MAX_DIGITS`] digits.
fn parse_major(value: Option<&[u8]>) -> Result<u64, IgnoreReason> {
    let invalid = IgnoreReason::InvalidValue(KEY_MAJOR);
    let digits = value.ok_or(invalid)?;
    let canonical = !digits.is_empty()
        && digits.len() <= MAJOR_MAX_DIGITS
        && digits.iter().all(u8::is_ascii_digit)
        && (digits[0] != b'0' || digits.len() == 1);
    if !canonical {
        return Err(invalid);
    }
    Ok(digits
        .iter()
        .fold(0_u64, |major, digit| major * 10 + u64::from(digit - b'0')))
}

/// The UTF-8 text of a value that must exist, within `max_bytes`.
fn utf8_value<'a>(
    key: &'static str,
    value: Option<&'a [u8]>,
    max_bytes: usize,
) -> Result<&'a str, IgnoreReason> {
    let bytes = value.ok_or(IgnoreReason::InvalidValue(key))?;
    if bytes.len() > max_bytes {
        return Err(IgnoreReason::ValueTooLong(key));
    }
    std::str::from_utf8(bytes).map_err(|_| IgnoreReason::ValueNotUtf8(key))
}

// ---------------------------------------------------------------------------------------------
// Interfaces
// ---------------------------------------------------------------------------------------------

/// One address of an operating-system network interface, as the discovery policy sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInterface {
    pub name: String,
    pub address: IpAddr,
    pub index: Option<u32>,
    pub is_loopback: bool,
}

/// Name prefixes of interfaces that are tunnels, VPNs or virtual switches (compared lowercase).
const VIRTUAL_NAME_PREFIXES: &[&str] = &[
    "tun",
    "tap",
    "utun",
    "wg",
    "ppp",
    "ipsec",
    "zt",
    "docker",
    "veth",
    "br-",
    "virbr",
    "vmnet",
    "vboxnet",
    "awdl",
    "llw",
    "anpi",
    "gif",
    "stf",
    "bridge",
    "tailscale",
];
/// Name fragments of the same (compared lowercase); Windows adapter names are free text.
const VIRTUAL_NAME_FRAGMENTS: &[&str] = &[
    "vpn",
    "tailscale",
    "zerotier",
    "wireguard",
    "vethernet",
    "hyper-v",
    "vmware",
    "virtualbox",
    "wsl",
    "loopback",
    "pseudo",
    "tunnel",
    "teredo",
    "isatap",
    "6to4",
    "npcap",
    "bluetooth",
    "docker",
    "openvpn",
    "anyconnect",
    "globalprotect",
    "forti",
    "nordlynx",
    "mullvad",
    "warp",
    "virtual",
    "host-only",
    "local area connection*",
];

fn looks_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "lo"
        || VIRTUAL_NAME_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
        || VIRTUAL_NAME_FRAGMENTS
            .iter()
            .any(|fragment| name.contains(fragment))
}

/// A private or link-local address: reachable only on the local link or an organization's own
/// network, never a public or carrier-grade address.
fn is_local_network_address(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Which interfaces discovery may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfacePolicy {
    kind: PolicyKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PolicyKind {
    Automatic,
    /// Lowercase interface names the caller chose.
    Named(BTreeSet<String>),
    /// Loopback only, so tests never touch a real network.
    #[cfg(test)]
    LoopbackOnly,
}

impl InterfacePolicy {
    /// The default: non-loopback private or link-local addresses on interfaces that do not look
    /// like a VPN, tunnel or virtual switch. Detection is by name and address class only, so it
    /// is best effort; use [`Self::named`] to be exact.
    pub fn automatic() -> Self {
        Self {
            kind: PolicyKind::Automatic,
        }
    }

    /// Exactly the interfaces with these names (compared ignoring case), whatever their kind: the
    /// caller's explicit choice, for example from settings. Loopback, unspecified and multicast
    /// addresses are still refused. No names admits nothing.
    pub fn named<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> Self {
        Self {
            kind: PolicyKind::Named(
                names
                    .into_iter()
                    .map(|name| name.as_ref().to_lowercase())
                    .collect(),
            ),
        }
    }

    /// The loopback interface only, for tests.
    #[cfg(test)]
    fn loopback_only() -> Self {
        Self {
            kind: PolicyKind::LoopbackOnly,
        }
    }

    /// Whether discovery may use this interface address.
    pub fn admits(&self, interface: &NetworkInterface) -> bool {
        let address = interface.address.to_canonical();
        match &self.kind {
            PolicyKind::Automatic => {
                !interface.is_loopback
                    && !looks_virtual(&interface.name)
                    && is_local_network_address(address)
            }
            PolicyKind::Named(names) => {
                !interface.is_loopback
                    && !address.is_loopback()
                    && !address.is_unspecified()
                    && !address.is_multicast()
                    && names.contains(&interface.name.to_lowercase())
            }
            #[cfg(test)]
            PolicyKind::LoopbackOnly => interface.is_loopback,
        }
    }

    /// Whether a loopback address in a listing is acceptable (tests only).
    fn allows_loopback(&self) -> bool {
        match &self.kind {
            #[cfg(test)]
            PolicyKind::LoopbackOnly => true,
            PolicyKind::Automatic | PolicyKind::Named(_) => false,
        }
    }

    /// A library predicate that applies this policy and records every admitted address in `seen`,
    /// which is how the caller learns the names behind the addresses the library reports.
    fn predicate(&self, seen: Arc<Mutex<BTreeMap<IpAddr, NetworkInterface>>>) -> IfPredicate {
        let policy = self.clone();
        IfPredicate::new(move |interface| {
            let candidate = NetworkInterface {
                name: interface.name.clone(),
                address: interface.ip(),
                index: interface.index,
                is_loopback: interface.is_loopback(),
            };
            let admitted = policy.admits(&candidate);
            if admitted {
                seen.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(candidate.address, candidate);
            }
            admitted
        })
    }
}

/// Whether discovery can reach the network. Joining the multicast group is all this can know;
/// see the module documentation for what stays invisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkStatus {
    /// Multicast was joined on these interfaces.
    Ready { interfaces: Vec<NetworkInterface> },
    /// The policy admitted no interface: none is up, or none looks like a local network.
    NoEligibleInterface,
    /// Interfaces were admitted but multicast could not be joined on any of them (no multicast
    /// route, a permission denial or a socket error), or they have since gone away.
    MulticastUnavailable { attempted: Vec<NetworkInterface> },
}

// ---------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------

/// Why discovery could not start, continue or stop. Text from the library is operating-system
/// error text, bounded, and never contains session data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    /// The capability no longer admits this search or advertisement.
    Capability(CollaborationGateError),
    /// The library thread or its sockets could not be created.
    DaemonStart { detail: String },
    /// A command to the library failed.
    DaemonCommand { detail: String },
    /// The service could not be built from the advertisement.
    Registration { detail: String },
    /// The library thread did not answer in time.
    DaemonUnresponsive,
    /// The library thread ended while discovery was running.
    DaemonStopped,
    /// The library thread did not confirm its shutdown in time.
    ShutdownTimedOut,
    /// The withdrawal (goodbye) was not confirmed in time; the listing then expires by its TTL.
    WithdrawalNotConfirmed,
    /// The handle was already stopped.
    Stopped,
}

impl DiscoveryError {
    fn start(error: impl fmt::Display) -> Self {
        Self::DaemonStart {
            detail: bounded_detail(error),
        }
    }

    fn command(error: impl fmt::Display) -> Self {
        Self::DaemonCommand {
            detail: bounded_detail(error),
        }
    }
}

fn bounded_detail(error: impl fmt::Display) -> String {
    let mut text = error.to_string();
    if text.len() > DETAIL_MAX_BYTES {
        let mut end = DETAIL_MAX_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capability(_) => formatter.write_str("collaboration is not active"),
            Self::DaemonStart { detail } => {
                write!(formatter, "discovery could not start: {detail}")
            }
            Self::DaemonCommand { detail } => {
                write!(formatter, "discovery command failed: {detail}")
            }
            Self::Registration { detail } => write!(formatter, "advertisement refused: {detail}"),
            Self::DaemonUnresponsive => formatter.write_str("discovery did not answer in time"),
            Self::DaemonStopped => formatter.write_str("discovery stopped unexpectedly"),
            Self::ShutdownTimedOut => formatter.write_str("discovery did not confirm its shutdown"),
            Self::WithdrawalNotConfirmed => {
                formatter.write_str("the advertisement withdrawal was not confirmed")
            }
            Self::Stopped => formatter.write_str("discovery is already stopped"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

impl From<CollaborationGateError> for DiscoveryError {
    fn from(error: CollaborationGateError) -> Self {
        Self::Capability(error)
    }
}

// ---------------------------------------------------------------------------------------------
// The library thread
// ---------------------------------------------------------------------------------------------

/// One `mdns-sd` thread restricted to the interfaces a policy admits.
///
/// Owns the thread: [`Self::shutdown`] (also run on drop) asks it to exit and waits for the
/// confirmation, so no thread outlives its handle unless the library fails to answer, which is
/// reported as [`DiscoveryError::ShutdownTimedOut`].
struct Radio {
    daemon: ServiceDaemon,
    monitor: Receiver<DaemonEvent>,
    /// Every admitted address the library asked the policy about.
    seen: Arc<Mutex<BTreeMap<IpAddr, NetworkInterface>>>,
    /// Addresses on which the library confirmed the multicast join.
    joined: BTreeMap<IpAddr, NetworkInterface>,
    stopped: bool,
    shutdown_reply: Option<Receiver<DaemonStatus>>,
}

impl Radio {
    /// Starts the thread on UDP `port` (5353 in production) and limits it to `policy`'s
    /// interfaces before anything is queried or announced.
    fn start(policy: &InterfacePolicy, port: u16) -> Result<Self, DiscoveryError> {
        let daemon = ServiceDaemon::new_with_port(port).map_err(DiscoveryError::start)?;
        let monitor = match daemon.monitor() {
            Ok(monitor) => monitor,
            Err(error) => {
                let _ = daemon.shutdown();
                return Err(DiscoveryError::start(error));
            }
        };
        let mut radio = Self {
            daemon,
            monitor,
            seen: Arc::new(Mutex::new(BTreeMap::new())),
            joined: BTreeMap::new(),
            stopped: false,
            shutdown_reply: None,
        };
        radio.select_interfaces(policy)?;
        Ok(radio)
    }

    /// The library joins the multicast group on every interface when its thread starts and cannot
    /// be started narrower. Disable all, then enable the admitted ones: the library reports each
    /// successful join, so a failed join is visible as an absent report.
    fn select_interfaces(&mut self, policy: &InterfacePolicy) -> Result<(), DiscoveryError> {
        self.daemon
            .disable_interface(IfKind::All)
            .map_err(DiscoveryError::command)?;
        self.barrier()?;
        // Reports about interfaces that are being disabled are not ours.
        self.joined.clear();
        for _ in 0..MONITOR_EVENTS_PER_REFRESH {
            if self.monitor.try_recv().is_err() {
                break;
            }
        }
        let predicate = policy.predicate(Arc::clone(&self.seen));
        self.daemon
            .enable_interface(IfKind::Predicate(predicate))
            .map_err(DiscoveryError::command)?;
        self.barrier()?;
        self.refresh();
        Ok(())
    }

    /// Returns once the library thread has handled every command sent before this call.
    fn barrier(&self) -> Result<(), DiscoveryError> {
        self.daemon
            .status()
            .map_err(DiscoveryError::command)?
            .recv_timeout(DAEMON_REPLY_TIMEOUT)
            .map(|_| ())
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => DiscoveryError::DaemonUnresponsive,
                RecvTimeoutError::Disconnected => DiscoveryError::DaemonStopped,
            })
    }

    /// Applies the join and leave reports the library has queued.
    fn refresh(&mut self) {
        for _ in 0..MONITOR_EVENTS_PER_REFRESH {
            match self.monitor.try_recv() {
                Ok(DaemonEvent::IpAdd(address)) => {
                    let known = self
                        .seen
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&address)
                        .cloned();
                    if let Some(interface) = known {
                        self.joined.insert(address, interface);
                    }
                }
                Ok(DaemonEvent::IpDel(address)) => {
                    self.joined.remove(&address);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    fn network_status(&mut self) -> NetworkStatus {
        self.refresh();
        if !self.joined.is_empty() {
            return NetworkStatus::Ready {
                interfaces: self.joined.values().cloned().collect(),
            };
        }
        let attempted: Vec<NetworkInterface> = self
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        if attempted.is_empty() {
            NetworkStatus::NoEligibleInterface
        } else {
            NetworkStatus::MulticastUnavailable { attempted }
        }
    }

    /// Asks the thread to exit and waits for its confirmation. Idempotent.
    fn shutdown(&mut self) -> Result<(), DiscoveryError> {
        if self.stopped {
            return Ok(());
        }
        if self.shutdown_reply.is_none() {
            self.shutdown_reply = match self.daemon.shutdown() {
                Ok(confirmation) => Some(confirmation),
                Err(mdns_sd::Error::DaemonShutdown) => {
                    self.stopped = true;
                    return Ok(());
                }
                Err(error) => return Err(DiscoveryError::command(error)),
            };
        }
        match self
            .shutdown_reply
            .as_ref()
            .expect("shutdown reply was assigned")
            .recv_timeout(DAEMON_REPLY_TIMEOUT)
        {
            Ok(DaemonStatus::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                self.stopped = true;
                self.shutdown_reply = None;
                Ok(())
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => Err(DiscoveryError::ShutdownTimedOut),
        }
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

// ---------------------------------------------------------------------------------------------
// Advertising
// ---------------------------------------------------------------------------------------------

/// What a host announces for one session while Visible nearby is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advertisement {
    label: SessionLabel,
    txt: TxtRecord,
    enrollment_port: NonZeroU16,
}

impl Advertisement {
    /// `enrollment_port` is the TCP port of the enrollment listener (SRV record); the address
    /// records come from the admitted interfaces.
    pub fn new(
        label: SessionLabel,
        session_id: WireUuid,
        host: DisplayIdentity,
        join_mode: JoinModeHint,
        enrollment_port: NonZeroU16,
    ) -> Self {
        Self {
            label,
            txt: TxtRecord::new(session_id, host, join_mode),
            enrollment_port,
        }
    }

    pub fn label(&self) -> &SessionLabel {
        &self.label
    }

    pub fn txt(&self) -> &TxtRecord {
        &self.txt
    }

    /// Starts advertising on the interfaces `policy` admits and returns the handle that withdraws
    /// it. Starts a library thread and binds UDP 5353 (which can raise the operating system's
    /// firewall or Local Network prompt on first use); call it only when the person turned
    /// Visible nearby on. The result may still be [`NetworkStatus::NoEligibleInterface`] or
    /// [`NetworkStatus::MulticastUnavailable`]: ask [`AdvertisingHandle::network_status`].
    pub fn start(
        &self,
        workbench: &Workbench,
        policy: &InterfacePolicy,
    ) -> Result<AdvertisingHandle, DiscoveryError> {
        self.start_on_port(workbench, policy, mdns_sd::MDNS_PORT)
    }

    fn start_on_port(
        &self,
        workbench: &Workbench,
        policy: &InterfacePolicy,
        mdns_port: u16,
    ) -> Result<AdvertisingHandle, DiscoveryError> {
        Ok(AdvertisingHandle {
            resource: RegisteredResource::start(workbench, || self.start_radio(policy, mdns_port))?,
        })
    }

    fn start_radio(
        &self,
        policy: &InterfacePolicy,
        mdns_port: u16,
    ) -> Result<AdvertisingResource, DiscoveryError> {
        let radio = Radio::start(policy, mdns_port)?;
        // A random host name: the machine's own name says more than the protocol allows.
        let host_name = format!(
            "ps-{}.local.",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let txt = self.txt.encode();
        let mut service = ServiceInfo::new(
            SERVICE_TYPE,
            self.label.as_str(),
            &host_name,
            (),
            self.enrollment_port.get(),
            &txt[..],
        )
        .map_err(|error| DiscoveryError::Registration {
            detail: bounded_detail(error),
        })?
        .enable_addr_auto();
        service.set_interfaces(vec![IfKind::Predicate(
            policy.predicate(Arc::clone(&radio.seen)),
        )]);
        let fullname = service.get_fullname().to_owned();
        radio
            .daemon
            .register(service)
            .map_err(DiscoveryError::command)?;
        Ok(AdvertisingResource {
            radio,
            fullname,
            withdrawn: false,
        })
    }
}

/// A running advertisement. Stopping or dropping it sends the goodbye record and ends the library
/// thread; dropping may block for up to a few seconds if the library does not answer.
pub struct AdvertisingHandle {
    resource: RegisteredResource<AdvertisingResource>,
}

impl AdvertisingHandle {
    /// Multicast availability, or an explicit inactive-capability error after disable.
    pub fn network_status(&mut self) -> Result<NetworkStatus, DiscoveryError> {
        self.resource
            .with(|resource| Ok(resource.radio.network_status()))
    }

    /// Withdraws and stops this resource; a failed shutdown stays owned for retry on disable.
    pub fn stop(self) -> Result<(), DiscoveryError> {
        let result = self.resource.with(AdvertisingResource::finish);
        self.resource.stop();
        result
    }
}

/// Advertisement thread and goodbye state owned by the lifecycle registry.
struct AdvertisingResource {
    radio: Radio,
    fullname: String,
    withdrawn: bool,
}

impl AdvertisingResource {
    fn finish(&mut self) -> Result<(), DiscoveryError> {
        let withdrawal = self.withdraw();
        let shutdown = self.radio.shutdown();
        withdrawal.and(shutdown)
    }

    fn withdraw(&mut self) -> Result<(), DiscoveryError> {
        if self.withdrawn {
            return Ok(());
        }
        self.withdrawn = true;
        match self.radio.daemon.unregister(&self.fullname) {
            Ok(confirmation) => match confirmation.recv_timeout(DAEMON_REPLY_TIMEOUT) {
                Ok(_) => Ok(()),
                Err(_) => Err(DiscoveryError::WithdrawalNotConfirmed),
            },
            Err(mdns_sd::Error::DaemonShutdown) => Ok(()),
            Err(error) => Err(DiscoveryError::command(error)),
        }
    }
}

impl CollaborationResource for AdvertisingResource {
    fn shutdown(&mut self) -> Result<(), CollaborationFailure> {
        self.finish()
            .map_err(|_| CollaborationFailure::ComponentShutdown)
    }
}

impl Drop for AdvertisingResource {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

// ---------------------------------------------------------------------------------------------
// Browsing
// ---------------------------------------------------------------------------------------------

/// One session some host announced on the local network.
///
/// **Untrusted.** Every field was chosen by whoever sent the announcement, which anyone on the
/// network can do. Showing it is fine; believing it is not. It grants nothing, it does not
/// identify its host, and it carries no key material: after the person chooses it, pairing proves
/// the host's key over TLS, and `session_id` is only a hint for matching a remembered host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredSession {
    /// The DNS-SD instance name, unique per announcement; the key of [`BrowseUpdate::Withdrawn`].
    pub instance: String,
    /// The announced session label.
    pub label: SessionLabel,
    /// The announced session identifier (`sid`).
    pub session_id: WireUuid,
    /// The announced host display identity (`n`).
    pub host: DisplayIdentity,
    /// The protocol major of the announcement; always [`PROTOCOL_MAJOR`] for a kept listing.
    pub protocol_major: u64,
    /// The announced join mode (`m`); an unauthenticated hint.
    pub join_mode_hint: JoinModeHint,
    /// Enrollment endpoints, IPv4 first, at most [`MAX_ENDPOINTS`]. Hints only: reaching one
    /// proves nothing.
    pub endpoints: Vec<SocketAddr>,
}

/// A change to the set of listings, in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseUpdate {
    /// A listing appeared or changed.
    Found(DiscoveredSession),
    /// A listing was withdrawn by its host or its TTL ended.
    Withdrawn { instance: String },
    /// An announcement was not shown.
    Ignored { reason: IgnoreReason },
    /// A new listing was refused because [`MAX_DISCOVERED_SESSIONS`] are already kept.
    OverCapacity,
}

/// An endpoint address of a listing, or `None` for an address that cannot be a unicast peer.
fn endpoint(scoped: &ScopedIp, port: u16, allow_loopback: bool) -> Option<SocketAddr> {
    let address = scoped.to_ip_addr().to_canonical();
    if address.is_unspecified()
        || address.is_multicast()
        || (address.is_loopback() && !allow_loopback)
    {
        return None;
    }
    match address {
        IpAddr::V4(v4) if v4 == Ipv4Addr::BROADCAST => None,
        IpAddr::V4(v4) => Some(SocketAddr::V4(SocketAddrV4::new(v4, port))),
        IpAddr::V6(v6) => {
            let scope = match scoped {
                ScopedIp::V6(scoped_v6) if v6.is_unicast_link_local() => scoped_v6.scope_id().index,
                _ => 0,
            };
            Some(SocketAddr::V6(SocketAddrV6::new(v6, port, 0, scope)))
        }
    }
}

/// The session label of a resolved instance name.
fn instance_label(fullname: &str) -> Result<SessionLabel, IgnoreReason> {
    fullname
        .strip_suffix(INSTANCE_SUFFIX)
        .ok_or(IgnoreReason::InvalidInstanceName)
        .and_then(|instance| {
            SessionLabel::parse_instance(instance).map_err(|_| IgnoreReason::InvalidInstanceName)
        })
}

/// Validates a resolved foreign service into a listing.
fn session_from_resolved(
    resolved: &ResolvedService,
    allow_loopback: bool,
) -> Result<DiscoveredSession, IgnoreReason> {
    if resolved.ty_domain != SERVICE_TYPE {
        return Err(IgnoreReason::WrongServiceType);
    }
    let label = instance_label(&resolved.fullname)?;
    if resolved.port == 0 {
        return Err(IgnoreReason::InvalidPort);
    }
    let record = TxtRecord::parse(
        resolved
            .txt_properties
            .iter()
            .take(MAX_TXT_ENTRIES + 1)
            .map(|property| (property.key(), property.val())),
    )?;
    let endpoints: Vec<SocketAddr> = resolved
        .addresses
        .iter()
        .filter_map(|scoped| endpoint(scoped, resolved.port, allow_loopback))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(MAX_ENDPOINTS)
        .collect();
    if endpoints.is_empty() {
        return Err(IgnoreReason::NoUsableEndpoint);
    }
    Ok(DiscoveredSession {
        instance: resolved.fullname.clone(),
        label,
        protocol_major: record.protocol_major(),
        session_id: record.session_id,
        host: record.host,
        join_mode_hint: record.join_mode,
        endpoints,
    })
}

/// The bounded set of listings and the rules that change it.
#[derive(Debug, Default)]
struct SessionTable {
    sessions: BTreeMap<String, DiscoveredSession>,
}

impl SessionTable {
    /// Applies one library event; `None` when it changes nothing the caller shows.
    fn apply(&mut self, event: ServiceEvent, allow_loopback: bool) -> Option<BrowseUpdate> {
        match event {
            ServiceEvent::ServiceResolved(resolved) => {
                match session_from_resolved(&resolved, allow_loopback) {
                    Ok(session) => self.upsert(session),
                    Err(reason) => {
                        // A listing that now fails validation must not stay visible.
                        if self.sessions.remove(&resolved.fullname).is_some() {
                            Some(BrowseUpdate::Withdrawn {
                                instance: resolved.fullname,
                            })
                        } else {
                            Some(BrowseUpdate::Ignored { reason })
                        }
                    }
                }
            }
            ServiceEvent::ServiceRemoved(service_type, instance)
                if service_type == SERVICE_TYPE =>
            {
                self.sessions
                    .remove(&instance)
                    .map(|_| BrowseUpdate::Withdrawn { instance })
            }
            _ => None,
        }
    }

    fn upsert(&mut self, session: DiscoveredSession) -> Option<BrowseUpdate> {
        match self.sessions.get(&session.instance) {
            Some(existing) if *existing == session => return None,
            None if self.sessions.len() >= MAX_DISCOVERED_SESSIONS => {
                return Some(BrowseUpdate::OverCapacity);
            }
            _ => {}
        }
        self.sessions
            .insert(session.instance.clone(), session.clone());
        Some(BrowseUpdate::Found(session))
    }
}

/// A running search. The caller drives it by calling [`Self::poll`]; the library thread blocks
/// when its small event queue is full, so poll regularly while the Join workflow is open and stop
/// the search when it closes.
pub struct Browser {
    resource: RegisteredResource<BrowsingResource>,
}

impl Browser {
    /// Starts only for an explicit Join action in an enabled installation.
    pub fn start(workbench: &Workbench, policy: &InterfacePolicy) -> Result<Self, DiscoveryError> {
        Self::start_on_port(workbench, policy, mdns_sd::MDNS_PORT)
    }

    fn start_on_port(
        workbench: &Workbench,
        policy: &InterfacePolicy,
        mdns_port: u16,
    ) -> Result<Self, DiscoveryError> {
        Ok(Self {
            resource: RegisteredResource::start(workbench, || {
                BrowsingResource::start_on_port(policy, mdns_port)
            })?,
        })
    }

    /// Bounded poll; an obsolete callback cannot publish a listing after deactivation.
    pub fn poll(&mut self, wait: Duration) -> Result<Vec<BrowseUpdate>, DiscoveryError> {
        self.resource.with(|resource| resource.poll(wait))
    }

    /// Copies the bounded current listing set, refusing an inactive capability.
    pub fn sessions(&self) -> Result<Vec<DiscoveredSession>, DiscoveryError> {
        self.resource
            .with(|resource| Ok(resource.table.sessions.values().cloned().collect()))
    }

    /// Multicast availability, or an explicit inactive-capability error.
    pub fn network_status(&mut self) -> Result<NetworkStatus, DiscoveryError> {
        self.resource
            .with(|resource| Ok(resource.radio.network_status()))
    }

    /// Drops the receiver before shutdown so a full library queue cannot block termination.
    pub fn stop(self) -> Result<(), DiscoveryError> {
        let result = self.resource.with(BrowsingResource::finish);
        self.resource.stop();
        result
    }
}

/// Search thread, receiver and bounded listings owned by the lifecycle registry.
struct BrowsingResource {
    radio: Radio,
    events: Option<Receiver<ServiceEvent>>,
    table: SessionTable,
    allow_loopback: bool,
}

impl BrowsingResource {
    fn start_on_port(policy: &InterfacePolicy, mdns_port: u16) -> Result<Self, DiscoveryError> {
        let radio = Radio::start(policy, mdns_port)?;
        let events = radio
            .daemon
            .browse(SERVICE_TYPE)
            .map_err(DiscoveryError::command)?;
        Ok(Self {
            radio,
            events: Some(events),
            table: SessionTable::default(),
            allow_loopback: policy.allows_loopback(),
        })
    }

    /// Waits up to `wait` (at most [`MAX_POLL_WAIT`]) for the first event, then handles up to
    /// 128 events that are already queued. Returns the changes in order; empty when nothing
    /// happened. Use short waits where the caller must stay responsive: the call cannot be
    /// interrupted, only ended by `wait`.
    pub fn poll(&mut self, wait: Duration) -> Result<Vec<BrowseUpdate>, DiscoveryError> {
        let events = self.events.as_ref().ok_or(DiscoveryError::Stopped)?;
        let mut updates = Vec::new();
        let mut next = match events.recv_timeout(wait.min(MAX_POLL_WAIT)) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Err(DiscoveryError::DaemonStopped),
        };
        let mut budget = EVENTS_PER_POLL;
        while let Some(event) = next.take() {
            updates.extend(self.table.apply(event, self.allow_loopback));
            budget -= 1;
            if budget == 0 {
                break;
            }
            // A disconnect here is reported by the next poll.
            if let Ok(queued) = events.try_recv() {
                next = Some(queued);
            }
        }
        Ok(updates)
    }

    fn finish(&mut self) -> Result<(), DiscoveryError> {
        // The library blocks sending to a full queue; dropping the receiver releases it so it can
        // see the shutdown command.
        self.events = None;
        self.radio.shutdown()
    }
}

impl CollaborationResource for BrowsingResource {
    fn shutdown(&mut self) -> Result<(), CollaborationFailure> {
        self.finish()
            .map_err(|_| CollaborationFailure::ComponentShutdown)
    }
}

impl Drop for BrowsingResource {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
