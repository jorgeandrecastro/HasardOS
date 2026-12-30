use std::thread;
use std::time::Duration;

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    println!("HasardOS service-test: pid {}, args={args:?}", std::process::id());

    if let Some(position) = args.iter().position(|arg| arg == "--exit-after-ms") {
        if let Some(duration) = args.get(position + 1).and_then(|value| value.parse::<u64>().ok()) {
            thread::sleep(Duration::from_millis(duration));
            eprintln!("HasardOS service-test: intentional exit after {duration} ms");
            std::process::exit(42);
        }
    }

    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}
