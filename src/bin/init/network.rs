use super::config::NetworkConfig;
use super::config::Service;
use std::fs;
use std::mem::size_of;
use std::process::Command;
use std::slice;

const AF_NETLINK: i32 = 16;
const SOCK_RAW: i32 = 3;
const NETLINK_ROUTE: i32 = 0;
const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const NLM_F_REQUEST: u16 = 1;
const NLM_F_ACK: u16 = 4;
const NLM_F_CREATE: u16 = 0x400;
const NLM_F_EXCL: u16 = 0x200;
const NLMSG_ERROR: u16 = 2;
const IFLA_IFNAME: u16 = 3;
const IFLA_LINKINFO: u16 = 18;
const IFLA_INFO_KIND: u16 = 1;
const IFLA_INFO_DATA: u16 = 2;
const VETH_INFO_PEER: u16 = 1;

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(socket: i32, address: *const std::ffi::c_void, length: u32) -> i32;
    fn sendto(
        socket: i32,
        buffer: *const u8,
        length: usize,
        flags: i32,
        address: *const SockAddrNetlink,
        address_length: u32,
    ) -> isize;
    fn recv(socket: i32, buffer: *mut u8, length: usize, flags: i32) -> isize;
    fn close(fd: i32) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SockAddrNetlink {
    family: u16,
    padding: u16,
    pid: u32,
    groups: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NetlinkHeader {
    length: u32,
    message_type: u16,
    flags: u16,
    sequence: u32,
    pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InterfaceMessage {
    family: u8,
    padding: u8,
    device_type: u16,
    index: i32,
    flags: u32,
    change: u32,
}

fn align_netlink(length: usize) -> usize {
    (length + 3) & !3
}

fn append_attribute(message: &mut Vec<u8>, kind: u16, value: &[u8]) {
    let length = 4 + value.len();
    message.extend_from_slice(&(length as u16).to_ne_bytes());
    message.extend_from_slice(&kind.to_ne_bytes());
    message.extend_from_slice(value);
    message.resize(align_netlink(message.len()), 0);
}

fn nested_attribute(kind: u16, value: &[u8]) -> Vec<u8> {
    let mut attribute = Vec::new();
    append_attribute(&mut attribute, kind, value);
    attribute
}

fn interface_bytes() -> Vec<u8> {
    let message = InterfaceMessage {
        family: 0,
        padding: 0,
        device_type: 0,
        index: 0,
        flags: 0,
        change: 0,
    };
    // SAFETY: InterfaceMessage is repr(C), contains no padding pointers, and is copied as bytes.
    unsafe {
        slice::from_raw_parts(
            (&message as *const InterfaceMessage).cast(),
            size_of::<InterfaceMessage>(),
        )
    }
    .to_vec()
}

fn string_attribute(message: &mut Vec<u8>, kind: u16, value: &str) {
    let mut value = value.as_bytes().to_vec();
    value.push(0);
    append_attribute(message, kind, &value);
}

fn link_message(message_type: u16, flags: u16, payload: Vec<u8>) -> Vec<u8> {
    let header = NetlinkHeader {
        length: (size_of::<NetlinkHeader>() + payload.len()) as u32,
        message_type,
        flags,
        sequence: 1,
        pid: 0,
    };
    let mut message = Vec::with_capacity(header.length as usize);
    // SAFETY: NetlinkHeader is repr(C), contains no pointers, and is copied as bytes.
    message.extend_from_slice(unsafe {
        slice::from_raw_parts(
            (&header as *const NetlinkHeader).cast(),
            size_of::<NetlinkHeader>(),
        )
    });
    message.extend_from_slice(&payload);
    message
}

fn netlink_request(message: &[u8], description: &str) -> Result<(), String> {
    let local = SockAddrNetlink {
        family: AF_NETLINK as u16,
        padding: 0,
        pid: 0,
        groups: 0,
    };
    let kernel = SockAddrNetlink {
        family: AF_NETLINK as u16,
        padding: 0,
        pid: 0,
        groups: 0,
    };
    // SAFETY: socket returns an owned descriptor; all sockaddr pointers remain valid for calls.
    let fd = unsafe { socket(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE) };
    if fd < 0 {
        return Err(format!(
            "cannot open rtnetlink for {description}: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: fd and local are valid for bind.
    if unsafe {
        bind(
            fd,
            (&local as *const SockAddrNetlink).cast(),
            size_of::<SockAddrNetlink>() as u32,
        )
    } < 0
    {
        let error = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("cannot bind rtnetlink for {description}: {error}"));
    }
    // SAFETY: message and sockaddr remain valid for sendto.
    let sent = unsafe {
        sendto(
            fd,
            message.as_ptr(),
            message.len(),
            0,
            &kernel,
            size_of::<SockAddrNetlink>() as u32,
        )
    };
    if sent != message.len() as isize {
        let error = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("cannot send rtnetlink {description}: {error}"));
    }
    let mut response = [0_u8; 256];
    // SAFETY: response is writable storage and fd is valid.
    let received = unsafe { recv(fd, response.as_mut_ptr(), response.len(), 0) };
    unsafe { close(fd) };
    if received < size_of::<NetlinkHeader>() as isize {
        return Err(format!("short rtnetlink response for {description}"));
    }
    // SAFETY: received bytes cover a complete header; read_unaligned permits
    // netlink's byte buffer to have any native alignment.
    let header = unsafe { std::ptr::read_unaligned(response.as_ptr().cast::<NetlinkHeader>()) };
    if header.message_type != NLMSG_ERROR || received < 20 {
        return Err(format!("unexpected rtnetlink response for {description}"));
    }
    let error = i32::from_ne_bytes(response[16..20].try_into().unwrap());
    if error == 0 {
        Ok(())
    } else {
        Err(format!(
            "rtnetlink {description} failed with errno {}",
            -error
        ))
    }
}

fn create_bridge(name: &str) -> Result<(), String> {
    let mut kind = Vec::new();
    append_attribute(&mut kind, IFLA_INFO_KIND, b"bridge\0");
    let kind = nested_attribute(IFLA_LINKINFO, &kind);
    let mut payload = interface_bytes();
    string_attribute(&mut payload, IFLA_IFNAME, name);
    payload.extend_from_slice(&kind);
    netlink_request(
        &link_message(
            RTM_NEWLINK,
            NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
            payload,
        ),
        &format!("create bridge {name}"),
    )
}

fn create_veth(host: &str, service: &str) -> Result<(), String> {
    let mut peer = interface_bytes();
    string_attribute(&mut peer, IFLA_IFNAME, service);
    let peer = nested_attribute(VETH_INFO_PEER, &peer);

    let mut data = Vec::new();
    data.extend_from_slice(&peer);
    let data = nested_attribute(IFLA_INFO_DATA, &data);
    let mut kind = Vec::new();
    append_attribute(&mut kind, IFLA_INFO_KIND, b"veth\0");
    kind.extend_from_slice(&data);
    let link_info = nested_attribute(IFLA_LINKINFO, &kind);

    let mut payload = interface_bytes();
    string_attribute(&mut payload, IFLA_IFNAME, host);
    payload.extend_from_slice(&link_info);
    netlink_request(
        &link_message(
            RTM_NEWLINK,
            NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
            payload,
        ),
        &format!("create veth {host}/{service}"),
    )
}

fn busybox(args: &[&str]) -> Result<(), String> {
    let status = Command::new("/bin/busybox")
        .args(args)
        .status()
        .map_err(|error| format!("cannot run busybox {}: {error}", args.join(" ")))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "busybox {} exited with status {}",
            args.join(" "),
            status
        ))
    }
}

