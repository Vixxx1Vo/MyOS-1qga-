use anyhow::{bail, Context, Result};
use clap::Parser;
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Parser)]
#[command(name = "myos-install", about = "Install MyOS onto a disk from a live environment")]
struct Args {
    #[arg(long)]
    root: String,
    #[arg(long)]
    efi: Option<String>,
    #[arg(long)]
    disk: String,
    #[arg(long, value_parser = ["x86", "x86_64"])]
    arch: String,
    #[arg(long, default_value = "/mnt")]
    mountpoint: String,
    #[arg(long, default_value = "myos")]
    username: String,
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
            std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let a = Args::parse();
    let bits = Command::new("getconf").arg("LONG_BIT").output()?;
    let expected = if a.arch == "x86" { "32" } else { "64" };
    if String::from_utf8_lossy(&bits.stdout).trim() != expected {
        bail!("installation target {} requires a native {expected}-bit live environment", a.arch);
    }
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
        eprintln!("Verify device names. Type INSTALL to continue:");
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

    let share = PathBuf::from("/usr/share/myos");
    let config_root = if share.join("configs").exists() { share.join("configs") } else { PathBuf::from("configs") };
    let overlay_root = if share.join("rootfs-overlay").exists() { share.join("rootfs-overlay") } else { PathBuf::from("rootfs-overlay") };
    let pacman_conf = if a.arch == "x86" {
        config_root.join("pacman/pacman-x86.conf")
    } else {
        config_root.join("pacman/pacman-x86_64.conf")
    };
    let mut packages = vec![
        "base", "linux-lts", "linux-firmware", "mesa", "xorg-server",
        "xf86-video-vesa", "xf86-video-fbdev", "xf86-video-nouveau",
        "xf86-video-amdgpu", "xf86-video-intel", "xfce4", "xfce4-goodies",
        "xfce4-terminal", "lightdm", "lightdm-gtk-greeter", "dbus", "dbus-x11", "polkit", "xfce-polkit", "systemd",
        "bash", "pacman", "grub", "sudo", "shadow", "networkmanager", "arch-install-scripts", "dosfstools", "e2fsprogs",
        "amd-ucode", "intel-ucode", "archlinux-keyring",
    ];
    if a.arch == "x86" { packages.push("archlinux32-keyring"); }
    let mut pacstrap = Command::new("pacstrap");
    pacstrap.arg("-C").arg(&pacman_conf).arg(&a.mountpoint).args(packages);
    if a.arch == "x86_64" { pacstrap.arg("calamares"); }
    let status = pacstrap.status().context("run pacstrap")?;
    if !status.success() { bail!("pacstrap failed; verify native target architecture and pacman keyring"); }

    let mirrorlist = if a.arch == "x86" {
        config_root.join("pacman/mirrorlist-x86")
    } else {
        config_root.join("pacman/mirrorlist-x86_64")
    };

    copy_tree(&overlay_root, mount)?;
    if a.arch == "x86_64" { copy_tree(&config_root.join("calamares"), &mount.join("etc/calamares"))?; }
    fs::create_dir_all(mount.join("etc/pacman.d"))?;
    fs::copy(&pacman_conf, mount.join("etc/pacman.conf"))?;
    fs::copy(&pacman_conf, mount.join("etc/pacman.d/myos-pacman.conf"))?;
    fs::copy(&mirrorlist, mount.join("etc/pacman.d/mirrorlist"))?;
    let live_autologin = mount.join("etc/lightdm/lightdm.conf.d/20-myos-live.conf");
    if live_autologin.exists() { fs::remove_file(live_autologin)?; }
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

    // Install the distribution-owned PID 1 and CLI tools from the live system.
    fs::create_dir_all(mount.join("usr/bin"))?;
    for binary in ["myos-init", "myos-pkg", "myos-install"] {
        let source = Path::new("/usr/bin").join(binary);
        if !source.exists() { bail!("required live binary is missing: {}", source.display()); }
        fs::copy(&source, mount.join("usr/bin").join(binary))?;
    }
    fs::create_dir_all(mount.join("sbin"))?;
    let init_link = mount.join("sbin/init");
    if fs::symlink_metadata(&init_link).is_ok() { fs::remove_file(&init_link)?; }
    symlink("../usr/bin/myos-init", init_link)?;

    let _ = io::stdout().flush();
    println!("Installation completed. Review locale, timezone and hostname before reboot.");
    Ok(())
}
