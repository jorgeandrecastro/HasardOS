use super::config::{RestartPolicy, Service};
use super::network;
use std::collections::BTreeMap;
use std::ffi::{CString, c_char};
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub const SIGINT: i32 = 2;
pub const SIGTERM: i32 = 15;
pub const WNOHANG: i32 = 1;

pub static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn fork() -> i32;
    fn execve(path: *const c_char, argv: *const *const c_char, envp: *const *const c_char) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn signal(signum: i32, handler: usize) -> usize;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn unshare(flags: i64) -> i32;
    fn sethostname(name: *const c_char, length: usize) -> i32;
    fn mount(
        source: *const c_char,
        target: *const c_char,
        filesystem: *const c_char,
        flags: u64,
        data: *const c_char,
    ) -> i32;
    fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
    fn pipe(file_descriptors: *mut i32) -> i32;
    fn read(fd: i32, buffer: *mut u8, length: usize) -> isize;
    fn write(fd: i32, buffer: *const u8, length: usize) -> isize;
    fn close(fd: i32) -> i32;
}

fn seccomp_syscall(operation: u32, flags: u32, program: *const SockFprog) -> i64 {
    // SAFETY: inline asm uses the Linux x86_64 syscall ABI. `program` points
    // to a live SockFprog for the duration of the seccomp syscall.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let result: i64;
        std::arch::asm!(
            "syscall",
            in("rax") 317_i64,
            in("rdi") operation as i64,
            in("rsi") flags as i64,
            in("rdx") program as i64,
            lateout("rax") result,
            out("rcx") _,
            out("r11") _,
            options(nostack)
        );
        result
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (operation, flags, program);
        -1
    }
}

const PR_SET_NO_NEW_PRIVS: i32 = 38;
const SECCOMP_SET_MODE_FILTER: u32 = 1;
const SECCOMP_FILTER_FLAG_LOG: u32 = 2;
const AUDIT_ARCH_X86_64: u32 = 0xc000003e;
const BPF_LD: u16 = 0x00;
const BPF_W: u16 = 0x00;
const BPF_ABS: u16 = 0x20;
const BPF_JMP: u16 = 0x05;
const BPF_JEQ: u16 = 0x10;
const BPF_K: u16 = 0x00;
const BPF_RET: u16 = 0x06;
const SECCOMP_RET_KILL: u32 = 0;
const SECCOMP_RET_ALLOW: u32 = 0x7fff0000;

#[repr(C)]
#[derive(Clone, Copy)]
struct SockFilter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

#[repr(C)]
struct SockFprog {
    len: u16,
    filter: *const SockFilter,
}

fn syscall_number(name: &str) -> Option<u32> {
    Some(match name {
        "read" => 0,
        "write" => 1,
        "open" => 2,
        "close" => 3,
        "stat" => 4,
        "fstat" => 5,
        "lstat" => 6,
        "poll" => 7,
        "lseek" => 8,
        "mmap" => 9,
        "mprotect" => 10,
        "munmap" => 11,
        "brk" => 12,
        "mincore" => 27,
        "madvise" => 28,
        "rt_sigaction" => 13,
        "rt_sigprocmask" => 14,
        "rt_sigreturn" => 15,
        "ioctl" => 16,
        "pread64" => 17,
        "pwrite64" => 18,
        "readv" => 19,
        "writev" => 20,
        "access" => 21,
        "pipe" => 22,
        "select" => 23,
        "dup" => 32,
        "dup2" => 33,
        "nanosleep" => 35,
        "getitimer" => 36,
        "setitimer" => 38,
        "getppid" => 110,
        "getpid" => 39,
        "kill" => 62,
        "getuid" => 102,
        "getgid" => 104,
        "geteuid" => 107,
        "getegid" => 108,
        "gettid" => 186,
        "socket" => 41,
        "connect" => 42,
        "accept" => 43,
        "sendto" => 44,
        "recvfrom" => 45,
        "bind" => 49,
        "listen" => 50,
        "clone" => 56,
        "fork" => 57,
        "vfork" => 58,
        "execve" => 59,
        "exit" => 60,
        "wait4" => 61,
        "uname" => 63,
        "fcntl" => 72,
        "getcwd" => 79,
        "unlink" => 87,
        "readlink" => 89,
        "umask" => 95,
        "getrlimit" => 97,
        "gettimeofday" => 96,
        "getgroups" => 115,
        "setgroups" => 116,
        "getpgid" => 121,
        "getpgrp" => 111,
        "sigaltstack" => 131,
        "setpriority" => 141,
        "statfs" => 137,
        "sched_yield" => 24,
        "sched_getaffinity" => 204,
        "sched_setaffinity" => 203,
        "prctl" => 157,
        "arch_prctl" => 158,
        "setrlimit" => 160,
        "restart_syscall" => 219,
        "set_tid_address" => 218,
        "futex" => 202,
        "tgkill" => 234,
        "clock_getres" => 229,
        "clock_nanosleep" => 230,
        "clock_gettime" => 228,
        "exit_group" => 231,
        "epoll_wait" => 232,
        "epoll_ctl" => 233,
        "statx" => 332,
        "prlimit64" => 302,
        "setns" => 308,
        "openat" => 257,
        "newfstatat" => 262,
        "readlinkat" => 267,
        "set_robust_list" => 273,
        "getrandom" => 318,
        "membarrier" => 324,
        "clone3" => 435,
        "close_range" => 436,
        "rseq" => 334,
        _other => return None,
    })
}

