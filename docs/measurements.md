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

## Image footprint - 2027-01-01

Measured by `scripts/measure-image.sh` from the current x86_64 release
artifacts:

- Linux kernel: 13,603,840 bytes (13.0 MiB);
- compressed initramfs: 4,719,210 bytes (4.50 MiB);
- boot system total: 18,323,050 bytes (17.48 MiB);
- uncompressed initramfs: 12,045,748 bytes (11.49 MiB);
- raw image logical size: 536,870,912 bytes (512 MiB);
- raw image allocated on the host: 56,164,352 bytes (53.56 MiB);
- QCOW2 file: 52,953,088 bytes (50.50 MiB);
- QCOW2 allocated on the host: 52,895,744 bytes (50.45 MiB);
- downloadable test bundle: 40,017,396 bytes (38.16 MiB).

The 512 MiB value is disk capacity, not consumed space. The bootable operating
system payload is the kernel plus compressed initramfs. The sparse raw image
and QCOW2 reserve 512 MiB virtually but occupy about 50-54 MiB on the host.

Run the same measurement with:

```sh
./scripts/measure-image.sh
./scripts/test-measurements.sh
```
