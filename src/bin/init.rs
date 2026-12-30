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
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const SockAddrUn, length: u32) -> i32;
    fn listen(fd: i32, backlog: i32) -> i32;
    fn accept(fd: i32, address: *mut SockAddrUn, length: *mut u32) -> i32;
    fn close(fd: i32) -> i32;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn chown(path: *const i8, uid: u32, gid: u32) -> i32;
    fn chmod(path: *const i8, mode: u32) -> i32;
    fn poll(fds: *mut PollFd, count: u64, timeout: i32) -> i32;
    fn unlink(path: *const i8) -> i32;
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
    socket: Option<SocketConfig>,
}

#[derive(Clone, Debug)]
struct SocketConfig {
    path: String,
    stream: bool,
    uid: u32,
    gid: u32,
    mode: u32,
    backlog: i32,
    fd: i32,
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
    #[serde(default)]
    socket: Option<SocketDefinition>,
}

#[derive(Clone, Debug, Deserialize)]
struct TimerDefinition {
    #[serde(default)]
    initial_ms: Option<u64>,
    interval_ms: u64,
    #[serde(default)]
    one_shot: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct SocketDefinition {
    path: String,
    #[serde(default = "default_socket_type")]
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    uid: u32,
    #[serde(default)]
    gid: u32,
    #[serde(default = "default_socket_mode")]
    mode: String,
    #[serde(default = "default_socket_backlog")]
    backlog: i32,
    #[serde(default = "default_socket_fd")]
    fd: i32,
}

fn default_socket_type() -> String {
    "stream".to_string()
}

fn default_socket_mode() -> String {
    "0660".to_string()
}

fn default_socket_backlog() -> i32 {
    16
}

fn default_socket_fd() -> i32 {
    3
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

struct SocketState {
    service: Service,
    config: SocketConfig,
    listener_fd: i32,
    wake_pending: bool,
}

#[repr(C)]
struct SockAddrUn {
    family: u16,
    path: [i8; 108],
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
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

    let timer = match file.wake.as_ref().and_then(|wake| wake.timer.as_ref()) {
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

    let socket = match file.wake.as_ref().and_then(|wake| wake.socket.as_ref()) {
        Some(socket) => {
            if timer.is_some() {
                return Err(format!("{}: timer and socket wake sources cannot be combined", path.display()));
            }
            if socket.path.is_empty() || socket.path.as_bytes().len() >= 108 {
                return Err(format!("{}: wake.socket.path must contain 1 to 107 bytes", path.display()));
            }
            let stream = match socket.kind.to_ascii_lowercase().as_str() {
                "stream" => true,
                "dgram" => false,
                kind => return Err(format!("{}: unknown socket type: {}", path.display(), kind)),
            };
            if !(1..=4096).contains(&socket.backlog) {
                return Err(format!("{}: wake.socket.backlog must be between 1 and 4096", path.display()));
            }
            if socket.fd < 3 {
                return Err(format!("{}: wake.socket.fd must be at least 3", path.display()));
            }
            let mode = u32::from_str_radix(socket.mode.trim_start_matches("0o"), 8)
                .map_err(|_| format!("{}: wake.socket.mode must be octal", path.display()))?;
            Some(SocketConfig {
                path: socket.path.clone(),
                stream,
                uid: socket.uid,
                gid: socket.gid,
                mode,
                backlog: socket.backlog,
                fd: socket.fd,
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
        socket,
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
    spawn_with_listener(service, None)
}

fn spawn_with_listener(service: &Service, listener: Option<(i32, i32)>) -> Result<i32, String> {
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
        if let Some((listener_fd, target_fd)) = listener {
            unsafe {
                if dup2(listener_fd, target_fd) < 0 {
                    _exit(127);
                }
            }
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

fn create_socket(config: &SocketConfig) -> Result<i32, String> {
    let kind = if config.stream { 1 } else { 2 };
    // SAFETY: socket() returns a valid Linux file descriptor or -1.
    let listener = unsafe { socket(1, kind, 0) };
    if listener < 0 {
        return Err(format!("socket() failed for {}", config.path));
    }

    let path_bytes = config.path.as_bytes();
    let mut address = SockAddrUn {
        family: 1,
        path: [0; 108],
    };
    for (index, byte) in path_bytes.iter().enumerate() {
        address.path[index] = *byte as i8;
    }

    // SAFETY: address is a valid SockAddrUn with a bounded, NUL-terminated
    // path and remains alive for bind().
    let path = c_string(&config.path)?;
    unsafe {
        let _ = unlink(path.as_ptr());
        if bind(listener, &address, 2 + path_bytes.len() as u32) < 0 {
            let _ = close(listener);
            return Err(format!("bind() failed for {}", config.path));
        }
        if chown(path.as_ptr(), config.uid, config.gid) < 0 {
            let _ = close(listener);
            return Err(format!("chown() failed for {}", config.path));
        }
        if chmod(path.as_ptr(), config.mode) < 0 {
            let _ = close(listener);
            return Err(format!("chmod() failed for {}", config.path));
        }
        if config.stream && listen(listener, config.backlog) < 0 {
            let _ = close(listener);
            return Err(format!("listen() failed for {}", config.path));
        }
    }
    Ok(listener)
}

fn socket_has_event(listener: i32) -> bool {
    let mut poll_fd = PollFd {
        fd: listener,
        events: 1,
        revents: 0,
    };
    // SAFETY: poll_fd is valid for the duration of poll() and count is one.
    unsafe { poll(&mut poll_fd, 1, 0) > 0 && poll_fd.revents & 1 != 0 }
}

fn consume_stream_connection(listener: i32, stream: bool) {
    if stream {
        let mut address = SockAddrUn {
            family: 1,
            path: [0; 108],
        };
        let mut length = std::mem::size_of::<SockAddrUn>() as u32;
        // SAFETY: accept() receives writable address storage and a valid length.
        let connection = unsafe { accept(listener, &mut address, &mut length) };
        if connection >= 0 {
            unsafe {
                let _ = close(connection);
            }
        }
    }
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
    let mut socket_states = BTreeMap::<String, SocketState>::new();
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
        if let Some(socket) = &service.socket {
            match create_socket(socket) {
                Ok(listener_fd) => {
                    socket_states.insert(
                        service.name.clone(),
                        SocketState {
                            service: service.clone(),
                            config: socket.clone(),
                            listener_fd,
                            wake_pending: false,
                        },
                    );
                    println!(
                        "HasardOS init: socket listener {} opened for {} at fd {}",
                        socket.path,
                        service.name,
                        listener_fd
                    );
                }
                Err(error) => eprintln!("HasardOS init: cannot create socket wake {}: {}", service.name, error),
            }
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
                    || socket_states
                        .get(&entry.service.name)
                        .is_some_and(|socket| socket.wake_pending)
                {
                    let name = entry.service.name.clone();
                    let listener = socket_states
                        .get(&name)
                        .map(|socket| (socket.listener_fd, socket.config.fd));
                    let wake_result = match listener {
                        Some(listener) => spawn_with_listener(&entry.service, Some(listener)),
                        None => spawn(&entry.service),
                    };
                    match wake_result {
                        Ok(new_pid) => {
                            println!(
                                "HasardOS init: wake restarted {} (pid {})",
                                entry.service.name,
                                new_pid
                            );
                            entry.pid = new_pid;
                            entry.retry_at = None;
                            running.insert(new_pid, entry);
                            if let Some(timer) = timer_states.get_mut(&name) {
                                timer.wake_pending = false;
                            }
                            if let Some(socket) = socket_states.get_mut(&name) {
                                socket.wake_pending = false;
                            }
                            if let Some(socket) = socket_states.get_mut(&name) {
                                socket.wake_pending = false;
                            }
                        }
                        Err(error) => {
                            eprintln!(
                                "HasardOS init: wake could not start {}: {}",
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
        let socket_names = socket_states.keys().cloned().collect::<Vec<_>>();
        for name in socket_names {
            let (listener_fd, stream, target_fd) = socket_states
                .get(&name)
                .map(|socket| (socket.listener_fd, socket.config.stream, socket.config.fd))
                .unwrap();
            if !socket_has_event(listener_fd) {
                continue;
            }

            let service_running = running
                .values()
                .any(|entry| entry.service.name == name);
            let service_retrying = retry_queue
                .iter()
                .any(|entry| entry.service.name == name);

            if let Some(socket) = socket_states.get_mut(&name) {
                socket.wake_pending = true;
            }

            if !service_running && !service_retrying {
                let service = socket_states[&name].service.clone();
                match spawn_with_listener(&service, Some((listener_fd, target_fd))) {
                    Ok(pid) => {
                        println!(
                            "HasardOS init: socket wake started {} (pid {})",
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
                        if let Some(socket) = socket_states.get_mut(&name) {
                            socket.wake_pending = false;
                        }
                        consume_stream_connection(listener_fd, stream);
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: socket wake could not start {}: {}", name, error);
                        if let Some(socket) = socket_states.get_mut(&name) {
                            socket.wake_pending = true;
                        }
                    }
                }
            }
        }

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
                let name = entry.service.name.clone();
                let listener = socket_states
                    .get(&name)
                    .map(|socket| (socket.listener_fd, socket.config.fd));
                let restart_result = match listener {
                    Some(listener) => spawn_with_listener(&entry.service, Some(listener)),
                    None => spawn(&entry.service),
                };
                match restart_result {
                    Ok(pid) => {
                        println!("HasardOS init: restarted {} (pid {})", entry.service.name, pid);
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
    for socket in socket_states.values() {
        unsafe {
            let _ = close(socket.listener_fd);
            if let Ok(path) = c_string(&socket.config.path) {
                let _ = unlink(path.as_ptr());
            }
        }
    }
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
