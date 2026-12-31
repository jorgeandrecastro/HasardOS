use super::config::NetworkConfig;
use std::fs;
use std::process::Command;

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

pub fn apply_network(config: &NetworkConfig) -> Result<(), String> {
    busybox(&["ip", "link", "set", "lo", "up"])?;

    let interface = config.interface.as_deref().unwrap_or("eth0");
    if config.mode == "disabled" {
        return Ok(());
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
