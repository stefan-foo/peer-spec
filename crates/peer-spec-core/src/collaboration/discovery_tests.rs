//! Discovery: TXT round trips and every malformed-record class, label and identity canonical
//! forms, the interface policy, listing validation and the bounded listing set. The tests that
//! start the library thread bind UDP sockets on all interfaces, which raises the operating
//! system's firewall prompt, so they are ignored by default; run them with `--ignored`.
use super::*;
use std::time::Instant;

const SESSION: &str = "0d8c7a44-5d41-4f47-9a5c-3a1c2f6b9e10";

/// A TXT value from text.
fn txt(value: &'static str) -> Option<&'static [u8]> {
    Some(value.as_bytes())
}

fn session_id() -> WireUuid {
    WireUuid::parse(SESSION).unwrap()
}

fn host() -> DisplayIdentity {
    DisplayIdentity::parse("Alex's laptop").unwrap()
}

fn record() -> TxtRecord {
    TxtRecord::new(session_id(), host(), JoinModeHint::Secured)
}

/// Raw TXT entries as a foreign record presents them.
type RawEntries = Vec<(&'static str, Option<&'static [u8]>)>;

fn entries(raw: &[(&'static str, Option<&'static [u8]>)]) -> Result<TxtRecord, IgnoreReason> {
    TxtRecord::parse(raw.iter().copied())
}

/// A valid record as raw entries, for tests that damage one of them.
fn valid_entries() -> RawEntries {
    vec![
        ("v", txt("1")),
        ("sid", txt(SESSION)),
        ("n", txt("Alex's laptop")),
        ("m", txt("s")),
    ]
}

fn replaced(key: &'static str, value: Option<&'static [u8]>) -> RawEntries {
    let mut all = valid_entries();
    for entry in &mut all {
        if entry.0 == key {
            entry.1 = value;
        }
    }
    all
}

// ---- TXT record ----

#[test]
fn txt_record_round_trips_and_has_exactly_the_protocol_keys() {
    let encoded = record().encode();
    let keys: Vec<&str> = encoded.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, ["v", "sid", "n", "m"]);
    assert_eq!(
        encoded.each_ref().map(|(_, value)| value.as_str()),
        ["1", SESSION, "Alex's laptop", "s"]
    );
    let parsed = TxtRecord::parse(
        encoded
            .iter()
            .map(|(key, value)| (*key, Some(value.as_bytes()))),
    )
    .unwrap();
    assert_eq!(parsed, record());
    assert_eq!(parsed.protocol_major(), 1);

    let open = TxtRecord::new(session_id(), host(), JoinModeHint::Open);
    assert_eq!(open.encode()[3].1, "o");
}

#[test]
fn txt_keys_are_case_insensitive_and_order_does_not_matter() {
    let mut shuffled = valid_entries();
    shuffled.reverse();
    shuffled[0].0 = "M";
    assert_eq!(entries(&shuffled), Ok(record()));
}

#[test]
fn every_entry_of_the_longest_record_fits_a_txt_string() {
    let longest = TxtRecord::new(
        session_id(),
        DisplayIdentity::sanitize(&"é".repeat(100)).unwrap(),
        JoinModeHint::Open,
    );
    for (key, value) in longest.encode() {
        assert!(key.len() + 1 + value.len() <= 255);
    }
}

