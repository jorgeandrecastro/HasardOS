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
    fn umount2(target: *const std::ffi::c_char, flags: i32) -> i32;
    fn syncfs(fd: i32) -> i32;
}

const MS_RDONLY: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedStorage {
    pub device: String,
    pub mount_point: String,
    pub readonly: bool,
}

pub fn mount_boot_partition() -> Result<Option<MountedStorage>, String> {
    let command_line = fs::read_to_string("/proc/cmdline")
        .map_err(|error| format!("cannot read kernel command line: {error}"))?;
    let Some(device) = command_line
        .split_whitespace()
        .find_map(|argument| argument.strip_prefix("hasardos.boot_device="))
    else {
        return Ok(None);
    };
    if !device.starts_with("/dev/") {
        return Err("hasardos.boot_device must be an absolute /dev path".to_string());
    }

    fs::create_dir_all("/dev").map_err(|error| format!("cannot create /dev: {error}"))?;
    // SAFETY: the static mount operands remain valid for the duration of mount().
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

    let device = CString::new(device).map_err(|_| "NUL in boot device".to_string())?;
    fs::create_dir_all("/rootfs")
        .map_err(|error| format!("cannot create /rootfs mount point: {error}"))?;
    // SAFETY: device and static mount operands remain valid for this call.
    let result = unsafe {
        mount(
            device.as_ptr(),
            c"/rootfs".as_ptr(),
            c"ext4".as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    if result < 0 {
        return Err(format!(
            "mount {} on /rootfs failed: {}",
            device.to_string_lossy(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(Some(MountedStorage {
        device: device.to_string_lossy().into_owned(),
        mount_point: "/rootfs".to_string(),
        readonly: false,
    }))
}

pub fn apply_storage(config: &StorageConfig) -> Result<MountedStorage, String> {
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
    Ok(MountedStorage {
        device: device.to_string_lossy().into_owned(),
        mount_point: mount_point.to_string_lossy().into_owned(),
        readonly: config.readonly,
    })
}

pub fn sync_storage(storage: &MountedStorage) -> Result<(), String> {
    let path = CString::new(storage.mount_point.as_str())
        .map_err(|_| "NUL in storage mount point".to_string())?;
    unsafe extern "C" {
        fn open(path: *const std::ffi::c_char, flags: i32) -> i32;
        fn close(fd: i32) -> i32;
    }
    const O_DIRECTORY: i32 = 0x10000;
    const O_RDONLY: i32 = 0;
    // SAFETY: path is a valid C string; open returns an owned fd on success.
    let fd = unsafe { open(path.as_ptr(), O_DIRECTORY | O_RDONLY) };
    if fd < 0 {
        return Err(format!(
            "cannot open storage mount {} for sync: {}",
            storage.mount_point,
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: fd is valid for syncfs.
    let result = unsafe { syncfs(fd) };
    let error = std::io::Error::last_os_error();
    unsafe { close(fd) };
    if result < 0 {
        Err(format!("syncfs {} failed: {error}", storage.mount_point))
    } else {
        Ok(())
    }
}

pub fn unmount_storage(storage: &MountedStorage) -> Result<(), String> {
    sync_storage(storage)?;
    let mount_point = CString::new(storage.mount_point.as_str())
        .map_err(|_| "NUL in storage mount point".to_string())?;
    // SAFETY: mount_point is a valid C string and all storage users have exited.
    let result = unsafe { umount2(mount_point.as_ptr(), 0) };
    if result < 0 {
        Err(format!(
            "umount {} failed: {}",
            storage.mount_point,
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}
