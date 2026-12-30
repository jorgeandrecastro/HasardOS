use serde::Deserialize;
use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartPolicy {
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
    #[serde(default = "default_socket_type", rename = "type")]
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
pub struct TimerConfig {
    pub initial_ms: u64,
    pub interval_ms: u64,
    pub one_shot: bool,
}

#[derive(Clone, Debug)]
pub struct SocketConfig {
    pub path: String,
    pub stream: bool,
    pub uid: u32,
    pub gid: u32,
    pub mode: u32,
    pub backlog: i32,
    pub fd: i32,
}

#[derive(Clone, Debug)]
pub struct Service {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub restart: RestartPolicy,
    pub backoff_ms: u64,
    pub timer: Option<TimerConfig>,
    pub socket: Option<SocketConfig>,
}

pub fn parse_restart(value: &str) -> Result<RestartPolicy, String> {
    match value.to_ascii_lowercase().as_str() {
        "always" => Ok(RestartPolicy::Always),
        "on-failure" => Ok(RestartPolicy::OnFailure),
        "never" => Ok(RestartPolicy::Never),
        other => Err(format!("unknown restart policy: {other}")),
    }
}

pub fn load_service(path: &Path) -> Result<Service, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file: ServiceFile =
        toml::from_str(&text).map_err(|error| format!("invalid TOML {}: {error}", path.display()))?;

    if file.service.name.trim().is_empty() {
        return Err(format!("{}: service.name cannot be empty", path.display()));
    }
    if file.service.command.trim().is_empty() {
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
        name: file.service.name,
        command: file.service.command,
        args: file.service.args,
        restart: parse_restart(&file.service.restart)
            .map_err(|error| format!("{}: {error}", path.display()))?,
        backoff_ms: file.service.backoff_ms,
        timer,
        socket,
    })
}

pub fn load_services(directory: &Path) -> Result<Vec<Service>, String> {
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