#[test]
fn malformed_records_are_ignored_with_a_typed_reason() {
    use IgnoreReason::*;
    let long_name = "x".repeat(65);
    let leading_space: &'static [u8] = b" lead";
    let nine: RawEntries = (0..9).map(|_| ("v", Some(&b"1"[..]))).collect();
    let mut oversized = valid_entries();
    let big: &'static [u8] = Box::leak(vec![b'a'; 255].into_boxed_slice());
    oversized[2].1 = Some(big);
    let mut duplicate = valid_entries();
    duplicate.push(("SID", txt(SESSION)));
    let mut unknown = valid_entries();
    unknown.push(("pin", txt("abcd")));
    let mut unknown_and_future = unknown.clone();
    unknown_and_future[0].1 = txt("2");
    let cases: Vec<(&str, RawEntries, IgnoreReason)> = vec![
        ("no entries", vec![], MissingKey("v")),
        (
            "missing sid",
            valid_entries()
                .into_iter()
                .filter(|e| e.0 != "sid")
                .collect(),
            MissingKey("sid"),
        ),
        (
            "missing n",
            valid_entries().into_iter().filter(|e| e.0 != "n").collect(),
            MissingKey("n"),
        ),
        (
            "missing m",
            valid_entries().into_iter().filter(|e| e.0 != "m").collect(),
            MissingKey("m"),
        ),
        ("duplicate key", duplicate, DuplicateKey),
        ("unknown key", unknown, UnknownKey),
        (
            "future major wins over unknown keys",
            unknown_and_future,
            UnsupportedMajor(2),
        ),
        ("major 2", replaced("v", txt("2")), UnsupportedMajor(2)),
        ("major 0", replaced("v", txt("0")), UnsupportedMajor(0)),
        (
            "major with leading zero",
            replaced("v", txt("01")),
            InvalidValue("v"),
        ),
        ("major empty", replaced("v", txt("")), InvalidValue("v")),
        (
            "major not a number",
            replaced("v", txt("1a")),
            InvalidValue("v"),
        ),
        (
            "major too many digits",
            replaced("v", txt("100000")),
            InvalidValue("v"),
        ),
        (
            "major without value",
            replaced("v", None),
            InvalidValue("v"),
        ),
        (
            "sid uppercase",
            replaced("sid", txt("0D8C7A44-5D41-4F47-9A5C-3A1C2F6B9E10")),
            InvalidValue("sid"),
        ),
        (
            "sid without hyphens",
            replaced("sid", txt("0d8c7a445d414f479a5c3a1c2f6b9e10")),
            InvalidValue("sid"),
        ),
        (
            "sid too long",
            replaced("sid", txt("0d8c7a44-5d41-4f47-9a5c-3a1c2f6b9e10-00")),
            ValueTooLong("sid"),
        ),
        (
            "sid not utf-8",
            replaced("sid", Some(&[0xff; 36][..])),
            ValueNotUtf8("sid"),
        ),
        (
            "sid without value",
            replaced("sid", None),
            InvalidValue("sid"),
        ),
        (
            "n not utf-8",
            replaced("n", Some(&[0xc3, 0x28][..])),
            ValueNotUtf8("n"),
        ),
        (
            "n too long",
            replaced(
                "n",
                Some(Box::leak(long_name.into_bytes().into_boxed_slice())),
            ),
            ValueTooLong("n"),
        ),
        ("n empty", replaced("n", txt("")), InvalidValue("n")),
        (
            "n leading space",
            replaced("n", Some(leading_space)),
            InvalidValue("n"),
        ),
        (
            "n control character",
            replaced("n", txt("a\x07b")),
            InvalidValue("n"),
        ),
        (
            "n right-to-left override",
            replaced("n", txt("a\u{202e}b")),
            InvalidValue("n"),
        ),
        ("n without value", replaced("n", None), InvalidValue("n")),
        ("m unknown mode", replaced("m", txt("x")), InvalidValue("m")),
        ("m uppercase", replaced("m", txt("S")), InvalidValue("m")),
        ("m too long", replaced("m", txt("ss")), ValueTooLong("m")),
        ("too many entries", nine, TxtTooLarge),
        ("entry over 255 bytes", oversized, TxtTooLarge),
    ];
    for (name, raw, expected) in cases {
        assert_eq!(entries(&raw), Err(expected), "{name}");
    }
}

#[test]
fn parsing_stops_reading_after_the_entry_bound() {
    let endless = std::iter::repeat(("v", Some(&b"1"[..])));
    assert_eq!(TxtRecord::parse(endless), Err(IgnoreReason::TxtTooLarge));
}

// ---- labels and display identities ----

#[test]
fn a_label_is_made_displayable_and_never_contains_a_dot() {
    let label = SessionLabel::sanitize("  Spec\u{202e} v1.2\\draft\t\n review  ").unwrap();
    assert_eq!(label.as_str(), "Spec v1-2-draft review");
    assert_eq!(
        SessionLabel::sanitize(" \u{0007}\u{200b} "),
        Err(TextError::Empty)
    );
    assert_eq!(SessionLabel::sanitize(""), Err(TextError::Empty));
}

