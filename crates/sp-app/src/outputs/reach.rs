//! Where an output may send, judged by the addresses a target's name resolves to as it is sent,
//! not only by how it was written: a name on the internet can resolve to the local network, and a
//! `.local` name to anywhere.
//!
//! - **Never**, for any output: an unspecified address (`0.0.0.0/8`, `::`), a multicast or the
//!   broadcast address, and the addresses clouds answer their own machines' questions on
//!   (`169.254.169.254`, `169.254.170.2`, `100.100.100.200`, `fd00:ec2::254`), however written (an IPv4 address
//!   inside an IPv6 one, mapped, behind NAT64 or in the old `::a.b.c.d` form, is judged as the IPv4
//!   address).
//! - **Local only** (OSC, and a webhook by `http`): every address the name resolves to is this
//!   computer or its local network ([`sp_video::web_proxy::is_local_address`]: loopback, the
//!   private ranges, link-local, the shared range `100.64.0.0/10`, unique local IPv6, this
//!   computer's own address and its IPv6 /64).
//! - **Anywhere else** (a webhook by `https`): any address not in the first list. The local
//!   network is allowed too, since an `https` webhook may be the church's own server.
//! - **Never this computer, for an output a remote page set up** (`judge_from_page`): a loopback
//!   or unspecified address, however written, or one of this computer's own addresses. Its
//!   services that listen only there are the computer's; set up at the computer, an output may
//!   send there (Node-RED or a show program beside SoftPresenter).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

/// Why an address was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is never sent to (see the module's notes).
    Never,
    /// It is outside the local network, and the output sends there only.
    NotLocal,
    /// It is this computer, and a remote page set the output up.
    ThisComputer,
}

/// The IPv4 address an IPv6 one carries, mapped (`::ffff:a.b.c.d`) or behind NAT64
/// (`64:ff9b::a.b.c.d`), or the address as it is.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let s = v6.segments();
            // Behind NAT64, or the old "IPv4-compatible" form `::a.b.c.d` (not `::` or `::1`).
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] || (s[..6] == [0; 6] && s[6] != 0) {
                let [a, b] = s[6].to_be_bytes();
                let [c, d] = s[7].to_be_bytes();
                return IpAddr::V4(Ipv4Addr::new(a, b, c, d));
            }
            IpAddr::V6(v6)
        }
        v4 => v4,
    }
}

/// Whether `ip` is one no output ever sends to.
pub fn never(ip: IpAddr) -> bool {
    const METADATA_V4: [Ipv4Addr; 3] = [
        Ipv4Addr::new(169, 254, 169, 254),
        Ipv4Addr::new(169, 254, 170, 2),
        // Inside the shared range counted as local, so named here.
        Ipv4Addr::new(100, 100, 100, 200),
    ];
    const METADATA_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254);
    match canonical(ip) {
        IpAddr::V4(v4) => v4.octets()[0] == 0 || v4.is_multicast() || v4.is_broadcast() || METADATA_V4.contains(&v4),
        IpAddr::V6(v6) => v6.is_unspecified() || v6.is_multicast() || v6 == METADATA_V6,
    }
}

/// Whether an output may send to `ip`: never to the addresses no output sends to, and only to the
/// local network when `local_only`. `is_local` is [`sp_video::web_proxy::is_local_address`],
/// given here so tests can say what is local.
pub fn judge(ip: IpAddr, local_only: bool, is_local: impl Fn(IpAddr) -> bool) -> Result<(), Refusal> {
    if never(ip) {
        Err(Refusal::Never)
    } else if local_only && !(is_local(ip) || is_local(canonical(ip))) {
        Err(Refusal::NotLocal)
    } else {
        Ok(())
    }
}

/// Every address `ip`s, judged: all must pass, or the first refused says why. An empty list is
/// refused as not local (nothing was found to send to).
pub fn judge_all(ips: &[IpAddr], local_only: bool, is_local: impl Fn(IpAddr) -> bool) -> Result<(), Refusal> {
    if ips.is_empty() {
        return Err(Refusal::NotLocal);
    }
    ips.iter().try_for_each(|ip| judge(*ip, local_only, &is_local))
}

/// Whether `ip` is this computer itself: a loopback or unspecified address, however written (an
/// IPv4 one inside an IPv6 one too), or one of this computer's own addresses (the address it
/// would send from to reach `ip` is `ip` itself).
pub fn is_this_computer(ip: IpAddr) -> bool {
    let ip = canonical(ip);
    ip.is_loopback() || ip.is_unspecified() || route_source(ip) == Some(ip)
}

