//! Windows supplies both a network profile and a stable adapter identity for each local address.
//! No other platform automatically restores a listener until it can make the same trust decision.

use peer_spec_core::phone_access::RememberedPhoneNetwork;
use std::net::Ipv4Addr;

/// Addresses can change with DHCP. Only a single unambiguous address on the saved profile qualifies.
pub(crate) fn address_on(network: RememberedPhoneNetwork) -> Option<Ipv4Addr> {
    let routes = private_routes()?;
    matching_address(&routes, network)
}

fn matching_address(
    routes: &[(Ipv4Addr, RememberedPhoneNetwork)],
    network: RememberedPhoneNetwork,
) -> Option<Ipv4Addr> {
    let mut matches = routes.iter().filter(|(_, id)| *id == network);
    let address = matches.next()?.0;
    (matches.next().is_none() && routes.iter().filter(|(ip, _)| *ip == address).count() == 1)
        .then_some(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_requires_the_same_network_and_adapter_and_one_unambiguous_address() {
        let home = RememberedPhoneNetwork::new(1, 2).unwrap();
        let other_network = RememberedPhoneNetwork::new(1, 3).unwrap();
        let other_adapter = RememberedPhoneNetwork::new(2, 2).unwrap();
        let first = Ipv4Addr::new(192, 168, 1, 2);
        let next = Ipv4Addr::new(192, 168, 1, 3);
        assert_eq!(matching_address(&[], home), None);
        assert_eq!(
            matching_address(&[(first, other_network), (next, other_adapter)], home),
            None
        );
        assert_eq!(matching_address(&[(next, home)], home), Some(next));
        assert_eq!(matching_address(&[(first, home), (next, home)], home), None);
        assert_eq!(
            matching_address(&[(first, home), (first, other_network)], home),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "deliberate live check requires a Windows Private network"]
    fn selected_windows_private_route_round_trips() {
        let address: Ipv4Addr = std::env::var("PEER_SPEC_TEST_PRIVATE_IP")
            .unwrap()
            .parse()
            .unwrap();
        let network =
            network_at(address).expect("the selected address should have one live Private network");
        assert_eq!(address_on(network), Some(address));
    }
}

/// Consent can only be recorded while the specific selected address is currently Private.
pub(crate) fn network_at(address: Ipv4Addr) -> Option<RememberedPhoneNetwork> {
    let routes = private_routes()?;
    let mut matches = routes.iter().filter(|(ip, _)| *ip == address);
    let network = matches.next()?.1;
    (matches.next().is_none() && routes.iter().filter(|(_, id)| *id == network).count() == 1)
        .then_some(network)
}

#[cfg(not(windows))]
fn private_routes() -> Option<Vec<(Ipv4Addr, RememberedPhoneNetwork)>> {
    None
}

#[cfg(windows)]
fn private_routes() -> Option<Vec<(Ipv4Addr, RememberedPhoneNetwork)>> {
    use std::collections::HashMap;
    use windows::Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Networking::NetworkListManager::{
            INetworkListManager, NLM_NETWORK_CATEGORY_PRIVATE, NetworkListManager,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance,
            CoInitializeEx, CoUninitialize,
        },
    };

    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: only balance our own successful initialization on this thread.
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }
    // SAFETY: no reserved arguments, COM interfaces stay in this apartment and drop before it.
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if init.is_err() && init != RPC_E_CHANGED_MODE {
        return None;
    }
    let _apartment = Apartment(init.is_ok());
    let mut adapters = HashMap::new();
    // SAFETY: typed Network List Manager methods initialize their outputs. Next has exactly
    // one output slot and a live fetched-count pointer. COM owns all returned interfaces.
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(
            &NetworkListManager,
            None,
            CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
        )
        .ok()?;
        let connections = manager.GetNetworkConnections().ok()?;
        loop {
            let mut slot = [None];
            let mut count = 0;
            connections.Next(&mut slot, Some(&mut count)).ok()?;
            if count == 0 {
                break;
            }
            let connection = slot[0].take()?;
            if !connection.IsConnected().ok()?.as_bool() {
                continue;
            }
            let adapter = connection.GetAdapterId().ok()?.to_u128();
            let profile = connection.GetNetwork().ok()?;
            let identity = (profile.GetCategory().ok()? == NLM_NETWORK_CATEGORY_PRIVATE)
                .then(|| {
                    RememberedPhoneNetwork::new(adapter, profile.GetNetworkId().ok()?.to_u128())
                })
                .flatten();
            // A public or ambiguous adapter cannot qualify even if one entry is private.
            adapters
                .entry(adapter)
                .and_modify(|existing| *existing = None)
                .or_insert(identity);
        }
    }
    let mut addresses = HashMap::new();
    for (address, adapter) in adapter_addresses()? {
        let identity = adapters.get(&adapter).copied().flatten();
        addresses
            .entry(address)
            .and_modify(|existing| *existing = None)
            .or_insert(identity);
    }
    Some(
        addresses
            .into_iter()
            .filter_map(|(address, network)| Some((address, network?)))
            .collect(),
    )
}

#[cfg(windows)]
fn adapter_addresses() -> Option<Vec<(Ipv4Addr, u128)>> {
    use std::ptr::NonNull;
    use windows::{
        Win32::{
            NetworkManagement::IpHelper::{
                ConvertInterfaceLuidToGuid, FreeMibTable, GetUnicastIpAddressTable,
                MIB_UNICASTIPADDRESS_TABLE,
            },
            Networking::WinSock::{AF_INET, IpDadStatePreferred},
        },
        core::GUID,
    };
    struct Table(NonNull<MIB_UNICASTIPADDRESS_TABLE>);
    impl Drop for Table {
        fn drop(&mut self) {
            // SAFETY: GetUnicastIpAddressTable allocated this table and we own its only free.
            unsafe {
                FreeMibTable(self.0.as_ptr().cast());
            }
        }
    }
    let mut raw = std::ptr::null_mut();
    // SAFETY: the OS initializes an owned table on success; AF_INET restricts the address union
    // to IPv4. The flexible trailing array contains exactly NumEntries rows and outlives this scan.
    unsafe {
        GetUnicastIpAddressTable(AF_INET, &mut raw).ok().ok()?;
        let table = Table(NonNull::new(raw)?);
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table.0.as_ptr()).Table)
                .cast::<windows::Win32::NetworkManagement::IpHelper::MIB_UNICASTIPADDRESS_ROW>(),
            (*raw).NumEntries as usize,
        );
        let mut addresses = Vec::new();
        for row in rows {
            if row.DadState != IpDadStatePreferred || row.Address.si_family != AF_INET {
                continue;
            }
            let address = Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            if !address.is_private() {
                continue;
            }
            let mut guid = GUID::zeroed();
            ConvertInterfaceLuidToGuid(&row.InterfaceLuid, &mut guid)
                .ok()
                .ok()?;
            addresses.push((address, guid.to_u128()));
        }
        Some(addresses)
    }
}