#[test]
fn a_label_is_cut_at_a_character_boundary_without_trailing_space() {
    let label = SessionLabel::sanitize(&format!("{} {}", "a".repeat(57), "ééé")).unwrap();
    assert_eq!(label.as_str(), "a".repeat(57));
    let two_byte = SessionLabel::sanitize(&"é".repeat(40)).unwrap();
    assert_eq!(two_byte.as_str().len(), 58);
    assert!(two_byte.as_str().len() <= LABEL_MAX_BYTES);
    // What is advertised is what a peer accepts.
    assert_eq!(
        SessionLabel::parse_instance(two_byte.as_str()),
        Ok(two_byte)
    );
}

#[test]
fn a_foreign_instance_name_must_already_be_canonical() {
    assert!(SessionLabel::parse_instance("Spec review (2)").is_ok());
    assert!(SessionLabel::parse_instance(&"a".repeat(63)).is_ok());
    assert_eq!(
        SessionLabel::parse_instance(&"a".repeat(64)),
        Err(TextError::TooLong { limit: 63 })
    );
    for raw in [
        "",
        " a",
        "a ",
        "a  b",
        "a.b",
        "a\\.b",
        "a\u{0}b",
        "a\u{202e}b",
        "a\tb",
    ] {
        assert!(SessionLabel::parse_instance(raw).is_err(), "{raw:?}");
    }
}

#[test]
fn a_display_identity_keeps_dots_and_is_bounded() {
    let identity = DisplayIdentity::sanitize("Alex\u{202e} v1.2").unwrap();
    assert_eq!(identity.as_str(), "Alex v1.2");
    assert_eq!(DisplayIdentity::parse(identity.as_str()), Ok(identity));
    assert_eq!(
        DisplayIdentity::parse(&"x".repeat(65)),
        Err(TextError::TooLong { limit: 64 })
    );
    assert_eq!(
        DisplayIdentity::sanitize(&"x".repeat(100))
            .unwrap()
            .as_str()
            .len(),
        64
    );
}

// ---- interface policy ----

fn interface(name: &str, address: &str) -> NetworkInterface {
    let address: IpAddr = address.parse().unwrap();
    NetworkInterface {
        name: name.to_owned(),
        address,
        index: Some(7),
        is_loopback: address.is_loopback(),
    }
}

#[test]
fn the_automatic_policy_admits_only_local_network_interfaces() {
    let policy = InterfacePolicy::automatic();
    for (name, address) in [
        ("Wi-Fi", "192.168.1.20"),
        ("Ethernet", "10.1.2.3"),
        ("eth0", "172.16.5.9"),
        ("en0", "169.254.8.8"),
        ("wlan0", "fe80::1c2b:3d4e:5f60:7182"),
        ("enp3s0", "fd12:3456:789a::5"),
    ] {
        assert!(policy.admits(&interface(name, address)), "{name} {address}");
    }
    for (name, address) in [
        ("lo", "127.0.0.1"),
        ("Loopback Pseudo-Interface 1", "::1"),
        ("Ethernet", "203.0.113.9"),
        ("Wi-Fi", "100.101.102.103"),
        ("Wi-Fi", "2001:db8::5"),
        ("tun0", "10.8.0.2"),
        ("utun3", "192.168.50.2"),
        ("wg0", "10.0.0.2"),
        ("Tailscale", "100.64.0.1"),
        ("vEthernet (WSL)", "172.20.0.1"),
        ("docker0", "172.17.0.1"),
        ("br-1a2b3c", "172.18.0.1"),
        ("virbr0", "192.168.122.1"),
        ("VMware Network Adapter VMnet8", "192.168.40.1"),
        ("Local Area Connection* 10", "192.168.137.1"),
        ("Proton VPN", "10.2.0.2"),
        ("awdl0", "fe80::2"),
    ] {
        assert!(
            !policy.admits(&interface(name, address)),
            "{name} {address}"
        );
    }
}

