//! Minimal PID 1 for MyOS. Mounts the kernel API filesystems, starts udev,
//! launches a login shell on tty1, and reaps orphaned children.
use anyhow::{Context, Result};
use nix::{
    mount::{mount, MsFlags},
    sys::wait::{waitpid, WaitPidFlag, WaitStatus},
    unistd::{fork, ForkResult, Pid},
};
use std::{
    fs::{self, OpenOptions},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

fn mount_if_missing(source: &str, target: &str, fs_type: &str, flags: MsFlags) -> Result<()> {
    fs::create_dir_all(target)?;
    if mount(Some(source), target, Some(fs_type), flags, None::<&str>).is_err() {
        // Already-mounted filesystems are acceptable; all other failures are surfaced
        // by checking mountinfo rather than silently continuing.
        let mounted = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        if !mounted.lines().any(|line| line.split_whitespace().nth(4) == Some(target)) {
            anyhow::bail!("failed to mount {fs_type} on {target}");
        }
    }
    Ok(())
}

fn setup_filesystems() -> Result<()> {
    mount_if_missing("proc", "/proc", "proc", MsFlags::empty())?;
    mount_if_missing("sysfs", "/sys", "sysfs", MsFlags::empty())?;
    mount_if_missing("devtmpfs", "/dev", "devtmpfs", MsFlags::empty())?;
    fs::create_dir_all("/run")?;
    mount_if_missing("tmpfs", "/run", "tmpfs", MsFlags::NOSUID | MsFlags::NODEV)?;
    fs::create_dir_all("/dev/pts")?;
    let _ = mount(Some("devpts"), "/dev/pts", Some("devpts"),
        MsFlags::NOSUID | MsFlags::NOEXEC, None::<&str>);
    Ok(())
}

fn start_udev() {
    for binary in ["/usr/lib/systemd/systemd-udevd", "/usr/bin/udevd"] {
        if std::path::Path::new(binary).exists() {
            let _ = Command::new(binary).arg("--daemon").status();
            let _ = Command::new("udevadm").args(["trigger", "--action=add"]).status();
            let _ = Command::new("udevadm").arg("settle").status();
            break;
        }
    }
}

fn reap_children() {
    loop {
        match waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::StillAlive) | Err(_) => break,
            Ok(_) => continue,
        }
    }
}

fn launch_tty() -> Result<()> {
    let tty = OpenOptions::new().read(true).write(true).open("/dev/tty1")
        .context("open /dev/tty1 (ensure a getty-capable console is configured)")?;
    let input = tty.try_clone()?;
    let output = tty.try_clone()?;
    let mut child = Command::new("/bin/bash")
        .arg("-l")
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(output))
        .stderr(Stdio::from(tty))
        .env("TERM", "linux")
        .env("HOME", "/root")
        .spawn()
        .context("start /bin/bash")?;

    loop {
        reap_children();
        match child.try_wait()? {
            Some(_) => {
                child = Command::new("/bin/bash").arg("-l").stdin(Stdio::inherit())
                    .stdout(Stdio::inherit()).stderr(Stdio::inherit()).spawn()?;
            }
            None => thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn main() -> Result<()> {
    if nix::unistd::getpid().as_raw() != 1 {
        eprintln!("myos-init is intended to run as PID 1");
    }
    setup_filesystems()?;
    start_udev();
    let _ = fs::create_dir_all("/root");
    let _ = fs::create_dir_all("/etc/skel");
    launch_tty()
}
