# Measurements

Record every result with the exact kernel, Rust, musl, QEMU and host versions.

Planned measurements:

- boot time: kernel start to init startup marker;
- resident memory with init idle;
- initramfs compressed and uncompressed size;
- init binary size;
- future timer, GPIO and socket wake latency.

Initial automated output should include at least:

- `file build/initramfs/init`;
- `gzip -l build/initramfs.cpio.gz`;
- startup marker observed by QEMU serial output.

## 0.1 measurements to add

- service start latency;
- zombie reaping latency;
- restart intervals for at least 4 crashes;
- shutdown duration before and after the 5-second grace period;
- initramfs size with the test service;
- resident memory with one idle service.

## Verified 0.1 bootstrap - 2026-12-30

- unit tests: 4 passed;
- init binary: static PIE musl;
- init started in QEMU at `2.260056s`;
- stable service started with PID 123;
- stable service arguments: `hello`, `hasardos`;
- crash-test exited with status 42 and restarted repeatedly;
- repeated restart PIDs observed: 125, 127, 128, 129, 130;
- unit-tested backoff: 100 ms, 200 ms, then 30-second cap.

## Verified bootstrap - 2026-12-30

- host kernel: Linux 6.12.117+deb13-amd64;
- Rust: 1.97.0;
- target: `x86_64-unknown-linux-musl`;
- QEMU: 10.0.13;
- init binary: 555152 bytes;
- compressed initramfs: 238303 bytes;
- QEMU memory: 128 MiB;
- kernel `/init` handoff: `2.066070s` kernel uptime;
- observed startup marker: `HasardOS init: PID 1 started`.
