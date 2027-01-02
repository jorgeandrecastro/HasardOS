# HasardOS

![License: GPL-3.0-only](https://img.shields.io/badge/License-GPL%203.0--only-blue.svg)
![Rust 1.97](https://img.shields.io/badge/Rust-1.97-orange.svg)
![Linux 6.12.117](https://img.shields.io/badge/Linux-6.12.117-green.svg)
![Targets: x86_64 and arm64](https://img.shields.io/badge/Targets-x86__64%20%7C%20arm64-lightgrey.svg)

**A tiny Rust PID 1 + signed A/B update Linux base for embedded edge boxes 
built to sit between bare-metal RTOS stacks and bloated Yocto/systemd stacks.**

<p align="center">
  <img src="assets/Quirky.jpeg"
       alt="Quirky, the Hasard ecosystem mascot"
       width="300">
</p>

<p align="center"><strong>Quirky</strong>, the Hasard ecosystem mascot</p>

HasardOS is a security-first embedded Linux distribution developed from the
Hasard ecosystem. It combines a fixed Linux kernel, a static Rust PID 1, typed
service declarations and vertically integrated tooling.

It is not a new kernel and it is not another full Linux distribution. Linux
provides the scheduler, drivers, memory management, sockets and process model.
HasardOS adds a small, auditable userland control plane for declaring services,
isolating them and updating them safely.

## Why HasardOS

- **Small surface:** no systemd, no desktop environment and no unnecessary
  userland.
- **Rust PID 1:** process startup, reaping, restart policy and shutdown live in
  a static Rust binary.
- **Deny by default:** cgroups, namespaces and seccomp are declared at the
  service level.
- **Signed updates:** Ed25519 signatures, SHA-256 file hashes and A/B rollback.
- **Vertical integration:** kernel, init, service format, build scripts,
  signing, updates and validation are part of one repository.
- **Predictable targets:** x86_64 and arm64 first; Linux 6.12.117 is pinned.
- **QEMU first:** every runtime and boot abstraction is tested before hardware
  is considered.

This project follows the Hasard philosophy: one coherent stack, explicit
interfaces, measured behavior and hardware-oriented use cases.

## Current status

HasardOS is an **advanced prototype, verified in QEMU**. It is not
production-ready and has not yet been validated on physical hardware.

The current implementation includes:

| Area | Status |
|---|---|
| Rust PID 1 | Verified |
| Linux 6.12.117 | Verified build |
| PREEMPT_RT 6.12.117 RT23 | Verified build and QEMU boot |
| TOML service declarations | Verified |
| Timer and Unix socket wakes | Verified |
| cgroups v2 | Verified |
| PID, mount, UTS, IPC and network namespaces | Verified |
| seccomp | Verified |
| Ed25519 updates | Verified |
| A/B boot state and rollback | Verified |
| Reproducible initramfs | Verified |
| 512 MiB BIOS disk image | Verified in QEMU |
| ARM64 cross-build | Verified in QEMU |
| Physical-board support | Not yet verified |

## Identity

HasardOS is designed for:

- security gateways and industrial edge boxes;
- telemetry and sensor appliances;
- local AI/control nodes;
- remote devices that need signed A/B updates;
- long-running embedded services;
- systems that need Linux flexibility without a large desktop/systemd stack.

The distribution is intentionally opinionated. Components are selected,
configured and measured together instead of being assembled as an unrestricted
package ecosystem.

`hasard-cli` is the intended ecosystem entry point for generating and
integrating Hasard targets. The first HasardOS implementations expose a focused
service contract; higher-level CLI automation will grow on top of it.

## Architecture

```text
Linux kernel
  -> Rust PID 1
     -> TOML service definitions
     -> timer/socket wake handling
     -> cgroups v2
     -> Linux namespaces
     -> seccomp filters
     -> Ed25519 update tools
     -> A/B boot state
```

Linux remains the kernel. HasardOS does not replace scheduling, virtual
memory, drivers or the POSIX socket model.

## Service format

Each file in `/etc/hasardos/services/*.toml` defines one service:

```toml
[service]
name = "sensor"
command = "/bin/sensor"
args = ["--rate", "10"]
restart = "on-failure"
backoff_ms = 250

[limits]
memory_mb = 32
pids = 8
cpu_quota_us = 25000
cpu_period_us = 100000

[security]
seccomp = true
allow = ["getgroups"]
```

Supported restart policies:

- `always`: restart after every exit;
- `on-failure`: restart after failure or signal termination;
- `never`: do not restart automatically.

The restart delay doubles after repeated failures and is capped at 30 seconds.
Timer and socket wake events do not count as restart attempts.

## Network provisioning

Static IPv4:

```toml
[network]
mode = "static"
interface = "eth0"
ipv4 = "10.42.0.10"
prefix = 24
gateway = "10.42.0.1"
dns = ["1.1.1.1"]
```

DHCP:

```toml
[network]
mode = "dhcp"
interface = "eth0"
dns = ["10.0.2.3"]
```

Every service with a `[network]` block automatically receives its own Linux
network namespace. PID 1 creates a veth pair, attaches its host end to the
`hasard0` bridge and moves the other end into the service namespace before
`execve`. The configured interface, DHCP lease and iptables policy therefore
belong only to that service.

IP configuration and DHCP are handled through BusyBox. A deny-default iptables
policy is applied after address configuration. A `mode = "disabled"` service
gets an isolated loopback-only namespace without a veth. Static and DHCP
address formats are validated before PID 1 applies network state.

The custom kernels enable `CONFIG_BRIDGE` and `CONFIG_VETH` for this mechanism.

TCP/UDP traffic is exercised in QEMU. Allowed TCP and UDP ports receive ACK
responses; a TCP client without an allow rule is refused or filtered.

## Wakes

Periodic timer:

```toml
[wake.timer]
initial_ms = 1000
interval_ms = 5000
one_shot = false
```

Unix socket:

```toml
[wake.socket]
path = "/run/hasardos/sensor.sock"
type = "stream"
uid = 0
gid = 0
mode = "0660"
backlog = 16
fd = 3
```

PID 1 creates Unix listeners, applies ownership and permissions, and passes the
listener to the service at the configured descriptor. Only one service instance
is running at once. Additional events are coalesced into at most one pending
wake.

## Isolation

PID, mount, UTS and IPC namespaces are opt-in as shown below. A network
namespace is also created automatically for any service with a `[network]`
block:

```toml
[isolation]
pid = true
mount = true
uts = true
ipc = true
net = true
hostname = "sensor-edge"
```

Each service can also declare cgroup v2 limits:

```toml
[limits]
memory_mb = 32
pids = 8
cpu_quota_us = 25000
cpu_period_us = 100000
```

Seccomp is opt-in and deny-default:

```toml
[security]
seccomp = true
allow = ["getgroups"]
```

PID 1 installs the filter before `execve`. Unknown syscalls outside the startup
base and declared allow list terminate the service.

## Updates

Updates use a signed `tar.zst` bundle:

- Ed25519 signature;
- SHA-256 file hashes;
- x86_64 or arm64 architecture;
- numeric release identifier;
- A/B slot preparation;
- five-second stability period;
- rollback after three failed attempts.

The update tool writes the same state into
`/boot/hasardos.bootstate` and GRUB's `/boot/grub/grubenv`. GRUB selects the
active or candidate slot and increments the candidate attempt count before
Linux starts. PID 1 mounts the ext4 partition, confirms the selected slot after
five stable seconds, and synchronizes both files durably. If power is lost
between the TOML and GRUB environment writes, PID 1 rewrites `grubenv` from the
state selected by the bootloader. A candidate that GRUB did not select is
cancelled instead of being applied by a later boot.

Create test keys:

```sh
target/x86_64-unknown-linux-musl/release/update-tool \
  keygen keys/update-private.hex keys/update-public.hex
```

Sign and verify:

```sh
./scripts/build-update.sh x86_64 0.6.0 1
./scripts/test-update.sh
```

The private key is never included in the repository or update bundle.

## Build and run

### Prerequisites

Linux x86_64 host:

- Rust 1.97.0;
- `x86_64-unknown-linux-musl`;
- GNU cpio;
- gzip;
- zstd;
- Python 3;
- QEMU;
- GRUB i386-pc;
- `sfdisk`, `losetup`, `mkfs.ext4`;
- sudo for disk-image construction.

ARM64 host tooling:

- `aarch64-unknown-linux-musl`;
- `qemu-system-aarch64`;
- `aarch64-linux-gnu-gcc`.

### Kernel and initramfs

```sh
./scripts/build-kernel.sh
./scripts/build-initramfs.sh
./scripts/run-vm.sh
```

Run directly with QEMU:

```sh
KERNEL=kernel/bzImage ./scripts/run-qemu.sh
```

Stop QEMU with `Ctrl+A`, then `X`.

### PREEMPT_RT

```sh
./scripts/build-kernel-rt.sh
./scripts/test-latency.sh
```

The RT variant uses Linux 6.12.117 plus `patch-6.12.117-rt23.patch`.
Latency tests measure 1 ms user-space scheduling overshoot in QEMU, not
hardware interrupt latency.

### ARM64

```sh
./scripts/build-kernel-arm64.sh
./scripts/test-arm64.sh
./scripts/run-qemu-arm64.sh
```

ARM64 tests use musl AArch64, Linux 6.12.117 and QEMU `virt` with 256 MiB.

### Disk image

```sh
./scripts/build-disk.sh
./scripts/run-disk.sh
./scripts/test-disk.sh
```

The disk test creates a 512 MiB MBR disk with an ext4 partition, GRUB i386-pc,
slot A and slot B. It prepares slot B, verifies that GRUB boots it, waits for
PID 1 confirmation, powers QEMU off and re-reads both persistent boot state
files from the disk.

Storage declarations can mount an explicit ext4 device read/write or read-only
at an absolute `/data`-style path. A missing or invalid device fails closed and
prevents the service from starting.

PID 1 tracks every mounted filesystem and deduplicates identical declarations.
Conflicting devices, mount points or read-only modes are rejected before any
service starts. During shutdown, services exit first; each filesystem is then
`syncfs`-synchronized and unmounted in reverse mount order. A failed sync or
unmount makes shutdown incomplete and visible in the console log.

### UKI and Secure Boot status

The repository can build a signed PE UKI with the kernel, initramfs and command
line. A test signing certificate is stored outside Git. OVMF secure mode rejects
the test key until the test DB variable is enrolled.

The secure-boot chain is not yet claimed as complete:

- test signing works;
- UKI sections and signature are inspectable;
- Secure Boot variable enrollment is not automated;
- a real firmware trust key is not included;
- hardware verification is not performed.

## Test a release without compiling

Alpha test releases are published on
[GitHub Releases](https://github.com/jorgeandrecastro/HasardOS/releases).

For example, for the `v0.3.0-alpha.1` release:

```sh
curl -fLO https://github.com/jorgeandrecastro/HasardOS/releases/download/v0.3.0-alpha.1/HasardOS-x86_64-test.tar.zst
curl -fLO https://github.com/jorgeandrecastro/HasardOS/releases/download/v0.3.0-alpha.1/SHA256SUMS

sha256sum -c --ignore-missing SHA256SUMS
tar --zstd -xf HasardOS-x86_64-test.tar.zst
./run-hasardos-vm.sh
```

The GitHub Release provides a top-level `SHA256SUMS` file and the bundle
contains another `SHA256SUMS` covering the image, launcher, GPL license and
third-party notices.
`--ignore-missing` lets the top-level list verify the two downloaded files
without requiring every release asset. After extraction, run the bundled
check from that directory:

```sh
sha256sum -c SHA256SUMS
```

The default boot is intentionally small but visible:

- `welcome` starts once and prints the HasardOS demo banner;
- `heartbeat` sleeps until a TOML timer wakes it every two seconds;
- no crash/restart-loop service is included in release images;
- QEMU console output shows the PID 1 decisions and service wake events.

The default demo also prints the read-only service status through:

```sh
/bin/hasardos status
```

PID 1 atomically publishes `/run/hasardos/status.toml`. The command reports the
selected boot slot, uptime since PID 1 started, total/available memory and
service counts. Each service reports its state, PID, restart count, last exit
code, wake source (`none`, `timer` or `socket`), pending state, wake count and
last wake time. PID 1 refreshes system metrics every second. The command does
not start, stop or reconfigure services and no interactive shell is included.

## Service logs

Console output remains the default. A service can instead declare a bounded
file log:

```toml
[logging]
output = "file"
path = "/data/logs/sensor.log"
max_bytes = 1048576
```

The path must be absolute. PID 1 opens the file before `execve`, redirects both
stdout and stderr, and rotates an existing file to `.1` before a new start when
`max_bytes` is reached. Only one rotated generation is kept. Logs are volatile
unless the path is on an explicitly mounted persistent storage device.

Read logs through the same read-only utility:

```sh
/bin/hasardos logs sensor
```

Log files are synchronized and unmounted as part of the normal storage
shutdown path.

## Watchdog

Watchdog use is opt-in:

```toml
[watchdog]
enabled = true
timeout_seconds = 10
kick_interval_ms = 1000
device = "/dev/watchdog0"
```

PID 1 opens the configured Linux watchdog before starting services and feeds
it from the supervisor loop. Invalid configuration, an unavailable device or a
failed feed is fatal. The interface works with hardware watchdog drivers and
is tested in QEMU with the built-in softdog driver. It is not a health check
for individual services; it detects a stalled PID 1 event loop. The QEMU test
injects a feed starvation behind an explicit test-only kernel flag and verifies
that softdog resets the VM and starts PID 1 again.

Press `Ctrl-A`, then `X`, to leave QEMU.

Requirements:

- Linux x86_64;
- QEMU installed;
- at least 128 MiB RAM;
- no Rust/Cargo toolchain required.

The primary test artifact is `HasardOS-x86_64.qcow2`. The raw fallback is
`hasardos.img`; both are 512 MiB BIOS/GRUB disks.
`HasardOS-sources.tar.zst` provides the exact HasardOS repository snapshot,
Linux source archive, PREEMPT_RT patch, kernel configurations and Debian
source-package manifest for the release.

The 512 MiB disk capacity is not the occupied footprint. The exact kernel,
initramfs, QCOW2 and bundle sizes vary with the release artifacts. Run
`./scripts/measure-image.sh` for byte-accurate values; dated reference results
are recorded in `docs/measurements.md` and `STATE.md`.

## Release gate

Run the complete local validation:

```sh
./scripts/release-check.sh
```

The gate covers:

1. Rust formatting;
2. locked Cargo metadata;
3. Clippy with `-D warnings`;
4. Rust unit tests;
5. reproducible initramfs;
6. 128 MiB VM stress;
7. shutdown, timer, socket, watchdog, cgroups, namespaces and seccomp QEMU
   scenarios;
8. signed updates and A/B rollback;
9. arm64 cross-build and QEMU;
10. MBR disk boot.

## Verified validation

The release gate has passed repeatedly in this environment:

- 35 Rust unit tests;
- five consecutive VM boot runs;
- softdog feed failure followed by a verified QEMU reboot;
- initramfs SHA-256 reproducibility;
- shutdown and zombie reaping;
- timer and Unix socket wakes;
- cgroups v2 limits;
- namespaces;
- seccomp denial;
- Ed25519 signatures and tampering rejection;
- A/B confirmation and rollback;
- arm64 static binaries and QEMU boot;
- BIOS disk boot under QEMU.

GitHub Actions runs this same gate on pushes and pull requests. Tagged assets
are published only from a separate job that requires the validation job.
Each tagged release also publishes `HasardOS-sources.tar.zst`, containing the
exact repository snapshot, Linux source archive, PREEMPT_RT patch, kernel
configurations and source manifest for Debian-derived components.

A 1000-cycle 1 ms sleep test in QEMU measured scheduling overshoot. The result
is useful for repeatability comparisons but is not a physical latency or
real-time guarantee.

## Limitations

HasardOS is not currently:

- tested on physical hardware;
- certified for an embedded target;
- a replacement for a hardware security module;
- a complete network provisioning system;
- a desktop distribution;
- an OTA service with a remote control plane;
- a final UEFI arm64 boot system;
- a PREEMPT_RT solution verified on physical hardware.

Security features provide isolation and attack-surface reduction. They do not
replace secure boot, hardware key storage, signed firmware, review, or
operational monitoring.

## Licensing

HasardOS—the Rust PID 1, service supervisor, `boot-select`, `update-tool`,
build scripts and documentation in this repository—is licensed under
**GPL-3.0-only**. See [LICENSE](LICENSE).

This follows the Linux-style boundary between an OS component and separate
programs, but HasardOS itself is GPLv3 rather than the Linux kernel's GPLv2.
Independently developed applications, services, firmware payloads and workloads
that run separately on HasardOS do not automatically need to be published under
GPLv3 and may be proprietary or differently licensed.

This boundary is not a blanket exemption for copied or modified HasardOS
source, linked code, kernel modules or derivative components. The actual
technical integration determines the applicable obligations.

Published disk images also contain upstream components under their own
licenses. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for the component
inventory and source/notice requirements.

## Source layout

- `src/bin/init.rs`: PID 1 entry point;
- `src/bin/init/config.rs`: TOML parsing;
- `src/bin/init/process.rs`: fork, waitpid, process groups, backoff and seccomp;
- `src/bin/init/socket.rs`: Unix sockets;
- `src/bin/init/cgroup.rs`: cgroups v2;
- `src/bin/init/supervisor.rs`: service state machine;
- `src/bin/boot-select.rs`: A/B boot selection;
- `src/bin/update-tool.rs`: Ed25519 signing and verification;
- `scripts/`: kernels, initramfs, VM, QEMU, disk and release automation;
- `docs/`: architecture and measurements;
- `STATE.md`: verified development state.
