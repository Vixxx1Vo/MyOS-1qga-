# MyOS

MyOS is an experimental dual-architecture Linux distribution. Distribution-owned userspace orchestration and utilities are written in Rust. The project consumes upstream Linux, pacman/libalpm, GRUB, xorriso, Calamares, Xorg, XFCE, Mesa, firmware, udev and Bash; these upstream projects are not reimplementations in Rust.

## Architectures

- x86_64 uses Arch Linux core and extra repositories.
- x86 / i686 uses Arch Linux 32 core and extra repositories. Official Arch Linux no longer publishes i686 packages.
- Rootfs package installation requires a native userspace matching the target bitness. Do not execute package scriptlets under a mismatched ABI.
- The kernel config files are baseline fragments, not complete generated kernel configurations.

## Rust workspace

- myos-init: minimal PID 1; mounts procfs, sysfs, devtmpfs, devpts and /run; starts udev, D-Bus, logind and NetworkManager; supervises LightDM and has a tty fallback.
- myos-pkg: Rust CLI frontend for pacman.
- myos-install: confirmation-gated console installer using pacstrap, genfstab, useradd, passwd and GRUB.
- myos-builder: target-native rootfs package installation, overlay staging, SquashFS generation, compressed initramfs creation and GRUB/xorriso ISO packaging.

## Desktop and graphics

The target package set includes Xorg, XFCE, XFCE Goodies, xfce4-terminal, LightDM and its GTK greeter, Mesa, linux-firmware, VESA/fbdev and vendor Xorg DDX packages. Kernel DRM drivers such as amdgpu, i915 and nouveau are provided by the kernel build. CPU microcode packages are included.

No finite driver list guarantees graphics on every GPU. Some newer or proprietary NVIDIA devices may require additional firmware or proprietary drivers. Calamares is included in the x86_64 package set; availability in Arch Linux 32 must be verified before enabling its GUI installer on i686. The console installer is the fallback.

## Build prerequisites

Use a native Arch Linux or Arch Linux 32 environment for the selected target. Install Rust stable and initialize the native pacman keyring before building. On Arch Linux use pacman-key --init and pacman-key --populate archlinux. On Arch Linux 32 populate both archlinux and archlinux32 keyrings. The builder verifies package signatures with the native host keyring and installs the corresponding target keyring packages into the rootfs. ISO creation additionally needs xorriso, GRUB utilities, squashfs-tools, cpio, gzip, find and mknod. Installation requires pacstrap, genfstab, mkfs tools and arch-chroot.

## Rust checks

```sh
cargo check --workspace
cargo test --workspace
cargo build --workspace --release
cargo check --workspace --target i686-unknown-linux-gnu
```

## Build rootfs and ISO

Run from the repository root in a native environment matching the selected architecture. Build all Rust binaries first so the builder can find the other workspace executables next to itself:

```sh
cargo build --workspace --release
sudo ./target/release/myos-builder --arch x86_64
sudo ./target/release/myos-builder --arch x86
```

The rootfs is staged under build/rootfs-x86_64 or build/rootfs-i686. ISO files are written to dist/MyOS-x86_64.iso and dist/MyOS-x86.iso. To only populate the rootfs, append --rootfs-only.

The current live image uses a gzip-compressed newc initramfs containing the complete root filesystem. This is a RAM-root design: it is simple and avoids a non-Rust initramfs switch_root script, but it has a high memory footprint. The SquashFS copy is embedded as the Calamares installation source. A later iteration should replace the full-RAM root with a dedicated Rust live-init and a read-only SquashFS root handoff.

The builder invokes grub-mkrescue, which uses xorriso to produce a hybrid optical image. BIOS and UEFI boot entries depend on the GRUB platform modules installed on the native build host. Check the resulting image on both firmware paths before distributing it.

## Console installation

Boot a compatible live environment with this repository available. Identify partitions carefully: the installer formats the selected root partition and optional EFI System Partition.

```sh
sudo myos-install --arch x86_64 --disk /dev/sda --root /dev/sda2 --efi /dev/sda1
```

For legacy BIOS, omit --efi. The installer uses GRUB i386-pc for BIOS, x86_64-efi for 64-bit UEFI and i386-efi for 32-bit UEFI. Verify all device names before confirming. The installer prompts before destructive formatting and asks arch-chroot passwd to set the account password.

## QEMU

```sh
qemu-system-i386 -m 4096 -cdrom dist/MyOS-x86.iso -boot d
qemu-system-x86_64 -m 8192 -cdrom dist/MyOS-x86_64.iso -boot d
```

For UEFI testing, install OVMF and pass the appropriate firmware using -bios /path/to/OVMF.fd. The memory values above are starting points for the current RAM-root design, not measured minimums.

## CI status

GitHub Actions runs workspace checks, unit/integration tests, i686 compilation and release-binary artifact upload. It does not yet provision native Arch/Arch32 package build environments or publish the two ISO files automatically.

## Easter egg

The exact UTF-8 string Разработчик гей is staged in /root/Poshalka.txt, /etc/skel/Poshalka.txt and the skeleton desktop. The builder also places a copy on the live user's desktop.

## License

MIT
