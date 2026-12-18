//! MyOS PID 1: mount kernel filesystems, start core services and supervise LightDM.
use anyhow::{Context, Result};
use nix::{
    mount::{mount, MsFlags},
    sys::{signal::{kill, Signal}, wait::{waitpid, WaitPidFlag, WaitStatus}},
    unistd::Pid,
};
use signal_hook::{consts::signal::{SIGINT, SIGTERM}, flag};
use std::{
    fs::{self, OpenOptions},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::Duration,
};

fn mounted_at(target: &str) -> bool {
    fs::read_to_string("/proc/self/mountinfo").unwrap_or_default().lines()
        .any(|line| line.split_whitespace().nth(4) == Some(target))
}

fn mount_if_missing(source: &str, target: &str, fs_type: &str, flags: MsFlags) -> Result<()> {
    fs::create_dir_all(target)?;
    if mounted_at(target) { return Ok(()); }
    mount(Some(source), target, Some(fs_type), flags, None::<&str>)
        .with_context(|| format!("mount {fs_type} on {target}"))?;
    Ok(())
}

fn setup_filesystems() -> Result<()> {
    mount_if_missing("proc", "/proc", "proc", MsFlags::empty())?;
    mount_if_missing("sysfs", "/sys", "sysfs", MsFlags::empty())?;
    mount_if_missing("devtmpfs", "/dev", "devtmpfs", MsFlags::empty())?;
    mount_if_missing("tmpfs", "/run", "tmpfs", MsFlags::MS_NOSUID | MsFlags::MS_NODEV)?;
    fs::create_dir_all("/dev/pts")?;
    mount_if_missing("tmpfs", "/dev/shm", "tmpfs", MsFlags::MS_NOSUID | MsFlags::MS_NODEV)?;
    if !mounted_at("/dev/pts") {
        mount(Some("devpts"), "/dev/pts", Some("devpts"),
            MsFlags::MS_NOSUID | MsFlags::MS_NOEXEC, None::<&str>)?;
    }
    fs::create_dir_all("/run/lock")?;
    fs::create_dir_all("/run/dbus")?;
    fs::create_dir_all("/run/udev")?;
    fs::create_dir_all("/run/systemd")?;
    Ok(())
}

fn start_udev() {
    let daemon = "/usr/lib/systemd/systemd-udevd";
    if Path::new(daemon).exists() {
        let _ = Command::new(daemon).arg("--daemon").status();
        let _ = Command::new("/usr/bin/udevadm").args(["trigger", "--action=add"]).status();
        let _ = Command::new("/usr/bin/udevadm").arg("settle").status();
    }
}

fn start_dbus() {
    let daemon = "/usr/bin/dbus-daemon";
    if Path::new(daemon).exists() {
        let _ = Command::new(daemon).args(["--system", "--fork", "--nopidfile"]).status();
    }
}

fn start_logind() {
    let daemon = "/usr/lib/systemd/systemd-logind";
    if Path::new(daemon).exists() {
        let _ = Command::new(daemon).spawn();
    }
}

fn start_networkmanager() {
    let daemon = "/usr/bin/NetworkManager";
    if Path::new(daemon).exists() {
        let _ = Command::new(daemon).arg("--no-daemon").spawn();
    }
}

fn spawn_lightdm() -> Result<Option<Pid>> {
    if !Path::new("/usr/bin/lightdm").exists() { return Ok(None); }
    let child = Command::new("/usr/bin/lightdm")
        .arg("--debug")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .context("start LightDM")?;
    Ok(Some(Pid::from_raw(child.id() as i32)))
}

fn spawn_tty_shell() -> Result<Pid> {
    let tty = OpenOptions::new().read(true).write(true).open("/dev/tty1")
        .context("open /dev/tty1")?;
    let input = tty.try_clone()?;
    let output = tty.try_clone()?;
    let child = Command::new("/bin/bash").arg("-l")
        .stdin(Stdio::from(input)).stdout(Stdio::from(output)).stderr(Stdio::from(tty))
        .env("TERM", "linux").env("HOME", "/root")
        .spawn().context("start emergency login shell")?;
    Ok(Pid::from_raw(child.id() as i32))
}

fn supervise(shutdown: Arc<AtomicBool>) -> Result<()> {
    let mut service = match spawn_lightdm()? {
        Some(pid) => Some(pid),
        None => {
            eprintln!("myos-init: LightDM not installed; starting tty1 shell");
            Some(spawn_tty_shell()?)
        }
    };
    loop {
        if shutdown.load(Ordering::Relaxed) {
            if let Some(pid) = service { let _ = kill(pid, Signal::SIGTERM); }
            // PID 1 cannot return. Poweroff/reboot handling will be added with
            // the dedicated system-control interface.
            loop { thread::sleep(Duration::from_secs(60)); }
        }
        match waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::Exited(pid, _)) | Ok(WaitStatus::Signaled(pid, _, _)) => {
                if Some(pid) == service {
                    service = if Path::new("/usr/bin/lightdm").exists() {
                        spawn_lightdm()?
                    } else {
                        Some(spawn_tty_shell()?)
                    };
                }
            }
            Ok(WaitStatus::StillAlive) | Err(_) | Ok(_) => {}
        }
        thread::sleep(Duration::from_millis(150));
    }
}

fn main() -> Result<()> {
    std::env::set_var("PATH", "/usr/local/sbin:/usr/local/bin:/usr/bin:/usr/sbin:/sbin:/bin");
    std::env::set_var("HOME", "/root");
    if nix::unistd::getpid().as_raw() != 1 {
        eprintln!("warning: myos-init is intended to run as PID 1");
    }
    let shutdown = Arc::new(AtomicBool::new(false));
    flag::register(SIGTERM, Arc::clone(&shutdown))?;
    flag::register(SIGINT, Arc::clone(&shutdown))?;
    setup_filesystems()?;
    start_udev();
    start_dbus();
    start_logind();
    start_networkmanager();
    fs::create_dir_all("/root")?;
    fs::create_dir_all("/etc/skel")?;
    supervise(shutdown)
}
