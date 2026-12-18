use anyhow::{bail, Context, Result};
use clap::{Parser, ValueEnum};
use myos_builder::write_poshalka;
use std::{fs, path::{Path, PathBuf}, process::Command};

#[derive(Clone, Copy, ValueEnum)]
enum Arch { X86, X86_64 }

#[derive(Parser)]
#[command(name = "myos-builder", about = "Build a target-native MyOS root filesystem")]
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

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()
        .with_context(|| format!("failed to execute {program}"))?;
    if !status.success() { bail!("{program} exited with {status}"); }
    Ok(())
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
            #[cfg(unix)]
            std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
        }
    }
    Ok(())
}

fn copy_overlay(root: &Path) -> Result<()> {
    let overlay = Path::new("rootfs-overlay");
    if overlay.exists() { copy_tree(overlay, root)?; }
    write_poshalka(root)?;
    // The live account receives the skeleton, including the desktop launcher.
    let skeleton = root.join("etc/skel");
    let home = root.join("home/myos");
    if skeleton.exists() { copy_tree(&skeleton, &home)?; }
    fs::create_dir_all(home.join("Desktop"))?;
    fs::write(home.join("Desktop/Poshalka.txt"), "Разработчик гей")?;
    Ok(())
}

fn install_custom_binaries(root: &Path) -> Result<()> {
    let exe = std::env::current_exe()?;
    let bin_dir = exe.parent().context("builder executable has no parent directory")?;
    let target_bin = root.join("usr/bin");
    fs::create_dir_all(&target_bin)?;
    for name in ["myos-init", "myos-pkg", "myos-install"] {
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
    #[cfg(unix)]
    std::os::unix::fs::symlink("../usr/bin/myos-init", init_link)?;
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    let arch = match args.arch { Arch::X86 => "i686", Arch::X86_64 => "x86_64" };
    let expected_bits = if arch == "i686" { "32" } else { "64" };
    let native = Command::new("getconf").arg("LONG_BIT").output()
        .context("getconf is required to verify the build ABI")?;
    let host_bits = String::from_utf8_lossy(&native.stdout).trim().to_owned();
    if host_bits != expected_bits {
        bail!("target {arch} requires a matching {expected_bits}-bit userspace (detected {host_bits}-bit); use a native build environment");
    }
    if unsafe { libc_geteuid() } != 0 { bail!("rootfs package installation must run as root"); }

    let root = args.workdir.join(format!("rootfs-{arch}"));
    fs::create_dir_all(&root)?;
    let pacman_conf = if arch == "i686" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let mirrorlist = if arch == "i686" { "configs/pacman/mirrorlist-x86" } else { "configs/pacman/mirrorlist-x86_64" };

    let mut packages = vec![
        "base", "linux-lts", "linux-firmware", "mesa", "xorg-server",
        "xf86-video-vesa", "xf86-video-fbdev", "xf86-video-nouveau",
        "xf86-video-amdgpu", "xf86-video-intel", "xfce4", "xfce4-goodies",
        "xfce4-terminal", "lightdm", "lightdm-gtk-greeter", "dbus", "systemd",
        "bash", "pacman", "grub", "sudo", "shadow", "networkmanager",
        "amd-ucode", "intel-ucode",
    ];
    if arch == "x86_64" { packages.push("calamares"); }
    // pacman --root uses the target architecture's package database. The
    // selected config has explicit target mirrors and never inherits host repos.
    let mut command = Command::new("pacman");
    command.args(["--root", root.to_str().context("non-UTF8 rootfs path")?,
        "--config", pacman_conf, "--arch", arch, "--noconfirm", "-Sy"]);
    command.args(&packages);
    let status = command.status().context("pacman is required to populate rootfs")?;
    if !status.success() {
        bail!("pacman rootfs installation failed; check repository availability, keyring and target ABI");
    }

    fs::create_dir_all(root.join("etc/pacman.d"))?;
    fs::copy(mirrorlist, root.join("etc/pacman.d/mirrorlist"))?;
    fs::copy(pacman_conf, root.join("etc/pacman.conf"))?;
    copy_overlay(&root)?;
    install_custom_binaries(&root)?;

    // Create the unprivileged live user and enable passwordless sudo only in
    // the disposable live image. Installed systems use normal user policy.
    let useradd = root.join("usr/bin/useradd");
    if useradd.exists() {
        let status = Command::new(useradd).args(["-R", root.to_str().unwrap(), "-m", "-G", "wheel,audio,video,storage", "-s", "/bin/bash", "myos"]).status()?;
        if !status.success() { bail!("failed to create the live myos account"); }
    }
    fs::create_dir_all(root.join("etc/sudoers.d"))?;
    fs::write(root.join("etc/sudoers.d/ myos-live"), "myos ALL=(ALL:ALL) NOPASSWD: ALL\n")?;
    fs::remove_file(root.join("etc/sudoers.d/ myos-live"))?;

    if args.rootfs_only {
        println!("rootfs ready: {}", root.display());
        return Ok(());
    }

    // Safety gate: a bootable live ISO requires a Rust initramfs entry point
    // that discovers the ISO medium, mounts the SquashFS and switch_roots into
    // it. Do not publish a non-bootable image as if it were finished.
    let _ = args.outdir;
    bail!("rootfs is ready, but ISO generation is gated until the live-root initramfs handoff and BIOS/UEFI QEMU tests are implemented");
}

#[cfg(unix)]
fn libc_geteuid() -> u32 {
    // std does not expose geteuid; invoking id keeps this crate free of unsafe.
    Command::new("id").arg("-u").output()
        .ok().and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poshalka_is_written_to_both_locations_and_desktop() {
        let tmp = std::env::temp_dir().join(format!("myos-rootfs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        copy_overlay(&tmp).unwrap();
        let expected = "Разработчик гей";
        assert_eq!(fs::read_to_string(tmp.join("root/Poshalka.txt")).unwrap(), expected);
        assert_eq!(fs::read_to_string(tmp.join("etc/skel/Poshalka.txt")).unwrap(), expected);
        assert_eq!(fs::read_to_string(tmp.join("home/myos/Desktop/Poshalka.txt")).unwrap(), expected);
        let _ = fs::remove_dir_all(tmp);
    }
}
