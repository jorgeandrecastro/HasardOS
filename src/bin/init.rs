#[path = "init/config.rs"]
mod config;
#[path = "init/process.rs"]
mod process;
#[path = "init/socket.rs"]
mod socket;
#[path = "init/supervisor.rs"]
mod supervisor;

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
    use config::{
        load_service, parse_restart, RestartPolicy,
    };
    use process::{backoff_duration, should_restart};
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn init_message_identifies_pid_one() {
        assert_eq!(init_message(), "HasardOS init: PID 1 started");
    }

    #[test]
    fn parses_restart_policies() {
        assert_eq!(parse_restart("always").unwrap(), RestartPolicy::Always);
        assert_eq!(parse_restart("on-failure").unwrap(), RestartPolicy::OnFailure);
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
}
