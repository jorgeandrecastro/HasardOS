use serde::Deserialize;
use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestartPolicy {
    #[default]
    Always,
    OnFailure,
    Never,
}

#[derive(Debug, Deserialize)]
struct ServiceFile {
    service: ServiceDefinition,
    #[serde(default)]
    wake: Option<WakeConfig>,
    #[serde(default)]
    limits: Option<LimitsDefinition>,
    #[serde(default)]
    isolation: Option<IsolationDefinition>,
    #[serde(default)]
    security: Option<SecurityDefinition>,
    #[serde(default)]
    network: Option<NetworkDefinition>,
    #[serde(default)]
    storage: Option<StorageDefinition>,
    #[serde(default)]
    logging: Option<LoggingDefinition>,
}

#[derive(Clone, Debug, Deserialize)]
struct StorageDefinition {
    #[serde(default)]
    data_device: Option<String>,
    #[serde(default)]
    data_mount: Option<String>,
    #[serde(default)]
    readonly: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct LoggingDefinition {
    #[serde(default)]
    output: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default = "default_log_max_bytes")]
    max_bytes: u64,
}

#[derive(Clone, Debug, Deserialize)]
struct NetworkDefinition {
    #[serde(default)]
    mode: String,
    #[serde(default)]
    interface: Option<String>,
    #[serde(default)]
    ipv4: Option<String>,
    #[serde(default)]
    prefix: Option<u8>,
    #[serde(default)]
    gateway: Option<String>,
    #[serde(default)]
    dns: Vec<String>,
    #[serde(default)]
    ingress: Vec<NetworkRuleDefinition>,
    #[serde(default)]
    egress: Vec<NetworkRuleDefinition>,
}

