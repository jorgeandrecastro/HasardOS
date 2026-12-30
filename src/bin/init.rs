use serde::Deserialize;
use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;
const WNOHANG: i32 = 1;

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" {
    fn fork() -> i32;
    fn execve(path: *const i8, argv: *const *const i8, envp: *const *const i8) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn signal(signum: i32, handler: usize) -> usize;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestartPolicy {
    Always,
    OnFailure,
    Never,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self::Always
    }
}

#[derive(Debug, Deserialize)]
struct ServiceFile {
    service: ServiceDefinition,
    #[serde(default)]
    wake: Option<WakeConfig>,
}

#[derive(Clone, Debug, Deserialize)]
struct ServiceDefinition {
    name: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default = "default_restart")]
    restart: String,
    #[serde(default = "default_backoff_ms")]
    backoff_ms: u64,
}

fn default_restart() -> String {
    "always".to_string()
}

fn default_backoff_ms() -> u64 {
    1000
}

#[derive(Clone, Debug)]
struct Service {
    name: String,
    command: String,
    args: Vec<String>,
    restart: RestartPolicy,
    backoff_ms: u64,
    timer: Option<TimerConfig>,
}

#[derive(Debug)]
struct RunningService {
    service: Service,
    pid: i32,
    restart_count: u32,
    retry_at: Option<Instant>,
}

#[derive(Clone, Debug, Deserialize)]
struct WakeConfig {
    #[serde(default)]
    timer: Option<TimerDefinition>,
}

#[derive(Clone, Debug, Deserialize)]
struct TimerDefinition {
    #[serde(default)]
    initial_ms: Option<u64>,
    interval_ms: u64,
    #[serde(default)]
    one_shot: bool,
}

#[derive(Clone, Debug)]
struct TimerConfig {
    initial_ms: u64,
    interval_ms: u64,
    one_shot: bool,
}

struct TimerState {
    service: Service,
    config: TimerConfig,
    next_at: Option<Instant>,
    wake_pending: bool,
}

fn init_message() -> &'static str {
    "HasardOS init: PID 1 started"
}

fn parse_restart(value: &str) -> Result<RestartPolicy, String> {
    match value.to_ascii_lowercase().as_str() {
        "always" => Ok(RestartPolicy::Always),
        "on-failure" => Ok(RestartPolicy::OnFailure),
        "never" => Ok(RestartPolicy::Never),
        other => Err(format!("unknown restart policy: {other}")),
    }
}

fn load_service(path: &Path) -> Result<Service, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file: ServiceFile =
        toml::from_str(&text).map_err(|error| format!("invalid TOML {}: {error}", path.display()))?;

    let definition = file.service;
    if definition.name.trim().is_empty() {
        return Err(format!("{}: service.name cannot be empty", path.display()));
    }
    if definition.command.trim().is_empty() {
        return Err(format!("{}: service.command cannot be empty", path.display()));
    }

    let timer = match file.wake.and_then(|wake| wake.timer) {
        Some(timer) => {
            if timer.interval_ms == 0 {
                return Err(format!("{}: wake.timer.interval_ms must be greater than zero", path.display()));
            }
            Some(TimerConfig {
                initial_ms: timer.initial_ms.unwrap_or(timer.interval_ms),
                interval_ms: timer.interval_ms,
                one_shot: timer.one_shot,
            })
        }
        None => None,
    };

    Ok(Service {
        name: definition.name,
        command: definition.command,
        args: definition.args,
        restart: parse_restart(&definition.restart)
            .map_err(|error| format!("{}: {error}", path.display()))?,
        backoff_ms: definition.backoff_ms,
        timer,
    })
}

fn load_services(directory: &Path) -> Result<Vec<Service>, String> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, io::Error>>()
        .map_err(|error| error.to_string())?;
    entries.sort_by_key(|entry| entry.path());

    let mut services = Vec::new();
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("toml") {
            continue;
        }
        services.push(load_service(&path)?);
    }
    Ok(services)
}

fn c_string(value: &str) -> Result<CString, String> {
    CString::new(value).map_err(|_| format!("NUL byte in string: {value:?}"))
}

