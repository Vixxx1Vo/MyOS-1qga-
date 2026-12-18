use anyhow::{bail, Context, Result};
use clap::{Parser, ValueEnum};
use myos_builder::write_poshalka;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, ValueEnum)]
enum Arch { X86, X86_64 }

#[derive(Parser)]
#[command(name = "myos-builder", about = "Build MyOS rootfs and hybrid Live ISO")]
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

fn copy_overlay(root: &Path) -> Result<()> {
    copy_tree(Path::new("rootfs-overlay"), root)?;
    write_poshalka(root)?;
    let skeleton = root.join("etc/skel");
    let home = root.join("home/myos");
    copy_tree(&skeleton, &home)?;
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
    if fs::symlink_metadata(&init_link).is_ok() { fs::remove_file(&init_link)?; }
    std::os::unix::fs::symlink("../usr/bin/myos-init", init_link)?;
    Ok(())
}

fn create_device_node(path: &Path, kind: &str, major: &str, minor: &str, mode: &str) -> Result<()> {
    if path.exists() { return Ok(()); }
    let path_text = path.to_str().context("non-UTF8 device path")?;
    run("mknod", &["-m", mode, path_text, kind, major, minor])
}

fn make_initramfs(root: &Path, output: &Path) -> Result<()> {
    fs::create_dir_all(root.join("dev"))?;
    fs::create_dir_all(root.join("proc"))?;
    fs::create_dir_all(root.join("sys"))?;
    fs::create_dir_all(root.join("run"))?;
    create_device_node(&root.join("dev/console"), "c", "5", "1", "600")?;
    create_device_node(&root.join("dev/tty"), "c", "5", "0", "666")?;
    create_device_node(&root.join("dev/tty1"), "c", "4", "1", "600")?;
    create_device_node(&root.join("dev/null"), "c", "1", "3", "666")?;
    create_device_node(&root.join("dev/zero"), "c", "1", "5", "666")?;

    let init = root.join("init");
    if fs::symlink_metadata(&init).is_ok() { fs::remove_file(&init)?; }
    std::os::unix::fs::symlink("usr/bin/myos-init", init)?;

    let mut find = Command::new("find")
        .args([".", "-print0"])
        .current_dir(root)
        .stdout(Stdio::piped())
        .spawn().context("find is required to enumerate the rootfs")?;
    let find_stdout = find.stdout.take().context("capture find output")?;
    let mut cpio = Command::new("cpio")
        .args(["--null", "-o", "-H", "newc"])
        .current_dir(root)
        .stdin(Stdio::from(find_stdout))
        .stdout(Stdio::piped())
        .spawn().context("cpio is required to build the initramfs")?;
    let cpio_stdout = cpio.stdout.take().context("capture cpio output")?;
    let mut gzip = Command::new("gzip")
        .args(["-9", "-c"])
        .stdin(Stdio::from(cpio_stdout))
        .stdout(File::create(output)?)
        .spawn().context("gzip is required to compress the initramfs")?;

    let gzip_status = gzip.wait()?;
    let cpio_status = cpio.wait()?;
    let find_status = find.wait()?;
    if !gzip_status.success() || !cpio_status.success() || !find_status.success() {
        bail!("failed to create the gzip-compressed newc initramfs");
    }
    Ok(())
}

