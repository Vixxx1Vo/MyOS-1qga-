use anyhow::{bail, Context, Result};
use myos_builder::write_poshalka;
use clap::{Parser, ValueEnum};
use std::{fs, path::{Path, PathBuf}, process::Command};

#[derive(Clone, Copy, ValueEnum)]
enum Arch { X86, X86_64 }
#[derive(Parser)]
#[command(name = "myos-builder", about = "Populate a target-native MyOS root filesystem")]
struct Args {
    #[arg(long, value_enum)]
    arch: Arch,
    #[arg(long, default_value = "build")]
    workdir: PathBuf,
    #[arg(long, default_value = "dist")]
    outdir: PathBuf,
    #[arg(long)]
    rootfs_only: bool,
}
fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() { copy_tree(&from, &to)?; }
        else if kind.is_file() { fs::copy(&from, &to)?; }
        else if kind.is_symlink() {
            #[cfg(unix)] std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
        }
    }
    Ok(())
}
fn copy_overlay(root: &Path) -> Result<()> {
    let overlay = Path::new("rootfs-overlay");
    if overlay.exists() { copy_tree(overlay, root)?; }
    write_poshalka(root)
}
fn install_custom_binaries(root: &Path) -> Result<()> {
    let exe = std::env::current_exe()?;
    let bin_dir = exe.parent().context("builder executable has no parent directory")?;
    let target_bin = root.join("usr/bin");
    fs::create_dir_all(&target_bin)?;
    for name in ["myos-init", "myos-pkg"] {
        let source = bin_dir.join(name);
        if !source.is_file() {
            bail!("{name} is missing beside myos-builder; run cargo build --workspace --release first");
        }
        fs::copy(&source, target_bin.join(name))
            .with_context(|| format!("copy {name} into rootfs"))?;
    }
    fs::create_dir_all(root.join("sbin"))?;
    let init_link = root.join("sbin/init");
    if init_link.exists() { fs::remove_file(&init_link)?; }
    #[cfg(unix)] std::os::unix::fs::symlink("../usr/bin/myos-init", init_link)?;
    Ok(())
}
fn main() -> Result<()> {
    let args = Args::parse();
    let arch = match args.arch { Arch::X86 => "i686", Arch::X86_64 => "x86_64" };
    let root = args.workdir.join(format!("rootfs-{arch}"));
    fs::create_dir_all(&root)?;
    let pacman_conf = if arch == "i686" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let mirrorlist = if arch == "i686" { "configs/pacman/mirrorlist-x86" } else { "configs/pacman/mirrorlist-x86_64" };
    let native = Command::new("getconf").arg("LONG_BIT").output()?;
    let host_bits = String::from_utf8_lossy(&native.stdout).trim().to_string();
    let expected_bits = if arch == "i686" { "32" } else { "64" };
    if host_bits != expected_bits {
        bail!("target {arch} requires a matching {expected_bits}-bit userspace (detected {host_bits}-bit); do not cross-install package scriptlets");
    }
    // Kernel modules provide amdgpu, i915 and nouveau. Mesa supplies userspace
    // OpenGL/Vulkan drivers; Xorg VESA/fbdev are fallback display drivers.
    let mut packages = vec![
        "base", "linux-lts", "linux-firmware", "mesa", "xf86-video-vesa",
        "xf86-video-fbdev", "amd-ucode", "intel-ucode", "grub", "sudo",
        "bash", "pacman", "systemd", "foot", "xorg-server", "xorg-xinit",
        "networkmanager",
    ];
    // Arch currently publishes uutils-coreutils for x86_64. Do not make the
    // Arch32 rootfs depend on a package that is not present in its repositories.
    if arch == "x86_64" { packages.push("uutils-coreutils"); }
    let status = Command::new("pacman")
        .args(["--root", root.to_str().unwrap(), "--config", pacman_conf,
            "--arch", arch, "--noconfirm", "-Sy"])
        .args(packages).status().context("pacman is required to populate rootfs")?;
    if !status.success() { bail!("pacman rootfs installation failed"); }

    fs::create_dir_all(root.join("etc/pacman.d"))?;
    fs::copy(pacman_conf, root.join("etc/pacman.d/myos-pacman.conf"))?;
    fs::copy(mirrorlist, root.join("etc/pacman.d/mirrorlist"))?;
    fs::copy(pacman_conf, root.join("etc/pacman.conf"))?;
    copy_overlay(&root)?;
    install_custom_binaries(&root)?;

    if args.rootfs_only {
        println!("rootfs ready: {}", root.display());
        return Ok(());
    }
    // Do not emit a misleading "bootable" ISO yet. The kernel needs an initramfs
    // that mounts the ISO's SquashFS and switch_roots into it before PID 1 starts.
    let _ = args.outdir;
    bail!("rootfs is ready, but ISO creation is disabled until initramfs/root-switch and GRUB are implemented and QEMU-tested");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poshalka_is_written_to_both_locations() {
        let tmp = std::env::temp_dir().join(format!("myos-rootfs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        copy_overlay(&tmp).unwrap();
        assert_eq!(fs::read_to_string(tmp.join("root/Poshalka.txt")).unwrap(), "Разработчик гей");
        assert_eq!(fs::read_to_string(tmp.join("etc/skel/Poshalka.txt")).unwrap(), "Разработчик гей");
        let _ = fs::remove_dir_all(tmp);
    }
}
