use super::cgroup::{create_cgroup, mount_cgroup2, place_in_cgroup, remove_cgroup};
use super::config::{Service, SocketConfig, TimerConfig};
use super::network::cleanup_service;
use super::process::{
    RunningService, SHUTDOWN_REQUESTED, backoff_duration, exit_code, install_shutdown_handlers,
    should_restart, spawn, spawn_with_listener, term_and_reap, unshare_pid_namespace, wait_one,
};
use super::socket::{close_socket, consume_stream_connection, create_socket, socket_has_event};
use super::storage::{MountedStorage, apply_storage, mount_boot_partition, unmount_storage};
use super::watchdog;
use crate::bootstate::{self, BootState};
use crate::status::{self, ServiceStatus, StatusSnapshot};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

fn kernel_boot_slot() -> Result<Option<String>, String> {
    let command_line = fs::read_to_string("/proc/cmdline")
        .map_err(|error| format!("cannot read kernel command line: {error}"))?;
    command_line
        .split_whitespace()
        .find_map(|argument| argument.strip_prefix("hasardos.slot="))
        .map(str::to_string)
        .map(|slot| {
            bootstate::validate_slot(&slot)?;
            Ok(slot)
        })
        .transpose()
}

fn boot_select(root: &str, selected_slot: Option<&str>) -> Result<String, String> {
    let root = Path::new(root);
    let mut state = bootstate::load(root)?;
    bootstate::validate_slot(&state.active)?;

    if let Some(selected) = selected_slot {
        bootstate::validate_slot(selected)?;
        if selected == state.active && state.attempted.is_some() {
            state.attempted = None;
            state.confirmed = true;
            state.attempts = 0;
        }
        // GRUB may hold stale state after power loss between the TOML and
        // grubenv writes. Rewriting the state chosen by the bootloader repairs
        // that split without confirming a candidate prematurely.
        bootstate::save(root, &state)?;
        return Ok(selected.to_string());
    }

    if let Some(attempted) = &state.attempted {
        bootstate::validate_slot(attempted)?;
        if !state.confirmed {
            state.attempts = state.attempts.saturating_add(1).min(3);
            if state.attempts >= 3 {
                let state = BootState {
                    active: state.active.clone(),
                    attempted: None,
                    confirmed: true,
                    attempts: 0,
                };
                bootstate::save(root, &state)?;
                println!(
                    "HasardOS init: rollback limit reached, selecting active slot {}",
                    state.active
                );
                return Ok(state.active);
            }
            let next_state = BootState {
                active: state.active.clone(),
                attempted: Some(attempted.clone()),
                confirmed: false,
                attempts: state.attempts,
            };
            bootstate::save(root, &next_state)?;
            return Ok(attempted.clone());
        }
    }
    Ok(state.active)
}

fn confirm_selected_slot(root: &str, selected_slot: &str) -> Result<(), String> {
    let root = Path::new(root);
    let mut state = bootstate::load(root)?;
    bootstate::validate_slot(selected_slot)?;
    state.active = selected_slot.to_string();
    state.attempted = None;
    state.confirmed = true;
    state.attempts = 0;
    bootstate::save(root, &state)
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

fn shutdown_storage(mounted_storage: &[MountedStorage]) -> bool {
    let mut success = true;
    for storage in mounted_storage.iter().rev() {
        match unmount_storage(storage) {
            Ok(()) => println!(
                "HasardOS init: storage unmounted {} from {}",
                storage.device, storage.mount_point
            ),
            Err(error) => {
                eprintln!("HasardOS init: cannot unmount storage: {error}");
                success = false;
            }
        }
    }
    success
}

fn memory_metrics() -> (u64, u64) {
    let Ok(meminfo) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0);
    };
    let value = |key: &str| {
        meminfo
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|line| line.split_whitespace().next())
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (value("MemTotal:"), value("MemAvailable:"))
}

#[derive(Clone, Copy)]
struct StatusContext<'a> {
    slot: &'a str,
    booted_at: Instant,
}

fn publish_status(context: StatusContext<'_>, services: &BTreeMap<String, ServiceStatus>) {
    let (memory_total_kib, memory_available_kib) = memory_metrics();
    let snapshot = StatusSnapshot {
        boot_slot: context.slot.to_string(),
        uptime_ms: context.booted_at.elapsed().as_millis(),
        memory_total_kib,
        memory_available_kib,
        services_running: services
            .values()
            .filter(|service| service.state == "running")
            .count(),
        services_sleeping: services
            .values()
            .filter(|service| service.state == "sleeping")
            .count(),
        services_failed: services
            .values()
            .filter(|service| service.state == "failed")
            .count(),
        services: services.values().cloned().collect(),
    };
    if let Err(error) = status::save(&snapshot) {
        eprintln!("HasardOS init: cannot publish service status: {error}");
    }
}

