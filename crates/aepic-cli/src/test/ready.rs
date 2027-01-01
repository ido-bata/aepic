use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

fn parse_ready(content: &str) -> Option<(&str, &str, &str, u32)> {
    let mut parts = content.strip_suffix('\n')?.split(' ');
    if parts.next()? != "ready" {
        return None;
    }
    let id = parts.next()?;
    let version = parts.next()?;
    let build = parts.next()?;
    let raw_pid = parts.next()?;
    if parts.next().is_some()
        || [id, version, build, raw_pid]
            .iter()
            .any(|token| token.is_empty() || token.chars().any(char::is_whitespace))
    {
        return None;
    }
    let pid: u32 = raw_pid.parse().ok()?;
    (pid > 0 && pid.to_string() == raw_pid).then_some((id, version, build, pid))
}

fn wait_for_marker(
    timeout: Duration,
    elapsed: impl Fn() -> Duration,
    mut read: impl FnMut() -> io::Result<String>,
    mut sleep: impl FnMut(Duration),
) -> Result<String, String> {
    while elapsed() < timeout {
        match read() {
            Ok(content) if elapsed() < timeout => return Ok(content),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("e2e ready marker read failed: {e}")),
        }
        let remaining = timeout.saturating_sub(elapsed());
        if remaining.is_zero() {
            break;
        }
        sleep(remaining.min(Duration::from_millis(500)));
    }
    Err(format!(
        "e2e plugin did not become ready within {}s\n       \
         AE may still be launching, showing a startup dialog, or running a non-e2e build",
        timeout.as_secs()
    ))
}

