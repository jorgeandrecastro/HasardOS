use super::config::{LimitsConfig, Service};
use std::ffi::c_char;
use std::fs;
use std::path::{Path, PathBuf};

unsafe extern "C" {
    fn mount(
        source: *const c_char,
        target: *const c_char,
        filesystem: *const c_char,
        flags: u64,
        data: *const c_char,
    ) -> i32;
}

const CGROUP_ROOT: &str = "/sys/fs/cgroup";
const HASARDOS_ROOT: &str = "/sys/fs/cgroup/hasardos";
const MS_NOSUID: u64 = 2;
const MS_NODEV: u64 = 4;
const MS_NOEXEC: u64 = 8;

pub fn sanitize_name(name: &str) -> String {
    let mut result = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
            result.push(character.to_ascii_lowercase());
        } else {
            result.push('-');
        }
    }
    if result.is_empty() {
        "service".to_string()
    } else {
        result
    }
}

pub fn mount_cgroup2() -> Result<(), String> {
    fs::create_dir_all(CGROUP_ROOT)
        .map_err(|error| format!("cannot create {}: {error}", CGROUP_ROOT))?;
    fs::create_dir_all(HASARDOS_ROOT)
        .map_err(|error| format!("cannot create {}: {error}", HASARDOS_ROOT))?;
    fs::create_dir_all("/proc").map_err(|error| format!("cannot create /proc: {error}"))?;

    // SAFETY: procfs is mounted for PID 1 and remains valid for /proc/self/cgroup.
    let proc_mounted = unsafe {
        mount(
            b"proc\0".as_ptr().cast::<c_char>(),
            b"/proc\0".as_ptr().cast::<c_char>(),
            b"proc\0".as_ptr().cast::<c_char>(),
            MS_NOSUID | MS_NODEV | MS_NOEXEC,
            std::ptr::null(),
        )
    };
    if proc_mounted < 0 {
        let errno = std::io::Error::last_os_error();
        if errno.raw_os_error() != Some(17) {
            return Err(format!("cannot mount procfs: {errno}"));
        }
    }

    // SAFETY: all pointers remain valid C strings for the mount syscall.
    let mounted = unsafe {
        mount(
            b"cgroup\0".as_ptr().cast::<c_char>(),
            b"/sys/fs/cgroup\0".as_ptr().cast::<c_char>(),
            b"cgroup2\0".as_ptr().cast::<c_char>(),
            MS_NOSUID | MS_NODEV | MS_NOEXEC,
            std::ptr::null(),
        )
    };
    if mounted < 0 {
        let errno = std::io::Error::last_os_error();
        if errno.raw_os_error() != Some(17) {
            return Err(format!("cannot mount cgroup2: {errno}"));
        }
    }
    fs::create_dir_all(HASARDOS_ROOT)
        .map_err(|error| format!("cannot create {}: {error}", HASARDOS_ROOT))?;

    let controllers =
        fs::read_to_string(format!("{CGROUP_ROOT}/cgroup.controllers")).unwrap_or_default();
    let mut controllers = controllers
        .split_whitespace()
        .filter(|controller| matches!(*controller, "cpu" | "memory" | "pids"))
        .collect::<Vec<_>>();
    controllers.sort();
    controllers.dedup();
    if !controllers.is_empty() {
        let control = format!("+{}\n", controllers.join(" +"));
        fs::write(format!("{CGROUP_ROOT}/cgroup.subtree_control"), &control)
            .map_err(|error| format!("cannot enable root cgroup controllers: {error}"))?;
        fs::write(format!("{HASARDOS_ROOT}/cgroup.subtree_control"), &control)
            .map_err(|error| format!("cannot enable HasardOS cgroup controllers: {error}"))?;
    }
    Ok(())
}

pub fn cgroup_path(service: &Service) -> PathBuf {
    Path::new(HASARDOS_ROOT).join(sanitize_name(&service.name))
}

pub fn create_cgroup(service: &Service) -> Result<PathBuf, String> {
    let path = cgroup_path(service);
    fs::create_dir_all(&path)
        .map_err(|error| format!("cannot create cgroup {}: {error}", path.display()))?;

    if let Some(limits) = &service.limits {
        apply_limits(&path, limits)?;
    }
    Ok(path)
}

fn apply_limits(path: &Path, limits: &LimitsConfig) -> Result<(), String> {
    if let Some(memory_mb) = limits.memory_mb {
        fs::write(
            path.join("memory.max"),
            format!("{}\n", memory_mb.saturating_mul(1024 * 1024)),
        )
        .map_err(|error| format!("cannot set memory.max: {error}"))?;
    }
    if let Some(pids) = limits.pids {
        fs::write(path.join("pids.max"), format!("{pids}\n"))
            .map_err(|error| format!("cannot set pids.max: {error}"))?;
    }
    if let Some(quota) = limits.cpu_quota_us {
        let period = limits.cpu_period_us.unwrap_or(100_000);
        fs::write(path.join("cpu.max"), format!("{quota} {period}\n"))
            .map_err(|error| format!("cannot set cpu.max: {error}"))?;
    } else if limits.cpu_period_us.is_some() {
        let period = limits.cpu_period_us.unwrap_or(100_000);
        fs::write(path.join("cpu.max"), format!("max {period}\n"))
            .map_err(|error| format!("cannot set cpu.max: {error}"))?;
    }
    Ok(())
}

pub fn place_in_cgroup(path: &Path, pid: i32) -> Result<(), String> {
    fs::write(path.join("cgroup.procs"), format!("{pid}\n"))
        .map_err(|error| format!("cannot place pid {} in {}: {error}", pid, path.display()))?;
    let members = fs::read_to_string(path.join("cgroup.procs")).unwrap_or_default();
    if members.lines().any(|member| member == pid.to_string()) {
        println!("HasardOS init: placed pid {} in {}", pid, path.display());
        Ok(())
    } else {
        Err(format!(
            "pid {} was not recorded in {}",
            pid,
            path.display()
        ))
    }
}

pub fn remove_cgroup(service: &Service) {
    let path = cgroup_path(service);
    let _ = fs::remove_dir(&path);
}