fn build_iso(root: &Path, arch: &str, workdir: &Path, outdir: &Path) -> Result<PathBuf> {
    let kernel = root.join("boot/vmlinuz-linux-lts");
    if !kernel.is_file() {
        bail!("LTS kernel not found at {}; check linux-lts package installation", kernel.display());
    }
    let squashfs = workdir.join(format!("desktopfs-{arch}.squashfs"));
    run("mksquashfs", &[
        root.to_str().context("non-UTF8 rootfs path")?,
        squashfs.to_str().context("non-UTF8 squashfs path")?,
        "-noappend", "-comp", "xz", "-no-progress",
    ])?;
    fs::create_dir_all(root.join("usr/share/myos"))?;
    fs::copy(&squashfs, root.join("usr/share/myos/desktopfs.squashfs"))?;

    let initramfs = workdir.join(format!("initramfs-{arch}.img"));
    make_initramfs(root, &initramfs)?;

    let iso_root = workdir.join(format!("iso-{arch}"));
    if iso_root.exists() { fs::remove_dir_all(&iso_root)?; }
    fs::create_dir_all(iso_root.join("boot/grub"))?;
    fs::copy(&kernel, iso_root.join("boot/vmlinuz-linux-lts"))?;
    fs::copy(&initramfs, iso_root.join("boot/initramfs-myos.img"))?;
    fs::write(
        iso_root.join("boot/grub/grub.cfg"),
        "set timeout=5\nset default=0\nmenuentry 'MyOS Live' {\n  linux /boot/vmlinuz-linux-lts console=tty0 console=ttyS0\n  initrd /boot/initramfs-myos.img\n}\n",
    )?;

    fs::create_dir_all(outdir)?;
    let iso_name = if arch == "i686" { "MyOS-x86.iso" } else { "MyOS-x86_64.iso" };
    let iso_path = outdir.join(iso_name);
    run("grub-mkrescue", &[
        "-o", iso_path.to_str().context("non-UTF8 ISO path")?,
        iso_root.to_str().context("non-UTF8 ISO staging path")?,
    ])?;
    Ok(iso_path)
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
    let uid = Command::new("id").arg("-u").output()?;
    if String::from_utf8_lossy(&uid.stdout).trim() != "0" {
        bail!("rootfs package installation must run as root");
    }

    fs::create_dir_all(&args.workdir)?;
    let root = args.workdir.join(format!("rootfs-{arch}"));
    fs::create_dir_all(&root)?;
    let pacman_conf = if arch == "i686" { "configs/pacman/pacman-x86.conf" } else { "configs/pacman/pacman-x86_64.conf" };
    let mirrorlist = if arch == "i686" { "configs/pacman/mirrorlist-x86" } else { "configs/pacman/mirrorlist-x86_64" };

    let mut packages = vec![
        "base", "linux-lts", "linux-firmware", "mesa", "xorg-server",
        "xf86-video-vesa", "xf86-video-fbdev", "xf86-video-nouveau",
        "xf86-video-amdgpu", "xf86-video-intel", "xfce4", "xfce4-goodies",
        "xfce4-terminal", "lightdm", "lightdm-gtk-greeter", "dbus", "dbus-x11", "polkit",
        "xfce-polkit", "systemd", "bash", "pacman", "grub", "sudo", "shadow",
        "networkmanager", "arch-install-scripts", "dosfstools", "e2fsprogs", "archlinux-keyring", "amd-ucode", "intel-ucode",
    ];
    if arch == "x86_64" { packages.push("calamares"); }
    else { packages.push("archlinux32-keyring"); }

    let mut pacman = Command::new("pacman");
    pacman.args(["--root", root.to_str().context("non-UTF8 rootfs path")?,
        "--config", pacman_conf, "--gpgdir", "/etc/pacman.d/gnupg", "--arch", arch, "--noconfirm", "-Sy"]);
    pacman.args(&packages);
    let status = pacman.status().context("pacman is required to populate rootfs")?;
    if !status.success() {
        bail!("pacman rootfs installation failed; check target mirrors, signing keys and package availability");
    }

    install_custom_binaries(&root)?;
    let useradd = root.join("usr/bin/useradd");
    if !useradd.exists() { bail!("shadow package did not provide useradd"); }
    let status = Command::new(useradd)
        .args(["-R", root.to_str().unwrap(), "-m", "-G", "wheel,audio,video,storage", "-s", "/bin/bash", "myos"])
        .status().context("create live account")?;
    if !status.success() { bail!("failed to create the live myos account"); }

    copy_overlay(&root)?;
    run("chown", &["-R", "1000:1000", root.join("home/myos").to_str().context("non-UTF8 live home")?])?;
    fs::create_dir_all(root.join("etc/pacman.d"))?;
    fs::copy(pacman_conf, root.join("etc/pacman.conf"))?;
    fs::copy(pacman_conf, root.join("etc/pacman.d/myos-pacman.conf"))?;
    fs::copy(mirrorlist, root.join("etc/pacman.d/mirrorlist"))?;

    let share = root.join("usr/share/myos");
    fs::create_dir_all(&share)?;
    copy_tree(Path::new("configs"), &share.join("configs"))?;
    copy_tree(Path::new("rootfs-overlay"), &share.join("rootfs-overlay"))?;
    if arch == "x86_64" {
        copy_tree(Path::new("configs/calamares"), &root.join("etc/calamares"))?;
    }

    fs::create_dir_all(root.join("etc/sudoers.d"))?;
    let sudoers = root.join("etc/sudoers.d/myos-live");
    fs::write(&sudoers, "myos ALL=(ALL:ALL) NOPASSWD: ALL\n")?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&sudoers, fs::Permissions::from_mode(0o440))?;

    if args.rootfs_only {
        println!("rootfs ready: {}", root.display());
        return Ok(());
    }

    let iso = build_iso(&root, arch, &args.workdir, &args.outdir)?;
    println!("ISO created: {}", iso.display());
    Ok(())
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
