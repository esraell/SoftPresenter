use std::mem::{MaybeUninit, size_of};
use std::net::Ipv4Addr;
use std::ptr::null;

use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, GetIfEntry2, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
    MIB_IF_ROW2,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

pub fn network_interfaces() -> Vec<(String, bool, Ipv4Addr)> {
    let flags =
        GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_FRIENDLY_NAME;
    let mut bytes = 15_000_u32;
    // The required size can change if an adapter comes or goes while Windows is asked.
    for _ in 0..3 {
        let count = (bytes as usize).div_ceil(size_of::<IP_ADAPTER_ADDRESSES_LH>());
        let mut buffer = vec![MaybeUninit::<IP_ADAPTER_ADDRESSES_LH>::uninit(); count];
        let head = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: The buffer is aligned for the result and holds at least bytes bytes.
        // Reserved is null as required. Only a successful answer is read.
        let result = unsafe { GetAdaptersAddresses(u32::from(AF_INET), flags, null(), head, &mut bytes) };
        match result {
            ERROR_BUFFER_OVERFLOW => continue,
            ERROR_SUCCESS => {
                let mut interfaces = Vec::new();
                let mut current = head;
                // SAFETY: On success Windows filled a null-terminated list whose entries
                // and unicast addresses are valid while the buffer stays here.
                while let Some(adapter) = unsafe { current.as_ref() } {
                    current = adapter.Next;
                    if adapter.OperStatus == IfOperStatusUp
                        && matches!(adapter.IfType, IF_TYPE_IEEE80211 | IF_TYPE_ETHERNET_CSMACD)
                    {
                        append_hardware(adapter, &mut interfaces);
                    }
                }
                return interfaces;
            }
            _ => break,
        }
    }
    Vec::new()
}

fn append_hardware(adapter: &IP_ADAPTER_ADDRESSES_LH, interfaces: &mut Vec<(String, bool, Ipv4Addr)>) {
    let mut row = MIB_IF_ROW2 { InterfaceLuid: adapter.Luid, ..MIB_IF_ROW2::default() };
    // SAFETY: This is a writable row with the LUID of the adapter Windows just returned.
    // GetIfEntry2 uses that LUID and fills the remaining fields on success.
    let result = unsafe { GetIfEntry2(&mut row) };
    // Bit 0 is HardwareInterface. Virtual switches and most VPN adapters also report
    // the Ethernet IfType, so the type alone does not identify hardware.
    if result != ERROR_SUCCESS || row.InterfaceAndOperStatusFlags._bitfield & 1 == 0 {
        return;
    }
    let name = super::from_wide(&row.Alias);
    let wifi = adapter.IfType == IF_TYPE_IEEE80211;
    let mut current = adapter.FirstUnicastAddress;
    // SAFETY: These entries belong to the live GetAdaptersAddresses result and end at null.
    while let Some(unicast) = unsafe { current.as_ref() } {
        current = unicast.Next;
        let socket = unicast.Address;
        if !socket.lpSockaddr.is_null() && socket.iSockaddrLength >= size_of::<SOCKADDR_IN>() as i32 {
            // SAFETY: The pointer is non-null and the length covers a SOCKADDR_IN.
            let socket = unsafe { &*socket.lpSockaddr.cast::<SOCKADDR_IN>() };
            if socket.sin_family != AF_INET {
                continue;
            }
            // SAFETY: The family is IPv4 and S_addr reads its four network-order bytes.
            let address = unsafe { socket.sin_addr.S_un.S_addr };
            interfaces.push((name.clone(), wifi, Ipv4Addr::from(address.to_ne_bytes())));
        }
    }
}
