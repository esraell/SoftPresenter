//! Looks for Wi-Fi while NDI is in use. Only the worker asks the system about interfaces.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::i18n::t;

const EVERY: Duration = Duration::from_secs(60);
type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Wifi,
    Ethernet,
}

struct Interface {
    name: String,
    kind: Kind,
    up: bool,
    address: Ipv4Addr,
}

impl Interface {
    fn usable(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        self.up
            && !self.address.is_loopback()
            && !self.address.is_link_local()
            && !self.address.is_unspecified()
            && ![
                "utun",
                "ipsec",
                "awdl",
                "llw",
                "bridge",
                "br-",
                "virbr",
                "vmnet",
                "vboxnet",
                "docker",
                "veth",
                "tun",
                "tap",
                "tailscale",
                "zerotier",
                "zt",
                "wg",
                "vpn",
                "ppp",
            ]
            .iter()
            .any(|&prefix| name.starts_with(prefix))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Network {
    OnlyWifi,
    WifiAndWired,
    NoWifi,
    Unknown,
}

struct Reading {
    network: Network,
    interfaces: Vec<String>,
}

fn classify(interfaces: &[Interface]) -> Reading {
    let mut wifi = false;
    let mut wired = false;
    let mut names = Vec::new();
    for interface in interfaces.iter().filter(|interface| interface.usable()) {
        let kind = match interface.kind {
            Kind::Wifi => {
                wifi = true;
                "Wi-Fi"
            }
            Kind::Ethernet => {
                wired = true;
                "Ethernet"
            }
        };
        names.push(format!("{} ({kind})", interface.name.replace(char::is_control, " ")));
    }
    names.sort_unstable();
    names.dedup();
    let network = match (wifi, wired) {
        (true, false) => Network::OnlyWifi,
        (true, true) => Network::WifiAndWired,
        (false, true) => Network::NoWifi,
        (false, false) => Network::Unknown,
    };
    Reading { network, interfaces: names }
}

fn notice(previous_known: Option<Network>, network: Network) -> (Option<Network>, Option<&'static str>) {
    if network == Network::Unknown || previous_known == Some(network) {
        return (previous_known, None);
    }
    let words = match network {
        Network::OnlyWifi => Some(t(
            "notices.ndi.only_wifi",
            "NDI is going over Wi-Fi, which can make NDI video jittery or drop frames. A wired network connection is steadier.",
        )),
        Network::WifiAndWired => Some(t(
            "notices.ndi.wifi_and_wired",
            "This computer is on Wi-Fi and a wired network, so NDI may go over Wi-Fi, which can make NDI video jittery or drop frames. If the other NDI computers are on the wired network too, turning Wi-Fi off keeps NDI on the cable.",
        )),
        Network::NoWifi | Network::Unknown => None,
    };
    (Some(network), words)
}

#[derive(Default)]
pub struct Check {
    last: Option<Network>,
    last_known: Option<Network>,
    next: Option<Instant>,
    pending: Option<Receiver<Reading>>,
    wake: Option<Wake>,
}

impl Check {
    pub fn tick(
        &mut self,
        active: bool,
        now: Instant,
        prepare_wake: impl FnOnce() -> Wake,
    ) -> (Option<Instant>, Option<&'static str>) {
        if !active {
            self.next = None;
        }
        let mut said = None;
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(reading) => {
                    self.pending = None;
                    // A result from a spell of NDI use that ended is discarded.
                    if self.next.is_some() {
                        said = self.observed(reading);
                    }
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => return (None, None),
            }
        }
        if active && self.next.is_none_or(|at| at <= now) {
            self.next = Some(now + EVERY);
            let (tx, rx) = mpsc::channel();
            let wake = Arc::clone(self.wake.get_or_insert_with(prepare_wake));
            self.pending = std::thread::Builder::new()
                .name("ndi network".to_owned())
                .spawn(move || {
                    let _ = tx.send(classify(&list()));
                    wake();
                })
                .ok()
                .map(|_| rx);
        }
        (self.next, said)
    }

    fn observed(&mut self, reading: Reading) -> Option<&'static str> {
        let network = reading.network;
        if self.last.replace(network) != Some(network) {
            let state = match network {
                Network::OnlyWifi => "Wi-Fi only",
                Network::WifiAndWired => "Wi-Fi and wired",
                Network::NoWifi => "wired only",
                Network::Unknown => "unknown",
            };
            let names = reading.interfaces.join(", ");
            let names = if names.is_empty() { "no usable interfaces" } else { &names };
            crate::applog::event("ndi", &format!("network: {state} ({names})"));
        }
        let (known, said) = notice(self.last_known, network);
        self.last_known = known;
        said
    }
}

