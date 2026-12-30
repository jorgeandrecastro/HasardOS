use super::config::{RestartPolicy, Service};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub const SIGINT: i32 = 2;
pub const SIGTERM: i32 = 15;
pub const WNOHANG: i32 = 1;

pub static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" {
    fn fork() -> i32;
    fn execve(path: *const i8, argv: *const *const i8, envp: *const *const i8) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn signal(signum: i32, handler: usize) -> usize;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn unshare(flags: i64) -> i32;
    fn sethostname(name: *const i8, length: usize) -> i32;
    fn mount(
        source: *const i8,
        target: *const i8,
        filesystem: *const i8,
        flags: u64,
        data: *const i8,
    ) -> i32;
}

const CLONE_NEWNS: i64 = 0x0002_0000;
const CLONE_NEWUTS: i64 = 0x0400_0000;
const CLONE_NEWIPC: i64 = 0x0800_0000;
const CLONE_NEWPID: i64 = 0x2000_0000;
const CLONE_NEWNET: i64 = 0x4000_0000;
const MS_NOSUID: u64 = 2;
const MS_NODEV: u64 = 4;
const MS_NOEXEC: u64 = 8;

fn apply_isolation(service: &Service) -> Result<(), String> {
    let isolation = &service.isolation;
    let mut flags = 0_i64;
    if isolation.mount {
        flags |= CLONE_NEWNS;
    }
    if isolation.uts {
        flags |= CLONE_NEWUTS;
    }
    if isolation.ipc {
        flags |= CLONE_NEWIPC;
    }
    if isolation.pid {
        flags |= CLONE_NEWPID;
    }
    if isolation.net {
        flags |= CLONE_NEWNET;
    }
    if flags != 0 {
        // SAFETY: unshare accepts only the flag bitmask and returns a status.
        let result = unsafe { unshare(flags) };
        if result < 0 {
            return Err(format!("unshare() failed for {} (errno {})", service.name, std::io::Error::last_os_error()));
        }
    }

    if isolation.pid || isolation.mount {
        // SAFETY: procfs mount operands are valid C strings.
        let mounted = unsafe {
            mount(
                b"proc\0".as_ptr().cast::<i8>(),
                b"/proc\0".as_ptr().cast::<i8>(),
                b"proc\0".as_ptr().cast::<i8>(),
                MS_NOSUID | MS_NODEV | MS_NOEXEC,
                std::ptr::null(),
            )
        };
        if mounted < 0 {
            return Err(format!(
                "proc mount failed for {} ({})",
                service.name,
                std::io::Error::last_os_error()
            ));
        }
    }

    if let Some(hostname) = &isolation.hostname {
        let hostname = c_string(hostname)?;
        // SAFETY: hostname is a valid bounded C string for sethostname.
        let result = unsafe { sethostname(hostname.as_ptr(), hostname.as_bytes().len()) };
        if result < 0 {
            return Err(format!("sethostname() failed for {} ({})", service.name, std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct RunningService {
    pub service: Service,
    pub pid: i32,
    pub restart_count: u32,
    pub retry_at: Option<Instant>,
}

pub fn c_string(value: &str) -> Result<CString, String> {
    CString::new(value).map_err(|_| format!("NUL byte in string: {value:?}"))
}

pub fn spawn_with_listener(service: &Service, listener: Option<(i32, i32)>) -> Result<i32, String> {
    let command = c_string(&service.command)?;
    let mut c_args = Vec::<CString>::new();
    c_args.push(c_string(&service.command)?);
    for arg in &service.args {
        c_args.push(c_string(arg)?);
    }

    // SAFETY: fork() is called in a single-threaded PID 1 process. The child
    // only performs async-signal-safe operations before execve.
    let pid = unsafe { fork() };
    if pid < 0 {
        return Err(format!("fork failed for {}", service.name));
    }
    if pid == 0 {
        unsafe {
            let _ = setpgid(0, 0);
        }
        if let Err(error) = apply_isolation(service) {
            eprintln!("HasardOS init: cannot apply isolation for {}: {}", service.name, error);
            unsafe { _exit(126); }
        }
        unsafe {
            if let Some((listener_fd, target_fd)) = listener {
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

pub fn spawn(service: &Service) -> Result<i32, String> {
    spawn_with_listener(service, None)
}

pub fn wait_one() -> Option<(i32, i32)> {
    let mut status = 0;
    // SAFETY: status points to valid writable memory for waitpid.
    let pid = unsafe { waitpid(-1, &mut status, WNOHANG) };
    if pid <= 0 {
        None
    } else {
        Some((pid, status))
    }
}

pub fn exit_code(status: i32) -> i32 {
    if status & 0x7f == 0 {
        (status >> 8) & 0xff
    } else {
        128 + (status & 0x7f)
    }
}

pub fn was_signaled(status: i32) -> bool {
    status & 0x7f != 0
}

pub fn should_restart(policy: RestartPolicy, status: i32) -> bool {
    match policy {
        RestartPolicy::Always => true,
        RestartPolicy::OnFailure => exit_code(status) != 0 || was_signaled(status),
        RestartPolicy::Never => false,
    }
}

pub fn backoff_duration(restart_count: u32, base_ms: u64) -> Duration {
    let exponent = restart_count.min(10);
    let multiplier = 1_u64.checked_shl(exponent).unwrap_or(u64::MAX);
    Duration::from_millis(base_ms.saturating_mul(multiplier).min(30_000))
}

extern "C" fn shutdown_handler(_signal: i32) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

pub fn install_shutdown_handlers() {
    // SAFETY: the handler only stores an AtomicBool.
    unsafe {
        let handler = shutdown_handler as *const () as usize;
        let _ = signal(SIGINT, handler);
        let _ = signal(SIGTERM, handler);
    }
}

pub fn term_and_reap(running: &mut BTreeMap<i32, RunningService>) {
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
