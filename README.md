# MyOS

MyOS is an experimental Linux distribution project. Custom system userspace components are written in Rust; the project consumes upstream Linux, pacman/libalpm, GRUB, xorriso, Mesa, firmware, udev and shell packages.

## Targets

- `x86_64`: Arch Linux repositories (`core`, `extra`).
- `x86` / `i686`: Arch Linux 32 repositories (`core`, `extra`); official Arch Linux no longer publishes i686 packages.
- Linux LTS packages are installed from the selected distribution repositories. `configs/kernel/*.config` are baseline fragments, not complete generated kernel configurations.

## Rust workspace

- `myos-init`: minimal PID 1; mounts procfs, sysfs, devtmpfs and /run, starts udev when available, launches a login shell on tty1, and reaps children.
- `myos-pkg`: Rust CLI frontend for pacman. Direct `pacman` use remains supported.
- `myos-builder`: target-native rootfs package installation and ISO staging.

Custom code is Rust. Upstream components such as the Linux kernel, pacman/libalpm, GRUB, xorriso, Mesa, firmware, udev and Bash are not reimplementations in Rust. The current Arch `uutils-coreutils` package is published for x86_64; the Arch32 package set needs a separately built i686 uutils package before the same Rust coreutils coverage can be claimed there.

## Build prerequisites

Use a native build environment for the selected target architecture. The i686 rootfs must be populated by an i686 Arch Linux 32 pacman environment; cross-installing package scriptlets from an x86_64 host is rejected.

Install Rust stable, pacman, GRUB utilities, xorriso and the relevant target repositories. Initialize the target pacman keyring in the native build environment before running the builder.

## Commands

```sh
cargo check --workspace
cargo test --workspace
cargo build --workspace --release

# Run in a native x86_64 Arch Linux environment:
cargo run -p myos-builder -- --arch x86_64 --rootfs-only

# Run in a native i686 Arch Linux 32 environment:
cargo run -p myos-builder -- --arch x86 --rootfs-only
```

The current implementation is a rootfs/build-system prototype. It is not yet a boot-validated Linux ISO: an initramfs that locates and switches into the packaged root filesystem, a complete GRUB configuration, and BIOS/UEFI QEMU smoke tests remain required. Do not treat an ISO artifact as bootable until those tests pass.

## QEMU

After the initramfs/root-switch and ISO boot path are completed and validated:

```sh
qemu-system-i386 -m 2048 -cdrom dist/MyOS-i686.iso -boot d
qemu-system-x86_64 -m 4096 -cdrom dist/MyOS-x86_64.iso -boot d
```

For UEFI testing, provide OVMF firmware with `-bios` (the path depends on the host distribution).

## Easter egg

The builder writes the UTF-8 string `Разработчик гей` to `/root/Poshalka.txt` and `/etc/skel/Poshalka.txt`.

## License

MIT
