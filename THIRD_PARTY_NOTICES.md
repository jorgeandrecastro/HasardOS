# Third-party notices

HasardOS release images combine independent components under different
licenses. Copyright and license obligations apply to each component; the
license chosen for HasardOS does not replace upstream licenses.

## Component inventory

| Component | Version | License | Source/build notes |
| --- | --- | --- | --- |
| Linux | 6.12.117 | GPL-2.0-only | `scripts/build-kernel.sh` pins the source version and records the generated configuration. |
| Linux PREEMPT_RT | 6.12.117-rt23 | GPL-2.0-only | `scripts/build-kernel-rt.sh` pins the RT patch version. |
| BusyBox static | 1.37.0 Debian 1:1.37.0-6+b9 | GPL-2.0-only | Built into the initramfs by `scripts/build-initramfs.sh`; exact CI package version is recorded by `dpkg`. |
| GNU GRUB | 2.12 Debian 2.12-9+deb13u4 | GPL-3.0-or-later | `grub-install` provides the i386-pc BIOS bootloader. |
| iptables / xtables | 1.8.11 Debian 1.8.11-2 | GPL-2.0 | The legacy multicall binary is copied into the release initramfs. |
| GNU C Library | 2.41 Debian 2.41-12+deb13u6 | LGPL-2.1-or-later, with runtime-specific terms | Runtime libraries required by the host-distribution xtables binary. |
| musl libc | Rust target toolchain | MIT | Used for statically linked x86_64 and aarch64 Rust binaries. |
| Rust crates | versions in `Cargo.lock` | See each crate's SPDX metadata and license text | The crates are build dependencies of HasardOS binaries and are resolved from the locked manifest. |

The locked Rust crates use permissive MIT, Apache-2.0, BSD-2/3-Clause and
Unicode licenses, as reported by Cargo metadata. Their exact dual-license
expressions and versions are retained in `Cargo.lock` and in the source offered
for each release.

The version table is informational. Release workflows must verify that a
package update has not changed the actual component version.

## Linux and runtime programs

Following the kernel/userspace separation, independently developed programs
that merely run as services on HasardOS are not automatically relicensed as
GPLv3. Applications may use another license, including a proprietary one,
provided they remain separate works and do not incorporate or derive from
copyleft-covered HasardOS, Linux or other component source code.

Linking, static inclusion, copied source, kernel modules and derivative kernel
or userland modifications may create separate obligations. That determination
depends on the actual technical integration and applicable law, not just the
service TOML declaration. Consult qualified legal advice for a production
distribution or commercial licensing decision.

## Source and notices obligations

Before treating an image as a compliant binary distribution, the publisher
must make the corresponding source, patches, configurations and build
instructions available as required by each component. These are distinct from
the independent applications supplied by a customer.

At minimum, each release must retain:

- the exact HasardOS commit and generated kernel configuration;
- Linux and PREEMPT_RT versions and patches;
- package source references and version metadata for BusyBox, GRUB, iptables
  and glibc;
- the complete Rust lockfile;
- this notice file and the GPLv3 text in `LICENSE`;
- upstream license texts and any required written source offer.
