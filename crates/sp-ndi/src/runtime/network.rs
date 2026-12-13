//! The hardware interface types reported by macOS's SystemConfiguration framework.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFArray, CFRetained, CFString};

#[link(name = "SystemConfiguration", kind = "framework")]
unsafe extern "C-unwind" {
    fn SCNetworkInterfaceCopyAll() -> *mut CFArray;
    fn SCNetworkInterfaceGetBSDName(interface: *const c_void) -> *const CFString;
    fn SCNetworkInterfaceGetInterfaceType(interface: *const c_void) -> *const CFString;
    #[link_name = "kSCNetworkInterfaceTypeIEEE80211"]
    static WIFI: &'static CFString;
    #[link_name = "kSCNetworkInterfaceTypeEthernet"]
    static ETHERNET: &'static CFString;
}

/// BSD names of Wi-Fi and Ethernet interfaces, with true for Wi-Fi. The list includes
/// disconnected hardware. Ask off the window and screens threads.
pub fn mac_network_interfaces() -> Vec<(String, bool)> {
    // SAFETY: CopyAll returns null or a retained CFArray, which CFRetained releases.
    let Some(interfaces) = (unsafe { NonNull::new(SCNetworkInterfaceCopyAll()).map(|p| CFRetained::from_raw(p)) })
    else {
        return Vec::new();
    };
    (0..interfaces.count())
        .filter_map(|index| {
            // SAFETY: The index is in bounds. CopyAll's entries are SCNetworkInterfaceRefs.
            // They and their borrowed CFStrings live as long as the array, and the two
            // framework constants are non-null CFStrings for the life of the process.
            let (name, wifi) = unsafe {
                let interface = interfaces.value_at_index(index);
                let name = SCNetworkInterfaceGetBSDName(interface).as_ref()?;
                let kind = SCNetworkInterfaceGetInterfaceType(interface).as_ref()?;
                let wifi = kind == WIFI;
                (wifi || kind == ETHERNET).then_some((name, wifi))?
            };
            Some((name.to_string(), wifi))
        })
        .collect()
}