fn apply_seccomp(service: &Service) -> Result<(), String> {
    if !service.security.seccomp {
        return Ok(());
    }

    let mut allowed = vec![
        "read",
        "write",
        "close",
        "fstat",
        "mmap",
        "mprotect",
        "munmap",
        "brk",
        "madvise",
        "mincore",
        "getitimer",
        "setitimer",
        "rt_sigaction",
        "rt_sigprocmask",
        "rt_sigreturn",
        "ioctl",
        "pread64",
        "pwrite64",
        "sigaltstack",
        "readv",
        "writev",
        "access",
        "pipe",
        "poll",
        "lseek",
        "nanosleep",
        "getpid",
        "getppid",
        "gettid",
        "getuid",
        "geteuid",
        "getgid",
        "getegid",
        "socket",
        "connect",
        "accept",
        "sendto",
        "recvfrom",
        "bind",
        "listen",
        "execve",
        "exit",
        "exit_group",
        "wait4",
        "fcntl",
        "readlink",
        "kill",
        "getpgrp",
        "getpgid",
        "statfs",
        "statx",
        "uname",
        "getcwd",
        "unlink",
        "umask",
        "getrlimit",
        "gettimeofday",
        "prctl",
        "arch_prctl",
        "prlimit64",
        "set_tid_address",
        "futex",
        "clock_nanosleep",
        "clock_gettime",
        "epoll_wait",
        "epoll_ctl",
        "clock_getres",
        "tgkill",
        "membarrier",
        "clone3",
        "close_range",
        "openat",
        "newfstatat",
        "readlinkat",
        "set_robust_list",
        "getrandom",
        "rseq",
        "sched_yield",
        "sched_getaffinity",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<_>>();
    allowed.extend(service.security.allow.clone());
    allowed.sort();
    allowed.dedup();

    let mut numbers = Vec::<u32>::new();
    for name in allowed {
        if let Some(number) = syscall_number(&name) {
            numbers.push(number);
        } else {
            return Err(format!("unknown allowed syscall: {}", name));
        }
    }
    numbers.sort();
    numbers.dedup();

    let mut filters = vec![
        SockFilter {
            code: BPF_LD | BPF_W | BPF_ABS,
            jt: 0,
            jf: 0,
            k: 4,
        },
        SockFilter {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: 1,
            jf: 0,
            k: AUDIT_ARCH_X86_64,
        },
        SockFilter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_KILL,
        },
        SockFilter {
            code: BPF_LD | BPF_W | BPF_ABS,
            jt: 0,
            jf: 0,
            k: 0,
        },
    ];
    for number in numbers {
        filters.push(SockFilter {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: 0,
            jf: 1,
            k: number,
        });
        filters.push(SockFilter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ALLOW,
        });
    }
    filters.push(SockFilter {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: SECCOMP_RET_KILL,
    });

    // SAFETY: prctl with PR_SET_NO_NEW_PRIVS requires no privilege and only
    // integer arguments.
    let no_new_privs = unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if no_new_privs < 0 {
        return Err(format!(
            "prctl(PR_SET_NO_NEW_PRIVS) failed for {} ({})",
            service.name,
            std::io::Error::last_os_error()
        ));
    }

    let program = SockFprog {
        len: filters.len() as u16,
        filter: filters.as_ptr(),
    };
    // SAFETY: program references a live filter array for the seccomp syscall.
    let installed = seccomp_syscall(SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_LOG, &program);
    if installed < 0 {
        return Err(format!(
            "seccomp() failed for {} ({})",
            service.name,
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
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
    if isolation.net || service.network.is_some() {
        flags |= CLONE_NEWNET;
    }
    if flags != 0 {
        // SAFETY: unshare accepts only the flag bitmask and returns a status.
        let result = unsafe { unshare(flags) };
        if result < 0 {
            return Err(format!(
                "unshare() failed for {} (errno {})",
                service.name,
                std::io::Error::last_os_error()
            ));
        }
    }

    if isolation.pid || isolation.mount {
        // SAFETY: procfs mount operands are valid C strings.
        let mounted = unsafe {
            mount(
                c"proc".as_ptr(),
                c"/proc".as_ptr(),
                c"proc".as_ptr(),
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
            return Err(format!(
                "sethostname() failed for {} ({})",
                service.name,
                std::io::Error::last_os_error()
            ));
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
    let log_file = open_service_log(service)?;
    let command = c_string(&service.command)?;
    let mut c_args = Vec::<CString>::new();
    c_args.push(c_string(&service.command)?);
    for arg in &service.args {
        c_args.push(c_string(arg)?);
    }

    let mut ready_pipe = [-1_i32; 2];
    let mut proceed_pipe = [-1_i32; 2];
    let needs_network = service.network.is_some();
    if needs_network {
        // SAFETY: each pipe points to two writable file descriptor slots.
        if unsafe { pipe(ready_pipe.as_mut_ptr()) } < 0
            || unsafe { pipe(proceed_pipe.as_mut_ptr()) } < 0
        {
            if ready_pipe[0] >= 0 {
                unsafe {
                    close(ready_pipe[0]);
                    close(ready_pipe[1]);
                }
            }
            return Err(format!(
                "pipe() failed for {}: {}",
                service.name,
                std::io::Error::last_os_error()
            ));
        }
    }

    // SAFETY: fork() is called in a single-threaded PID 1 process. The child
    // only performs async-signal-safe operations before execve.
    let pid = unsafe { fork() };
    if pid < 0 {
        if needs_network {
            unsafe {
                close(ready_pipe[0]);
                close(ready_pipe[1]);
                close(proceed_pipe[0]);
                close(proceed_pipe[1]);
            }
        }
        return Err(format!("fork failed for {}", service.name));
    }
    if pid == 0 {
        if let Some(file) = &log_file {
            unsafe {
                if dup2(file.as_raw_fd(), 1) < 0 || dup2(file.as_raw_fd(), 2) < 0 {
                    _exit(127);
                }
            }
        }
        if needs_network {
            unsafe {
                close(ready_pipe[0]);
                close(proceed_pipe[1]);
            }
        }
        unsafe {
            let _ = setpgid(0, 0);
        }
        if let Err(error) = apply_isolation(service) {
            eprintln!(
                "HasardOS init: cannot apply isolation for {}: {}",
                service.name, error
            );
            unsafe {
                if needs_network {
                    let failure = 0_u8;
                    let _ = write(ready_pipe[1], &failure, 1);
                    close(ready_pipe[1]);
                }
                _exit(126);
            }
        }
        if needs_network {
            let ready = 1_u8;
            let mut proceed = 0_u8;
            unsafe {
                if write(ready_pipe[1], &ready, 1) != 1
                    || read(proceed_pipe[0], &mut proceed, 1) != 1
                {
                    _exit(126);
                }
                close(proceed_pipe[0]);
            }
            if proceed != 1 {
                unsafe {
                    _exit(126);
                }
            }
            if let Some(config) = &service.network
                && let Err(error) =
                    network::apply_network(config, Some(&network::peer_link_name(service)))
            {
                eprintln!(
                    "HasardOS init: cannot apply network for {}: {}",
                    service.name, error
                );
                unsafe {
                    let failure = 0_u8;
                    let _ = write(ready_pipe[1], &failure, 1);
                    close(ready_pipe[1]);
                    _exit(126);
                }
            }
            let configured = 2_u8;
            // SAFETY: ready_pipe[1] is the open synchronization writer.
            unsafe {
                if write(ready_pipe[1], &configured, 1) != 1 {
                    _exit(126);
                }
                close(ready_pipe[1]);
            }
            println!("HasardOS init: network policy active for {}", service.name);
        }
        if let Err(error) = apply_seccomp(service) {
            eprintln!(
                "HasardOS init: cannot apply seccomp for {}: {}",
                service.name, error
            );
            unsafe {
                _exit(126);
            }
        }
        unsafe {
            if let Some((listener_fd, target_fd)) = listener
                && dup2(listener_fd, target_fd) < 0
            {
                _exit(127);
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
    if needs_network {
        unsafe {
            close(ready_pipe[1]);
            close(proceed_pipe[0]);
        }
        let mut ready = 0_u8;
        // SAFETY: ready is writable and synchronization[0] is the read end.
        if unsafe { read(ready_pipe[0], &mut ready, 1) } != 1 || ready != 1 {
            unsafe {
                close(ready_pipe[0]);
                close(proceed_pipe[1]);
            }
            return Err(format!(
                "service {} could not enter its network namespace",
                service.name
            ));
        }
        let prepared = network::prepare_service(service, pid);
        let proceed = u8::from(prepared.is_ok());
        // SAFETY: proceed_pipe[1] remains valid until it is closed.
        let result = unsafe { write(proceed_pipe[1], &proceed, 1) };
        unsafe { close(proceed_pipe[1]) };
        if result != 1 {
            unsafe { close(ready_pipe[0]) };
            return Err(format!("cannot release {} for exec", service.name));
        }
        if let Err(error) = prepared {
            unsafe {
                close(ready_pipe[0]);
                let mut status = 0;
                let _ = waitpid(pid, &mut status, 0);
            }
            return Err(error);
        }
        let mut configured = 0_u8;
        let configured_result =
            // SAFETY: configured is writable and ready_pipe[0] is valid.
            unsafe { read(ready_pipe[0], &mut configured, 1) };
        unsafe { close(ready_pipe[0]) };
        if configured_result != 1 || configured != 2 {
            unsafe {
                let mut status = 0;
                let _ = waitpid(pid, &mut status, 0);
            }
            return Err(format!(
                "service {} could not configure its network",
                service.name
            ));
        }
    }
    Ok(pid)
}

fn open_service_log(service: &Service) -> Result<Option<File>, String> {
    if service.logging.output == "console" {
        return Ok(None);
    }
    let path = service
        .logging
        .path
        .as_deref()
        .ok_or_else(|| format!("{}: missing file log path", service.name))?;
    let parent = std::path::Path::new(path)
        .parent()
        .ok_or_else(|| format!("{}: log path has no parent", service.name))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create log directory {}: {error}", parent.display()))?;
    if fs::metadata(path)
        .map(|metadata| metadata.len() >= service.logging.max_bytes)
        .unwrap_or(false)
    {
        let rotated = format!("{path}.1");
        let _ = fs::remove_file(&rotated);
        fs::rename(path, &rotated)
            .map_err(|error| format!("cannot rotate {path} to {rotated}: {error}"))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("cannot open service log {path}: {error}"))?;
    Ok(Some(file))
}

pub fn spawn(service: &Service) -> Result<i32, String> {
    spawn_with_listener(service, None)
}

pub fn unshare_pid_namespace() -> Result<(), String> {
    // SAFETY: CLONE_NEWPID is the only flag passed. The namespace affects
    // subsequently forked children; PID 1 remains in the initial namespace.
    let result = unsafe { unshare(CLONE_NEWPID) };
    if result < 0 {
        Err(format!(
            "unshare(CLONE_NEWPID) failed: {}",
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}

pub fn wait_one() -> Option<(i32, i32)> {
    let mut status = 0;
    // SAFETY: status points to valid writable memory for waitpid.
    let pid = unsafe { waitpid(-1, &mut status, WNOHANG) };
    if pid <= 0 { None } else { Some((pid, status)) }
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