/// Checks that the ready marker names the expected plugin, build, and
/// already identified host. It does not establish process ownership.
pub(super) fn wait_ready(
    path: &Path,
    expected_id: &str,
    expected_build: &str,
    expected_pid: u32,
    timeout: Duration,
) -> Result<(), String> {
    let start = Instant::now();
    let content = wait_for_marker(
        timeout,
        || start.elapsed(),
        || std::fs::read_to_string(path),
        std::thread::sleep,
    )?;
    let Some((id, _version, build, pid)) = parse_ready(&content) else {
        return Err(format!(
            "e2e ready marker at {} is malformed: {:?}",
            path.display(),
            content
        ));
    };
    if id != expected_id {
        return Err(format!(
            "e2e plugin identity mismatch: expected `{expected_id}`, \
             ready marker reports `{id}` (wrong plugin or stale build?)"
        ));
    }
    if build != expected_build {
        return Err(format!(
            "e2e build mismatch: expected installed build `{expected_build}`, \
             ready marker reports `{build}` — AE is likely running a stale build"
        ));
    }
    if pid != expected_pid {
        return Err(format!(
            "e2e ownership mismatch: expected AE pid {expected_pid}, \
             but the ready marker reports pid {pid} — refusing to deliver commands"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    const MARKER: &str = "ready com.example.p 0.1.0 abc123 4242\n";

    #[test]
    fn parse_ready_requires_one_canonical_line() {
        assert_eq!(
            parse_ready(MARKER),
            Some(("com.example.p", "0.1.0", "abc123", 4242))
        );
        for malformed in [
            "",
            "ok whatever\n",
            "ready only-id\n",
            "ready id ver\n",
            "ready com.example.p 0.1.0 abc123\n",
            "ready com.example.p 0.1.0 abc123 4242",
            "ready com.example.p 0.1.0 abc123 4242\r\n",
            "ready com.example.p 0.1.0 abc123 4242\n\n",
            "ready com.example.p 0.1.0 abc123 4242\nok extra\n",
            "ready com.example.p 0.1.0 abc123 4242 extra\n",
            "ready com.example.p 0.1.0 abc123 4242 \n",
            "ready  com.example.p 0.1.0 abc123 4242\n",
            "ready com.example.p\t0.1.0 abc123 4242\n",
            "ready com.example.p 0.1.0\nabc123 4242\n",
            "ready com.example.p 0.1.0 abc123 +1\n",
            "ready com.example.p 0.1.0 abc123 0\n",
            "ready com.example.p 0.1.0 abc123 01\n",
            "ready com.example.p 0.1.0 abc123 -1\n",
            "ready com.example.p 0.1.0 abc123 1e4\n",
            "ready com.example.p 0.1.0 abc123 4294967296\n",
        ] {
            assert_eq!(parse_ready(malformed), None, "{malformed:?}");
        }
    }

    #[test]
    fn wait_ready_rejects_foreign_identity() {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
        fs::create_dir_all(&parent).unwrap();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = parent.join(format!("ready-fixture-{}-{nanos}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let ready = dir.join("x.ready");
        let wait =
            |build, pid| wait_ready(&ready, "com.example.p", build, pid, Duration::from_secs(1));
        fs::write(&ready, "ready com.other.plugin 0.1.0 h1 111\n").unwrap();
        let err = wait("h1", 111).unwrap_err();
        assert!(
            err.contains("identity mismatch") && err.contains("com.other.plugin"),
            "{err}"
        );
        fs::write(&ready, "garbage line\n").unwrap();
        assert!(wait("h1", 111).unwrap_err().contains("malformed"));
        fs::write(&ready, MARKER).unwrap();
        assert!(wait("abc123", 4242).is_ok());
        assert!(wait("deadbeef", 4242)
            .unwrap_err()
            .contains("build mismatch"));
        assert!(wait("abc123", 222)
            .unwrap_err()
            .contains("ownership mismatch"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn accepts_reads_completed_before_but_not_at_or_after_deadline() {
        for (read_duration, accepted) in [(499, true), (500, false), (501, false)] {
            let elapsed = Cell::new(Duration::ZERO);
            let reads = Cell::new(0);
            let result = wait_for_marker(
                Duration::from_millis(1500),
                || elapsed.get(),
                || {
                    reads.set(reads.get() + 1);
                    if reads.get() < 3 {
                        Err(io::ErrorKind::NotFound.into())
                    } else {
                        elapsed.set(elapsed.get() + Duration::from_millis(read_duration));
                        Ok(MARKER.into())
                    }
                },
                |sleep| {
                    assert_eq!(sleep, Duration::from_millis(500));
                    elapsed.set(elapsed.get() + sleep);
                },
            );
            assert_eq!(reads.get(), 3);
            if accepted {
                assert_eq!(result.unwrap(), MARKER);
            } else {
                assert!(result.unwrap_err().contains("did not become ready"));
            }
        }
    }

    #[test]
    fn missing_marker_clamps_final_sleep_and_does_not_read_after_deadline() {
        let elapsed = Cell::new(Duration::ZERO);
        let mut sleeps = Vec::new();
        let mut reads = Vec::new();
        let result = wait_for_marker(
            Duration::from_millis(1100),
            || elapsed.get(),
            || {
                reads.push(elapsed.get());
                Err(io::ErrorKind::NotFound.into())
            },
            |sleep| {
                sleeps.push(sleep);
                elapsed.set(elapsed.get() + sleep);
            },
        );
        assert!(result.unwrap_err().contains("did not become ready"));
        assert_eq!(reads, [0, 500, 1000].map(Duration::from_millis));
        assert_eq!(sleeps, [500, 500, 100].map(Duration::from_millis));
    }

    #[test]
    fn stops_immediately_on_non_missing_read_error() {
        let mut reads = 0;
        let result = wait_for_marker(
            Duration::from_secs(1),
            || Duration::ZERO,
            || {
                reads += 1;
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "blocked"))
            },
            |_| panic!("must not retry"),
        );
        assert_eq!(reads, 1);
        assert_eq!(result.unwrap_err(), "e2e ready marker read failed: blocked");
    }
}
