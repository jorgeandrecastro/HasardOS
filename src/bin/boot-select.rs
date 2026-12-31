use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;

#[derive(Debug, Deserialize, Serialize)]
struct BootState {
    active: String,
    attempted: Option<String>,
    confirmed: bool,
    attempts: u32,
}

#[derive(Debug, Deserialize, Serialize)]
struct BootSelectInfo {
    slot: String,
    action: String,
}

fn load_state(root: &Path) -> Result<BootState, String> {
    let path = root.join("boot/hasardos.bootstate");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    toml::from_str(&text)
        .map_err(|error| format!("invalid boot state {}: {error}", path.display()))
}

fn save_state(root: &Path, state: &BootState) -> Result<(), String> {
    let path = root.join("boot/hasardos.bootstate");
    fs::create_dir_all(path.parent().unwrap())
        .map_err(|error| format!("cannot create boot directory: {error}"))?;
    let text = toml::to_string(state)
        .map_err(|error| format!("cannot encode boot state: {error}"))?;
    let temporary = root.join("boot/hasardos.bootstate.tmp");
    fs::write(&temporary, text)
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("cannot replace {}: {error}", path.display()))
}

fn validate_slot(slot: &str) -> Result<(), String> {
    if slot != "a" && slot != "b" {
        return Err(format!("invalid slot name: {slot}"));
    }
    Ok(())
}

fn select(root: &Path) -> Result<BootSelectInfo, String> {
    let mut state = load_state(root)?;
    validate_slot(&state.active)?;
    if let Some(attempted) = &state.attempted {
        validate_slot(attempted)?;
        if state.confirmed {
            return Ok(BootSelectInfo {
                slot: state.active.clone(),
                action: "active-confirmed".to_string(),
            });
        }
        if state.attempts >= 3 {
            state.active = state.active.clone();
            state.attempted = None;
            state.confirmed = true;
            state.attempts = 0;
            save_state(root, &state)?;
            return Ok(BootSelectInfo {
                slot: state.active.clone(),
                action: "rollback-limit".to_string(),
            });
        }
        state.attempts = state.attempts.saturating_add(1);
        save_state(root, &state)?;
        return Ok(BootSelectInfo {
            slot: attempted.clone(),
            action: "boot-candidate".to_string(),
        });
    }

    Ok(BootSelectInfo {
        slot: state.active.clone(),
        action: "boot-active".to_string(),
    })
}

fn confirm(root: &Path) -> Result<(), String> {
    let mut state = load_state(root)?;
    if let Some(attempted) = state.attempted.take() {
        validate_slot(&attempted)?;
        state.active = attempted;
    }
    state.confirmed = true;
    state.attempts = 0;
    save_state(root, &state)
}

fn usage() -> ! {
    eprintln!(
        "usage:\n\
         boot-select <root> select\n\
         boot-select <root> confirm"
    );
    exit(2);
}

fn main() {
    let mut args = env::args().skip(1);
    let root = args.next().map(PathBuf::from);
    let command = args.next();
    if args.next().is_some() {
        usage();
    }
    let root = match root {
        Some(root) => root,
        None => usage(),
    };
    let result: Result<(), String> = match command.as_deref() {
        Some("select") => select(&root).map(|info| {
            println!("slot={} action={}", info.slot, info.action);
        }),
        Some("confirm") => confirm(&root),
        _ => Err("unknown boot-select command".to_string()),
    };
    if let Err(error) = result {
        eprintln!("boot-select: {error}");
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_active_slot_without_attempt() {
        let root = Path::new("/tmp/hasardos-bootselect-active");
        let _ = fs::remove_dir_all(root);
        fs::create_dir_all(root.join("boot")).unwrap();
        fs::write(
            root.join("boot/hasardos.bootstate"),
            "active = \"a\"\nconfirmed = true\nattempts = 0\n",
        )
        .unwrap();
        assert_eq!(select(root).unwrap().slot, "a");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn candidate_is_selected_and_confirmed() {
        let root = Path::new("/tmp/hasardos-bootselect-candidate");
        let _ = fs::remove_dir_all(root);
        fs::create_dir_all(root.join("boot")).unwrap();
        fs::write(
            root.join("boot/hasardos.bootstate"),
            "active = \"a\"\nattempted = \"b\"\nconfirmed = false\nattempts = 0\n",
        )
        .unwrap();
        assert_eq!(select(root).unwrap().slot, "b");
        confirm(root).unwrap();
        let state = load_state(root).unwrap();
        assert_eq!(state.active, "b");
        assert!(state.confirmed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rollback_after_three_attempts() {
        let root = Path::new("/tmp/hasardos-bootselect-limit");
        let _ = fs::remove_dir_all(root);
        fs::create_dir_all(root.join("boot")).unwrap();
        fs::write(
            root.join("boot/hasardos.bootstate"),
            "active = \"a\"\nattempted = \"b\"\nconfirmed = false\nattempts = 3\n",
        )
        .unwrap();
        let info = select(root).unwrap();
        assert_eq!(info.slot, "a");
        assert_eq!(info.action, "rollback-limit");
        fs::remove_dir_all(root).unwrap();
    }
}
