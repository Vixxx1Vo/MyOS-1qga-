//! Minimal PID 1 for MyOS. Mounts kernel API filesystems, starts udev,
//! launches a login shell on tty1, handles termination signals and reaps children.
use anyhow::{Context, Result};
use nix::{
    mount::{mount, MsFlags},
    sys::{signal::{kill, Signal}, wait::{waitpid, WaitPidFlag, WaitStatus}},
    unistd::Pid,
};
use signal_hook::{consts::signal::{SIGINT, SIGTERM}, flag};
use std::{
    fs::{self, OpenOptions},
    process::{Command, Stdio},
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::Duration,
};

fn mount_if_missing(source: &str, target: &str, fs_type: &str, flags: MsFlags) -> Result<()> {
    fs::create_dir_all(target)?;
    if mount(Some(source), target, Some(fs_type), flags, None::<&str>).is_err() {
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
fn spawn_tty_shell() -> Result<Pid> {
    let tty = OpenOptions::new().read(true).write(true).open("/dev/tty1")
        .context("open /dev/tty1")?;
    let input = tty.try_clone()?;
    let output = tty.try_clone()?;
    let child = Command::new("/bin/bash").arg("-l")
        .stdin(Stdio::from(input)).stdout(Stdio::from(output)).stderr(Stdio::from(tty))
        .env("TERM", "linux").env("HOME", "/root")
        .spawn().context("start login shell on tty1")?;
    Ok(Pid::from_raw(child.id() as i32))
}
fn launch_tty(shutdown: Arc<AtomicBool>) -> Result<()> {
    let mut shell_pid = spawn_tty_shell()?;
    loop {
        if shutdown.load(Ordering::Relaxed) {
            let _ = kill(shell_pid, Signal::SIGTERM);
            let _ = waitpid(shell_pid, None);
            // PID 1 must not return; a proper service manager will replace this
            // emergency wait loop when power-management support is implemented.
            loop { thread::sleep(Duration::from_secs(60)); }
        }
        // PID 1 must reap all adopted children. Track the shell by PID so that
        // reaping it here does not conflict with std::process::Child::try_wait().
        match waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::Exited(pid, _)) if pid == shell_pid => shell_pid = spawn_tty_shell()?,
            Ok(WaitStatus::Signaled(pid, _, _)) if pid == shell_pid => shell_pid = spawn_tty_shell()?,
            Ok(WaitStatus::StillAlive) | Err(_) => {}
            Ok(_) => {}
        }
        thread::sleep(Duration::from_millis(200));
    }
}
fn main() -> Result<()> {
    if nix::unistd::getpid().as_raw() != 1 {
        eprintln!("warning: myos-init is intended to run as PID 1");
    }
    let shutdown = Arc::new(AtomicBool::new(false));
    flag::register(SIGTERM, Arc::clone(&shutdown))?;
    flag::register(SIGINT, Arc::clone(&shutdown))?;
    setup_filesystems()?;
    start_udev();
    fs::create_dir_all("/root")?;
    fs::create_dir_all("/etc/skel")?;
    launch_tty(shutdown)
}