fn iptables(args: &[&str]) -> Result<(), String> {
    let status = Command::new("/sbin/iptables")
        .args(args)
        .status()
        .map_err(|error| format!("cannot run iptables: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "iptables {} exited with status {}",
            args.join(" "),
            status
        ))
    }
}

fn interface_exists(name: &str) -> bool {
    fs::read_to_string("/proc/net/dev").is_ok_and(|devices| {
        devices
            .lines()
            .any(|line| line.trim_start().starts_with(&format!("{name}:")))
    })
}

fn service_link_name(service: &Service) -> String {
    let hash = service.name.bytes().fold(5381_u32, |hash, byte| {
        hash.wrapping_mul(33) ^ u32::from(byte)
    });
    format!("hs{hash:08x}")
}

pub fn peer_link_name(service: &Service) -> String {
    format!("p{}", &service_link_name(service)[1..])
}

pub fn prepare_service(service: &Service, pid: i32) -> Result<String, String> {
    let Some(config) = &service.network else {
        return Ok(String::new());
    };
    if config.mode == "disabled" {
        return Ok(String::new());
    }

    const BRIDGE: &str = "hasard0";
    if !interface_exists(BRIDGE) {
        create_bridge(BRIDGE)?;
    }
    let uplink = "eth0";
    busybox(&["ip", "link", "set", uplink, "master", BRIDGE])?;
    busybox(&["ip", "link", "set", uplink, "up"])?;
    busybox(&["ip", "link", "set", BRIDGE, "up"])?;

    let host_link = service_link_name(service);
    let peer_link = peer_link_name(service);
    create_veth(&host_link, &peer_link)?;
    busybox(&["ip", "link", "set", &host_link, "master", BRIDGE])?;
    busybox(&["ip", "link", "set", &host_link, "up"])?;
    busybox(&["ip", "link", "set", &peer_link, "netns", &pid.to_string()])?;
    Ok(peer_link)
}

