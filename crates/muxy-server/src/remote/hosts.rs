use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use muxy_protocol::MAX_PAIRING_HOSTS;

const PRIVATE_TARGETS: [&str; 3] = ["10.0.0.1:9", "172.16.0.1:9", "192.168.0.1:9"];

#[derive(Clone, Debug, Eq, PartialEq)]
struct InterfaceAddress {
    name: String,
    address: Ipv4Addr,
    point_to_point: bool,
}

#[derive(Default)]
struct Discovered {
    bound: Option<Ipv4Addr>,
    routed_default: Option<Ipv4Addr>,
    routed_private: Vec<Ipv4Addr>,
    routed_tailscale: Option<Ipv4Addr>,
    interfaces: Vec<InterfaceAddress>,
    local_name: Option<String>,
}

pub(super) fn candidates(given: &[String]) -> Vec<String> {
    let discovered = Discovered {
        bound: bound_address(),
        routed_default: route_v4("192.0.2.1:9"),
        routed_private: PRIVATE_TARGETS
            .iter()
            .filter_map(|target| route_v4(target))
            .filter(Ipv4Addr::is_private)
            .collect(),
        routed_tailscale: route_v4("100.100.100.100:53").filter(|address| is_tailscale(*address)),
        interfaces: interface_addresses(),
        local_name: local_name(),
    };
    select(given, &discovered)
}

fn select(given: &[String], discovered: &Discovered) -> Vec<String> {
    let mut hosts = given.to_vec();
    if let Some(address) = discovered.bound.filter(|address| usable(*address)) {
        hosts.push(address.to_string());
    }
    let is_tun_or_virtual = |address: Ipv4Addr| {
        discovered.interfaces.iter().any(|iface| {
            iface.address == address && (iface.point_to_point || is_virtual_interface(&iface.name))
        })
    };
    if let Some(address) = discovered
        .routed_default
        .filter(|address| usable(*address) && !is_tun_or_virtual(*address))
    {
        hosts.push(address.to_string());
    }
    for &address in &discovered.routed_private {
        if usable(address) && address.is_private() && !is_tun_or_virtual(address) {
            hosts.push(address.to_string());
        }
    }
    let physical: Vec<Ipv4Addr> = discovered
        .interfaces
        .iter()
        .filter(|iface| {
            !iface.point_to_point && !is_virtual_interface(&iface.name) && usable(iface.address)
        })
        .map(|iface| iface.address)
        .collect();
    for &address in &physical {
        if address.octets()[0] == 10 {
            hosts.push(address.to_string());
        }
    }
    for &address in &physical {
        if address.is_private() {
            hosts.push(address.to_string());
        }
    }
    for &address in &physical {
        hosts.push(address.to_string());
    }
    for &address in &discovered.routed_private {
        if usable(address)
            && address.is_private()
            && !(is_tun_or_virtual(address) && discovered.routed_default == Some(address))
        {
            hosts.push(address.to_string());
        }
    }
    if let Some(address) = discovered.routed_default.filter(|address| usable(*address)) {
        hosts.push(address.to_string());
    }
    if let Some(address) = discovered
        .routed_tailscale
        .filter(|address| is_tailscale(*address))
    {
        hosts.push(address.to_string());
    }
    if let Some(name) = &discovered.local_name {
        hosts.push(name.clone());
    }
    unique(hosts)
}

fn unique(hosts: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(MAX_PAIRING_HOSTS);
    for host in hosts {
        if kept.len() < MAX_PAIRING_HOSTS
            && !kept.iter().any(|known| known.eq_ignore_ascii_case(&host))
        {
            kept.push(host);
        }
    }
    kept
}

pub(super) fn display_name() -> String {
    let name = node_name();
    let name = name.strip_suffix(".local").unwrap_or(&name);
    if name.is_empty() {
        "Muxy".into()
    } else {
        name.into()
    }
}

fn bound_address() -> Option<Ipv4Addr> {
    std::env::var_os("MUXY_REMOTE_BIND")?.to_str()?.parse().ok()
}

fn route_v4(target: &str) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(target).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if usable(address) => Some(address),
        _ => None,
    }
}

fn usable(address: Ipv4Addr) -> bool {
    !address.is_loopback()
        && !address.is_unspecified()
        && !address.is_link_local()
        && !address.is_broadcast()
        && !address.is_multicast()
        && !is_benchmarking(address)
}

fn is_benchmarking(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 198 && (second == 18 || second == 19)
}

fn is_tailscale(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && (64..128).contains(&second)
}

