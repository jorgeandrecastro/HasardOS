use std::ffi::c_char;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Duration;

unsafe extern "C" {
    fn fork() -> i32;
    fn execve(path: *const c_char, argv: *const *const c_char, envp: *const *const c_char) -> i32;
    fn getppid() -> i32;
    fn getpid() -> i32;
    fn getpgrp() -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn signal(signum: i32, handler: usize) -> usize;
    fn _exit(status: i32) -> !;
    fn gethostname(name: *mut c_char, length: usize) -> i32;
    fn getgroups(size: i32, list: *mut u32) -> i32;
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    println!(
        "HasardOS service-test: pid {}, args={args:?}",
        std::process::id()
    );
    if args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--network-policy" | "--tcp-server" | "--tcp-client" | "--udp-server" | "--udp-client"
        )
    }) && let Ok(namespace) = std::fs::read_link("/proc/self/ns/net")
    {
        let network_case = if args.iter().any(|arg| arg == "--tcp-server") {
            "tcp-server"
        } else if args.iter().any(|arg| arg == "--udp-server") {
            "udp-server"
        } else if args.iter().any(|arg| arg == "--tcp-client") {
            if args.iter().any(|arg| arg == "127.0.0.1") {
                "denied-tcp"
            } else {
                "tcp-client"
            }
        } else if args.iter().any(|arg| arg == "--udp-client") {
            "udp-client"
        } else {
            "network-policy"
        };
        println!(
            "HasardOS service-test: netns-case={} netns={}",
            network_case,
            namespace.to_string_lossy()
        );
    }

    if args.iter().any(|arg| arg == "--orphan-child") {
        thread::sleep(Duration::from_millis(500));
        println!("HasardOS service-test: orphan child exiting");
        return;
    }

    if args.iter().any(|arg| arg == "--demo-welcome") {
        println!("=== HasardOS alpha demo ===");
        println!("PID 1, typed TOML services, timers, sockets and least-privilege limits");
        println!("Demo services: welcome (long-running) + heartbeat (timer-woken)");
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--demo-heartbeat") {
        thread::sleep(Duration::from_millis(100));
        println!("HasardOS demo: timer heartbeat");
        match std::process::Command::new("/bin/hasardos")
            .arg("status")
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("HasardOS demo: status command exited with {status}"),
            Err(error) => eprintln!("HasardOS demo: cannot run status command: {error}"),
        }
        return;
    }

    if let Some(position) = args.iter().position(|arg| arg == "--read-service-logs")
        && let Some(service) = args.get(position + 1)
    {
        thread::sleep(Duration::from_millis(1800));
        let status = std::process::Command::new("/bin/hasardos")
            .args(["logs", service])
            .status();
        match status {
            Ok(status) if status.success() => println!("HasardOS demo: service logs readable"),
            Ok(status) => {
                eprintln!("HasardOS demo: log command failed with {status}");
                std::process::exit(1);
            }
            Err(error) => {
                eprintln!("HasardOS demo: cannot read service logs: {error}");
                std::process::exit(1);
            }
        }
        if std::fs::metadata(format!("/run/hasardos/logs/{service}.log.1")).is_ok() {
            println!("HasardOS demo: service log rotation verified");
        }
        return;
    }

    if args.iter().any(|arg| arg == "--spawn-orphan") {
        let child_argv = [
            c"/bin/service-test".as_ptr(),
            c"--orphan-child".as_ptr(),
            std::ptr::null(),
        ];
        // SAFETY: fork is called before any Rust child state is needed. The
        // child uses execve immediately and _exit if execve fails.
        let pid = unsafe { fork() };
        if pid == 0 {
            unsafe {
                let _ = execve(
                    c"/bin/service-test".as_ptr(),
                    child_argv.as_ptr(),
                    [std::ptr::null()].as_ptr(),
                );
                _exit(127);
            }
        }
        if pid > 0 {
            println!("HasardOS service-test: spawned orphan pid {}", pid);
        }
        return;
    }

    if args.iter().any(|arg| arg == "--signal-parent-term") {
        thread::sleep(Duration::from_millis(300));
        // SAFETY: getppid and kill only return kernel process identifiers;
        // no Rust memory is mutated through these calls.
        unsafe {
            let parent = getppid();
            println!(
                "HasardOS service-test: signaling PID 1 parent pid {}",
                parent
            );
            let _ = kill(parent, 15);
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--ignore-term") {
        println!("HasardOS service-test: ignoring SIGTERM");
        unsafe {
            let _ = signal(15, 1);
        }
        let child_argv = [
            c"/bin/service-test".as_ptr(),
            c"--group-child".as_ptr(),
            std::ptr::null(),
        ];
        // SAFETY: fork and execve are only used after PID 1 has already
        // created a dedicated process group for this service.
        let pid = unsafe { fork() };
        if pid == 0 {
            unsafe {
                let _ = execve(
                    c"/bin/service-test".as_ptr(),
                    child_argv.as_ptr(),
                    [std::ptr::null()].as_ptr(),
                );
                _exit(127);
            }
        }
        if pid > 0 {
            unsafe {
                println!(
                    "HasardOS service-test: service pid {}, process group {}",
                    getpid(),
                    getpgrp()
                );
                let parent = getppid();
                println!(
                    "HasardOS service-test: signaling PID 1 parent pid {}",
                    parent
                );
                let _ = kill(parent, 15);
            }
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--group-child") {
        unsafe {
            let _ = signal(15, 1);
            println!(
                "HasardOS service-test: child pid {}, process group {}",
                getpid(),
                getpgrp()
            );
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--socket-wake") {
        println!("HasardOS service-test: socket listener inherited at fd 3");
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if let Some(position) = args.iter().position(|arg| arg == "--connect-socket") {
        if let Some(path) = args.get(position + 1) {
            println!("HasardOS service-test: connecting to socket {}", path);
            thread::sleep(Duration::from_millis(100));
            match UnixStream::connect(path) {
                Ok(stream) => {
                    println!("HasardOS service-test: connected to socket {}", path);
                    drop(stream);
                }
                Err(error) => eprintln!("HasardOS service-test: socket connect failed: {}", error),
            }
        }
        return;
    }

    if args.iter().any(|arg| arg == "--show-cgroup") {
        thread::sleep(Duration::from_millis(100));
        if let Ok(cgroup) = std::fs::read_to_string("/proc/self/cgroup") {
            println!("HasardOS service-test: cgroup={}", cgroup.trim());
        }
        for (name, path) in [
            (
                "memory.max",
                "/sys/fs/cgroup/hasardos/cgroup-test/memory.max",
            ),
            ("pids.max", "/sys/fs/cgroup/hasardos/cgroup-test/pids.max"),
            ("cpu.max", "/sys/fs/cgroup/hasardos/cgroup-test/cpu.max"),
        ] {
            if let Ok(value) = std::fs::read_to_string(path) {
                println!("HasardOS service-test: {}={}", name, value.trim());
            }
        }
    }

    if args.iter().any(|arg| arg == "--show-isolation") {
        thread::sleep(Duration::from_millis(100));
        let mut hostname = [0 as c_char; 65];
        // SAFETY: hostname points to writable 65-byte storage.
        let hostname_result = unsafe { gethostname(hostname.as_mut_ptr(), hostname.len()) };
        if hostname_result == 0 {
            let end = hostname
                .iter()
                .position(|character| *character == 0)
                .unwrap_or(hostname.len());
            let hostname_bytes = hostname[..end]
                .iter()
                .map(|character| *character as u8)
                .collect::<Vec<_>>();
            let hostname = String::from_utf8_lossy(&hostname_bytes);
            println!("HasardOS service-test: hostname={}", hostname);
        }
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if line.starts_with("NSpid:") || line.starts_with("NStgid:") {
                    println!("HasardOS service-test: {}", line);
                }
            }
        }
        for (name, path) in [
            ("pid", "/proc/thread-self/ns/pid"),
            ("mnt", "/proc/thread-self/ns/mnt"),
            ("uts", "/proc/thread-self/ns/uts"),
            ("ipc", "/proc/thread-self/ns/ipc"),
            ("net", "/proc/thread-self/ns/net"),
        ] {
            if let Ok(namespace) = std::fs::read_link(path) {
                println!(
                    "HasardOS service-test: namespace {}={}",
                    name,
                    namespace.to_string_lossy()
                );
            }
        }

        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--seccomp-ok") {
        println!("HasardOS service-test: seccomp allowed service running");
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--seccomp-denial") {
        println!("HasardOS service-test: seccomp denial call starting");
        unsafe {
            let _ = getgroups(0, std::ptr::null_mut());
        }
        println!("HasardOS service-test: seccomp denial unexpectedly returned");
        return;
    }

    if args.iter().any(|arg| arg == "--network-policy") {
        println!("HasardOS service-test: network deny-default policy active");
        if let Ok(dhcp) = std::fs::read_to_string("/run/hasardos/dhcp.env") {
            println!("HasardOS service-test: dhcp={}", dhcp.replace('\n', ";"));
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--storage-write") {
        let marker = "/data/hasardos-storage-test.txt";
        match std::fs::write(marker, b"HasardOS persistent storage\n") {
            Ok(()) => {
                unsafe extern "C" {
                    fn sync() -> i32;
                }
                unsafe {
                    let _ = sync();
                }
                thread::sleep(Duration::from_millis(250));
                unsafe {
                    let _ = sync();
                }
                println!("HasardOS service-test: storage marker written");
            }
            Err(error) => {
                println!(
                    "HasardOS service-test: storage marker write failed {}",
                    error
                );
                return;
            }
        }
        if args.iter().any(|arg| arg == "--storage-shutdown") {
            unsafe {
                let _ = kill(getppid(), 15);
            }
            return;
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--storage-log") {
        println!("HasardOS persistent service log");
        unsafe {
            let _ = kill(getppid(), 15);
        }
        return;
    }

    if args.iter().any(|arg| arg == "--storage-log-read") {
        match std::fs::read_to_string("/data/logs/storage-logger.log") {
            Ok(content) if content.contains("HasardOS persistent service log") => {
                println!("HasardOS service log read after reboot");
            }
            Ok(content) => {
                eprintln!("unexpected persistent service log: {}", content.trim());
                std::process::exit(1);
            }
            Err(error) => {
                eprintln!("cannot read persistent service log: {error}");
                std::process::exit(1);
            }
        }
        unsafe {
            let _ = kill(getppid(), 15);
        }
        return;
    }

    if args.iter().any(|arg| arg == "--storage-read") {
        let marker = "/data/hasardos-storage-test.txt";
        match std::fs::read_to_string(marker) {
            Ok(content) => println!(
                "HasardOS service-test: storage marker read {}",
                content.trim()
            ),
            Err(error) => println!(
                "HasardOS service-test: storage marker read failed {}",
                error
            ),
        }
        if args.iter().any(|arg| arg == "--storage-shutdown") {
            unsafe {
                let _ = kill(getppid(), 15);
            }
            return;
        }
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if args.iter().any(|arg| arg == "--tcp-server") {
        let listener = TcpListener::bind("0.0.0.0:14443").expect("bind TCP test listener");
        println!("HasardOS service-test: TCP listen 0.0.0.0:14443");
        for mut stream in listener.incoming().take(2).flatten() {
            let mut buffer = [0_u8; 32];
            if let Ok(size) = stream.read(&mut buffer) {
                let message = String::from_utf8_lossy(&buffer[..size]);
                println!("HasardOS service-test: TCP received {}", message.trim());
                let _ = stream.write_all(b"HASARDOS-TCP-ACK");
            }
        }
        return;
    }

    if args.iter().any(|arg| arg == "--tcp-client") {
        thread::sleep(Duration::from_millis(750));
        let address = args
            .iter()
            .position(|arg| arg == "--tcp-client")
            .and_then(|position| args.get(position + 1))
            .map(String::as_str)
            .unwrap_or("127.0.0.1");
        match TcpStream::connect(format!("{address}:14443")) {
            Ok(mut stream) => {
                let _ = stream.write_all(b"HASARDOS-TCP");
                let mut buffer = [0_u8; 32];
                if let Ok(size) = stream.read(&mut buffer) {
                    println!(
                        "HasardOS service-test: TCP client received {}",
                        String::from_utf8_lossy(&buffer[..size])
                    );
                }
            }
            Err(error) => {
                println!(
                    "HasardOS service-test: TCP client denied/filtered {}",
                    error
                );
                return;
            }
        }
        return;
    }

    if args.iter().any(|arg| arg == "--udp-server") {
        let socket = UdpSocket::bind("0.0.0.0:15353").expect("bind UDP test listener");
        println!("HasardOS service-test: UDP listen 0.0.0.0:15353");
        let mut buffer = [0_u8; 64];
        if let Ok((size, peer)) = socket.recv_from(&mut buffer) {
            println!(
                "HasardOS service-test: UDP received {}",
                String::from_utf8_lossy(&buffer[..size])
            );
            let _ = socket.send_to(b"HASARDOS-UDP-ACK", peer);
        }
        return;
    }

    if args.iter().any(|arg| arg == "--udp-client") {
        thread::sleep(Duration::from_millis(750));
        let socket = UdpSocket::bind("0.0.0.0:0").expect("bind UDP client");
        socket
            .set_read_timeout(Some(Duration::from_millis(1500)))
            .ok();
        let address = args
            .iter()
            .position(|arg| arg == "--udp-client")
            .and_then(|position| args.get(position + 1))
            .map(String::as_str)
            .unwrap_or("127.0.0.1");
        let destination = format!("{address}:15353");
        if socket
            .send_to(b"HASARDOS-UDP", destination.as_str())
            .is_err()
        {
            println!("HasardOS service-test: UDP client denied");
            return;
        }
        let mut buffer = [0_u8; 64];
        match socket.recv_from(&mut buffer) {
            Ok((size, _peer)) => println!(
                "HasardOS service-test: UDP client received {}",
                String::from_utf8_lossy(&buffer[..size])
            ),
            Err(error) => println!("HasardOS service-test: UDP client denied {}", error),
        }
        return;
    }

    if let Some(position) = args.iter().position(|arg| arg == "--latency") {
        let count = args
            .get(position + 1)
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(1000);
        let period_ms = args
            .get(position + 2)
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(1);
        let start = std::time::Instant::now();
        let period = Duration::from_millis(period_ms);
        let mut max_us = 0_u128;
        let mut total_us = 0_u128;
        for index in 0..count {
            let target = start + period.saturating_mul(index as u32);
            loop {
                let now = std::time::Instant::now();
                if now >= target {
                    break;
                }
                thread::sleep(target.duration_since(now));
            }
            let late = std::time::Instant::now()
                .saturating_duration_since(target)
                .as_micros();
            max_us = max_us.max(late);
            total_us += late;
        }
        println!(
            "HasardOS service-test: latency count={} period_ms={} avg_us={} max_us={}",
            count,
            period_ms,
            total_us / count as u128,
            max_us
        );
        return;
    }

    if let Some(position) = args.iter().position(|arg| arg == "--exit-after-ms")
        && let Some(duration) = args
            .get(position + 1)
            .and_then(|value| value.parse::<u64>().ok())
    {
        thread::sleep(Duration::from_millis(duration));
        eprintln!("HasardOS service-test: intentional exit after {duration} ms");
        std::process::exit(42);
    }

    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}
