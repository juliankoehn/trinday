//! Keeps addresses that users enter away from the network this server is in.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Looks up names, but only knows addresses on the public internet.
/// The connection goes to exactly the addresses checked here, so a name cannot change its mind in between.
pub struct Outside;

impl Resolve for Outside {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|address| is_outside(address.ip())).collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

pub fn is_outside(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_outside_v4(ip),
        IpAddr::V6(ip) => match (ip.to_ipv4_mapped(), ip.segments()) {
            (Some(ip), _) => is_outside_v4(ip),
            // Reserved, for documentation, or with an IPv4 address inside.
            (_, [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002 | 0x3fff, ..]) => false,
            (_, [first, ..]) => first & 0xe000 == 0x2000,
        },
    }
}

fn is_outside_v4(ip: Ipv4Addr) -> bool {
    let reserved = matches!(ip.octets(), [0, ..] | [100, 64..=127, ..] | [192, 0, 0, _] | [192, 88, 99, _] | [198, 18..=19, ..] | [240..=255, ..]);
    !(reserved || ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() || ip.is_documentation())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_count() {
        for ip in ["1.1.1.1", "100.63.0.1", "172.32.0.1", "2606:4700::1111", "2a01:4f8::1", "::ffff:1.1.1.1"] {
            assert!(is_outside(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "0.0.0.0", "10.1.2.3", "100.100.0.1", "127.0.0.1", "169.254.169.254", "172.16.0.1", "192.168.1.1", "198.18.0.1", "224.0.0.1", "255.255.255.255",
            "::", "::1", "::ffff:127.0.0.1", "::127.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::", "2001:db8::1", "2001::1", "fc00::1", "fd12::1", "fe80::1", "ff02::1",
        ] {
            assert!(!is_outside(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn names_of_this_computer_lead_nowhere() {
        assert!(Outside.resolve("localhost".parse().unwrap()).await.is_err());
    }
}
