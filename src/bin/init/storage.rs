use super::config::StorageConfig;
use std::ffi::CString;
use std::fs;

unsafe extern "C" {
    fn mount(
        source: *const std::ffi::c_char,
        target: *const std::ffi::c_char,
        filesystem: *const std::ffi::c_char,
        flags: u64,
        data: *const std::ffi::c_char,
    ) -> i32;
}

const MS_RDONLY: u64 = 1;

pub fn apply_storage(config: &StorageConfig) -> Result<(), String> {
    std::fs::create_dir_all("/dev").map_err(|error| format!("cannot create /dev: {error}"))?;
    let dev_mounted = unsafe {
        mount(
            c"devtmpfs".as_ptr(),
            c"/dev".as_ptr(),
            c"devtmpfs".as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    if dev_mounted < 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(17) {
            return Err(format!("cannot mount devtmpfs: {error}"));
        }
    }

    let device = config
        .data_device
        .as_deref()
        .ok_or_else(|| "storage.data_device is required".to_string())?;
    let mount_point = config
        .data_mount
        .as_deref()
        .ok_or_else(|| "storage.data_mount is required".to_string())?;

    fs::create_dir_all(mount_point)
        .map_err(|error| format!("cannot create storage mount {}: {error}", mount_point))?;
    let device = CString::new(device).map_err(|_| "NUL in storage data_device".to_string())?;
    let mount_point =
        CString::new(mount_point).map_err(|_| "NUL in storage data_mount".to_string())?;
    let filesystem = c"ext4";
    let flags = if config.readonly { MS_RDONLY } else { 0 };

    // SAFETY: all C strings remain alive for mount() and the ext4 filesystem
    // name is a static C string. Mount flags are MS_RDONLY or zero.
    let result = unsafe {
        mount(
            device.as_ptr(),
            mount_point.as_ptr(),
            filesystem.as_ptr(),
            flags,
            std::ptr::null(),
        )
    };
    if result < 0 {
        return Err(format!(
            "mount {} on {} failed: {}",
            device.to_string_lossy(),
            mount_point.to_string_lossy(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}