pub fn cleanup_service(service: &Service) {
    if service
        .network
        .as_ref()
        .is_none_or(|config| config.mode == "disabled")
    {
        return;
    }
    let name = service_link_name(service);
    let index = match fs::read_to_string(format!("/sys/class/net/{name}/ifindex"))
        .ok()
        .and_then(|value| value.trim().parse::<i32>().ok())
    {
        Some(index) => index,
        None => return,
    };
    let mut payload = interface_bytes();
    let header = InterfaceMessage {
        family: 0,
        padding: 0,
        device_type: 0,
        index,
        flags: 0,
        change: 0,
    };
    // SAFETY: InterfaceMessage is repr(C), has no pointers, and is copied as bytes.
    payload[..size_of::<InterfaceMessage>()].copy_from_slice(unsafe {
        slice::from_raw_parts(
            (&header as *const InterfaceMessage).cast(),
            size_of::<InterfaceMessage>(),
        )
    });
    string_attribute(&mut payload, IFLA_IFNAME, &name);
    if let Err(error) = netlink_request(
        &link_message(RTM_DELLINK, NLM_F_REQUEST | NLM_F_ACK, payload),
        &format!("delete veth {name}"),
    ) {
        eprintln!(
            "HasardOS init: cannot remove network link for {}: {}",
            service.name, error
        );
    }
}

pub fn apply_network(config: &NetworkConfig, link_name: Option<&str>) -> Result<(), String> {
    busybox(&["ip", "link", "set", "lo", "up"])?;

    let interface = config.interface.as_deref().unwrap_or("eth0");
    if config.mode == "disabled" {
        return Ok(());
    }

    if let Some(link_name) = link_name
        && link_name != interface
    {
        busybox(&["ip", "link", "set", link_name, "name", interface])?;
    }
    busybox(&["ip", "link", "set", interface, "up"])?;
    match config.mode.as_str() {
        "dhcp" => {
            busybox(&["timeout", "5", "udhcpc", "-n", "-q", "-i", interface])?;
        }
        "static" => {
            let ipv4 = config
                .ipv4
                .as_deref()
                .ok_or_else(|| "static network requires ipv4".to_string())?;
            let prefix = config.prefix.unwrap_or(24);
            busybox(&[
                "ip",
                "addr",
                "add",
                &format!("{ipv4}/{prefix}"),
                "dev",
                interface,
            ])?;
            if let Some(gateway) = &config.gateway {
                busybox(&["ip", "route", "add", "default", "via", gateway])?;
            }
        }
        other => return Err(format!("unknown network mode: {other}")),
    }

    if !config.dns.is_empty() {
        fs::create_dir_all("/etc").map_err(|error| format!("cannot create /etc: {error}"))?;
        let resolv = config
            .dns
            .iter()
            .map(|server| format!("nameserver {server}\n"))
            .collect::<String>();
        fs::write("/etc/resolv.conf", resolv)
            .map_err(|error| format!("cannot write resolv.conf: {error}"))?;
    }

    iptables(&["-F"])?;
    iptables(&["-X"])?;
    iptables(&["-P", "INPUT", "DROP"])?;
    iptables(&["-P", "FORWARD", "DROP"])?;
    iptables(&["-P", "OUTPUT", "DROP"])?;
    iptables(&["-A", "INPUT", "-i", "lo", "-j", "ACCEPT"])?;
    iptables(&["-A", "OUTPUT", "-o", "lo", "-j", "ACCEPT"])?;
    iptables(&[
        "-A",
        "INPUT",
        "-m",
        "conntrack",
        "--ctstate",
        "ESTABLISHED,RELATED",
        "-j",
        "ACCEPT",
    ])?;
    iptables(&[
        "-A",
        "OUTPUT",
        "-m",
        "conntrack",
        "--ctstate",
        "ESTABLISHED,RELATED",
        "-j",
        "ACCEPT",
    ])?;
    for rule in &config.ingress {
        if rule.action == "allow" {
            iptables(&[
                "-A",
                "INPUT",
                "-p",
                &rule.protocol,
                "--dport",
                &rule.port.to_string(),
                "-j",
                "ACCEPT",
            ])?;
        }
    }
    for rule in &config.egress {
        if rule.action == "allow" {
            iptables(&[
                "-A",
                "OUTPUT",
                "-p",
                &rule.protocol,
                "--dport",
                &rule.port.to_string(),
                "-j",
                "ACCEPT",
            ])?;
        }
    }
    Ok(())
}
