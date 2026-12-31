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

fn nft(rule_file: &str) -> Result<(), String> {
    let output = Command::new("/lib64/ld-linux-x86-64.so.2")
        .args(["/usr/sbin/nft", "-f", rule_file])
        .output()
        .map_err(|error| format!("cannot run nft: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "nft exited with status {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn nft_rule_file(config: &NetworkConfig) -> String {
    let mut rules = String::from(
        "table inet hasardos {\n\
         chain input {\n\
         type filter hook input priority 0;\n\
         policy drop;\n\
         iifname \"lo\" accept;\n\
         ct state established,related accept;\n",
    );
    for rule in &config.ingress {
        if rule.action == "allow" {
            rules.push_str(&format!("{} dport {} accept;\n", rule.protocol, rule.port));
        }
    }
    rules.push_str("}\nchain output {\n");
    rules.push_str(
        "type filter hook output priority 0;\n\
         policy drop;\n\
         oifname \"lo\" accept;\n\
         ct state established,related accept;\n",
    );
    for rule in &config.egress {
        if rule.action == "allow" {
            rules.push_str(&format!("{} dport {} accept;\n", rule.protocol, rule.port));
        }
    }
    rules.push_str("}\nchain forward {\n");
    rules.push_str(
        "type filter hook forward priority 0;\n\
         policy drop;\n\
         }\n}\n",
    );
    rules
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
            busybox(&["udhcpc", "-b", "-f", "-i", interface])?;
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

    let rule_file = "/run/hasardos/network.nft";
    fs::create_dir_all("/run/hasardos")
        .map_err(|error| format!("cannot create network policy directory: {error}"))?;
    fs::write(rule_file, nft_rule_file(config))
        .map_err(|error| format!("cannot write nftables policy: {error}"))?;
    nft(rule_file)
}
