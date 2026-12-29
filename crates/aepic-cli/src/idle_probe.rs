use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const PING: &[u8] = b"invoke ping\n";
const PONG: &[u8] = b"ok {\"pong\":true}\n";
const POLL_INTERVAL: Duration = Duration::from_millis(200);

pub(crate) fn start_smoke(
    trigger: &Path,
    result: &Path,
    timeout: Duration,
    verify_owner: impl FnOnce() -> bool,
    smoke: impl FnOnce() -> bool,
) -> Result<bool, String> {
    wait_pong(trigger, result, timeout)?;
    handoff_to_smoke(result)?;
    if !verify_owner() {
        return Err("could not verify AE ownership before smoke".into());
    }
    absent(trigger)?;
    absent(result)?;
    Ok(smoke())
}

fn scan_pong(bytes: &[u8]) -> Result<bool, String> {
    if bytes == PONG {
        Ok(true)
    } else if PONG.starts_with(bytes) {
        Ok(false)
    } else {
        Err("e2e ping rejected: expected exactly one complete pong".into())
    }
}

fn absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(format!("unexpected channel entry {}", path.display())),
        Err(e) => Err(format!(
            "cannot inspect channel entry {}: {e}",
            path.display()
        )),
    }
}

fn read_result(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read(path)
            .map(Some)
            .map_err(|e| format!("cannot read ping result {}: {e}", path.display())),
        Ok(_) => Err(format!(
            "ping result is not a regular file: {}",
            path.display()
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!(
            "cannot inspect ping result {}: {e}",
            path.display()
        )),
    }
}

fn wait_pong(trigger: &Path, result: &Path, timeout: Duration) -> Result<(), String> {
    absent(result)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(trigger)
        .map_err(|e| format!("cannot create e2e ping trigger {}: {e}", trigger.display()))?;
    file.write_all(PING)
        .map_err(|e| format!("cannot write e2e ping trigger {}: {e}", trigger.display()))?;
    drop(file);

    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(bytes) = read_result(result)? {
            if scan_pong(&bytes)? && started.elapsed() < timeout {
                return Ok(());
            }
        }
        std::thread::sleep(timeout.saturating_sub(started.elapsed()).min(POLL_INTERVAL));
    }
    Err(format!(
        "e2e plugin marked ready but did not answer a no-op ping within {timeout:?} — \
         the AEGP idle hook is not draining commands (startup dialog or modal blocking?)"
    ))
}

fn handoff_to_smoke(result: &Path) -> Result<(), String> {
    handoff_with(result, |path| fs::remove_file(path))
}

