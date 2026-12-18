use anyhow::{bail, Context, Result};
use clap::Parser;
use std::{path::Path, process::Command};

#[derive(Parser)]
#[command(name = "myos-install", about = "Install MyOS onto a disk from a live environment")]
struct Args {
    /// Target root partition (for example /dev/sda2)
    #[arg(long)]
    root: String,
    /// Optional EFI System Partition (for example /dev/sda1)
    #[arg(long)]
    efi: Option<String>,
    /// Whole disk used by GRUB BIOS installation (for example /dev/sda)
    #[arg(long)]
    disk: String,
    /// Target architecture: x86 (i686) or x86_64
    #[arg(long, value_parser = ["x86", "x86_64"])]
    arch: String,
    /// Mount point used during installation
    #[arg(long, default_value = "/mnt")]
    mountpoint: String,
    /// Skip destructive-operation confirmation (for automated testing only)
    #[arg(long)]
    yes: bool,
}
fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()
        .with_context(|| format!("failed to execute {program}"))?;
    if !status.success() { bail!("{program} exited with {status}"); }
    Ok(())
}
fn main() -> Result<()> {
    let a = Args::parse();
    if unsafe { libc_placeholder_root_check() } == false { bail!("myos-install must run as root"); }
    for device in [&a.root, &a.disk].into_iter().chain(a.efi.iter()) {
        if !device.starts_with("/dev/") || !Path::new(device).exists() {
            bail!("invalid or missing block device: {device}");
        }
    }
    if !a.yes {
        eprintln!("WARNING: ALL DATA ON {} (and EFI partition, if supplied) MAY BE DESTROYED.", a.root);
        eprintln!("Type INSTALL to continue:");
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if answer.trim() != "INSTALL" { bail!("installation cancelled"); }
    }
    let mount = Path::new(&a.mountpoint);
    std::fs::create_dir_all(mount)?;
    run("mkfs.ext4", &["-F", &a.root])?;
    run("mount", &[&a.root, &a.mountpoint])?;
    if let Some(efi) = &a.efi {
        run("mkfs.fat", &["-F", "32", efi])?;
        std::fs::create_dir_all(mount.join("boot/efi"))?;
        run("mount", &[efi, mount.join("boot/efi").to_str().unwrap()])?;
    }
    let pacman_conf = if a.arch == "x86" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let packages = "base linux-lts linux-firmware mesa xorg-server xfce4 xfce4-goodies lightdm lightdm-gtk-greeter xfce4-terminal bash pacman grub networkmanager sudo dbus";
    run("pacstrap", &[a.mountpoint.as_str(), "base", "linux-lts", "linux-firmware", "mesa", "xorg-server", "xfce4", "xfce4-goodies", "lightdm", "lightdm-gtk-greeter", "xfce4-terminal", "bash", "pacman", "grub", "networkmanager", "sudo", "dbus"])?;
    let _ = (pacman_conf, packages); // The target-specific pacman.conf is installed below.
    std::fs::create_dir_all(mount.join("etc"))?;
    std::fs::copy(pacman_conf, mount.join("etc/pacman.conf"))?;
    run("genfstab", &["-U", a.mountpoint.as_str()])?;
    if a.efi.is_some() {
        run("arch-chroot", &[a.mountpoint.as_str(), "grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi", "--bootloader-id=MyOS"])?;
    } else {
        run("arch-chroot", &[a.mountpoint.as_str(), "grub-install", "--target=i386-pc", &a.disk])?;
    }
    run("arch-chroot", &[a.mountpoint.as_str(), "grub-mkconfig", "-o", "/boot/grub/grub.cfg"])?;
    run("arch-chroot", &[a.mountpoint.as_str(), "systemctl", "enable", "lightdm", "NetworkManager"])?;
    println!("MyOS packages installed. Configure users, locale and hostname before reboot.");
    Ok(())
}
fn libc_placeholder_root_check() -> bool {
    std::process::Command::new("id").arg("-u").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0").unwrap_or(false)
}
