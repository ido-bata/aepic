use std::io;
use std::process::{Command, ExitStatus, Output};
use std::time::Instant;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::{Child, Stdio};
    use std::time::Duration;

    const POLL: Duration = Duration::from_millis(10);
    const REAP: Duration = Duration::from_secs(2);
    const LIMIT: usize = 1024 * 1024;

    fn before_deadline(until: Instant) -> io::Result<()> {
        if Instant::now() < until {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::TimedOut, "deadline expired"))
        }
    }

    fn pause(until: Instant) {
        std::thread::sleep(until.saturating_duration_since(Instant::now()).min(POLL));
    }

    fn run<T>(
        cmd: &mut Command,
        until: Instant,
        capture: Option<(OwnedFd, OwnedFd)>,
        mut complete: impl FnMut(Option<ExitStatus>) -> io::Result<Option<T>>,
    ) -> io::Result<T> {
        let name = cmd.get_program().to_string_lossy().into_owned();
        let capturing = capture.is_some();
        if let Some((out, err)) = capture {
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        } else {
            cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
        }
        let spawn = before_deadline(until).and_then(|()| cmd.spawn());
        if capturing {
            cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
        }
        let mut child = spawn.map_err(|e| {
            io::Error::new(e.kind(), format!("{name}: no direct child started: {e}"))
        })?;
        let mut reaped = None;
        let run = (|| loop {
            before_deadline(until)?;
            if reaped.is_none() {
                reaped = child.try_wait()?;
            }
            if let Some(result) = complete(reaped)? {
                before_deadline(until)?;
                return Ok(result);
            }
            pause(until);
        })();
        run.map_err(|e: io::Error| {
            let disposition = if reaped.is_some() {
                "direct child reaped".into()
            } else {
                stop(&mut child)
            };
            io::Error::new(e.kind(), format!("{name}: {e}; {disposition}"))
        })
    }

    fn stop(child: &mut Child) -> String {
        let until = Instant::now() + REAP;
        match child.try_wait() {
            Ok(Some(_)) => return "direct child reaped".into(),
            Ok(None) => {}
            Err(e) => return format!("direct child reap unconfirmed: {e}"),
        }
        let kill = child.kill();
        while Instant::now() < until {
            match child.try_wait() {
                Ok(Some(_)) => return "direct child reaped".into(),
                Ok(None) => pause(until),
                Err(e) => return format!("direct child reap unconfirmed: {e}"),
            }
        }
        format!("direct child reap unconfirmed (kill: {kill:?})")
    }

    pub(super) fn status(cmd: &mut Command, until: Instant) -> io::Result<ExitStatus> {
        run(cmd, until, None, Ok)
    }

    struct Reader {
        stream: UnixStream,
        bytes: Vec<u8>,
        eof: bool,
    }

    impl Reader {
        fn pair() -> io::Result<(Self, OwnedFd)> {
            let (stream, writer) = UnixStream::pair()?;
            stream.set_nonblocking(true)?;
            Ok((
                Self {
                    stream,
                    bytes: Vec::new(),
                    eof: false,
                },
                writer.into(),
            ))
        }

        fn drain(&mut self) -> io::Result<()> {
            if !self.eof {
                let mut chunk = [0; 16384];
                match self.stream.read(&mut chunk) {
                    Ok(0) => self.eof = true,
                    Ok(n) if self.bytes.len() + n <= LIMIT => self.bytes.extend(&chunk[..n]),
                    Ok(_) => return Err(io::Error::other("captured stream exceeds 1 MiB")),
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        }
    }

    pub(super) fn output(cmd: &mut Command, until: Instant) -> io::Result<Output> {
        let (mut out, stdout) = Reader::pair()?;
        let (mut err, stderr) = Reader::pair()?;
        run(cmd, until, Some((stdout, stderr)), |status| {
            out.drain()?;
            err.drain()?;
            Ok(status.filter(|_| out.eof && err.eof).map(|status| Output {
                status,
                stdout: std::mem::take(&mut out.bytes),
                stderr: std::mem::take(&mut err.bytes),
            }))
        })
    }
}

pub(super) fn status(cmd: &mut Command, until: Instant) -> io::Result<ExitStatus> {
    #[cfg(unix)]
    return unix::status(cmd, until);
    #[cfg(not(unix))]
    {
        let _ = (cmd, until);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "bounded children require Unix",
        ))
    }
}

