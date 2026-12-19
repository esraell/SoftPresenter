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

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Why an address was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is never sent to (see the module's notes).
    Never,
    /// It is outside the local network, and the output sends there only.
    NotLocal,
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
}
