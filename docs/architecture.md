# Architecture

HasardOS is not a new kernel. Linux provides scheduling, process management,
interrupt handling and asynchronous I/O.

The 0.1 stage is intentionally narrow:

1. The Linux kernel boots from an initramfs.
2. The kernel starts `/init` as PID 1.
3. PID 1 prints a startup marker.
4. PID 1 reads `/etc/hasardos/services/*.toml`.
5. Each service is started once, in sorted filename order.
6. PID 1 reaps children with `waitpid(..., WNOHANG)`.
7. PID 1 applies the restart policy and increasing backoff.
8. PID 1 handles SIGINT/SIGTERM by stopping all children and reaping them.
9. PID 1 maintains optional timers independently for each timed service.
10. Timer expiry starts a stopped service or records one pending wake.
11. PID 1 may create a Unix listener and pass it to a service at fd 3.
12. Socket connections start a stopped service or set one pending wake.

## PID 1 source layout

- `src/bin/init.rs`: binary entry point and unit tests;
- `src/bin/init/config.rs`: TOML types and validation;
- `src/bin/init/process.rs`: Linux process APIs, groups and backoff;
- `src/bin/init/socket.rs`: Unix socket listener helpers;
- `src/bin/init/supervisor.rs`: service state machine and event loop.
- `src/bin/init/cgroup.rs`: cgroup v2 mount, limits and process placement.
- `src/bin/init/process.rs`: Linux process and seccomp filter APIs.
- `scripts/build-kernel-rt.sh`: separate Linux 6.12.117 PREEMPT_RT build.

The init binary is statically linked with musl and has no external Rust
dependencies. It contains no unsafe blocks at this stage.

## Unsafe boundaries

The first unsafe boundaries are Linux process APIs declared in the init:

- `fork`: creates a child process;
- `execve`: replaces the child image;
- `waitpid`: reaps child statuses;
- `kill`: sends shutdown signals;
- `setpgid`: creates a separate process group;
- `signal`: installs PID 1 shutdown handlers.

Each use is deliberately isolated in a small helper. The child calls only
`setpgid`, `execve`, and `_exit` after `fork`; it does not run Rust I/O or
allocation code before `execve`.
