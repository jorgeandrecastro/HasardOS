use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

pub const STATUS_PATH: &str = "/run/hasardos/status.toml";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ServiceStatus {
    pub name: String,
    pub state: String,
    pub pid: Option<i32>,
    pub restarts: u32,
    pub last_exit: Option<i32>,
    pub log_path: Option<String>,
    pub wake: String,
    pub wake_pending: bool,
    pub wake_events: u64,
    pub last_wake_ms: Option<u128>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StatusSnapshot {
    pub boot_slot: String,
    pub uptime_ms: u128,
    pub memory_total_kib: u64,
    pub memory_available_kib: u64,
    pub services_running: usize,
    pub services_sleeping: usize,
    pub services_failed: usize,
    pub services: Vec<ServiceStatus>,
}

#[allow(dead_code)]
pub fn save(snapshot: &StatusSnapshot) -> Result<(), String> {
    let path = Path::new(STATUS_PATH);
    let parent = path
        .parent()
        .ok_or_else(|| "status path has no parent".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let text =
        toml::to_string(snapshot).map_err(|error| format!("cannot encode status: {error}"))?;
    let temporary = path.with_extension("toml.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)
        .map_err(|error| format!("cannot open {}: {error}", temporary.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot sync {}: {error}", temporary.display()))?;
    fs::rename(&temporary, path)
        .map_err(|error| format!("cannot replace {}: {error}", path.display()))?;
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("cannot sync status directory: {error}"))
}

#[allow(dead_code)]
pub fn load() -> Result<StatusSnapshot, String> {
    let text = fs::read_to_string(STATUS_PATH)
        .map_err(|error| format!("cannot read {STATUS_PATH}: {error}"))?;
    toml::from_str(&text).map_err(|error| format!("invalid {STATUS_PATH}: {error}"))
}
