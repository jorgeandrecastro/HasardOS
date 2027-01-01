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

- Linux kernel: 13,612,032 bytes (12.98 MiB);
- compressed initramfs: 4,604,902 bytes (4.39 MiB);
- boot system total: 18,216,934 bytes (17.37 MiB);
- uncompressed initramfs: 11,437,636 bytes (10.91 MiB);
- raw image logical size: 536,870,912 bytes (512 MiB);
- raw image allocated on the host: 55,951,360 bytes (53.36 MiB);
- QCOW2 file: 52,559,872 bytes (50.12 MiB);
- QCOW2 allocated on the host: 52,502,528 bytes (50.07 MiB);
- downloadable test bundle: 39,805,714 bytes (37.96 MiB).

The x86_64 and aarch64 initramfs copies of `init`, `service-test` and
`hasardos` are stripped with their architecture's `strip` tool. The unstripped
development binaries remain in `target/` for diagnostics.

The 512 MiB value is disk capacity, not consumed space. The bootable operating
system payload is the kernel plus compressed initramfs. The sparse raw image
and QCOW2 reserve 512 MiB virtually but occupy about 50-54 MiB on the host.

Run the same measurement with:

```sh
./scripts/measure-image.sh
./scripts/test-measurements.sh
```
