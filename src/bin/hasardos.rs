#[path = "../status.rs"]
mod status;

fn usage() -> ! {
    eprintln!("usage: hasardos status");
    std::process::exit(2);
}

fn show_status() -> Result<(), String> {
    let snapshot = status::load()?;
    println!("HasardOS boot slot: {}", snapshot.boot_slot);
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
            "{:<24} state={:<14} pid={:<6} restarts={:<4} last_exit={}",
            service.name, service.state, pid, service.restarts, exit
        );
    }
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
        _ => usage(),
    }
}