#[test]
fn naming_interfaces_is_an_exact_explicit_choice() {
    let policy = InterfacePolicy::named(["Wi-Fi", "tailscale"]);
    assert!(policy.admits(&interface("wi-fi", "192.168.1.20")));
    assert!(policy.admits(&interface("Tailscale", "100.64.0.1")));
    assert!(!policy.admits(&interface("Ethernet", "192.168.1.21")));
    assert!(!policy.admits(&interface("Wi-Fi", "224.0.0.251")));
    assert!(!policy.admits(&interface("Wi-Fi", "0.0.0.0")));
    assert!(
        !InterfacePolicy::named(Vec::<String>::new()).admits(&interface("Wi-Fi", "192.168.1.20"))
    );
    let mut loopback = interface("Wi-Fi", "127.0.0.1");
    loopback.is_loopback = true;
    assert!(!policy.admits(&loopback));
}

#[test]
fn loopback_is_admitted_only_by_the_test_policy() {
    let policy = InterfacePolicy::loopback_only();
    assert!(policy.admits(&interface("lo", "127.0.0.1")));
    assert!(!policy.admits(&interface("Wi-Fi", "192.168.1.20")));
    assert!(policy.allows_loopback());
    assert!(!InterfacePolicy::automatic().allows_loopback());
    assert!(!InterfacePolicy::named(["lo"]).allows_loopback());
}

// ---- listings ----

fn txt_pairs(session: &str, name: &str, mode: &str, major: &str) -> Vec<(String, String)> {
    vec![
        ("v".to_owned(), major.to_owned()),
        ("sid".to_owned(), session.to_owned()),
        ("n".to_owned(), name.to_owned()),
        ("m".to_owned(), mode.to_owned()),
    ]
}

fn resolved_with(
    label: &str,
    pairs: &[(String, String)],
    addresses: &str,
    port: u16,
) -> ResolvedService {
    ServiceInfo::new(SERVICE_TYPE, label, "peer.local.", addresses, port, pairs)
        .unwrap()
        .as_resolved_service()
}

fn resolved(label: &str, addresses: &str) -> ResolvedService {
    resolved_with(
        label,
        &txt_pairs(SESSION, "Alex's laptop", "s", "1"),
        addresses,
        4433,
    )
}

fn found(event: Option<BrowseUpdate>) -> DiscoveredSession {
    match event {
        Some(BrowseUpdate::Found(session)) => session,
        other => panic!("expected a listing, got {other:?}"),
    }
}

#[test]
fn a_valid_announcement_becomes_an_untrusted_listing() {
    let session =
        session_from_resolved(&resolved("Spec review", "10.0.0.7,192.168.1.5"), false).unwrap();
    assert_eq!(session.label.as_str(), "Spec review");
    assert_eq!(session.instance, "Spec review._peerspec._tcp.local.");
    assert_eq!(session.session_id, session_id());
    assert_eq!(session.host, host());
    assert_eq!(session.protocol_major, 1);
    assert_eq!(session.join_mode_hint, JoinModeHint::Secured);
    assert_eq!(
        session.endpoints,
        [
            "10.0.0.7:4433".parse::<SocketAddr>().unwrap(),
            "192.168.1.5:4433".parse().unwrap()
        ]
    );
}

#[test]
fn announcements_with_a_bad_name_type_port_or_record_are_ignored() {
    let ok_pairs = txt_pairs(SESSION, "Alex's laptop", "s", "1");
    let ignored = |resolved: ResolvedService| session_from_resolved(&resolved, false).unwrap_err();

    assert_eq!(
        ignored(resolved("a.b", "10.0.0.7")),
        IgnoreReason::InvalidInstanceName
    );
    assert_eq!(
        ignored(resolved_with(&"x".repeat(64), &ok_pairs, "10.0.0.7", 4433)),
        IgnoreReason::InvalidInstanceName
    );
    assert_eq!(
        ignored(resolved_with("Spec", &ok_pairs, "10.0.0.7", 0)),
        IgnoreReason::InvalidPort
    );
    assert_eq!(
        ignored(resolved_with(
            "Spec",
            &txt_pairs(SESSION, "n", "s", "2"),
            "10.0.0.7",
            4433
        )),
        IgnoreReason::UnsupportedMajor(2)
    );
    assert_eq!(
        ignored(resolved_with(
            "Spec",
            &txt_pairs("not-a-uuid", "n", "s", "1"),
            "10.0.0.7",
            4433
        )),
        IgnoreReason::InvalidValue("sid")
    );
    let mut extra = ok_pairs.clone();
    extra.push(("pin".to_owned(), "abcd".to_owned()));
    assert_eq!(
        ignored(resolved_with("Spec", &extra, "10.0.0.7", 4433)),
        IgnoreReason::UnknownKey
    );
    let mut wrong_type = resolved("Spec", "10.0.0.7");
    wrong_type.ty_domain = "_other._tcp.local.".to_owned();
    assert_eq!(ignored(wrong_type), IgnoreReason::WrongServiceType);
}

