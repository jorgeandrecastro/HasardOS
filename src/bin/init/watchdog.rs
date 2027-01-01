use serde::Deserialize;
use std::ffi::CString;
use std::fs;
use std::os::fd::RawFd;
use std::path::Path;
use std::time::{Duration, Instant};

const WATCHDOG_CONFIG: &str = "/etc/hasardos/watchdog.toml";
const WDIOC_SETTIMEOUT: LibcUlong = 0xC0045706;
const WDIOC_KEEPALIVE: LibcUlong = 0x80045705;
const O_WRONLY: i32 = 1;
const O_CLOEXEC: i32 = 0o2000000;

type LibcUlong = u64;

#[derive(Deserialize)]
struct WatchdogFile {
    watchdog: WatchdogDefinition,
}

#[derive(Deserialize)]
struct WatchdogDefinition {
    #[serde(default)]
    enabled: bool,
    #[serde(default = "default_timeout")]
    timeout_seconds: u32,
    #[serde(default = "default_kick_interval")]
    kick_interval_ms: u64,
    #[serde(default = "default_device")]
    device: String,
    #[serde(default)]
    test_starve_after_ms: Option<u64>,
}

fn default_timeout() -> u32 {
    10
}

fn default_kick_interval() -> u64 {
    1000
}

fn default_device() -> String {
    "/dev/watchdog0".to_string()
}

#[derive(Clone, Debug)]
pub struct Watchdog {
    fd: RawFd,
    pub kick_interval_ms: u64,
    opened_at: Instant,
    test_starve_after: Option<Duration>,
}

unsafe extern "C" {
    #[link_name = "open"]
    fn open_watchdog(path: *const std::ffi::c_char, flags: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn ioctl(fd: i32, request: LibcUlong, argument: *const u8) -> i32;
    fn write(fd: i32, buffer: *const u8, length: usize) -> isize;
}

pub fn open() -> Result<Option<Watchdog>, String> {
    if !Path::new(WATCHDOG_CONFIG).exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(WATCHDOG_CONFIG)
        .map_err(|error| format!("cannot read {WATCHDOG_CONFIG}: {error}"))?;
    let file: WatchdogFile =
        toml::from_str(&text).map_err(|error| format!("invalid {WATCHDOG_CONFIG}: {error}"))?;
    if !file.watchdog.enabled {
        return Ok(None);
    }
    super::storage::ensure_devtmpfs()?;
    if file.watchdog.timeout_seconds == 0 || file.watchdog.timeout_seconds > 300 {
        return Err("watchdog.timeout_seconds must be between 1 and 300".to_string());
    }
    if file.watchdog.kick_interval_ms == 0
        || u64::from(file.watchdog.timeout_seconds).saturating_mul(1000)
            <= file.watchdog.kick_interval_ms
    {
        return Err("watchdog.kick_interval_ms must be lower than the timeout".to_string());
    }
    if !file.watchdog.device.starts_with("/dev/watchdog") {
        return Err("watchdog.device must be under /dev/watchdog".to_string());
    }
    if let Some(starve_after_ms) = file.watchdog.test_starve_after_ms {
        let command_line = fs::read_to_string("/proc/cmdline")
            .map_err(|error| format!("cannot read kernel command line: {error}"))?;
        if !command_line
            .split_whitespace()
            .any(|argument| argument == "hasardos.test-watchdog=starve")
        {
            return Err("watchdog.test_starve_after_ms requires the test kernel flag".to_string());
        }
        if starve_after_ms == 0 {
            return Err("watchdog.test_starve_after_ms must be positive".to_string());
        }
    }

    let device = CString::new(file.watchdog.device.as_str())
        .map_err(|_| "NUL in watchdog.device".to_string())?;
    // SAFETY: device is a valid C string; open returns an owned watchdog fd.
    let fd = unsafe { open_watchdog(device.as_ptr(), O_WRONLY | O_CLOEXEC) };
    if fd < 0 {
        return Err(format!(
            "cannot open watchdog {}: {}",
            file.watchdog.device,
            std::io::Error::last_os_error()
        ));
    }
    let mut timeout = file.watchdog.timeout_seconds;
    // SAFETY: fd is open and timeout points to a u32 for WDIOC_SETTIMEOUT.
    if unsafe { ioctl(fd, WDIOC_SETTIMEOUT, (&mut timeout as *mut u32).cast()) } < 0 {
        let error = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("cannot set watchdog timeout: {error}"));
    }
    Ok(Some(Watchdog {
        fd,
        kick_interval_ms: file.watchdog.kick_interval_ms,
        opened_at: Instant::now(),
        test_starve_after: file
            .watchdog
            .test_starve_after_ms
            .map(Duration::from_millis),
    }))
}

impl Watchdog {
    pub fn should_feed(&self) -> bool {
        self.test_starve_after
            .is_none_or(|delay| self.opened_at.elapsed() < delay)
    }

    pub fn kick(&self) -> Result<(), String> {
        let keepalive = 0_u8;
        // SAFETY: fd remains open for the lifetime of Watchdog; a one-byte
        // argument buffer is valid for either KEEPALIVE ioctl implementation.
        let result = unsafe { ioctl(self.fd, WDIOC_KEEPALIVE, &keepalive) };
        if result >= 0 {
            return Ok(());
        }
        let keepalive = b"\0";
        // SAFETY: fd is valid and keepalive is readable for one byte.
        if unsafe { write(self.fd, keepalive.as_ptr(), keepalive.len()) } == 1 {
            Ok(())
        } else {
            Err(format!(
                "cannot feed watchdog: {}",
                std::io::Error::last_os_error()
            ))
        }
    }

    pub fn close(&self) -> Result<(), String> {
        // SAFETY: fd is owned by this Watchdog and closed exactly once here.
        if unsafe { close(self.fd) } == 0 {
            Ok(())
        } else {
            Err(format!(
                "cannot close watchdog: {}",
                std::io::Error::last_os_error()
            ))
        }
    }
}