#[cfg(any(target_os = "macos", windows))]
fn hardware_kind(wifi: bool) -> Kind {
    if wifi { Kind::Wifi } else { Kind::Ethernet }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn list() -> Vec<Interface> {
    use nix::net::if_::InterfaceFlags as Flags;

    let Ok(addresses) = nix::ifaddrs::getifaddrs() else { return Vec::new() };
    #[cfg(target_os = "macos")]
    let kinds: std::collections::HashMap<_, _> = sp_ndi::mac_network_interfaces().into_iter().collect();

    addresses
        .filter_map(|entry| {
            if entry.flags.intersects(Flags::IFF_LOOPBACK | Flags::IFF_POINTOPOINT) {
                return None;
            }
            let address = entry.address?.as_sockaddr_in()?.ip();
            let name = entry.interface_name;
            #[cfg(target_os = "macos")]
            let kind = hardware_kind(*kinds.get(&name)?);
            #[cfg(target_os = "linux")]
            let kind = linux_kind(&name)?;
            let up = entry.flags.contains(Flags::IFF_UP | Flags::IFF_RUNNING);
            Some(Interface { name, kind, up, address })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn linux_kind(name: &str) -> Option<Kind> {
    use std::path::Path;

    let interface = Path::new("/sys/class/net").join(name);
    // A physical interface has a device behind it. Virtual Ethernet devices such as
    // bridges, veths and TAP adapters can otherwise have the same link type as a real port.
    if !interface.join("device").exists() {
        return None;
    }
    if interface.join("wireless").exists() || interface.join("phy80211").exists() {
        return Some(Kind::Wifi);
    }
    // Linux ARPHRD_ETHER is 1.
    std::fs::read_to_string(interface.join("type")).is_ok_and(|kind| kind.trim() == "1").then_some(Kind::Ethernet)
}

#[cfg(windows)]
fn list() -> Vec<Interface> {
    sp_winapi::network_interfaces()
        .into_iter()
        .map(|(name, wifi, address)| Interface { name, kind: hardware_kind(wifi), up: true, address })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn interface(name: &str, kind: Kind) -> Interface {
        Interface { name: name.to_owned(), kind, up: true, address: Ipv4Addr::new(192, 168, 1, 2) }
    }

    #[test]
    fn classifies_wifi_and_ethernet() {
        use Kind::{Ethernet, Wifi};
        use Network::{NoWifi, OnlyWifi, Unknown, WifiAndWired};

        assert_eq!(classify(&[interface("en0", Wifi)]).network, OnlyWifi);
        let both = classify(&[interface("en0", Wifi), interface("en1", Ethernet), interface("en0", Wifi)]);
        assert_eq!(both.network, WifiAndWired);
        assert_eq!(both.interfaces, ["en0 (Wi-Fi)", "en1 (Ethernet)"]);
        assert_eq!(classify(&[interface("en1", Ethernet)]).network, NoWifi);
        assert_eq!(classify(&[interface("en0", Wifi), interface("tun0", Ethernet)]).network, OnlyWifi);
        assert_eq!(
            classify(&[
                interface("en1", Ethernet),
                interface("utun0", Ethernet),
                interface("awdl0", Wifi),
                interface("llw0", Wifi),
            ])
            .network,
            NoWifi
        );
        assert_eq!(classify(&[]).network, Unknown);
        let down = Interface { up: false, ..interface("en0", Wifi) };
        let link_local = Interface { address: Ipv4Addr::new(169, 254, 1, 2), ..interface("en1", Ethernet) };
        let loopback = Interface { address: Ipv4Addr::LOCALHOST, ..interface("lo", Ethernet) };
        assert_eq!(classify(&[down, link_local, loopback, interface("vEthernet", Ethernet)]).network, Unknown);
    }

    #[test]
    fn notices_follow_changes_in_known_network() {
        use Network::{NoWifi, OnlyWifi, Unknown, WifiAndWired};

        let mut known = None;
        for (network, expected) in [
            (OnlyWifi, true),
            (OnlyWifi, false),
            (WifiAndWired, true),
            (Unknown, false),
            (WifiAndWired, false),
            (NoWifi, false),
            (OnlyWifi, true),
        ] {
            let (next, said) = notice(known, network);
            assert_eq!(said.is_some(), expected, "{network:?}");
            known = next;
        }
    }

    #[test]
    fn wifi_notices_have_the_requested_english_words() {
        with_language(Language::English, || {
            assert_eq!(
                notice(None, Network::OnlyWifi).1,
                Some(
                    "NDI is going over Wi-Fi, which can make NDI video jittery or drop frames. A wired network connection is steadier."
                )
            );
            assert_eq!(
                notice(None, Network::WifiAndWired).1,
                Some(
                    "This computer is on Wi-Fi and a wired network, so NDI may go over Wi-Fi, which can make NDI video jittery or drop frames. If the other NDI computers are on the wired network too, turning Wi-Fi off keeps NDI on the cable."
                )
            );
        });
    }

    #[test]
    fn a_network_check_prepares_no_wake_while_idle_or_waiting_for_its_deadline() {
        let now = Instant::now();
        let mut check = Check::default();
        let prepare_wake = || -> Wake { panic!("no check is due") };
        assert_eq!(check.tick(false, now, prepare_wake), (None, None));

        let next = now + EVERY;
        check.next = Some(next);
        assert_eq!(check.tick(true, now, prepare_wake), (Some(next), None));
        assert_eq!(check.tick(false, next, prepare_wake), (None, None));
    }

    #[test]
    fn lists_this_computers_interfaces_without_panicking() {
        let _ = list();
    }
}