#[test]
fn only_unicast_peer_addresses_become_endpoints() {
    let unusable = "0.0.0.0,224.0.0.251,255.255.255.255,127.0.0.1,::,ff02::fb,::1";
    assert_eq!(
        session_from_resolved(&resolved("Spec", unusable), false),
        Err(IgnoreReason::NoUsableEndpoint)
    );
    let mixed = session_from_resolved(
        &resolved("Spec", "0.0.0.0,192.168.1.5,fe80::1,::ffff:10.0.0.9"),
        false,
    )
    .unwrap();
    assert_eq!(
        mixed.endpoints,
        [
            "10.0.0.9:4433".parse::<SocketAddr>().unwrap(),
            "192.168.1.5:4433".parse().unwrap(),
            "[fe80::1]:4433".parse().unwrap(),
        ]
    );
    let loopback = session_from_resolved(&resolved("Spec", "127.0.0.1"), true).unwrap();
    assert_eq!(
        loopback.endpoints,
        ["127.0.0.1:4433".parse::<SocketAddr>().unwrap()]
    );
}

#[test]
fn endpoints_are_capped() {
    let many: Vec<String> = (1..=20).map(|n| format!("10.0.0.{n}")).collect();
    let session = session_from_resolved(&resolved("Spec", &many.join(",")), false).unwrap();
    assert_eq!(session.endpoints.len(), MAX_ENDPOINTS);
    assert_eq!(
        session.endpoints[0],
        "10.0.0.1:4433".parse::<SocketAddr>().unwrap()
    );
}

#[test]
fn listings_come_change_and_go() {
    let mut table = SessionTable::default();
    let event = |label: &str, addresses: &str| {
        ServiceEvent::ServiceResolved(Box::new(resolved(label, addresses)))
    };

    let first = found(table.apply(event("Spec review", "10.0.0.7"), false));
    assert_eq!(table.sessions.len(), 1);
    // The same announcement again changes nothing.
    assert_eq!(table.apply(event("Spec review", "10.0.0.7"), false), None);
    // A new address is a change of the same listing.
    let changed = found(table.apply(event("Spec review", "10.0.0.7,10.0.0.8"), false));
    assert_eq!(changed.instance, first.instance);
    assert_eq!(changed.endpoints.len(), 2);
    assert_eq!(table.sessions.len(), 1);

    let removed = table.apply(
        ServiceEvent::ServiceRemoved(SERVICE_TYPE.to_owned(), first.instance.clone()),
        false,
    );
    assert_eq!(
        removed,
        Some(BrowseUpdate::Withdrawn {
            instance: first.instance.clone()
        })
    );
    assert!(table.sessions.is_empty());
    // A second goodbye, or one for a type we do not browse, is nothing.
    let again = ServiceEvent::ServiceRemoved(SERVICE_TYPE.to_owned(), first.instance.clone());
    assert_eq!(table.apply(again, false), None);
    let other = ServiceEvent::ServiceRemoved("_other._tcp.local.".to_owned(), first.instance);
    assert_eq!(table.apply(other, false), None);
    assert_eq!(
        table.apply(ServiceEvent::SearchStarted(SERVICE_TYPE.to_owned()), false),
        None
    );
}

