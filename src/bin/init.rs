#[path = "../bootstate.rs"]
mod bootstate;
#[path = "init/cgroup.rs"]
mod cgroup;
#[path = "init/config.rs"]
mod config;
#[path = "init/network.rs"]
mod network;
#[path = "init/process.rs"]
mod process;
#[path = "init/socket.rs"]
mod socket;
#[path = "../status.rs"]
mod status;
#[path = "init/storage.rs"]
mod storage;
#[path = "init/supervisor.rs"]
mod supervisor;
#[path = "init/watchdog.rs"]
mod watchdog;

#[cfg(test)]
fn init_message() -> &'static str {
    "HasardOS init: PID 1 started"
}

fn main() {
    std::process::exit(supervisor::run_init());
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::{RestartPolicy, load_service, load_services, parse_restart};
    use process::{backoff_duration, should_restart};
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn init_message_identifies_pid_one() {
        assert_eq!(init_message(), "HasardOS init: PID 1 started");
    }

    #[test]
    fn rejects_duplicate_service_names() {
        let directory = Path::new("/tmp/hasardos-duplicate-services");
        let _ = fs::remove_dir_all(directory);
        fs::create_dir_all(directory).unwrap();
        let definition = r#"[service]
name = "duplicate"
command = "/bin/service-test"
restart = "never"
backoff_ms = 100
"#;
        fs::write(directory.join("a.toml"), definition).unwrap();
        fs::write(directory.join("b.toml"), definition).unwrap();
        let error = load_services(directory).unwrap_err();
        assert!(error.contains("duplicate service name duplicate"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn parses_restart_policies() {
        assert_eq!(parse_restart("always").unwrap(), RestartPolicy::Always);
        assert_eq!(
            parse_restart("on-failure").unwrap(),
            RestartPolicy::OnFailure
        );
        assert_eq!(parse_restart("never").unwrap(), RestartPolicy::Never);
        assert!(parse_restart("sometimes").is_err());
    }

    #[test]
    fn caps_and_increases_backoff() {
        assert_eq!(backoff_duration(0, 100), Duration::from_millis(100));
        assert_eq!(backoff_duration(1, 100), Duration::from_millis(200));
        assert_eq!(backoff_duration(20, 100), Duration::from_millis(30_000));
    }

    #[test]
    fn loads_typed_service_from_toml() {
        let path = Path::new("/tmp/hasardos-test-service.toml");
        fs::write(
            path,
            r#"[service]
name = "sensor"
command = "/usr/bin/sensor"
args = ["--rate", "10"]
restart = "on-failure"
backoff_ms = 250
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        assert_eq!(service.name, "sensor");
        assert_eq!(service.command, "/usr/bin/sensor");
        assert_eq!(service.args, ["--rate", "10"]);
        assert_eq!(service.restart, RestartPolicy::OnFailure);
        assert_eq!(service.backoff_ms, 250);
    }

    #[test]
    fn rejects_invalid_service_configuration() {
        let path = Path::new("/tmp/hasardos-invalid-service.toml");
        fs::write(path, "[service\nname = \"broken\"\n").unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();

        assert!(error.contains("invalid TOML"));
    }

    #[test]
    fn fail_closed_restart_policy_for_failed_process() {
        assert!(should_restart(RestartPolicy::OnFailure, 42 << 8));
        assert!(!should_restart(RestartPolicy::Never, 42 << 8));
        assert!(should_restart(RestartPolicy::Always, 0));
    }

    #[test]
    fn loads_timer_wake_configuration() {
        let path = Path::new("/tmp/hasardos-timer-service.toml");
        fs::write(
            path,
            r#"[service]
name = "timer-service"
command = "/bin/service"
restart = "never"
backoff_ms = 100

[wake.timer]
initial_ms = 250
interval_ms = 1000
one_shot = true
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let timer = service.timer.unwrap();
        assert_eq!(timer.initial_ms, 250);
        assert_eq!(timer.interval_ms, 1000);
        assert!(timer.one_shot);
    }

    #[test]
    fn rejects_zero_timer_interval() {
        let path = Path::new("/tmp/hasardos-zero-timer.toml");
        fs::write(
            path,
            r#"[service]
name = "timer-service"
command = "/bin/service"

[wake.timer]
interval_ms = 0
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();

        assert!(error.contains("interval_ms must be greater than zero"));
    }

    #[test]
    fn loads_socket_wake_configuration() {
        let path = Path::new("/tmp/hasardos-socket-service.toml");
        fs::write(
            path,
            r#"[service]
name = "socket-service"
command = "/bin/service"
restart = "never"

[wake.socket]
path = "/run/hasardos/socket-service.sock"
type = "stream"
uid = 0
gid = 0
mode = "0660"
backlog = 16
fd = 3
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let socket = service.socket.unwrap();
        assert_eq!(socket.path, "/run/hasardos/socket-service.sock");
        assert!(socket.stream);
        assert_eq!(socket.mode, 0o660);
        assert_eq!(socket.backlog, 16);
        assert_eq!(socket.fd, 3);
    }

    #[test]
    fn rejects_timer_and_socket_together() {
        let path = Path::new("/tmp/hasardos-mixed-wake.toml");
        fs::write(
            path,
            r#"[service]
name = "mixed"
command = "/bin/service"

[wake.timer]
interval_ms = 100

[wake.socket]
path = "/run/hasardos/mixed.sock"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();

        assert!(error.contains("cannot be combined"));
    }

    #[test]
    fn loads_cgroup_limits() {
        let path = Path::new("/tmp/hasardos-cgroup-service.toml");
        fs::write(
            path,
            r#"[service]
name = "limited"
command = "/bin/service"

[limits]
memory_mb = 32
pids = 8
cpu_quota_us = 25000
cpu_period_us = 100000
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let limits = service.limits.unwrap();
        assert_eq!(limits.memory_mb, Some(32));
        assert_eq!(limits.pids, Some(8));
        assert_eq!(limits.cpu_quota_us, Some(25000));
        assert_eq!(limits.cpu_period_us, Some(100000));
    }

    #[test]
    fn rejects_zero_and_excessive_cgroup_limits() {
        let path = Path::new("/tmp/hasardos-invalid-cgroup.toml");
        fs::write(
            path,
            r#"[service]
name = "invalid"
command = "/bin/service"

[limits]
pids = 0
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("pids must be greater than zero"));

        fs::write(
            path,
            r#"[service]
name = "invalid"
command = "/bin/service"

[limits]
cpu_quota_us = 200000
cpu_period_us = 100000
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("cannot exceed cpu_period_us"));
    }

    #[test]
    fn loads_isolation_configuration() {
        let path = Path::new("/tmp/hasardos-isolation-service.toml");
        fs::write(
            path,
            r#"[service]
name = "isolated"
command = "/bin/service"

[isolation]
pid = true
mount = true
uts = true
ipc = true
net = true
hostname = "isolated"
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        assert!(service.isolation.pid);
        assert!(service.isolation.mount);
        assert!(service.isolation.uts);
        assert!(service.isolation.ipc);
        assert!(service.isolation.net);
        assert_eq!(service.isolation.hostname.as_deref(), Some("isolated"));
    }

    #[test]
    fn isolation_is_default_closed() {
        let path = Path::new("/tmp/hasardos-no-isolation-service.toml");
        fs::write(
            path,
            r#"[service]
name = "plain"
command = "/bin/service"
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        assert!(!service.isolation.pid);
        assert!(!service.isolation.mount);
        assert!(!service.isolation.uts);
        assert!(!service.isolation.ipc);
        assert!(!service.isolation.net);
    }

    #[test]
    fn rejects_hostname_without_uts_namespace() {
        let path = Path::new("/tmp/hasardos-invalid-isolation.toml");
        fs::write(
            path,
            r#"[service]
name = "invalid"
command = "/bin/service"

[isolation]
pid = true
hostname = "invalid"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();

        assert!(error.contains("requires isolation.uts"));
    }

    #[test]
    fn loads_seccomp_configuration() {
        let path = Path::new("/tmp/hasardos-seccomp-service.toml");
        fs::write(
            path,
            r#"[service]
name = "restricted"
command = "/bin/service"

[security]
seccomp = true
allow = ["getgroups"]
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        assert!(service.security.seccomp);
        assert_eq!(service.security.allow, ["getgroups"]);
    }

    #[test]
    fn seccomp_is_default_closed() {
        let path = Path::new("/tmp/hasardos-seccomp-default.toml");
        fs::write(
            path,
            r#"[service]
name = "plain"
command = "/bin/service"
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        assert!(!service.security.seccomp);
        assert!(service.security.allow.is_empty());
    }

    #[test]
    fn loads_static_network_policy() {
        let path = Path::new("/tmp/hasardos-network-service.toml");
        fs::write(
            path,
            r#"[service]
name = "networked"
command = "/bin/service"

[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.10"
prefix = 24
gateway = "10.42.0.1"
dns = ["1.1.1.1"]

[[network.ingress]]
protocol = "tcp"
port = 443
action = "allow"

[[network.egress]]
protocol = "tcp"
port = 53
action = "allow"
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let network = service.network.unwrap();
        assert_eq!(network.mode, "static");
        assert_eq!(network.interface.as_deref(), Some("eth0"));
        assert_eq!(network.ingress[0].port, 443);
        assert_eq!(network.egress[0].protocol, "tcp");
    }

    #[test]
    fn rejects_invalid_network_policy() {
        let path = Path::new("/tmp/hasardos-invalid-network.toml");
        fs::write(
            path,
            r#"[service]
name = "networked"
command = "/bin/service"

[network]
mode = "static"
interface = "eth0"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("ipv4 is required"));

        fs::write(
            path,
            r#"[service]
name = "networked"
command = "/bin/service"

[network]
mode = "invalid"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("must be disabled, dhcp or static"));
    }

    #[test]
    fn loads_dhcp_network_policy() {
        let path = Path::new("/tmp/hasardos-dhcp-network.toml");
        fs::write(
            path,
            r#"[service]
name = "dhcp-network"
command = "/bin/service"

[network]
mode = "dhcp"
interface = "eth0"
dns = ["192.168.1.1"]
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let network = service.network.unwrap();
        assert_eq!(network.mode, "dhcp");
        assert_eq!(network.interface.as_deref(), Some("eth0"));
        assert_eq!(network.dns, ["192.168.1.1"]);
    }

    #[test]
    fn rejects_invalid_dns_and_ipv4() {
        let path = Path::new("/tmp/hasardos-invalid-network-addresses.toml");
        fs::write(
            path,
            r#"[service]
name = "invalid-network"
command = "/bin/service"

[network]
mode = "static"
ipv4 = "not-an-ip"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("valid IPv4"));

        fs::write(
            path,
            r#"[service]
name = "invalid-network"
command = "/bin/service"

[network]
mode = "dhcp"
dns = ["not-dns"]
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();
        assert!(error.contains("DNS entry must be IPv4"));
    }

    #[test]
    fn loads_explicit_storage_configuration() {
        let path = Path::new("/tmp/hasardos-storage-service.toml");
        fs::write(
            path,
            r#"[service]
name = "storage"
command = "/bin/service"

[storage]
data_device = "/dev/vda1"
data_mount = "/data"
readonly = false
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        fs::remove_file(path).unwrap();

        let storage = service.storage.unwrap();
        assert_eq!(storage.data_device.as_deref(), Some("/dev/vda1"));
        assert_eq!(storage.data_mount.as_deref(), Some("/data"));
        assert!(!storage.readonly);
    }

    #[test]
    fn loads_file_logging_configuration() {
        let path = Path::new("/tmp/hasardos-file-logging.toml");
        fs::write(
            path,
            r#"[service]
name = "logged"
command = "/bin/service-test"

[logging]
output = "file"
path = "/data/logs/logged.log"
max_bytes = 4096
"#,
        )
        .unwrap();
        let service = load_service(path).unwrap();
        assert_eq!(service.logging.output, "file");
        assert_eq!(
            service.logging.path.as_deref(),
            Some("/data/logs/logged.log")
        );
        assert_eq!(service.logging.max_bytes, 4096);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_relative_file_log_path() {
        let path = Path::new("/tmp/hasardos-invalid-logging.toml");
        fs::write(
            path,
            r#"[service]
name = "logged"
command = "/bin/service-test"

[logging]
output = "file"
path = "logs/logged.log"
"#,
        )
        .unwrap();
        assert!(load_service(path).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_relative_storage_mount() {
        let path = Path::new("/tmp/hasardos-invalid-storage.toml");
        fs::write(
            path,
            r#"[service]
name = "storage"
command = "/bin/service"

[storage]
data_device = "/dev/vda1"
data_mount = "data"
"#,
        )
        .unwrap();
        let error = load_service(path).unwrap_err();
        fs::remove_file(path).unwrap();

        assert!(error.contains("must be absolute"));
    }
}