/// The address the system would send from to reach `peer`. Connecting a UDP socket only picks
/// a route; nothing is sent.
fn route_source(peer: IpAddr) -> Option<IpAddr> {
    let any = match peer {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((peer, 9)).ok()?;
    Some(canonical(socket.local_addr().ok()?.ip()))
}

/// What an output a remote page set up may send to, beside the rest: none of the addresses its
/// name resolved to may be this computer (`is_here`, which is [`is_this_computer`], given here so
/// tests can say what is here).
pub fn judge_from_page(ips: &[IpAddr], is_here: impl Fn(IpAddr) -> bool) -> Result<(), Refusal> {
    if ips.iter().any(|ip| is_here(*ip)) { Err(Refusal::ThisComputer) } else { Ok(()) }
}

/// Whether `host` resolves to this computer: what a remote page's `output add` or `output set`
/// is checked for before it is carried out, on a thread of its own (it waits for the network).
/// A name that isn't found is not: what it resolves to is judged again as each message is sent.
pub fn resolves_here(host: &str, port: u16, is_here: impl Fn(IpAddr) -> bool) -> bool {
    use std::net::ToSocketAddrs;
    (host.trim_start_matches('[').trim_end_matches(']'), port)
        .to_socket_addrs()
        .is_ok_and(|mut found| found.any(|address| is_here(address.ip())))
}

/// The app's own judgement of what is local.
pub fn is_local(ip: IpAddr) -> bool {
    sp_video::web_proxy::is_local_address(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an address")
    }

    /// What the tests count as local: the private, loopback, link-local and shared ranges, and
    /// unique local IPv6, as the app does (less this computer's own address, which tests can't
    /// know).
    fn local(ip: IpAddr) -> bool {
        match canonical(ip) {
            IpAddr::V4(v4) => {
                let [a, b, ..] = v4.octets();
                v4.is_private() || v4.is_loopback() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
            }
            IpAddr::V6(v6) => {
                v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        }
    }

    #[test]
    fn some_addresses_are_never_sent_to() {
        for text in [
            "0.0.0.0",
            "0.1.2.3",
            "::",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "ff02::1",
            "169.254.169.254",
            "169.254.170.2",
            "fd00:ec2::254",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "::ffff:0.0.0.0",
            "::ffff:224.0.0.251",
            "::a9fe:a9fe",
            "100.100.100.200",
        ] {
            assert!(never(ip(text)), "{text}");
            for local_only in [false, true] {
                assert_eq!(judge(ip(text), local_only, local), Err(Refusal::Never), "{text}");
            }
        }
        for text in ["169.254.10.20", "192.168.1.20", "8.8.8.8", "fe80::1", "100.100.100.100", "127.0.0.1"] {
            assert!(!never(ip(text)), "{text}");
        }
    }

    #[test]
    fn local_only_means_every_address_is_local() {
        for text in [
            "192.168.1.20",
            "10.0.0.5",
            "172.16.4.4",
            "127.0.0.1",
            "::1",
            "169.254.10.20",
            "100.101.102.103",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.20",
            "64:ff9b::c0a8:0114",
        ] {
            assert_eq!(judge(ip(text), true, local), Ok(()), "{text}");
        }
        for text in ["8.8.8.8", "1.1.1.1", "2606:4700::1111", "::ffff:8.8.8.8", "172.32.0.1", "100.128.0.1"] {
            assert_eq!(judge(ip(text), true, local), Err(Refusal::NotLocal), "{text}");
            assert_eq!(judge(ip(text), false, local), Ok(()), "{text} by https");
        }
        // A name resolving to a local address and an outside one is refused as a whole: the
        // system could send to either.
        let both = [ip("192.168.1.20"), ip("8.8.8.8")];
        assert_eq!(judge_all(&both, true, local), Err(Refusal::NotLocal));
        assert_eq!(judge_all(&both, false, local), Ok(()));
        assert_eq!(judge_all(&[ip("8.8.8.8"), ip("169.254.169.254")], false, local), Err(Refusal::Never));
        assert_eq!(judge_all(&[], false, local), Err(Refusal::NotLocal));
    }

    #[test]
    fn this_computer_is_its_loopback_and_its_own_addresses_however_written() {
        for text in ["127.0.0.1", "127.9.9.9", "::1", "::ffff:127.0.0.1", "0.0.0.0", "::", "64:ff9b::7f00:1"] {
            assert!(is_this_computer(ip(text)), "{text}");
        }
        for text in ["192.0.2.10", "8.8.8.8", "2001:db8::1"] {
            assert!(!is_this_computer(ip(text)), "{text}");
        }
        // This computer's own address, where it has one on a network: the one it sends from.
        if let Some(own) = route_source(ip("192.0.2.10")).filter(|own| !own.is_unspecified()) {
            assert!(is_this_computer(own), "{own}");
        }
        // A page's output: refused if any address its name gives is here.
        let here = |ip: IpAddr| ip == "192.168.1.5".parse::<IpAddr>().unwrap() || ip.is_loopback();
        assert_eq!(judge_from_page(&[ip("192.168.1.20")], here), Ok(()));
        assert_eq!(judge_from_page(&[ip("192.168.1.20"), ip("192.168.1.5")], here), Err(Refusal::ThisComputer));
        assert_eq!(judge_from_page(&[ip("127.0.0.1")], here), Err(Refusal::ThisComputer));
        // `localhost` is found on every computer, and is here.
        assert!(resolves_here("localhost", 9000, is_this_computer));
        assert!(!resolves_here("no-such-name.invalid", 9000, is_this_computer), "a name not found is not");
    }
}