#[test]
fn a_listing_that_turns_invalid_is_withdrawn() {
    let mut table = SessionTable::default();
    let session = found(table.apply(
        ServiceEvent::ServiceResolved(Box::new(resolved("Spec", "10.0.0.7"))),
        false,
    ));
    let bad = resolved_with(
        "Spec",
        &txt_pairs("not-a-uuid", "n", "s", "1"),
        "10.0.0.7",
        4433,
    );
    assert_eq!(
        table.apply(ServiceEvent::ServiceResolved(Box::new(bad.clone())), false),
        Some(BrowseUpdate::Withdrawn {
            instance: session.instance
        })
    );
    assert_eq!(
        table.apply(ServiceEvent::ServiceResolved(Box::new(bad)), false),
        Some(BrowseUpdate::Ignored {
            reason: IgnoreReason::InvalidValue("sid")
        })
    );
}

#[test]
fn the_listing_set_is_bounded_and_known_listings_still_update() {
    let mut table = SessionTable::default();
    for n in 0..MAX_DISCOVERED_SESSIONS {
        let event =
            ServiceEvent::ServiceResolved(Box::new(resolved(&format!("Session {n}"), "10.0.0.7")));
        assert!(matches!(
            table.apply(event, false),
            Some(BrowseUpdate::Found(_))
        ));
    }
    let overflow = ServiceEvent::ServiceResolved(Box::new(resolved("One too many", "10.0.0.7")));
    assert_eq!(
        table.apply(overflow, false),
        Some(BrowseUpdate::OverCapacity)
    );
    assert_eq!(table.sessions.len(), MAX_DISCOVERED_SESSIONS);

    let update = ServiceEvent::ServiceResolved(Box::new(resolved("Session 0", "10.0.0.9")));
    assert!(matches!(
        table.apply(update, false),
        Some(BrowseUpdate::Found(_))
    ));
    let free = ServiceEvent::ServiceRemoved(
        SERVICE_TYPE.to_owned(),
        "Session 1._peerspec._tcp.local.".to_owned(),
    );
    assert!(matches!(
        table.apply(free, false),
        Some(BrowseUpdate::Withdrawn { .. })
    ));
    let retry = ServiceEvent::ServiceResolved(Box::new(resolved("One too many", "10.0.0.7")));
    assert!(matches!(
        table.apply(retry, false),
        Some(BrowseUpdate::Found(_))
    ));
}

// ---- the library thread (ignored: binds UDP sockets, needs multicast) ----

#[test]
fn disabled_discovery_refuses_before_starting_any_radio_and_reenable_does_not_restart_it() {
    let installation = super::super::test_fixture::Installation::new();
    installation.set_collaboration_enabled(false).unwrap();
    let policy = InterfacePolicy::named(["no such interface"]);
    assert!(matches!(
        Browser::start(&installation, &policy),
        Err(DiscoveryError::Capability(_))
    ));
    let advertisement = Advertisement::new(
        SessionLabel::sanitize("Spec").unwrap(),
        session_id(),
        host(),
        JoinModeHint::Open,
        NonZeroU16::new(4433).unwrap(),
    );
    assert!(matches!(
        advertisement.start(&installation, &policy),
        Err(DiscoveryError::Capability(_))
    ));
    assert_eq!(
        installation.collaboration_state().unwrap().phase,
        super::super::lifecycle::CollaborationPhase::Disabled
    );
    installation.set_collaboration_enabled(true).unwrap();
    assert_eq!(
        installation.collaboration_state().unwrap().phase,
        super::super::lifecycle::CollaborationPhase::EnabledIdle
    );
}

fn poll_until(
    browser: &mut Browser,
    seconds: u64,
    mut done: impl FnMut(&[BrowseUpdate]) -> bool,
) -> Vec<BrowseUpdate> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut all = Vec::new();
    while Instant::now() < deadline {
        all.extend(browser.poll(Duration::from_millis(200)).unwrap());
        if done(&all) {
            break;
        }
    }
    all
}