fn set_service_status(
    statuses: &mut BTreeMap<String, ServiceStatus>,
    context: StatusContext<'_>,
    name: &str,
    state: &str,
    pid: Option<i32>,
    exit_code: Option<i32>,
    restart: bool,
) {
    let Some(status) = statuses.get_mut(name) else {
        eprintln!("HasardOS init: status unavailable for unknown service {name}");
        return;
    };
    status.state = state.to_string();
    status.pid = pid;
    if let Some(code) = exit_code {
        status.last_exit = Some(code);
    }
    if restart {
        status.restarts = status.restarts.saturating_add(1);
    }
    publish_status(context, statuses);
}

fn record_wake(
    statuses: &mut BTreeMap<String, ServiceStatus>,
    context: StatusContext<'_>,
    name: &str,
) {
    let Some(status) = statuses.get_mut(name) else {
        return;
    };
    status.wake_events = status.wake_events.saturating_add(1);
    status.last_wake_ms = Some(context.booted_at.elapsed().as_millis());
    publish_status(context, statuses);
}

pub fn run_init() -> i32 {
    println!("HasardOS init: PID 1 started");
    install_shutdown_handlers();
    if let Err(error) = mount_cgroup2() {
        eprintln!("HasardOS init: cannot initialize cgroup v2: {error}");
        return 1;
    }

    let (boot_root, boot_storage) = match mount_boot_partition() {
        Ok(Some(storage)) => ("/rootfs", Some(storage)),
        Ok(None) => ("", None),
        Err(error) => {
            eprintln!("HasardOS init: cannot mount persistent boot state: {error}");
            return 1;
        }
    };
    let selected_by_bootloader = match kernel_boot_slot() {
        Ok(slot) => slot,
        Err(error) => {
            eprintln!("HasardOS init: invalid bootloader slot: {error}");
            return 1;
        }
    };
    let selected_slot = match boot_select(boot_root, selected_by_bootloader.as_deref()) {
        Ok(slot) => slot,
        Err(error) => {
            eprintln!("HasardOS init: boot state unavailable: {error}");
            "a".to_string()
        }
    };
    println!("HasardOS init: selected boot slot {}", selected_slot);

    let mut mounted_storage = Vec::<MountedStorage>::new();
    if let Some(storage) = boot_storage {
        mounted_storage.push(storage);
    }
    let services =
        match super::config::load_services(std::path::Path::new("/etc/hasardos/services")) {
            Ok(services) => services,
            Err(error) => {
                eprintln!("HasardOS init: {error}");
                shutdown_storage(&mounted_storage);
                return 1;
            }
        };

    let watchdog = match watchdog::open() {
        Ok(watchdog) => watchdog,
        Err(error) => {
            eprintln!("HasardOS init: cannot initialize watchdog: {error}");
            shutdown_storage(&mounted_storage);
            return 1;
        }
    };
    if let Some(watchdog) = &watchdog {
        if let Err(error) = watchdog.kick() {
            eprintln!("HasardOS init: cannot arm watchdog: {error}");
            shutdown_storage(&mounted_storage);
            return 1;
        }
        println!(
            "HasardOS init: watchdog active, feed every {} ms",
            watchdog.kick_interval_ms
        );
    }

    for (index, service) in services.iter().enumerate() {
        let Some(storage) = &service.storage else {
            continue;
        };
        for other_service in &services[index + 1..] {
            let Some(other) = &other_service.storage else {
                continue;
            };
            let conflict = (storage.data_device == other.data_device
                && storage.data_mount != other.data_mount)
                || (storage.data_mount == other.data_mount
                    && storage.data_device != other.data_device)
                || (storage.data_device == other.data_device
                    && storage.data_mount == other.data_mount
                    && storage.readonly != other.readonly);
            if conflict {
                eprintln!(
                    "HasardOS init: conflicting storage mount for {}: {} on {}",
                    other_service.name,
                    other.data_device.as_deref().unwrap_or_default(),
                    other.data_mount.as_deref().unwrap_or_default()
                );
                shutdown_storage(&mounted_storage);
                return 1;
            }
        }
    }

    for service in &services {
        if let Some(storage) = &service.storage {
            let device = storage.data_device.as_deref().unwrap_or_default();
            let mount_point = storage.data_mount.as_deref().unwrap_or_default();
            let already_mounted = mounted_storage
                .iter()
                .any(|mount| mount.device == device || mount.mount_point == mount_point);
            if already_mounted {
                let conflict = mounted_storage.iter().any(|mount| {
                    (mount.device == device && mount.mount_point != mount_point)
                        || (mount.mount_point == mount_point && mount.device != device)
                        || (mount.device == device
                            && mount.mount_point == mount_point
                            && mount.readonly != storage.readonly)
                });
                if conflict {
                    eprintln!(
                        "HasardOS init: conflicting storage mount for {}: {} on {}",
                        service.name, device, mount_point
                    );
                    shutdown_storage(&mounted_storage);
                    return 1;
                }
            } else {
                match apply_storage(storage) {
                    Ok(mount) => {
                        println!(
                            "HasardOS init: storage mounted for {}: {} on {}",
                            service.name, mount.device, mount.mount_point
                        );
                        mounted_storage.push(mount);
                    }
                    Err(error) => {
                        eprintln!(
                            "HasardOS init: cannot apply storage for {}: {}",
                            service.name, error
                        );
                        shutdown_storage(&mounted_storage);
                        return 1;
                    }
                }
            }
        }
    }

    let booted_at = Instant::now();
    let mut service_statuses = BTreeMap::<String, ServiceStatus>::new();
    for service in &services {
        let state = if service.timer.is_some() || service.socket.is_some() {
            "sleeping"
        } else {
            "starting"
        };
        service_statuses.insert(
            service.name.clone(),
            ServiceStatus {
                name: service.name.clone(),
                state: state.to_string(),
                pid: None,
                restarts: 0,
                last_exit: None,
                log_path: service.logging.path.clone(),
                wake: if service.timer.is_some() {
                    "timer".to_string()
                } else if service.socket.is_some() {
                    "socket".to_string()
                } else {
                    "none".to_string()
                },
                wake_pending: false,
                wake_events: 0,
                last_wake_ms: None,
            },
        );
    }
    let status_context = StatusContext {
        slot: &selected_slot,
        booted_at,
    };
    publish_status(status_context, &service_statuses);

    let mut running = BTreeMap::<i32, RunningService>::new();
    let mut retry_queue = Vec::<RunningService>::new();
    let mut timers = BTreeMap::<String, TimerState>::new();
    let mut sockets = BTreeMap::<String, SocketState>::new();
    let confirmation_deadline = booted_at + Duration::from_secs(5);
    let mut next_metrics_at = booted_at + Duration::from_secs(1);
    let mut next_watchdog_kick = watchdog
        .as_ref()
        .and_then(|device| booted_at.checked_add(Duration::from_millis(device.kick_interval_ms)));
    let mut boot_confirmed = false;

    if services.iter().any(|service| service.isolation.pid)
        && let Err(error) = unshare_pid_namespace()
    {
        eprintln!("HasardOS init: cannot create PID namespace: {error}");
        return 1;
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
                        socket.path, service.name, listener_fd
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
                    eprintln!(
                        "HasardOS init: cannot create socket wake {}: {}",
                        service.name, error
                    );
                }
            }
            continue;
        }
        match spawn(&service) {
            Ok(pid) => {
                let service_name = service.name.clone();
                println!("HasardOS init: started {} (pid {})", service.name, pid);
                if let Err(error) = place_started_service(&service, pid) {
                    eprintln!(
                        "HasardOS init: cannot apply cgroup limits for {}: {}",
                        service.name, error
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
                set_service_status(
                    &mut service_statuses,
                    status_context,
                    &service_name,
                    "running",
                    Some(pid),
                    None,
                    false,
                );
            }
            Err(error) => {
                eprintln!("HasardOS init: cannot start {}: {}", service.name, error);
                set_service_status(
                    &mut service_statuses,
                    status_context,
                    &service.name,
                    "failed",
                    None,
                    None,
                    false,
                );
            }
        }
    }

    while !SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
        while let Some((pid, status)) = wait_one() {
            if let Some(mut entry) = running.remove(&pid) {
                cleanup_service(&entry.service);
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
                    let delay = backoff_duration(entry.restart_count - 1, entry.service.backoff_ms);
                    println!(
                        "HasardOS init: scheduling {} restart in {} ms",
                        name,
                        delay.as_millis()
                    );
                    entry.retry_at = Some(Instant::now() + delay);
                    retry_queue.push(entry);
                    set_service_status(
                        &mut service_statuses,
                        status_context,
                        &name,
                        "restart-pending",
                        None,
                        Some(exit_code(status)),
                        true,
                    );
                } else if timers.get(&name).is_some_and(|timer| timer.wake_pending)
                    || sockets.get(&name).is_some_and(|socket| socket.wake_pending)
                {
                    entry.retry_at = Some(Instant::now());
                    retry_queue.push(entry);
                    set_service_status(
                        &mut service_statuses,
                        status_context,
                        &name,
                        "wake-pending",
                        None,
                        Some(exit_code(status)),
                        false,
                    );
                } else {
                    let state = if timers.contains_key(&name) || sockets.contains_key(&name) {
                        "sleeping"
                    } else {
                        "stopped"
                    };
                    set_service_status(
                        &mut service_statuses,
                        status_context,
                        &name,
                        state,
                        None,
                        Some(exit_code(status)),
                        false,
                    );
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
                .map(|socket| (socket.listener_fd, socket.config.stream, socket.config.fd))
                .unwrap();
            if !socket_has_event(listener) {
                continue;
            }

            if let Some(socket) = sockets.get_mut(&name) {
                socket.wake_pending = true;
            }
            record_wake(&mut service_statuses, status_context, &name);
            consume_stream_connection(listener, stream);

            if !service_running(&running, &name) && !service_retrying(&retry_queue, &name) {
                let service = sockets[&name].service.clone();
                match spawn_with_listener(&service, Some((listener, target_fd))) {
                    Ok(pid) => {
                        if let Err(error) = place_started_service(&service, pid) {
                            eprintln!(
                                "HasardOS init: cannot apply cgroup limits for {}: {}",
                                service.name, error
                            );
                        }
                        println!(
                            "HasardOS init: socket wake started {} (pid {})",
                            service.name, pid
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
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "running",
                            Some(pid),
                            None,
                            false,
                        );
                        if let Some(socket) = sockets.get_mut(&name) {
                            socket.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "HasardOS init: socket wake could not start {}: {}",
                            name, error
                        );
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "failed",
                            None,
                            None,
                            false,
                        );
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
            timers.get_mut(&name).unwrap().next_at = if one_shot {
                None
            } else {
                Some(now + Duration::from_millis(interval_ms))
            };
            if let Some(timer) = timers.get_mut(&name) {
                timer.wake_pending = true;
            }
            record_wake(&mut service_statuses, status_context, &name);

            if !service_running(&running, &name) && !service_retrying(&retry_queue, &name) {
                let service = timers[&name].service.clone();
                match spawn(&service) {
                    Ok(pid) => {
                        if let Err(error) = place_started_service(&service, pid) {
                            eprintln!(
                                "HasardOS init: cannot apply cgroup limits for {}: {}",
                                service.name, error
                            );
                        }
                        println!(
                            "HasardOS init: timer wake started {} (pid {})",
                            service.name, pid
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
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "running",
                            Some(pid),
                            None,
                            false,
                        );
                        if let Some(timer) = timers.get_mut(&name) {
                            timer.wake_pending = false;
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "HasardOS init: timer wake could not start {}: {}",
                            name, error
                        );
                        let service = timers[&name].service.clone();
                        retry_queue.push(RunningService {
                            service,
                            pid: 0,
                            restart_count: 0,
                            retry_at: Some(
                                now + Duration::from_millis(timers[&name].service.backoff_ms),
                            ),
                        });
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "restart-pending",
                            None,
                            None,
                            false,
                        );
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
                                entry.service.name, error
                            );
                        }
                        println!("HasardOS init: restarted {} (pid {})", name, pid);
                        entry.pid = pid;
                        entry.retry_at = None;
                        running.insert(pid, entry);
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "running",
                            Some(pid),
                            None,
                            false,
                        );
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
                                + backoff_duration(entry.restart_count, entry.service.backoff_ms),
                        );
                        retry_queue.push(entry);
                        set_service_status(
                            &mut service_statuses,
                            status_context,
                            &name,
                            "restart-pending",
                            None,
                            None,
                            false,
                        );
                    }
                }
            } else {
                i += 1;
            }
        }

        if Instant::now() >= next_metrics_at {
            for (name, timer) in &timers {
                if let Some(service) = service_statuses.get_mut(name) {
                    service.wake_pending = timer.wake_pending;
                }
            }
            for (name, socket) in &sockets {
                if let Some(service) = service_statuses.get_mut(name) {
                    service.wake_pending = socket.wake_pending;
                }
            }
            publish_status(status_context, &service_statuses);
            next_metrics_at = Instant::now() + Duration::from_secs(1);
        }

        if let Some(device) = &watchdog
            && next_watchdog_kick.is_some_and(|deadline| Instant::now() >= deadline)
        {
            if device.should_feed()
                && let Err(error) = device.kick()
            {
                eprintln!("HasardOS init: watchdog feed failed: {error}");
                return 1;
            }
            next_watchdog_kick =
                Instant::now().checked_add(Duration::from_millis(device.kick_interval_ms));
        }

        if !boot_confirmed && Instant::now() >= confirmation_deadline {
            match confirm_selected_slot(boot_root, &selected_slot) {
                Ok(()) => {
                    boot_confirmed = true;
                    println!("HasardOS init: boot slot confirmed after stability period");
                }
                Err(error) => {
                    eprintln!("HasardOS init: cannot confirm boot slot: {error}");
                }
            }
        }

        thread::sleep(Duration::from_millis(20));
    }

    println!("HasardOS init: shutdown requested");
    for name in service_statuses.keys().cloned().collect::<Vec<_>>() {
        let pid = service_statuses.get(&name).and_then(|status| status.pid);
        set_service_status(
            &mut service_statuses,
            status_context,
            &name,
            "stopping",
            pid,
            None,
            false,
        );
    }
    for running_service in running.values() {
        cleanup_service(&running_service.service);
    }
    term_and_reap(&mut running);
    for name in service_statuses.keys().cloned().collect::<Vec<_>>() {
        set_service_status(
            &mut service_statuses,
            status_context,
            &name,
            "stopped",
            None,
            None,
            false,
        );
    }
    for socket in &sockets {
        remove_cgroup(&socket.1.service);
    }
    for timer in &timers {
        remove_cgroup(&timer.1.service);
    }
    for socket in sockets.values() {
        close_socket(socket.listener_fd, &socket.config.path);
    }
    if let Some(device) = watchdog
        && let Err(error) = device.close()
    {
        eprintln!("HasardOS init: cannot close watchdog cleanly: {error}");
    }
    let shutdown_failed = !shutdown_storage(&mounted_storage);
    retry_queue.clear();
    if shutdown_failed {
        eprintln!("HasardOS init: shutdown incomplete");
        1
    } else {
        println!("HasardOS init: shutdown complete");
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn recovery_root(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("boot/grub")).unwrap();
        root
    }

    #[test]
    fn boot_reconciles_stale_grub_environment_after_confirmation() {
        let root = recovery_root("hasardos-stale-confirmed-slot");
        fs::write(
            root.join("boot/hasardos.bootstate"),
            "active = \"b\"\nconfirmed = true\nattempts = 0\n",
        )
        .unwrap();
        fs::write(
            root.join("boot/grub/grubenv"),
            "# stale\nactive=a\nattempted=b\nconfirmed=false\nattempts=2\n",
        )
        .unwrap();

        assert_eq!(boot_select(root.to_str().unwrap(), Some("b")).unwrap(), "b");
        let grubenv = fs::read_to_string(root.join("boot/grub/grubenv")).unwrap();
        assert!(grubenv.contains("active=b\n"));
        assert!(grubenv.contains("confirmed=true\n"));
        assert!(!grubenv.contains("attempted="));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn boot_cancels_unpublished_candidate_when_grub_selected_active() {
        let root = recovery_root("hasardos-stale-candidate-slot");
        fs::write(
            root.join("boot/hasardos.bootstate"),
            "active = \"a\"\nattempted = \"b\"\nconfirmed = false\nattempts = 0\n",
        )
        .unwrap();
        fs::write(
            root.join("boot/grub/grubenv"),
            "# stale\nactive=a\nconfirmed=true\nattempts=0\n",
        )
        .unwrap();

        assert_eq!(boot_select(root.to_str().unwrap(), Some("a")).unwrap(), "a");
        let state = bootstate::load(&root).unwrap();
        assert!(state.confirmed);
        assert_eq!(state.attempted, None);
        fs::remove_dir_all(root).unwrap();
    }
}