pub(super) fn output(cmd: &mut Command, until: Instant) -> io::Result<Output> {
    #[cfg(unix)]
    return unix::output(cmd, until);
    #[cfg(not(unix))]
    {
        let _ = (cmd, until);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "bounded children require Unix",
        ))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    fn timeout(err: io::Error, start: Instant) {
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(err.to_string().contains("direct child reaped"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(2));
        println!("bounded: {:.0?}; {err}", start.elapsed());
    }

    #[test]
    fn synchronous_status_waits_but_bounded_status_reaps() {
        let start = Instant::now();
        assert!(Command::new("/bin/sleep")
            .arg("0.4")
            .status()
            .unwrap()
            .success());
        assert!(start.elapsed() >= Duration::from_millis(350));
        println!("synchronous status: {:.0?}", start.elapsed());
        let start = Instant::now();
        timeout(
            status(
                Command::new("/bin/sleep").arg("0.4"),
                start + Duration::from_millis(80),
            )
            .unwrap_err(),
            start,
        );
    }

    #[test]
    fn bounded_status_accepts_a_successful_child_before_deadline() {
        let result = status(
            &mut Command::new("/usr/bin/true"),
            Instant::now() + Duration::from_secs(2),
        );
        assert!(result.unwrap().success());
    }

    #[test]
    fn rejects_delayed_output_and_inherited_writer() {
        use std::io::Read;
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        use std::process::Stdio;

        for script in ["sleep 0.4; printf late", "(sleep 0.4) & exit 0"] {
            let start = Instant::now();
            let old = Command::new("/bin/sh")
                .args(["-c", script])
                .output()
                .unwrap();
            assert!(old.status.success());
            assert!(start.elapsed() >= Duration::from_millis(350));
            println!("synchronous output: {:.0?}", start.elapsed());
            let (mut witness, inherited) = UnixStream::pair().unwrap();
            witness
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut cmd = Command::new("/bin/sh");
            cmd.arg("-c")
                .arg(format!("exec 3<&0; {script}"))
                .stdin(Stdio::from(OwnedFd::from(inherited)));
            let start = Instant::now();
            timeout(
                output(&mut cmd, start + Duration::from_millis(80)).unwrap_err(),
                start,
            );
            // FD 3 survives shell background stdin redirection and closes when the fixture exits.
            cmd.stdin(Stdio::null());
            assert_eq!(witness.read(&mut [0]).unwrap(), 0);
            println!("fixture witness closed: {:.0?}", start.elapsed());
        }
    }

    #[test]
    fn captures_both_streams_and_refuses_an_already_expired_spawn() {
        let cmd = &mut Command::new("/bin/sh");
        cmd.args(["-c", "printf first; printf second >&2"]);
        let error = output(cmd, Instant::now()).unwrap_err();
        assert!(error.to_string().contains("no direct child started"));
        let out = output(cmd, Instant::now() + Duration::from_secs(2)).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"first");
        assert_eq!(out.stderr, b"second");
    }

    #[test]
    fn oversized_capture_fails_and_reaps_the_direct_child() {
        let e = output(
            Command::new("/bin/dd").args(["if=/dev/zero", "bs=65536", "count=17"]),
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap_err();
        assert!(
            e.to_string().contains("captured stream exceeds 1 MiB"),
            "{e}"
        );
        assert!(e.to_string().contains("direct child reaped"), "{e}");
    }
}