fn spawn(service: &Service) -> Result<i32, String> {
    let command = c_string(&service.command)?;
    let mut c_args = Vec::<CString>::new();
    c_args.push(c_string(&service.command)?);
    for arg in &service.args {
        c_args.push(c_string(arg)?);
    }

    // SAFETY: fork() is called in a single-threaded PID 1 process. The child
    // only performs async-signal-safe operations through execve/_exit and uses
    // no Rust heap or I/O between fork and exec. CString storage remains alive
    // until execve returns or the child calls _exit.
    let pid = unsafe { fork() };
    if pid < 0 {
        return Err(format!("fork failed for {}", service.name));
    }
    if pid == 0 {
        unsafe {
            let _ = setpgid(0, 0);
        }
        let argv = c_args
            .iter()
            .map(|argument| argument.as_ptr())
            .chain(std::iter::once(std::ptr::null()))
            .collect::<Vec<_>>();
        unsafe {
            let _ = execve(command.as_ptr(), argv.as_ptr(), [std::ptr::null()].as_ptr());
            _exit(127);
        }
    }
    Ok(pid)
}

fn wait_one() -> Option<(i32, i32)> {
    let mut status = 0;
    // SAFETY: status points to a valid i32 for the duration of waitpid.
    // WNOHANG makes this non-blocking and only reaps children owned by PID 1.
    let pid = unsafe { waitpid(-1, &mut status, WNOHANG) };
    if pid <= 0 {
        None
    } else {
        Some((pid, status))
    }
}

fn exit_code(status: i32) -> i32 {
    if status & 0x7f == 0 {
        (status >> 8) & 0xff
    } else {
        128 + (status & 0x7f)
    }
}

fn was_signaled(status: i32) -> bool {
    status & 0x7f != 0
}

fn should_restart(policy: RestartPolicy, status: i32) -> bool {
    match policy {
        RestartPolicy::Always => true,
        RestartPolicy::OnFailure => exit_code(status) != 0 || was_signaled(status),
        RestartPolicy::Never => false,
    }
}

fn backoff_duration(restart_count: u32, base_ms: u64) -> Duration {
    let exponent = restart_count.min(10);
    let multiplier = 1_u64.checked_shl(exponent).unwrap_or(u64::MAX);
    Duration::from_millis(base_ms.saturating_mul(multiplier).min(30_000))
}

extern "C" fn shutdown_handler(_signal: i32) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

fn install_shutdown_handlers() {
    // SAFETY: the handlers only set an AtomicBool. signal() installs one
    // process-wide handler per signal and does not change Rust heap state.
    unsafe {
        let handler = shutdown_handler as *const () as usize;
        let _ = signal(SIGINT, handler);
        let _ = signal(SIGTERM, handler);
    }
}