#[derive(Clone, Debug, Deserialize)]
struct NetworkRuleDefinition {
    protocol: String,
    port: u16,
    #[serde(default)]
    action: String,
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

#[derive(Clone, Debug, Deserialize)]
struct LimitsDefinition {
    #[serde(default)]
    memory_mb: Option<u64>,
    #[serde(default)]
    pids: Option<u32>,
    #[serde(default)]
    cpu_quota_us: Option<u64>,
    #[serde(default)]
    cpu_period_us: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
struct IsolationDefinition {
    #[serde(default)]
    pid: bool,
    #[serde(default)]
    mount: bool,
    #[serde(default)]
    uts: bool,
    #[serde(default)]
    ipc: bool,
    #[serde(default)]
    net: bool,
    #[serde(default)]
    hostname: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct SecurityDefinition {
    #[serde(default)]
    seccomp: bool,
    #[serde(default)]
    allow: Vec<String>,
}

fn default_restart() -> String {
    "always".to_string()
}

fn default_backoff_ms() -> u64 {
    1000
}

fn default_log_max_bytes() -> u64 {
    1024 * 1024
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
pub struct LimitsConfig {
    pub memory_mb: Option<u64>,
    pub pids: Option<u32>,
    pub cpu_quota_us: Option<u64>,
    pub cpu_period_us: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct IsolationConfig {
    pub pid: bool,
    pub mount: bool,
    pub uts: bool,
    pub ipc: bool,
    pub net: bool,
    pub hostname: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SecurityConfig {
    pub seccomp: bool,
    pub allow: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct NetworkRuleConfig {
    pub protocol: String,
    pub port: u16,
    pub action: String,
}

#[derive(Clone, Debug)]
pub struct NetworkConfig {
    pub mode: String,
    pub interface: Option<String>,
    pub ipv4: Option<String>,
    pub prefix: Option<u8>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    pub ingress: Vec<NetworkRuleConfig>,
    pub egress: Vec<NetworkRuleConfig>,
}

#[derive(Clone, Debug)]
pub struct StorageConfig {
    pub data_device: Option<String>,
    pub data_mount: Option<String>,
    pub readonly: bool,
}

#[derive(Clone, Debug)]
pub struct LoggingConfig {
    pub output: String,
    pub path: Option<String>,
    pub max_bytes: u64,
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
    pub limits: Option<LimitsConfig>,
    pub isolation: IsolationConfig,
    pub security: SecurityConfig,
    pub network: Option<NetworkConfig>,
    pub storage: Option<StorageConfig>,
    pub logging: LoggingConfig,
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
    let file: ServiceFile = toml::from_str(&text)
        .map_err(|error| format!("invalid TOML {}: {error}", path.display()))?;

    if file.service.name.trim().is_empty() {
        return Err(format!("{}: service.name cannot be empty", path.display()));
    }
    if file.service.command.trim().is_empty() {
        return Err(format!(
            "{}: service.command cannot be empty",
            path.display()
        ));
    }

    let timer = match file.wake.as_ref().and_then(|wake| wake.timer.as_ref()) {
        Some(timer) => {
            if timer.interval_ms == 0 {
                return Err(format!(
                    "{}: wake.timer.interval_ms must be greater than zero",
                    path.display()
                ));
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
                return Err(format!(
                    "{}: timer and socket wake sources cannot be combined",
                    path.display()
                ));
            }
            if socket.path.is_empty() || socket.path.len() >= 108 {
                return Err(format!(
                    "{}: wake.socket.path must contain 1 to 107 bytes",
                    path.display()
                ));
            }
            let stream = match socket.kind.to_ascii_lowercase().as_str() {
                "stream" => true,
                "dgram" => false,
                kind => return Err(format!("{}: unknown socket type: {}", path.display(), kind)),
            };
            if !(1..=4096).contains(&socket.backlog) {
                return Err(format!(
                    "{}: wake.socket.backlog must be between 1 and 4096",
                    path.display()
                ));
            }
            if socket.fd < 3 {
                return Err(format!(
                    "{}: wake.socket.fd must be at least 3",
                    path.display()
                ));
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

    let limits = match file.limits.as_ref() {
        Some(limits) => {
            if limits.memory_mb == Some(0) {
                return Err(format!(
                    "{}: limits.memory_mb must be greater than zero",
                    path.display()
                ));
            }
            if limits.pids == Some(0) {
                return Err(format!(
                    "{}: limits.pids must be greater than zero",
                    path.display()
                ));
            }
            if limits.cpu_quota_us == Some(0) {
                return Err(format!(
                    "{}: limits.cpu_quota_us must be greater than zero",
                    path.display()
                ));
            }
            let period = limits.cpu_period_us.unwrap_or(100_000);
            if !(1_000..=1_000_000).contains(&period) {
                return Err(format!(
                    "{}: limits.cpu_period_us must be between 1000 and 1000000",
                    path.display()
                ));
            }
            if let Some(quota) = limits.cpu_quota_us
                && quota > period
            {
                return Err(format!(
                    "{}: limits.cpu_quota_us cannot exceed cpu_period_us",
                    path.display()
                ));
            }
            Some(LimitsConfig {
                memory_mb: limits.memory_mb,
                pids: limits.pids,
                cpu_quota_us: limits.cpu_quota_us,
                cpu_period_us: limits.cpu_period_us,
            })
        }
        None => None,
    };

    let isolation = match file.isolation.as_ref() {
        Some(isolation) => {
            if let Some(hostname) = &isolation.hostname {
                if !isolation.uts {
                    return Err(format!(
                        "{}: isolation.hostname requires isolation.uts = true",
                        path.display()
                    ));
                }
                if hostname.is_empty() || hostname.len() > 64 {
                    return Err(format!(
                        "{}: isolation.hostname must contain 1 to 64 bytes",
                        path.display()
                    ));
                }
            }
            IsolationConfig {
                pid: isolation.pid,
                mount: isolation.mount || isolation.pid,
                uts: isolation.uts,
                ipc: isolation.ipc,
                net: isolation.net,
                hostname: isolation.hostname.clone(),
            }
        }
        None => IsolationConfig {
            pid: false,
            mount: false,
            uts: false,
            ipc: false,
            net: false,
            hostname: None,
        },
    };

    let security = match file.security.as_ref() {
        Some(security) => {
            for name in &security.allow {
                if name.trim().is_empty() {
                    return Err(format!(
                        "{}: security.allow entries cannot be empty",
                        path.display()
                    ));
                }
            }
            SecurityConfig {
                seccomp: security.seccomp,
                allow: security.allow.clone(),
            }
        }
        None => SecurityConfig {
            seccomp: false,
            allow: Vec::new(),
        },
    };

    let network = match file.network.as_ref() {
        Some(network) => {
            let mode = if network.mode.is_empty() {
                "dhcp".to_string()
            } else {
                network.mode.to_ascii_lowercase()
            };
            if mode != "disabled" && mode != "dhcp" && mode != "static" {
                return Err(format!(
                    "{}: network.mode must be disabled, dhcp or static",
                    path.display()
                ));
            }
            if mode == "static" {
                if network.ipv4.is_none() {
                    return Err(format!(
                        "{}: network.ipv4 is required for static mode",
                        path.display()
                    ));
                }
                if let Some(ipv4) = &network.ipv4 {
                    ipv4.parse::<Ipv4Addr>().map_err(|_| {
                        format!(
                            "{}: network.ipv4 must be a valid IPv4 address",
                            path.display()
                        )
                    })?;
                }
                if let Some(gateway) = &network.gateway {
                    gateway.parse::<Ipv4Addr>().map_err(|_| {
                        format!(
                            "{}: network.gateway must be a valid IPv4 address",
                            path.display()
                        )
                    })?;
                }
                if let Some(prefix) = network.prefix
                    && !(1..=32).contains(&prefix)
                {
                    return Err(format!(
                        "{}: network.prefix must be between 1 and 32",
                        path.display()
                    ));
                }
            }

            for dns in &network.dns {
                dns.parse::<Ipv4Addr>()
                    .map_err(|_| format!("{}: network DNS entry must be IPv4", path.display()))?;
            }

            let mut ingress = Vec::new();
            for rule in &network.ingress {
                let protocol = rule.protocol.to_ascii_lowercase();
                let action = if rule.action.is_empty() {
                    "allow".to_string()
                } else {
                    rule.action.to_ascii_lowercase()
                };
                if protocol != "tcp" && protocol != "udp" {
                    return Err(format!(
                        "{}: network rule protocol must be tcp or udp",
                        path.display()
                    ));
                }
                if action != "allow" && action != "deny" {
                    return Err(format!(
                        "{}: network rule action must be allow or deny",
                        path.display()
                    ));
                }
                ingress.push(NetworkRuleConfig {
                    protocol,
                    port: rule.port,
                    action,
                });
            }

            let mut egress = Vec::new();
            for rule in &network.egress {
                let protocol = rule.protocol.to_ascii_lowercase();
                let action = if rule.action.is_empty() {
                    "allow".to_string()
                } else {
                    rule.action.to_ascii_lowercase()
                };
                if protocol != "tcp" && protocol != "udp" {
                    return Err(format!(
                        "{}: network rule protocol must be tcp or udp",
                        path.display()
                    ));
                }
                if action != "allow" && action != "deny" {
                    return Err(format!(
                        "{}: network rule action must be allow or deny",
                        path.display()
                    ));
                }
                egress.push(NetworkRuleConfig {
                    protocol,
                    port: rule.port,
                    action,
                });
            }

            Some(NetworkConfig {
                mode,
                interface: network.interface.clone(),
                ipv4: network.ipv4.clone(),
                prefix: network.prefix,
                gateway: network.gateway.clone(),
                dns: network.dns.clone(),
                ingress,
                egress,
            })
        }
        None => None,
    };

    let storage = match file.storage.as_ref() {
        Some(storage) => {
            if let Some(mount) = &storage.data_mount
                && !mount.starts_with('/')
            {
                return Err(format!(
                    "{}: storage.data_mount must be absolute",
                    path.display()
                ));
            }
            if storage.data_device.is_some() && storage.data_mount.is_none() {
                return Err(format!(
                    "{}: storage.data_mount is required with storage.data_device",
                    path.display()
                ));
            }
            Some(StorageConfig {
                data_device: storage.data_device.clone(),
                data_mount: storage.data_mount.clone(),
                readonly: storage.readonly,
            })
        }
        None => None,
    };

    let logging = match file.logging.as_ref() {
        Some(logging) => {
            let output = if logging.output.is_empty() {
                "file".to_string()
            } else {
                logging.output.to_ascii_lowercase()
            };
            if output != "console" && output != "file" {
                return Err(format!(
                    "{}: logging.output must be console or file",
                    path.display()
                ));
            }
            let log_path = match (&output[..], logging.path.as_deref()) {
                ("file", Some(path_value)) if path_value.starts_with('/') => path_value,
                ("file", Some(_)) => {
                    return Err(format!("{}: logging.path must be absolute", path.display()));
                }
                ("file", None) => {
                    return Err(format!(
                        "{}: logging.path is required for file output",
                        path.display()
                    ));
                }
                ("console", _) => "",
                _ => unreachable!(),
            };
            if !(1..=64 * 1024 * 1024).contains(&logging.max_bytes) {
                return Err(format!(
                    "{}: logging.max_bytes must be between 1 and 67108864",
                    path.display()
                ));
            }
            LoggingConfig {
                output,
                path: if log_path.is_empty() {
                    None
                } else {
                    Some(log_path.to_string())
                },
                max_bytes: logging.max_bytes,
            }
        }
        None => LoggingConfig {
            output: "console".to_string(),
            path: None,
            max_bytes: default_log_max_bytes(),
        },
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
        limits,
        isolation,
        security,
        network,
        storage,
        logging,
    })
}

pub fn load_services(directory: &Path) -> Result<Vec<Service>, String> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, io::Error>>()
        .map_err(|error| error.to_string())?;
    entries.sort_by_key(|entry| entry.path());

    let mut services = Vec::<Service>::new();
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("toml") {
            continue;
        }
        let service = load_service(&path)?;
        if services
            .iter()
            .any(|existing| existing.name == service.name)
        {
            return Err(format!(
                "duplicate service name {} in {}",
                service.name,
                path.display()
            ));
        }
        services.push(service);
    }
    Ok(services)
}
