//! Starts the network helper, always confined. It parses packets of strangers, so the
//! server refuses to run with a helper that has more rights than it needs.
use super::*;

#[cfg(target_os = "macos")]
pub(super) fn command(root: &Path, host: &Path) -> Result<Command> {
    let root = root.canonicalize()?;
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command
        .arg("-D")
        .arg(format!(
            "HOST={}",
            host.to_str().ok_or("invalid helper path")?
        ))
        .arg("-D")
        .arg(format!(
            "ACCOUNTS={}",
            root.to_str().ok_or("invalid account path")?
        ))
        .arg("-p")
        .arg(include_str!("../../native/helper.sb"))
        .arg(host);
    Ok(command)
}
/// The helper confines itself, see `native/sandbox.h`. [`check`] makes sure it did.
#[cfg(target_os = "linux")]
pub(super) fn command(_: &Path, host: &Path) -> Result<Command> {
    let mut command = Command::new(host);
    command.current_dir("/");
    Ok(command)
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn command(_: &Path, _: &Path) -> Result<Command> {
    Err("the network helper cannot be confined on this system".into())
}

/// Asks the kernel, not the helper. An older one, or one built without the sandbox,
/// would otherwise serve players with all rights of this account.
#[cfg(target_os = "linux")]
pub(super) async fn check(child: &tokio::process::Child) -> Result<()> {
    let id = child.id().ok_or("the network helper has ended")?;
    // The filter is in place shortly after the port was reported.
    for _ in 0..100 {
        let status = std::fs::read_to_string(format!("/proc/{id}/status"))
            .map_err(|_| "the state of the network helper cannot be read")?;
        if is_confined(&status) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err("the network helper is not confined, build it from this revision".into())
}
#[cfg(not(target_os = "linux"))]
pub(super) async fn check(_: &tokio::process::Child) -> Result<()> {
    Ok(())
}

/// Reads `/proc/PID/status`: an ordinary user, no way to gain rights, a system call
/// filter and no capabilities.
#[cfg(any(target_os = "linux", test))]
fn is_confined(status: &str) -> bool {
    let field = |name: &str| {
        let mut lines = status.lines().filter_map(|line| line.strip_prefix(name));
        lines.next().map(str::trim)
    };
    let none = |name| field(name).is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b == b'0'));
    let users = field("Uid:").unwrap_or_default().split_whitespace();
    let ordinary = users.clone().count() == 4 && users.clone().all(|id| id != "0");
    ordinary
        && field("NoNewPrivs:") == Some("1")
        && field("Seccomp:") == Some("2")
        && ["CapInh:", "CapPrm:", "CapEff:", "CapAmb:"]
            .into_iter()
            .all(none)
}

/// Ends with a request to stop: Ctrl-C, or SIGTERM from a service manager.
pub(super) async fn stop_requested() -> Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result?,
        _ = terminate.recv() => {}
    }
    Ok(())
}

/// Binds the control socket. One left behind by a crash is replaced, but only if
/// nobody listens on it.
pub(super) fn bind_control(path: &Path) -> Result<UnixListener> {
    use std::os::unix::{fs::FileTypeExt, net::UnixStream};
    if let Ok(found) = std::fs::symlink_metadata(path) {
        let refused = |e: &io::Error| e.kind() == io::ErrorKind::ConnectionRefused;
        if !found.file_type().is_socket() || !UnixStream::connect(path).is_err_and(|e| refused(&e))
        {
            return Err("the control socket is in use".into());
        }
        std::fs::remove_file(path)?;
        eprintln!("qa replaced the control socket of a server that is gone");
    }
    Ok(UnixListener::bind(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str =
        "Name:\tenet_host\nUid:\t1000\t1000\t1000\t1000\nCapInh:\t0000000000000000\n\
        CapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t000001ffffffffff\n\
        CapAmb:\t0000000000000000\nNoNewPrivs:\t1\nSeccomp:\t2\nSeccomp_filters:\t1\n";

    #[test]
    fn anything_less_than_full_confinement_is_refused() {
        assert!(is_confined(GOOD));
        assert!(!is_confined(""));
        for (from, to) in [
            ("Uid:\t1000\t1000", "Uid:\t1000\t0"),
            ("NoNewPrivs:\t1", "NoNewPrivs:\t0"),
            ("Seccomp:\t2", "Seccomp:\t0"),
            ("Seccomp:\t2", "Seccomp:\t1"),
            ("CapEff:\t0000000000000000", "CapEff:\t0000000000000400"),
            ("CapAmb:\t0000000000000000", "CapAmb:\t0000000000000400"),
            ("CapPrm:\t0000000000000000\n", ""),
        ] {
            let status = GOOD.replacen(from, to, 1);
            assert!(
                status != GOOD && !is_confined(&status),
                "{from:?} to {to:?}"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn an_ordinary_process_is_not_accepted_as_helper() -> Result<()> {
        let mut child = Command::new("sleep").arg("30").kill_on_drop(true).spawn()?;
        assert!(check(&child).await.is_err());
        child.kill().await?;
        assert!(check(&child).await.is_err(), "nor one that has ended");
        Ok(())
    }

    #[tokio::test]
    async fn only_an_abandoned_control_socket_is_replaced() -> Result<()> {
        let dir = Path::new("/tmp")
            .canonicalize()?
            .join(format!("kelp-bind-{}", accounts::random_id()?.get()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("control.sock");
        let first = bind_control(&path)?;
        assert!(bind_control(&path).is_err(), "still in use");
        // As after a crash: the file stays, nobody listens.
        drop(first);
        assert!(path.exists());
        drop(bind_control(&path)?);
        std::fs::remove_file(&path)?;
        std::fs::write(&path, "something else")?;
        assert!(bind_control(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path)?, "something else");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