fn term_and_reap(running: &mut BTreeMap<i32, RunningService>) {
    for pid in running.keys() {
        unsafe {
            let _ = kill(-*pid, SIGTERM);
        }
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !running.is_empty() {
        while let Some((pid, _status)) = wait_one() {
            running.remove(&pid);
        }
        if !running.is_empty() {
            thread::sleep(Duration::from_millis(20));
        }
    }

    for pid in running.keys() {
        unsafe {
            let _ = kill(-*pid, 9);
        }
    }
    let kill_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < kill_deadline && !running.is_empty() {
        while let Some((pid, status)) = wait_one() {
            if let Some(entry) = running.remove(&pid) {
                println!(
                    "HasardOS init: reaped {} (pid {}) after SIGKILL with status {}",
                    entry.service.name,
                    pid,
                    exit_code(status)
                );
            }
        }
        if !running.is_empty() {
            thread::sleep(Duration::from_millis(10));
        }
    }
    for pid in running.keys() {
        eprintln!("HasardOS init: unable to reap pid {} during shutdown", pid);
    }
    running.clear();
}

fn run_init() -> i32 {
    println!("{}", init_message());
    install_shutdown_handlers();

    let service_directory = Path::new("/etc/hasardos/services");
    let services = match load_services(service_directory) {
        Ok(services) => services,
        Err(error) => {
            eprintln!("HasardOS init: {error}");
            return 1;
        }
    };

    let mut running = BTreeMap::<i32, RunningService>::new();
    let mut timer_states = BTreeMap::<String, TimerState>::new();
    let booted_at = Instant::now();
    for service in services {
        if let Some(timer) = &service.timer {
            timer_states.insert(
                service.name.clone(),
                TimerState {
                    service: service.clone(),
                    config: timer.clone(),
                    next_at: Some(booted_at + Duration::from_millis(timer.initial_ms)),
                    wake_pending: false,
                },
            );
            continue;
        }
        match spawn(&service) {
            Ok(pid) => {
                println!("HasardOS init: started {} (pid {})", service.name, pid);
                running.insert(
                    pid,
                    RunningService {
                        service,
                        pid,
                        restart_count: 0,
                        retry_at: None,
                    },
                );
            }
            Err(error) => eprintln!("HasardOS init: cannot start {}: {}", service.name, error),
        }
    }

    let mut retry_queue = Vec::<RunningService>::new();
    while !SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
        while let Some((pid, status)) = wait_one() {
            if let Some(mut entry) = running.remove(&pid) {
                println!(
                    "HasardOS init: {} (pid {}) exited with status {}",
                    entry.service.name,
                    pid,
                    exit_code(status)
                );
                if should_restart(entry.service.restart, status) {
                    entry.restart_count += 1;
                    let delay = backoff_duration(entry.restart_count - 1, entry.service.backoff_ms);
                    println!(
                        "HasardOS init: scheduling {} restart in {} ms",
                        entry.service.name,
                        delay.as_millis()
                    );
                    entry.retry_at = Some(Instant::now() + delay);
                    entry.pid = 0;
                    retry_queue.push(entry);
                } else if timer_states
                    .get(&entry.service.name)
                    .is_some_and(|timer| timer.wake_pending)
                {
                    match spawn(&entry.service) {
                        Ok(new_pid) => {
                            println!(
                                "HasardOS init: timer wake restarted {} (pid {})",
                                entry.service.name,
                                new_pid
                            );
                            entry.pid = new_pid;
                            entry.retry_at = None;
                            let name = entry.service.name.clone();
                            running.insert(new_pid, entry);
                            if let Some(timer) = timer_states.get_mut(&name) {
                                timer.wake_pending = false;
                            }
                        }
                        Err(error) => {
                            eprintln!(
                                "HasardOS init: timer wake could not start {}: {}",
                                entry.service.name,
                                error
                            );
                            entry.pid = 0;
                            entry.retry_at =
                                Some(Instant::now() + Duration::from_millis(entry.service.backoff_ms));
                            retry_queue.push(entry);
                        }
                    }
                }
            } else {
                println!(
                    "HasardOS init: reaped orphan pid {} with status {}",
                    pid,
                    exit_code(status)
                );
            }
        }

        let now = Instant::now();
        let timer_names = timer_states.keys().cloned().collect::<Vec<_>>();
        for name in timer_names {
            let due = timer_states
                .get(&name)
                .and_then(|timer| timer.next_at)
                .is_some_and(|next_at| now >= next_at);
            if !due {
                continue;
            }

            let (interval_ms, one_shot) = timer_states
                .get(&name)
                .map(|timer| (timer.config.interval_ms, timer.config.one_shot))
                .unwrap();
            timer_states.get_mut(&name).unwrap().next_at =
                if one_shot { None } else { Some(now + Duration::from_millis(interval_ms)) };

            let service_running = running
                .values()
                .any(|entry| entry.service.name == name);
            let service_retrying = retry_queue
                .iter()
                .any(|entry| entry.service.name == name);

            if let Some(timer) = timer_states.get_mut(&name) {
                timer.wake_pending = true;
            }

            if !service_running && !service_retrying {
                let service = timer_states[&name].service.clone();
                match spawn(&service) {
                    Ok(pid) => {
                        println!(
                            "HasardOS init: timer wake started {} (pid {})",
                            service.name,
                            pid
                        );
                        running.insert(
                            pid,
                            RunningService {
                                service,
                                pid,
                                restart_count: 0,
                                retry_at: None,
                            },
                        );
                        if let Some(timer) = timer_states.get_mut(&name) {
                            timer.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: timer wake could not start {}: {}", name, error);
                        let service = timer_states[&name].service.clone();
                        retry_queue.push(RunningService {
                            service,
                            pid: 0,
                            restart_count: 0,
                            retry_at: Some(now + Duration::from_millis(timer_states[&name].service.backoff_ms)),
                        });
                    }
                }
            }
        }

        let mut i = 0;
        while i < retry_queue.len() {
            if retry_queue[i].retry_at.is_some_and(|retry_at| now >= retry_at) {
                let mut entry = retry_queue.remove(i);
                match spawn(&entry.service) {
                    Ok(pid) => {
                        println!("HasardOS init: restarted {} (pid {})", entry.service.name, pid);
                        let name = entry.service.name.clone();
                        entry.pid = pid;
                        entry.retry_at = None;
                        running.insert(pid, entry);
                        if let Some(timer) = timer_states.get_mut(&name) {
                            timer.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: cannot restart {}: {}", entry.service.name, error);
                        entry.retry_at =
                            Some(Instant::now() + backoff_duration(entry.restart_count, entry.service.backoff_ms));
                        entry.pid = 0;
                        retry_queue.push(entry);
                    }
                }
            } else {
                i += 1;
            }
        }

        thread::sleep(Duration::from_millis(20));
    }

    println!("HasardOS init: shutdown requested");
    term_and_reap(&mut running);
    retry_queue.clear();
    println!("HasardOS init: shutdown complete");
    0
}

fn main() {
    std::process::exit(run_init());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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
}
