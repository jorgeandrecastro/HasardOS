#[path = "../status.rs"]
mod status;

fn usage() -> ! {
    eprintln!("usage: hasardos status | logs <service>");
    std::process::exit(2);
}

fn show_status() -> Result<(), String> {
    let snapshot = status::load()?;
    println!("HasardOS boot slot: {}", snapshot.boot_slot);
    println!(
        "uptime_ms={} memory_kib={}/{} services_total={} running={} sleeping={} failed={}",
        snapshot.uptime_ms,
        snapshot.memory_available_kib,
        snapshot.memory_total_kib,
        snapshot.services.len(),
        snapshot.services_running,
        snapshot.services_sleeping,
        snapshot.services_failed
    );
    for service in snapshot.services {
        let pid = service
            .pid
            .map(|pid| pid.to_string())
            .unwrap_or_else(|| "-".to_string());
        let exit = service
            .last_exit
            .map(|code| code.to_string())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<24} state={:<14} pid={:<6} restarts={:<4} last_exit={} wake={} wake_pending={} wake_events={} last_wake_ms={}",
            service.name,
            service.state,
            pid,
            service.restarts,
            exit,
            service.wake,
            service.wake_pending,
            service.wake_events,
            service
                .last_wake_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string())
        );
    }
    Ok(())
}

fn show_logs(service: &str) -> Result<(), String> {
    let snapshot = status::load()?;
    let entry = snapshot
        .services
        .iter()
        .find(|entry| entry.name == service)
        .ok_or_else(|| format!("unknown service: {service}"))?;
    let path = entry
        .log_path
        .as_deref()
        .ok_or_else(|| format!("service {service} uses console output"))?;
    let content =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    print!("{content}");
    Ok(())
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    match arguments.next().as_deref() {
        Some("status") if arguments.next().is_none() => {
            if let Err(error) = show_status() {
                eprintln!("hasardos: {error}");
                std::process::exit(1);
            }
        }
        Some("logs") => match arguments.next() {
            Some(service) if arguments.next().is_none() => {
                if let Err(error) = show_logs(&service) {
                    eprintln!("hasardos: {error}");
                    std::process::exit(1);
                }
            }
            _ => usage(),
        },
        _ => usage(),
    }
}