#[test]
#[ignore = "starts the mdns-sd thread, which binds UDP on all interfaces (Windows Firewall or macOS Local Network prompt) and needs multicast over loopback; run with --ignored"]
fn an_advertisement_is_found_on_this_host_and_withdrawn_when_stopped() {
    let installation = super::super::test_fixture::Installation::new();
    const PORT: u16 = 47353;
    let policy = InterfacePolicy::loopback_only();
    let advertisement = Advertisement::new(
        SessionLabel::sanitize("Spec review").unwrap(),
        session_id(),
        host(),
        JoinModeHint::Open,
        NonZeroU16::new(4433).unwrap(),
    );
    let mut handle = advertisement
        .start_on_port(&installation, &policy, PORT)
        .unwrap();
    assert!(matches!(
        handle.network_status().unwrap(),
        NetworkStatus::Ready { .. }
    ));
    let mut browser = Browser::start_on_port(&installation, &policy, PORT).unwrap();
    assert!(matches!(
        browser.network_status().unwrap(),
        NetworkStatus::Ready { .. }
    ));

    let updates = poll_until(&mut browser, 20, |all| {
        all.iter()
            .any(|update| matches!(update, BrowseUpdate::Found(_)))
    });
    let session = updates
        .iter()
        .find_map(|update| match update {
            BrowseUpdate::Found(session) => Some(session.clone()),
            _ => None,
        })
        .expect("the advertisement was not found within 20 s");
    assert_eq!(session.label.as_str(), "Spec review");
    assert_eq!(session.session_id, session_id());
    assert_eq!(session.host, host());
    assert_eq!(session.protocol_major, 1);
    assert_eq!(session.join_mode_hint, JoinModeHint::Open);
    assert!(
        session
            .endpoints
            .contains(&"127.0.0.1:4433".parse().unwrap())
    );
    assert_eq!(browser.sessions().unwrap().len(), 1);

    handle.stop().unwrap();
    let updates = poll_until(&mut browser, 10, |all| {
        all.iter()
            .any(|update| matches!(update, BrowseUpdate::Withdrawn { .. }))
    });
    assert!(
        updates.iter().any(|update| matches!(update, BrowseUpdate::Withdrawn { instance } if *instance == session.instance)),
        "the goodbye did not withdraw the listing within 10 s: {updates:?}"
    );
    assert_eq!(browser.sessions().unwrap().len(), 0);
    browser.stop().unwrap();
}

#[test]
#[ignore = "starts the mdns-sd thread, which binds UDP on all interfaces (Windows Firewall or macOS Local Network prompt); run with --ignored"]
fn no_admitted_interface_is_reported_apart_from_nothing_found() {
    let installation = super::super::test_fixture::Installation::new();
    const PORT: u16 = 47354;
    let policy = InterfacePolicy::named(["no such interface"]);
    let mut browser = Browser::start_on_port(&installation, &policy, PORT).unwrap();
    assert_eq!(
        browser.network_status().unwrap(),
        NetworkStatus::NoEligibleInterface
    );
    assert_eq!(browser.poll(Duration::from_millis(100)), Ok(Vec::new()));
    browser.stop().unwrap();

    let advertisement = Advertisement::new(
        SessionLabel::sanitize("Spec review").unwrap(),
        session_id(),
        host(),
        JoinModeHint::Secured,
        NonZeroU16::new(4433).unwrap(),
    );
    let mut handle = advertisement
        .start_on_port(&installation, &policy, PORT)
        .unwrap();
    assert_eq!(
        handle.network_status().unwrap(),
        NetworkStatus::NoEligibleInterface
    );
    handle.stop().unwrap();
}

#[test]
#[ignore = "starts the mdns-sd thread, which binds UDP on all interfaces (Windows Firewall or macOS Local Network prompt); run with --ignored"]
fn dropping_a_handle_ends_its_thread_and_frees_the_port() {
    let installation = super::super::test_fixture::Installation::new();
    const PORT: u16 = 47355;
    let policy = InterfacePolicy::named(["no such interface"]);
    for _ in 0..3 {
        let browser = Browser::start_on_port(&installation, &policy, PORT).unwrap();
        drop(browser);
    }
    let mut browser = Browser::start_on_port(&installation, &policy, PORT).unwrap();
    assert_eq!(browser.poll(Duration::ZERO), Ok(Vec::new()));
    installation.set_collaboration_enabled(false).unwrap();
    assert!(matches!(
        browser.poll(Duration::ZERO),
        Err(DiscoveryError::Capability(_))
    ));
}