fn handoff_with(result: &Path, remove: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), String> {
    if read_result(result)?.as_deref() != Some(PONG) {
        return Err(format!(
            "ping result missing or changed before handoff: {}",
            result.display()
        ));
    }
    remove(result).map_err(|e| format!("cannot clear ping result {}: {e}", result.display()))?;
    absent(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    const RESPONDER_TIMEOUT: Duration = Duration::from_secs(3);
    const SHORT_TIMEOUT: Duration = Duration::from_millis(400);

    struct Fixture {
        dir: PathBuf,
        trigger: PathBuf,
        result: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let parent = Path::new(option_env!("CARGO_MANIFEST_DIR").unwrap_or("crates/aepic-cli"))
                .join("../../.tmp");
            fs::create_dir_all(&parent).unwrap();
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(
                "idle-probe-{}-{nanos}-{serial}",
                std::process::id()
            ));
            fs::create_dir(&dir).unwrap();
            Self {
                trigger: dir.join("fixture.trigger"),
                result: dir.join("fixture.trigger.result"),
                dir,
            }
        }

        fn drain_ping(&self) {
            let start = Instant::now();
            while start.elapsed() < RESPONDER_TIMEOUT {
                match fs::read(&self.trigger) {
                    Ok(bytes) if bytes == PING => {
                        fs::remove_file(&self.trigger).unwrap();
                        return;
                    }
                    Ok(bytes) if PING.starts_with(&bytes) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    other => panic!("invalid trigger: {other:?}"),
                }
                thread::sleep(Duration::from_millis(2));
            }
            panic!("fake responder did not receive a complete ping");
        }

        fn with_response<T>(
            &self,
            respond: impl FnOnce(&Path) + Send,
            run: impl FnOnce() -> T,
        ) -> T {
            thread::scope(|scope| {
                let responder = scope.spawn(|| {
                    self.drain_ping();
                    respond(&self.result);
                });
                let result = run();
                responder.join().unwrap();
                result
            })
        }

        fn start(
            &self,
            timeout: Duration,
            owner: impl FnOnce() -> bool,
            starts: &Cell<u32>,
        ) -> Result<bool, String> {
            start_smoke(&self.trigger, &self.result, timeout, owner, || {
                starts.set(starts.get() + 1);
                true
            })
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn scan_accepts_only_complete_pong_or_its_prefix() {
        for length in 0..PONG.len() {
            assert_eq!(scan_pong(&PONG[..length]), Ok(false));
        }
        assert_eq!(scan_pong(PONG), Ok(true));
        for wrong in [
            b"ok\n".as_slice(),
            b"ok {\"pong\":false}\n",
            b"ok {\"other\":true}\n",
            b"err no executor\n",
            b"noise\nok {\"pong\":true}\n",
            b"ok {\"pong\":true}\nok {\"pong\":true}\n",
            b"ok {\"pong\":true}\npartial",
        ] {
            assert!(scan_pong(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn split_pong_hands_off_an_empty_channel_once() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let run = f.with_response(
            |result| {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(result)
                    .unwrap();
                let (first, last) = PONG.split_at(PONG.len() - 1);
                file.write_all(first).unwrap();
                thread::yield_now();
                file.write_all(last).unwrap();
            },
            || {
                start_smoke(
                    &f.trigger,
                    &f.result,
                    RESPONDER_TIMEOUT,
                    || true,
                    || {
                        starts.set(starts.get() + 1);
                        absent(&f.result).unwrap();
                        OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&f.trigger)
                            .unwrap()
                            .write_all(b"invoke session_begin\n")
                            .unwrap();
                        assert_eq!(fs::read(&f.trigger).unwrap(), b"invoke session_begin\n");
                        fs::remove_file(&f.trigger).unwrap();
                        let response = b"ok {\"session\":\"begun\"}\n";
                        OpenOptions::new()
                            .create_new(true)
                            .write(true)
                            .open(&f.result)
                            .unwrap()
                            .write_all(response)
                            .unwrap();
                        assert_eq!(fs::read(&f.result).unwrap(), response);
                        true
                    },
                )
            },
        );
        assert_eq!(run, Ok(true));
        assert_eq!(starts.get(), 1);
    }

    #[test]
    fn bad_responses_do_not_start_smoke() {
        for response in [
            b"ok\n".as_slice(),
            b"ok {\"pong\":false}\n",
            b"ok {\"pong\":true}\nextra",
            b"ok {\"pong\":true}\nok {\"pong\":true}\n",
        ] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let run = f.with_response(
                |result| fs::write(result, response).unwrap(),
                || f.start(RESPONDER_TIMEOUT, || true, &starts),
            );
            assert!(run.unwrap_err().contains("ping rejected"), "{response:?}");
            assert_eq!(starts.get(), 0);
            assert_eq!(fs::read(&f.result).unwrap(), response);
        }
    }

    #[test]
    fn preexisting_result_or_trigger_is_not_overwritten() {
        for stale_result in [true, false] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let (existing, absent_path) = if stale_result {
                (&f.result, &f.trigger)
            } else {
                (&f.trigger, &f.result)
            };
            fs::write(existing, PONG).unwrap();
            assert!(f.start(RESPONDER_TIMEOUT, || true, &starts).is_err());
            assert_eq!(starts.get(), 0);
            assert_eq!(fs::read(existing).unwrap(), PONG);
            assert!(absent(absent_path).is_ok());
        }
    }

    #[test]
    fn silence_or_partial_reply_times_out() {
        for response in [None, Some(&PONG[..PONG.len() - 1])] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let start = Instant::now();
            let run = f.with_response(
                |result| {
                    if let Some(bytes) = response {
                        fs::write(result, bytes).unwrap();
                    }
                },
                || f.start(SHORT_TIMEOUT, || true, &starts),
            );
            assert!(run
                .unwrap_err()
                .contains("AEGP idle hook is not draining commands"));
            assert!(start.elapsed() >= SHORT_TIMEOUT);
            assert_eq!(starts.get(), 0);
        }
    }

    #[test]
    fn complete_pong_after_timeout_does_not_start_smoke() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let (timed_out, after_timeout) = mpsc::channel();
        let run = f.with_response(
            move |result| {
                after_timeout.recv_timeout(RESPONDER_TIMEOUT).unwrap();
                fs::write(result, PONG).unwrap();
            },
            || {
                let run = f.start(SHORT_TIMEOUT, || true, &starts);
                timed_out.send(()).unwrap();
                run
            },
        );
        assert!(run.unwrap_err().contains("did not answer"));
        assert_eq!(starts.get(), 0);
        assert_eq!(fs::read(&f.result).unwrap(), PONG);
    }

    #[test]
    fn lost_ownership_does_not_start_smoke() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let run = f.with_response(
            |result| fs::write(result, PONG).unwrap(),
            || f.start(RESPONDER_TIMEOUT, || false, &starts),
        );
        assert!(run.unwrap_err().contains("could not verify AE ownership"));
        assert_eq!(starts.get(), 0);
    }

    #[test]
    fn channel_entries_during_final_owner_check_prevent_smoke() {
        for is_trigger in [false, true] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let contaminated = if is_trigger { &f.trigger } else { &f.result };
            let run = f.with_response(
                |result| fs::write(result, PONG).unwrap(),
                || {
                    f.start(
                        RESPONDER_TIMEOUT,
                        || {
                            fs::write(contaminated, b"late entry").unwrap();
                            true
                        },
                        &starts,
                    )
                },
            );
            assert!(run.unwrap_err().contains("unexpected channel entry"));
            assert_eq!(starts.get(), 0);
            assert_eq!(fs::read(contaminated).unwrap(), b"late entry");
        }
    }

    #[test]
    fn handoff_rejects_missing_changed_or_nonregular_result() {
        let f = Fixture::new();
        assert!(handoff_to_smoke(&f.result)
            .unwrap_err()
            .contains("missing or changed"));
        fs::write(&f.result, b"ok\n").unwrap();
        assert!(handoff_to_smoke(&f.result)
            .unwrap_err()
            .contains("missing or changed"));
        assert_eq!(fs::read(&f.result).unwrap(), b"ok\n");
        fs::remove_file(&f.result).unwrap();
        fs::create_dir(&f.result).unwrap();
        assert!(handoff_to_smoke(&f.result)
            .unwrap_err()
            .contains("not a regular file"));
        assert!(f.result.is_dir());
    }

    #[test]
    fn handoff_requires_successful_removal_and_verified_absence() {
        let f = Fixture::new();
        fs::write(&f.result, PONG).unwrap();
        let fail_remove = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        let error = handoff_with(&f.result, fail_remove).unwrap_err();
        assert!(error.contains("cannot clear ping result"), "{error}");
        let error = handoff_with(&f.result, |_| Ok(())).unwrap_err();
        assert!(error.contains("unexpected channel entry"), "{error}");
        assert_eq!(fs::read(&f.result).unwrap(), PONG);
    }

    #[test]
    fn responder_directory_is_not_read_as_result() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let run = f.with_response(
            |result| fs::create_dir(result).unwrap(),
            || f.start(RESPONDER_TIMEOUT, || true, &starts),
        );
        assert!(run.unwrap_err().contains("not a regular file"));
        assert_eq!(starts.get(), 0);
    }
}
