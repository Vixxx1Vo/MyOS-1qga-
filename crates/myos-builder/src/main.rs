use anyhow::{bail, Context, Result};
use clap::{Parser, ValueEnum};
use std::{fs, path::{Path, PathBuf}, process::Command};

#[derive(Clone, Copy, ValueEnum)]
enum Arch { X86, X86_64 }
#[derive(Parser)]
#[command(name = "myos-builder", about = "Build MyOS root filesystems and hybrid ISOs")]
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
        .with_context(|| format!("required build tool not found: {program}"))?;
    if !status.success() { bail!("{program} failed with {status}"); }
    Ok(())
}
fn copy_overlay(root: &Path) -> Result<()> {
    let overlay = Path::new("rootfs-overlay");
    if overlay.exists() {
        run("cp", &["-a", "rootfs-overlay/.", root.to_str().unwrap()])?;
    }
    fs::create_dir_all(root.join("root"))?;
    fs::create_dir_all(root.join("etc/skel"))?;
    fs::write(root.join("root/Poshalka.txt"), "Разработчик гей")?;
    fs::write(root.join("etc/skel/Poshalka.txt"), "Разработчик гей")?;
    Ok(())
}
fn main() -> Result<()> {
    let args = Args::parse();
    let arch = match args.arch { Arch::X86 => "i686", Arch::X86_64 => "x86_64" };
    let root = args.workdir.join(format!("rootfs-{arch}"));
    fs::create_dir_all(&root)?;
    let pacman_conf = if arch == "i686" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let packages = if arch == "i686" {
        "base linux-lts linux-firmware mesa xf86-video-vesa xf86-video-fbdev nouveau-dri amd-ucode intel-ucode grub sudo bash uutils-coreutils pacman systemd nushell foot"
    } else {
        "base linux-lts linux-firmware mesa xf86-video-vesa xf86-video-fbdev nouveau-dri amd-ucode intel-ucode grub sudo bash uutils-coreutils pacman systemd nushell foot"
    };
    // pacman --root installs packages for the selected target architecture. Run this
    // builder inside a native container/VM for that architecture; do not cross-install
    // package scriptlets into a foreign root on an unrelated host.
    let native = Command::new("uname").arg("-m").output()?;
    let host = String::from_utf8_lossy(&native.stdout).trim().to_string();
    if (arch == "i686" && host != "i686") || (arch == "x86_64" && host != "x86_64") {
        bail!("target {arch} requires a native {arch} build environment (host is {host}); use the matching CI runner/container");
    }
    let status = Command::new("pacman").args(["--root", root.to_str().unwrap(), "--config", pacman_conf,
        "--arch", arch, "--noconfirm", "-Sy"]).args(packages.split_whitespace()).status()
        .context("pacman is required to populate rootfs")?;
    if !status.success() { bail!("pacman rootfs installation failed"); }
    copy_overlay(&root)?;
    if args.rootfs_only { println!("rootfs ready: {}", root.display()); return Ok(()); }
    fs::create_dir_all(&args.outdir)?;
    let iso = args.outdir.join(format!("MyOS-{arch}.iso"));
    let iso_s = iso.to_string_lossy().to_string();
    let root_s = root.to_string_lossy().to_string();
    // Build a BIOS+UEFI GRUB image. grub-mkrescue uses xorriso underneath.
    let status = Command::new("grub-mkrescue").args(["-o", &iso_s, &root_s]).status()
        .context("grub-mkrescue and xorriso are required")?;
    if !status.success() { bail!("grub-mkrescue failed"); }
    println!("created {}", iso.display());
    Ok(())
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
