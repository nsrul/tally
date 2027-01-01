//! Public https hosts only. A private or metadata address never receives the key.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Blocked,
    Unresolved,
}

pub fn classify(host: &str) -> Verdict {
    let name = host.trim_matches('.').to_ascii_lowercase();
    if name.is_empty() || blocked_name(&name) {
        return Verdict::Blocked;
    }
    if let Some(addr) = parse_ip(&name) {
        return if blocked_ip(addr) { Verdict::Blocked } else { Verdict::Allowed };
    }
    match (name.as_str(), 0u16).to_socket_addrs() {
        Ok(iter) => {
            let addrs: Vec<IpAddr> = iter.map(|socket| socket.ip()).collect();
            if addrs.is_empty() {
                Verdict::Unresolved
            } else if addrs.into_iter().any(blocked_ip) {
                Verdict::Blocked
            } else {
                Verdict::Allowed
            }
        }
        Err(_) => Verdict::Unresolved,
    }
}

pub fn blocked_name(host: &str) -> bool {
    let name = host.trim_matches('.').to_ascii_lowercase();
    name.is_empty() || name == "metadata" || name == "instance-data" || name == "metadata.google.internal"
}

pub fn is_numeric(host: &str) -> bool {
    parse_ip(&strip_zone(host).to_ascii_lowercase()).is_some()
}

pub fn blocked_address(presentation: &str) -> bool {
    match parse_ip(&strip_zone(presentation)) {
        Some(addr) => blocked_ip(addr),
        None => true,
    }
}

fn strip_zone(host: &str) -> &str {
    host.split_once('%').map(|(bare, _)| bare).unwrap_or(host)
}

fn parse_ip(host: &str) -> Option<IpAddr> {
    let bare = strip_zone(host);
    bare.parse().ok()
}

fn blocked_ip(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(ip) => ipv4_blocked(ip),
        IpAddr::V6(ip) => ipv6_blocked(ip),
    }
}

fn ipv4_blocked(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 0 || a == 10 || a == 127 || (a == 169 && b == 254) || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) || ip.is_broadcast()
}

fn ipv6_blocked(ip: Ipv6Addr) -> bool {
    let bytes = ip.octets();
    if bytes == [0; 16] {
        return true;
    }
    if bytes[..15].iter().all(|byte| *byte == 0) && bytes[15] == 1 {
        return true;
    }
    if bytes[0] == 0xfe && (bytes[1] & 0xc0) == 0x80 {
        return true;
    }
    if (bytes[0] & 0xfe) == 0xfc {
        return true;
    }
    let mapped = bytes[..10].iter().all(|byte| *byte == 0) && bytes[10] == 0xff && bytes[11] == 0xff;
    if mapped {
        return ipv4_blocked(Ipv4Addr::new(bytes[12], bytes[13], bytes[14], bytes[15]));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_metadata_hosts_are_blocked() {
        assert_eq!(classify("127.0.0.1"), Verdict::Blocked);
        assert_eq!(classify("10.1.2.3"), Verdict::Blocked);
        assert_eq!(classify("192.168.1.1"), Verdict::Blocked);
        assert_eq!(classify("169.254.169.254"), Verdict::Blocked);
        assert_eq!(classify("metadata.google.internal"), Verdict::Blocked);
        assert_eq!(classify("1.1.1.1"), Verdict::Allowed);
        assert_eq!(classify("::1"), Verdict::Blocked);
        // IPv4-compatible form is not the mapped form the guard rejects.
        assert_eq!(classify("::10.1.2.3"), Verdict::Allowed);
        assert_eq!(classify("::ffff:10.1.2.3"), Verdict::Blocked);
    }
}
