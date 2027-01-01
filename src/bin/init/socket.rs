use super::config::SocketConfig;
use super::process::c_string;
use std::ffi::c_char;

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const std::ffi::c_void, length: u32) -> i32;
    fn listen(fd: i32, backlog: i32) -> i32;
    fn accept(fd: i32, address: *mut SockAddrUn, length: *mut u32) -> i32;
    fn close(fd: i32) -> i32;
    fn chown(path: *const c_char, uid: u32, gid: u32) -> i32;
    fn chmod(path: *const c_char, mode: u32) -> i32;
    fn poll(fds: *mut PollFd, count: u64, timeout: i32) -> i32;
    fn unlink(path: *const c_char) -> i32;
}

#[repr(C)]
struct SockAddrUn {
    family: u16,
    path: [c_char; 108],
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

pub fn create_socket(config: &SocketConfig) -> Result<i32, String> {
    let kind = if config.stream { 1 } else { 2 };
    // SAFETY: socket() returns a Linux file descriptor or -1.
    let listener = unsafe { socket(1, kind, 0) };
    if listener < 0 {
        return Err(format!("socket() failed for {}", config.path));
    }

    let path_bytes = config.path.as_bytes();
    let mut address = SockAddrUn {
        family: 1,
        path: [0; 108],
    };
    for (index, byte) in path_bytes.iter().enumerate() {
        address.path[index] = *byte as c_char;
    }

    let path = c_string(&config.path)?;
    // SAFETY: address and path are valid for the duration of each syscall.
    unsafe {
        let _ = unlink(path.as_ptr());
        if bind(
            listener,
            (&address as *const SockAddrUn).cast(),
            2 + path_bytes.len() as u32,
        ) < 0
        {
            let _ = close(listener);
            return Err(format!("bind() failed for {}", config.path));
        }
        if chown(path.as_ptr(), config.uid, config.gid) < 0 {
            let _ = close(listener);
            return Err(format!("chown() failed for {}", config.path));
        }
        if chmod(path.as_ptr(), config.mode) < 0 {
            let _ = close(listener);
            return Err(format!("chmod() failed for {}", config.path));
        }
        if config.stream && listen(listener, config.backlog) < 0 {
            let _ = close(listener);
            return Err(format!("listen() failed for {}", config.path));
        }
    }
    Ok(listener)
}

pub fn socket_has_event(listener: i32) -> bool {
    let mut poll_fd = PollFd {
        fd: listener,
        events: 1,
        revents: 0,
    };
    // SAFETY: poll_fd remains valid for the poll syscall.
    unsafe { poll(&mut poll_fd, 1, 0) > 0 && poll_fd.revents & 1 != 0 }
}

pub fn consume_stream_connection(listener: i32, stream: bool) {
    if !stream {
        return;
    }
    let mut address = SockAddrUn {
        family: 1,
        path: [0; 108],
    };
    let mut length = std::mem::size_of::<SockAddrUn>() as u32;
    // SAFETY: address and length are writable valid storage.
    let connection = unsafe { accept(listener, &mut address, &mut length) };
    if connection >= 0 {
        unsafe {
            let _ = close(connection);
        }
    }
}

pub fn close_socket(listener: i32, path: &str) {
    unsafe {
        let _ = close(listener);
        if let Ok(path) = c_string(path) {
            let _ = unlink(path.as_ptr());
        }
    }
}
