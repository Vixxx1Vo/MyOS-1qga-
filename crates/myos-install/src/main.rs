use anyhow::{bail, Context, Result};
use clap::Parser;
use std::{fs, io::{self, Write}, path::Path, process::{Command, Stdio}};

#[derive(Parser)]
#[command(name = "myos-install", about = "Install MyOS onto a disk from a live environment")]
struct Args {
    /// Target root partition, e.g. /dev/sda2
    #[arg(long)]
    root: String,
    /// Optional EFI System Partition, e.g. /dev/sda1
    #[arg(long)]
    efi: Option<String>,
    /// Whole disk used for BIOS GRUB, e.g. /dev/sda
    #[arg(long)]
    disk: String,
    /// Target architecture
    #[arg(long, value_parser = ["x86", "x86_64"])]
    arch: String,
    /// Mount point used during installation
    #[arg(long, default_value = "/mnt")]
    mountpoint: String,
    /// Account name to create
    #[arg(long, default_value = "myos")]
    username: String,
    /// Skip confirmation (automation only)
    #[arg(long)]
    yes: bool,
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()
        .with_context(|| format!("failed to execute {program}"))?;
    if !status.success() { bail!("{program} exited with {status}"); }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    if !source.exists() { return Ok(()); }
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

fn main() -> Result<()> {
    let a = Args::parse();
    let uid = Command::new("id").arg("-u").output()?.stdout;
    if String::from_utf8_lossy(&uid).trim() != "0" {
        bail!("myos-install must run as root");
    }
    if a.username.is_empty() || !a.username.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        bail!("username may contain only ASCII letters, digits, '_' and '-'");
    }
    for device in [&a.root, &a.disk].into_iter().chain(a.efi.iter()) {
        if !device.starts_with("/dev/") || !Path::new(device).exists() {
            bail!("invalid or missing device: {device}");
        }
    }
    if !a.yes {
        eprintln!("WARNING: this will format {}{}.", a.root,
            a.efi.as_ref().map(|p| format!(" and {p}")).unwrap_or_default());
        eprintln!("Verify the device names. Type INSTALL to continue:");
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if answer.trim() != "INSTALL" { bail!("installation cancelled"); }
    }

    let mount = Path::new(&a.mountpoint);
    fs::create_dir_all(mount)?;
    run("mkfs.ext4", &["-F", &a.root])?;
    run("mount", &[&a.root, &a.mountpoint])?;
    if let Some(efi) = &a.efi {
        run("mkfs.fat", &["-F", "32", efi])?;
        fs::create_dir_all(mount.join("boot/efi"))?;
        run("mount", &[efi, mount.join("boot/efi").to_str().unwrap()])?;
    }

    let pacman_conf = if a.arch == "x86" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let packages = [
        "base", "linux-lts", "linux-firmware", "mesa", "xorg-server",
        "xf86-video-vesa", "xf86-video-fbdev", "xf86-video-nouveau",
        "xf86-video-amdgpu", "xf86-video-intel", "xfce4", "xfce4-goodies",
        "xfce4-terminal", "lightdm", "lightdm-gtk-greeter", "dbus", "systemd",
        "bash", "pacman", "grub", "sudo", "shadow", "networkmanager",
        "amd-ucode", "intel-ucode",
    ];
    let mut pacstrap = Command::new("pacstrap");
    pacstrap.arg("-C").arg(pacman_conf).arg(&a.mountpoint).args(packages);
    let status = pacstrap.status().context("run pacstrap")?;
    if !status.success() { bail!("pacstrap failed; verify native target architecture and pacman keyring"); }

    fs::create_dir_all(mount.join("etc/pacman.d"))?;
    fs::copy(pacman_conf, mount.join("etc/pacman.conf"))?;
    let mirrorlist = if a.arch == "x86" { "configs/pacman/mirrorlist-x86" } else { "configs/pacman/mirrorlist-x86_64" };
    fs::copy(mirrorlist, mount.join("etc/pacman.d/mirrorlist"))?;

    let overlay = Path::new("rootfs-overlay");
    copy_tree(overlay, mount)?;
    fs::create_dir_all(mount.join("root"))?;
    fs::create_dir_all(mount.join("etc/skel"))?;
    fs::write(mount.join("root/Poshalka.txt"), "Разработчик гей")?;
    fs::write(mount.join("etc/skel/Poshalka.txt"), "Разработчик гей")?;

    let fstab = Command::new("genfstab").args(["-U", &a.mountpoint]).output()
        .context("run genfstab")?;
    if !fstab.status.success() { bail!("genfstab failed"); }
    fs::write(mount.join("etc/fstab"), fstab.stdout)?;

    run("arch-chroot", &[&a.mountpoint, "useradd", "-m", "-G", "wheel,audio,video,storage", "-s", "/bin/bash", &a.username])?;
    eprintln!("Set a password for the new account:");
    run("arch-chroot", &[&a.mountpoint, "passwd", &a.username])?;

    if a.efi.is_some() {
        let target = if a.arch == "x86" { "i386-efi" } else { "x86_64-efi" };
        run("arch-chroot", &[&a.mountpoint, "grub-install", "--target", target, "--efi-directory=/boot/efi", "--bootloader-id=MyOS"])?;
    } else {
        run("arch-chroot", &[&a.mountpoint, "grub-install", "--target=i386-pc", &a.disk])?;
    }
    run("arch-chroot", &[&a.mountpoint, "grub-mkconfig", "-o", "/boot/grub/grub.cfg"])?;
    run("arch-chroot", &[&a.mountpoint, "systemctl", "enable", "lightdm", "NetworkManager"])?;
    let _ = io::stdout().flush();
    println!("Installation completed. Review locale, timezone and hostname before reboot.");
    Ok(())
}
