# MyOS

MyOS is an experimental dual-architecture Linux distribution. Distribution-owned userspace orchestration and utilities are written in Rust. The project consumes upstream Linux, pacman/libalpm, GRUB, xorriso, Calamares, Xorg, XFCE, Mesa, firmware, udev and Bash; these upstream projects are not reimplementations in Rust.

## Architectures

- x86_64 uses Arch Linux core and extra repositories.
- x86 / i686 uses Arch Linux 32 core and extra repositories. Official Arch Linux no longer publishes i686 packages.
- Rootfs package installation requires a native userspace matching the target bitness. Do not execute package scriptlets under a mismatched ABI.
- The kernel config files are baseline fragments, not complete generated kernel configurations.

## Rust workspace

- myos-init: minimal PID 1; mounts procfs, sysfs, devtmpfs, devpts and /run; starts udev, D-Bus and NetworkManager; supervises LightDM and has a tty fallback.
- myos-pkg: Rust CLI frontend for pacman.
- myos-install: confirmation-gated console installer using pacstrap, genfstab, useradd, passwd and GRUB.
- myos-builder: target-native rootfs package installation, overlay staging and rootfs validation.

## Desktop and graphics

The target package set includes Xorg, XFCE, XFCE Goodies, xfce4-terminal, LightDM and its GTK greeter, Mesa, linux-firmware, VESA/fbdev and vendor Xorg DDX packages. Kernel DRM drivers such as amdgpu, i915 and nouveau are provided by the kernel build. CPU microcode packages are included.

No finite driver list guarantees graphics on every GPU. Some newer or proprietary NVIDIA devices may require additional firmware or proprietary drivers. Calamares is included in the x86_64 package set; availability in Arch Linux 32 must be verified before enabling its GUI installer on i686. The console installer is the fallback.

## Build prerequisites

Use a native Arch Linux or Arch Linux 32 environment for the selected target. Install Rust stable, pacman with a populated keyring, and the target's package signing keys. The ISO toolchain additionally needs xorriso, GRUB utilities, squashfs-tools, cpio and gzip. Installation requires pacstrap, genfstab, mkfs tools and arch-chroot.

## Rust checks

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo build --workspace --release
cargo check --workspace --target i686-unknown-linux-gnu
```

## Root filesystem

Run from the repository root in a native environment matching the selected architecture:

```sh
cargo run -p myos-builder -- --arch x86_64 --rootfs-only
cargo run -p myos-builder -- --arch x86 --rootfs-only
```

The rootfs is staged under build/rootfs-x86_64 or build/rootfs-i686. The builder intentionally refuses to label an image bootable until a Rust initramfs entry point can discover the ISO medium, mount the SquashFS root and switch_root into it, and both BIOS and UEFI paths have passed QEMU smoke tests. The current workflow checks and uploads Rust binaries; it does not yet publish ISO files.

## Console installation

Boot a compatible live environment with this repository available. Identify partitions carefully: the installer formats the selected root partition and optional EFI System Partition.

```sh
sudo cargo run -p myos-install -- --arch x86_64 --disk /dev/sda --root /dev/sda2 --efi /dev/sda1
```

For legacy BIOS, omit --efi. The installer uses GRUB i386-pc for BIOS, x86_64-efi for 64-bit UEFI and i386-efi for 32-bit UEFI. Verify all device names before confirming. The installer prompts before destructive formatting and asks arch-chroot passwd to set the account password.

## QEMU

These are the intended smoke-test commands once bootable ISO generation is implemented and validated:

```sh
qemu-system-i386 -m 2048 -cdrom dist/MyOS-x86.iso -boot d
qemu-system-x86_64 -m 4096 -cdrom dist/MyOS-x86_64.iso -boot d
```

For UEFI testing, install OVMF and pass the appropriate firmware using -bios /path/to/OVMF.fd.

## Easter egg

The exact UTF-8 string Разработчик гей is staged in /root/Poshalka.txt, /etc/skel/Poshalka.txt and the skeleton desktop. The builder also places a copy on the live user's desktop.

## License

MIT