fn is_virtual_interface(name: &str) -> bool {
    const PREFIXES: [&str; 14] = [
        "docker", "br-", "virbr", "veth", "cni", "flannel", "cali", "podman", "lxc", "lxd", "anpi",
        "awdl", "llw", "bridge",
    ];
    let lower = name.to_ascii_lowercase();
    lower == "ap1" || PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn interface_addresses() -> Vec<InterfaceAddress> {
    struct IfAddrs(*mut libc::ifaddrs);

    impl Drop for IfAddrs {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { libc::freeifaddrs(self.0) };
            }
        }
    }

    fn has_flag(flags: u32, flag: i32) -> bool {
        u32::try_from(flag).is_ok_and(|bit| flags & bit != 0)
    }

    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&raw mut head) } != 0 || head.is_null() {
        return Vec::new();
    }
    let _guard = IfAddrs(head);
    let mut addresses = Vec::new();
    let mut current = head;
    while !current.is_null() {
        let iface = unsafe { &*current };
        current = iface.ifa_next;
        let flags = iface.ifa_flags;
        if !has_flag(flags, libc::IFF_UP)
            || !has_flag(flags, libc::IFF_RUNNING)
            || has_flag(flags, libc::IFF_LOOPBACK)
            || iface.ifa_addr.is_null()
            || iface.ifa_name.is_null()
        {
            continue;
        }
        let family = unsafe { i32::from((*iface.ifa_addr).sa_family) };
        if family != libc::AF_INET {
            continue;
        }
        #[allow(clippy::cast_ptr_alignment)]
        let sockaddr =
            unsafe { std::ptr::read_unaligned(iface.ifa_addr.cast::<libc::sockaddr_in>()) };
        let address = Ipv4Addr::from(sockaddr.sin_addr.s_addr.to_ne_bytes());
        let name = unsafe { std::ffi::CStr::from_ptr(iface.ifa_name) }
            .to_string_lossy()
            .into_owned();
        addresses.push(InterfaceAddress {
            name,
            address,
            point_to_point: has_flag(flags, libc::IFF_POINTOPOINT),
        });
    }
    addresses
}

#[cfg(not(unix))]
fn interface_addresses() -> Vec<InterfaceAddress> {
    Vec::new()
}

fn local_name() -> Option<String> {
    let name = node_name();
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
    {
        return None;
    }
    Some(if name.contains('.') {
        name
    } else {
        format!("{name}.local")
    })
}

fn node_name() -> String {
    #[cfg(unix)]
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    name.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(name: &str, ip: [u8; 4], point_to_point: bool) -> InterfaceAddress {
        InterfaceAddress {
            name: name.into(),
            address: Ipv4Addr::from(ip),
            point_to_point,
        }
    }

    #[test]
    fn fake_ip_tun_default_route_is_skipped_in_favor_of_corporate_lan() {
        let discovered = Discovered {
            routed_default: Some(Ipv4Addr::new(198, 18, 0, 1)),
            routed_private: vec![Ipv4Addr::new(10, 85, 20, 14)],
            interfaces: vec![
                iface("utun4", [198, 18, 0, 1], true),
                iface("en0", [10, 85, 20, 14], false),
                iface("docker0", [172, 17, 0, 1], false),
                iface("anpi0", [169, 254, 1, 2], false),
            ],
            local_name: Some("workstation.local".into()),
            ..Discovered::default()
        };
        assert_eq!(
            select(&[], &discovered),
            vec!["10.85.20.14", "workstation.local"]
        );
    }

    #[test]
    fn physical_corporate_lan_precedes_point_to_point_tun_default_route() {
        let discovered = Discovered {
            routed_default: Some(Ipv4Addr::new(172, 19, 0, 1)),
            routed_private: vec![Ipv4Addr::new(172, 19, 0, 1)],
            interfaces: vec![
                iface("utun4", [172, 19, 0, 1], true),
                iface("en0", [10, 12, 34, 56], false),
                iface("en1", [30, 18, 62, 14], false),
                iface("br-abc123", [172, 20, 0, 1], false),
            ],
            local_name: Some("devbox.local".into()),
            ..Discovered::default()
        };
        assert_eq!(
            select(&[], &discovered),
            vec!["10.12.34.56", "30.18.62.14", "172.19.0.1", "devbox.local"]
        );
    }

    #[test]
    fn routed_corporate_vpn_is_included_alongside_home_lan_and_given_comes_first() {
        let discovered = Discovered {
            routed_default: Some(Ipv4Addr::new(192, 168, 1, 5)),
            routed_private: vec![Ipv4Addr::new(10, 90, 1, 2)],
            routed_tailscale: Some(Ipv4Addr::new(100, 80, 1, 2)),
            interfaces: vec![
                iface("en0", [192, 168, 1, 5], false),
                iface("utun5", [10, 90, 1, 2], true),
            ],
            local_name: Some("laptop.local".into()),
            ..Discovered::default()
        };
        assert_eq!(
            select(&[], &discovered),
            vec!["192.168.1.5", "10.90.1.2", "100.80.1.2", "laptop.local"]
        );
        assert_eq!(
            select(&["10.90.1.2".into()], &discovered),
            vec!["10.90.1.2", "192.168.1.5", "100.80.1.2", "laptop.local"]
        );
    }

    #[test]
    fn bound_address_comes_after_given_and_loopback_is_ignored() {
        let discovered = Discovered {
            bound: Some(Ipv4Addr::new(10, 2, 3, 4)),
            routed_default: Some(Ipv4Addr::new(192, 168, 1, 5)),
            ..Discovered::default()
        };
        assert_eq!(select(&[], &discovered), vec!["10.2.3.4", "192.168.1.5"]);
        let loopback = Discovered {
            bound: Some(Ipv4Addr::LOCALHOST),
            routed_default: Some(Ipv4Addr::new(192, 168, 1, 5)),
            ..Discovered::default()
        };
        assert_eq!(select(&[], &loopback), vec!["192.168.1.5"]);
    }
}
