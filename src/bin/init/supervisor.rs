use super::config::{Service, TimerConfig, SocketConfig};
use super::process::{
    backoff_duration, exit_code, install_shutdown_handlers, should_restart, spawn,
    spawn_with_listener, term_and_reap, unshare_pid_namespace, wait_one, RunningService, SHUTDOWN_REQUESTED,
};
use super::socket::{
    close_socket, consume_stream_connection, create_socket, socket_has_event,
};
use super::cgroup::{
    create_cgroup, mount_cgroup2, place_in_cgroup, remove_cgroup,
};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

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

fn service_running(running: &BTreeMap<i32, RunningService>, name: &str) -> bool {
    running.values().any(|entry| entry.service.name == name)
}

fn service_retrying(retry_queue: &[RunningService], name: &str) -> bool {
    retry_queue.iter().any(|entry| entry.service.name == name)
}

fn place_started_service(service: &Service, pid: i32) -> Result<(), String> {
    let path = create_cgroup(service)?;
    place_in_cgroup(&path, pid)
}

pub fn run_init() -> i32 {
    println!("HasardOS init: PID 1 started");
    install_shutdown_handlers();
    if let Err(error) = mount_cgroup2() {
        eprintln!("HasardOS init: cannot initialize cgroup v2: {error}");
        return 1;
    }

    let services = match super::config::load_services(std::path::Path::new(
        "/etc/hasardos/services",
    )) {
        Ok(services) => services,
        Err(error) => {
            eprintln!("HasardOS init: {error}");
            return 1;
        }
    };

    let mut running = BTreeMap::<i32, RunningService>::new();
    let mut retry_queue = Vec::<RunningService>::new();
    let mut timers = BTreeMap::<String, TimerState>::new();
    let mut sockets = BTreeMap::<String, SocketState>::new();
    let booted_at = Instant::now();

    if services.iter().any(|service| service.isolation.pid) {
        if let Err(error) = unshare_pid_namespace() {
            eprintln!("HasardOS init: cannot create PID namespace: {error}");
            return 1;
        }
    }

    for service in services {
        if let Some(timer) = &service.timer {
            timers.insert(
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
                    println!(
                        "HasardOS init: socket listener {} opened for {} at fd {}",
                        socket.path,
                        service.name,
                        listener_fd
                    );
                    sockets.insert(
                        service.name.clone(),
                        SocketState {
                            service: service.clone(),
                            config: socket.clone(),
                            listener_fd,
                            wake_pending: false,
                        },
                    );
                }
                Err(error) => {
                    eprintln!("HasardOS init: cannot create socket wake {}: {}", service.name, error);
                }
            }
            continue;
        }
        match spawn(&service) {
            Ok(pid) => {
                println!("HasardOS init: started {} (pid {})", service.name, pid);
                if let Err(error) = place_started_service(&service, pid) {
                    eprintln!(
                        "HasardOS init: cannot apply cgroup limits for {}: {}",
                        service.name,
                        error
                    );
                }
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

    while !SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
        while let Some((pid, status)) = wait_one() {
            if let Some(mut entry) = running.remove(&pid) {
                remove_cgroup(&entry.service);
                println!(
                    "HasardOS init: {} (pid {}) exited with status {}",
                    entry.service.name,
                    pid,
                    exit_code(status)
                );
                let name = entry.service.name.clone();
                if should_restart(entry.service.restart, status) {
                    entry.restart_count += 1;
                    let delay =
                        backoff_duration(entry.restart_count - 1, entry.service.backoff_ms);
                    println!(
                        "HasardOS init: scheduling {} restart in {} ms",
                        name,
                        delay.as_millis()
                    );
                    entry.retry_at = Some(Instant::now() + delay);
                    retry_queue.push(entry);
                } else if timers
                    .get(&name)
                    .is_some_and(|timer| timer.wake_pending)
                    || sockets
                        .get(&name)
                        .is_some_and(|socket| socket.wake_pending)
                {
                    entry.retry_at = Some(Instant::now());
                    retry_queue.push(entry);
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

        let socket_names = sockets.keys().cloned().collect::<Vec<_>>();
        for name in socket_names {
            let (listener, stream, target_fd) = sockets
                .get(&name)
                .map(|socket| {
                    (
                        socket.listener_fd,
                        socket.config.stream,
                        socket.config.fd,
                    )
                })
                .unwrap();
            if !socket_has_event(listener) {
                continue;
            }

            if let Some(socket) = sockets.get_mut(&name) {
                socket.wake_pending = true;
            }
            consume_stream_connection(listener, stream);

            if !service_running(&running, &name)
                && !service_retrying(&retry_queue, &name)
            {
                let service = sockets[&name].service.clone();
                match spawn_with_listener(&service, Some((listener, target_fd))) {
                    Ok(pid) => {
                        if let Err(error) = place_started_service(&service, pid) {
                            eprintln!("HasardOS init: cannot apply cgroup limits for {}: {}", service.name, error);
                        }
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
                        if let Some(socket) = sockets.get_mut(&name) {
                            socket.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: socket wake could not start {}: {}", name, error);
                    }
                }
            }
        }

        let timer_names = timers.keys().cloned().collect::<Vec<_>>();
        for name in timer_names {
            let due = timers
                .get(&name)
                .and_then(|timer| timer.next_at)
                .is_some_and(|next_at| now >= next_at);
            if !due {
                continue;
            }

            let (interval_ms, one_shot) = timers
                .get(&name)
                .map(|timer| (timer.config.interval_ms, timer.config.one_shot))
                .unwrap();
            timers.get_mut(&name).unwrap().next_at =
                if one_shot {
                    None
                } else {
                    Some(now + Duration::from_millis(interval_ms))
                };
            if let Some(timer) = timers.get_mut(&name) {
                timer.wake_pending = true;
            }

            if !service_running(&running, &name)
                && !service_retrying(&retry_queue, &name)
            {
                let service = timers[&name].service.clone();
                match spawn(&service) {
                    Ok(pid) => {
                        if let Err(error) = place_started_service(&service, pid) {
                            eprintln!("HasardOS init: cannot apply cgroup limits for {}: {}", service.name, error);
                        }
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
                        if let Some(timer) = timers.get_mut(&name) {
                            timer.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: timer wake could not start {}: {}", name, error);
                        let service = timers[&name].service.clone();
                        retry_queue.push(RunningService {
                            service,
                            pid: 0,
                            restart_count: 0,
                            retry_at: Some(
                                now + Duration::from_millis(timers[&name].service.backoff_ms),
                            ),
                        });
                    }
                }
            }
        }

        let mut i = 0;
        while i < retry_queue.len() {
            if retry_queue[i]
                .retry_at
                .is_some_and(|retry_at| now >= retry_at)
            {
                let mut entry = retry_queue.remove(i);
                let name = entry.service.name.clone();
                let listener = sockets
                    .get(&name)
                    .map(|socket| (socket.listener_fd, socket.config.fd));
                let result = match listener {
                    Some(listener) => spawn_with_listener(&entry.service, Some(listener)),
                    None => spawn(&entry.service),
                };
                match result {
                    Ok(pid) => {
                        if let Err(error) = place_started_service(&entry.service, pid) {
                            eprintln!(
                                "HasardOS init: cannot apply cgroup limits for {}: {}",
                                entry.service.name,
                                error
                            );
                        }
                        println!("HasardOS init: restarted {} (pid {})", name, pid);
                        entry.pid = pid;
                        entry.retry_at = None;
                        running.insert(pid, entry);
                        if let Some(timer) = timers.get_mut(&name) {
                            timer.wake_pending = false;
                        }
                        if let Some(socket) = sockets.get_mut(&name) {
                            socket.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!("HasardOS init: cannot restart {}: {}", name, error);
                        entry.retry_at = Some(
                            Instant::now()
                                + backoff_duration(
                                    entry.restart_count,
                                    entry.service.backoff_ms,
                                ),
                        );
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
    for socket in &sockets {
        remove_cgroup(&socket.1.service);
    }
    for timer in &timers {
        remove_cgroup(&timer.1.service);
    }
    for socket in sockets.values() {
        close_socket(socket.listener_fd, &socket.config.path);
    }
    retry_queue.clear();
    println!("HasardOS init: shutdown complete");
    0
}
