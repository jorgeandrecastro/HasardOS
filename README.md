# HasardOS

HasardOS is an experimental Linux-based embedded distribution. It uses Linux as
the kernel and keeps process lifecycle management in a Rust PID 1.

This repository implements a Linux 6.12.117/PREEMPT_RT base with:

- a static Rust `init` binary for `x86_64-unknown-linux-musl`;
- an initramfs containing `/init`;
- a QEMU x86_64 boot script;
- TOML service discovery under `/etc/hasardos/services`;
- child startup with `fork`/`execve`;
- zombie reaping and restart backoff;
- SIGINT/SIGTERM shutdown handling;
- timers, Unix socket wakes and process isolation;
- cgroups v2, namespaces and seccomp;
- signed Ed25519 update bundles and A/B boot selection.

## Prerequisites

- Rust 1.97.0 with `x86_64-unknown-linux-musl`;
- GNU cpio;
- gzip;
- QEMU;
- an x86_64 Linux kernel in bzImage format.

## Build and run

The scripts first search `/boot/vmlinuz-*` if no kernel is configured.

```sh
KERNEL=/path/to/bzImage ./scripts/run-qemu.sh
```

Or copy a kernel to `kernel/bzImage` and run:

```sh
./scripts/run-qemu.sh
```

To build and pin the Linux kernel:

```sh
./scripts/build-kernel.sh
./scripts/run-qemu.sh
```

The kernel script uses Linux 6.12.117, verifies its official archive checksum,
and writes `kernel/bzImage`.

A small 128 MiB VM profile is available:

```sh
./scripts/run-vm.sh
./scripts/test-vm.sh
```

Stop QEMU with `Ctrl+A`, then `X`.

## Test

```sh
./scripts/test-initramfs.sh
./scripts/test-qemu.sh
```

For a complete local release gate:

```sh
./scripts/release-check.sh
```

`test-qemu.sh` boots separate initramfs variants and asserts PID 1 shutdown,
orphan reaping, invalid TOML rejection and restart backoff. Set `KERNEL` to
override the kernel selected by the script.

## Service format

Each file under `/etc/hasardos/services` uses the `[service]` table:

```toml
[service]
name = "sensor"
command = "/bin/sensor"
args = ["--rate", "10"]
restart = "on-failure"
backoff_ms = 250
```

Supported restart values are `always`, `on-failure`, and `never`.
The backoff starts at `backoff_ms` and doubles after every restart, capped at
30 seconds.

## Timer wake

A service can optionally have one timer in TOML:

```toml
[service]
name = "sensor"
command = "/bin/sensor"
restart = "never"
backoff_ms = 250

[wake.timer]
initial_ms = 1000
interval_ms = 5000
one_shot = false
```

`interval_ms` must be greater than zero. `initial_ms` defaults to
`interval_ms`; `one_shot` defaults to false.

A timer starts a stopped service. If the service is already running, only one
wake remains pending and timer ticks are not cumulative. A periodic timer also
does not start duplicate instances. Timer-triggered starts are independent of
restart backoff and do not increase `restart_count`.

If a policy restart is already pending, it satisfies the timer wake and no
second instance is started. On exit with `never` or a successful exit with
`on-failure`, a pending timer wake restarts once.

## Unix socket wake

A service can optionally receive a Unix stream listener from PID 1:

```toml
[service]
name = "sensor"
command = "/bin/sensor"
restart = "never"

[wake.socket]
path = "/run/hasardos/sensor.sock"
type = "stream"
uid = 0
gid = 0
mode = "0660"
backlog = 16
fd = 3
```

PID 1 creates and listens on the socket, sets UID/GID and permissions, and
passes the listener to the service at the configured descriptor. The service
accepts connections itself. The first connection starts a stopped service;
additional connections while it is running remain coalesced to one pending
wake.

If the service exits, a pending socket wake starts one instance. Restart policy
backoff and socket wake are merged, so they never create simultaneous instances.

## Cgroup limits

A service can declare cgroup v2 limits:

```toml
[service]
name = "sensor"
command = "/bin/sensor"
restart = "never"

[limits]
memory_mb = 32
pids = 8
cpu_quota_us = 25000
cpu_period_us = 100000
```

PID 1 mounts cgroup2, creates `/hasardos/<service>`, applies the declared
values and moves the service PID into that group. Memory, process count and
CPU quota are fail-closed: zero values and quota above the period are rejected.

## Seccomp

Seccomp is opt-in and deny-default:

```toml
[security]
seccomp = true
allow = ["getgroups"]
```

PID 1 installs an architecture-checked BPF filter before `execve`. A syscall
not in the mandatory startup base or `allow` list kills the service. Seccomp is
disabled when `[security]` is absent or `seccomp = false`.

## PREEMPT_RT

The RT variant is built separately:

```sh
./scripts/build-kernel-rt.sh
./scripts/test-latency.sh
```

The RT script uses Linux 6.12.117 plus `patch-6.12.117-rt23.patch` and writes
`kernel/bzImage-rt`. `test-latency.sh` measures 1000 user-space 1 ms sleeps
under QEMU and reports average and maximum scheduling overshoot. This is a
process-scheduling comparison, not a hardware interrupt-latency measurement.

## ARM64

Cross-build and boot Linux 6.12.117 ARM64 with:

```sh
./scripts/build-kernel-arm64.sh
./scripts/test-arm64.sh
```

`test-arm64.sh` cross-builds static musl AArch64 binaries, packages an initramfs,
and boots `qemu-system-aarch64 -machine virt` with 256 MiB of RAM.

## Signed updates

The first 0.6 update format uses an Ed25519 signature and SHA-256 file hashes:

```sh
mkdir -p keys
target/x86_64-unknown-linux-musl/release/update-tool \
  keygen keys/update-private.hex keys/update-public.hex
./scripts/build-update.sh x86_64 0.6.0 1
./scripts/test-update.sh
```

`build-update.sh` creates a tar.zst bundle with `update.toml`, `update.sig`,
`kernel`, and `initramfs.cpio.gz`. `test-update.sh` verifies a signed bundle,
then proves that removing or modifying payload content is rejected.

The private key is never included in the bundle or repository. Atomic A/B slot
selection is modeled on `/boot/slot-a`, `/boot/slot-b`, and
`/boot/hasardos.bootstate`. The test tool can prepare, confirm and roll back
slots. PID 1 selects the candidate slot, waits five seconds without shutdown,
then confirms it; a candidate reaches rollback after the third failed attempt.

During shutdown, PID 1 sends SIGTERM to every child, waits up to five seconds,
then sends SIGKILL to children that remain.

## Disk image

Build and boot a BIOS disk image:

```sh
./scripts/build-disk.sh
./scripts/run-disk.sh
./scripts/test-disk.sh
```

The 512 MiB raw disk contains an MBR, GRUB, slot A, slot B and the active boot
state. The first disk stage boots the kernel directly through GRUB.
