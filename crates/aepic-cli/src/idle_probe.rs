use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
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
    start_with(
        trigger,
        result,
        timeout,
        std::thread::sleep,
        |src, dst| fs::rename(src, dst),
        verify_owner,
        smoke,
    )
}

pub(crate) fn start_with(
    trigger: &Path,
    result: &Path,
    timeout: Duration,
    mut poll_wait: impl FnMut(Duration),
    detach: impl FnOnce(&Path, &Path) -> io::Result<()>,
    verify_owner: impl FnOnce() -> bool,
    smoke: impl FnOnce() -> bool,
) -> Result<bool, String> {
    let mut pong = wait_pong(trigger, result, timeout, &mut poll_wait)?;
    handoff_with(result, &mut pong, detach)?;
    if !verify_owner() {
        return Err("could not verify AE ownership before smoke".into());
    }
    verify_unlinked_pong(&mut pong)?;
    absent(trigger)?;
    absent(result)?;
    Ok(smoke())
}

fn is_complete_pong(bytes: &[u8]) -> Result<bool, String> {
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

fn open_result(path: &Path) -> Result<Option<File>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "cannot inspect ping result {}: {e}",
                path.display()
            ))
        }
    };
    if !meta.is_file() {
        return Err(format!(
            "ping result is not a regular file: {}",
            path.display()
        ));
    }
    let inspect_error = |e| format!("cannot open ping result {}: {e}", path.display());
    let file = File::open(path).map_err(inspect_error)?;
    let opened = file.metadata().map_err(inspect_error)?;
    if !opened.is_file() {
        return Err(format!(
            "ping result is not a regular file: {}",
            path.display()
        ));
    }
    #[cfg(unix)]
    if (meta.dev(), meta.ino()) != (opened.dev(), opened.ino()) {
        return Err(format!(
            "ping result changed while opening: {}",
            path.display()
        ));
    }
    Ok(Some(file))
}

fn read_pong_bytes(file: &mut File) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(PONG.len() + 1);
    file.take((PONG.len() + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read ping result: {e}"))?;
    Ok(bytes)
}

fn wait_pong(
    trigger: &Path,
    result: &Path,
    timeout: Duration,
    mut poll_wait: impl FnMut(Duration),
) -> Result<File, String> {
    let started = Instant::now();
    absent(result)?;
    if started.elapsed() >= timeout {
        return Err("e2e ping budget exhausted before sending".into());
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(trigger)
        .map_err(|e| format!("cannot create e2e ping trigger {}: {e}", trigger.display()))?;
    file.write_all(PING)
        .map_err(|e| format!("cannot write e2e ping trigger {}: {e}", trigger.display()))?;
    drop(file);

    let mut pinned = None;
    let mut observed_len = 0;
    while started.elapsed() < timeout {
        if pinned.is_none() {
            pinned = open_result(result)?;
        }
        if let Some(mut file) = pinned.take() {
            absent(trigger)?;
            verify_entry(result, &file)?;
            file.rewind()
                .map_err(|e| format!("cannot rewind ping result: {e}"))?;
            let bytes = read_pong_bytes(&mut file)?;
            if bytes.len() < observed_len {
                return Err("ping result shrank before completion".into());
            }
            observed_len = bytes.len();
            if is_complete_pong(&bytes)? && started.elapsed() < timeout {
                return Ok(file);
            }
            pinned = Some(file);
        }
        poll_wait(timeout.saturating_sub(started.elapsed()).min(POLL_INTERVAL));
    }
    Err(format!(
        "e2e plugin marked ready but did not answer a no-op ping within {timeout:?} — \
         the AEGP idle hook is not draining commands (startup dialog or modal blocking?)"
    ))
}

fn verify_pong(file: &mut File) -> Result<(), String> {
    file.rewind()
        .map_err(|e| format!("cannot rewind ping result: {e}"))?;
    if read_pong_bytes(file)? != PONG {
        return Err("ping result changed during handoff".into());
    }
    Ok(())
}

fn verify_unlinked_pong(file: &mut File) -> Result<(), String> {
    verify_pong(file)?;
    #[cfg(unix)]
    if file
        .metadata()
        .map_err(|e| format!("cannot inspect removed ping result: {e}"))?
        .nlink()
        != 0
    {
        return Err("original ping result is still linked after removal".into());
    }
    Ok(())
}

fn verify_entry(path: &Path, file: &File) -> Result<(), String> {
    let entry = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot inspect ping result {}: {e}", path.display()))?;
    let pinned = file
        .metadata()
        .map_err(|e| format!("cannot inspect pinned ping result: {e}"))?;
    if !entry.is_file() || !pinned.is_file() {
        return Err(format!(
            "ping result is not a regular file: {}",
            path.display()
        ));
    }
    #[cfg(unix)]
    if (entry.dev(), entry.ino()) != (pinned.dev(), pinned.ino()) {
        return Err(format!("ping result identity changed: {}", path.display()));
    }
    Ok(())
}

fn handoff_with(
    result: &Path,
    file: &mut File,
    detach: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), String> {
    verify_pong(file)?;
    verify_entry(result, file)?;
    let dir = result.with_extension("handoff");
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder.create(&dir).map_err(|e| {
        format!(
            "cannot create ping handoff directory {}: {e}",
            dir.display()
        )
    })?;
    let retired = dir.join("pong");
    detach(result, &retired).map_err(|e| {
        format!(
            "cannot detach ping result {} to {}: {e}",
            result.display(),
            retired.display()
        )
    })?;
    verify_entry(&retired, file)?;
    verify_pong(file)?;
    absent(result)?;
    fs::remove_file(&retired).map_err(|e| {
        format!(
            "cannot remove detached ping result {}: {e}",
            retired.display()
        )
    })?;
    fs::remove_dir(&dir).map_err(|e| {
        format!(
            "cannot remove ping handoff directory {}: {e}",
            dir.display()
        )
    })?;
    verify_unlinked_pong(file)?;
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
            assert_eq!(is_complete_pong(&PONG[..length]), Ok(false));
        }
        assert_eq!(is_complete_pong(PONG), Ok(true));
        for wrong in [
            b"ok\n".as_slice(),
            b"ok {\"pong\":false}\n",
            b"ok {\"other\":true}\n",
            b"err no executor\n",
            b"noise\nok {\"pong\":true}\n",
            b"ok {\"pong\":true}\nok {\"pong\":true}\n",
            b"ok {\"pong\":true}\npartial",
        ] {
            assert!(is_complete_pong(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn exhausted_budget_does_not_publish_ping() {
        let f = Fixture::new();
        assert!(start_with(
            &f.trigger,
            &f.result,
            Duration::ZERO,
            |_| panic!("must not poll"),
            |_, _| panic!("must not detach"),
            || panic!("must not verify"),
            || panic!("must not start smoke")
        )
        .is_err());
        assert!(absent(&f.trigger).is_ok());
    }

    #[test]
    fn split_and_delayed_pong_hand_off_once() {
        for split in [true, false] {
            let f = Fixture::new();
            let mut polls = 0;
            let starts = Cell::new(0);
            let run = start_with(
                &f.trigger,
                &f.result,
                RESPONDER_TIMEOUT,
                |_| {
                    polls += 1;
                    match (split, polls) {
                        (true, 1) => {
                            f.drain_ping();
                            fs::write(&f.result, &PONG[..PONG.len() - 1]).unwrap();
                        }
                        (true, 2) => {
                            OpenOptions::new()
                                .append(true)
                                .open(&f.result)
                                .unwrap()
                                .write_all(b"\n")
                                .unwrap();
                        }
                        (false, 1 | 2) => assert!(absent(&f.result).is_ok()),
                        (false, 3) => {
                            f.drain_ping();
                            fs::write(&f.result, PONG).unwrap();
                        }
                        _ => panic!("unexpected poll {polls}"),
                    }
                },
                |src, dst| fs::rename(src, dst),
                || true,
                || {
                    starts.set(starts.get() + 1);
                    assert!(absent(&f.trigger).is_ok());
                    assert!(absent(&f.result).is_ok());
                    assert!(absent(&f.result.with_extension("handoff")).is_ok());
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
            );
            assert_eq!(run, Ok(true));
            assert_eq!(starts.get(), 1);
            assert_eq!(polls, if split { 2 } else { 3 });
        }
    }

    #[test]
    fn partial_pong_must_remain_and_grow_after_trigger_is_drained() {
        for case in ["missing", "replace", "shrink", "early"] {
            let f = Fixture::new();
            let mut polls = 0;
            let mut starts = 0;
            let run = start_with(
                &f.trigger,
                &f.result,
                RESPONDER_TIMEOUT,
                |_| {
                    polls += 1;
                    match polls {
                        1 => {
                            if case == "early" {
                                assert_eq!(fs::read(&f.trigger).unwrap(), PING);
                            } else {
                                f.drain_ping();
                            }
                            fs::write(&f.result, &PONG[..8]).unwrap();
                        }
                        2 => match case {
                            "missing" => fs::remove_file(&f.result).unwrap(),
                            "replace" => {
                                fs::rename(&f.result, f.result.with_file_name("prior")).unwrap();
                                fs::write(&f.result, PONG).unwrap();
                            }
                            "shrink" => fs::write(&f.result, &PONG[..2]).unwrap(),
                            "early" => {
                                f.drain_ping();
                                OpenOptions::new()
                                    .append(true)
                                    .open(&f.result)
                                    .unwrap()
                                    .write_all(&PONG[8..])
                                    .unwrap();
                            }
                            _ => unreachable!(),
                        },
                        3 => fs::write(&f.result, PONG).unwrap(),
                        _ => panic!("unexpected poll {polls} for {case}"),
                    }
                },
                |src, dst| fs::rename(src, dst),
                || true,
                || {
                    starts += 1;
                    true
                },
            );
            assert!(run.is_err(), "{case}: {run:?}");
            assert_eq!(starts, 0, "{case}");
            assert_eq!(polls, if case == "early" { 1 } else { 2 }, "{case}");
        }
    }

    fn start_with_detach(
        f: &Fixture,
        detach: impl FnOnce(&Path, &Path) -> io::Result<()>,
        verify_owner: impl FnOnce() -> bool,
        starts: &Cell<u32>,
    ) -> Result<bool, String> {
        start_with(
            &f.trigger,
            &f.result,
            RESPONDER_TIMEOUT,
            |_| {
                f.drain_ping();
                fs::write(&f.result, PONG).unwrap();
            },
            detach,
            verify_owner,
            || {
                starts.set(starts.get() + 1);
                true
            },
        )
    }

    #[test]
    fn smoke_does_not_start_when_detach_fails_or_result_disappears() {
        for disappeared in [false, true] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let run = start_with_detach(
                &f,
                |src, dst| {
                    if !disappeared {
                        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                    }
                    fs::remove_file(src)?;
                    fs::rename(src, dst)
                },
                || true,
                &starts,
            );
            assert!(run.unwrap_err().contains("cannot detach ping result"));
            assert_eq!(starts.get(), 0);
            assert_eq!(f.result.exists(), !disappeared);
        }
    }

    #[test]
    fn smoke_does_not_start_when_a_reply_is_appended_during_detach() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let run = start_with_detach(
            &f,
            |src, dst| {
                OpenOptions::new().append(true).open(src)?.write_all(PONG)?;
                fs::rename(src, dst)
            },
            || true,
            &starts,
        );
        assert!(run
            .unwrap_err()
            .contains("ping result changed during handoff"));
        assert_eq!(starts.get(), 0);
        assert_eq!(
            fs::read(f.result.with_extension("handoff").join("pong")).unwrap(),
            [PONG, PONG].concat()
        );
    }

    #[cfg(unix)]
    #[test]
    fn smoke_does_not_start_when_an_identical_replacement_is_detached() {
        for remove_original in [false, true] {
            let f = Fixture::new();
            let starts = Cell::new(0);
            let moved = f.dir.join("moved");
            let run = start_with_detach(
                &f,
                |src, dst| {
                    if remove_original {
                        fs::remove_file(src)?;
                    } else {
                        fs::rename(src, &moved)?;
                    }
                    fs::write(src, PONG)?;
                    fs::rename(src, dst)
                },
                || true,
                &starts,
            );
            assert!(run.unwrap_err().contains("ping result identity changed"));
            assert_eq!(starts.get(), 0);
            assert_eq!(
                fs::read(f.result.with_extension("handoff").join("pong")).unwrap(),
                PONG
            );
            if !remove_original {
                assert_eq!(fs::read(moved).unwrap(), PONG);
            }
        }
    }

    #[test]
    fn smoke_does_not_start_when_handoff_directory_cannot_be_removed() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let foreign = f.result.with_extension("handoff").join("foreign");
        let run = start_with_detach(
            &f,
            |src, dst| {
                fs::rename(src, dst)?;
                fs::write(&foreign, b"keep")
            },
            || true,
            &starts,
        );
        assert!(run
            .unwrap_err()
            .contains("cannot remove ping handoff directory"));
        assert_eq!(starts.get(), 0);
        assert_eq!(fs::read(foreign).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn smoke_does_not_start_when_an_open_writer_appends_after_removal() {
        let f = Fixture::new();
        let starts = Cell::new(0);
        let writer = std::cell::RefCell::new(None::<File>);
        let run = start_with_detach(
            &f,
            |src, dst| {
                writer.replace(Some(OpenOptions::new().append(true).open(src)?));
                fs::rename(src, dst)
            },
            || {
                writer
                    .borrow_mut()
                    .as_mut()
                    .unwrap()
                    .write_all(PONG)
                    .unwrap();
                true
            },
            &starts,
        );
        assert!(run
            .unwrap_err()
            .contains("ping result changed during handoff"));
        assert_eq!(starts.get(), 0);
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
    fn handoff_rejects_missing_pinned_result() {
        let f = Fixture::new();
        fs::write(&f.result, PONG).unwrap();
        let mut pinned = File::open(&f.result).unwrap();
        fs::remove_file(&f.result).unwrap();
        let error =
            handoff_with(&f.result, &mut pinned, |_, _| panic!("must not detach")).unwrap_err();
        assert!(error.contains("cannot inspect ping result"), "{error}");
    }

    #[test]
    fn handoff_rejects_changed_pinned_result() {
        let f = Fixture::new();
        fs::write(&f.result, PONG).unwrap();
        let mut pinned = File::open(&f.result).unwrap();
        fs::write(&f.result, b"ok\n").unwrap();
        let error =
            handoff_with(&f.result, &mut pinned, |_, _| panic!("must not detach")).unwrap_err();
        assert!(error.contains("changed during handoff"), "{error}");
        assert_eq!(fs::read(&f.result).unwrap(), b"ok\n");
    }

    #[test]
    fn handoff_rejects_nonregular_result_path() {
        let f = Fixture::new();
        let moved = f.dir.join("moved");
        fs::write(&f.result, PONG).unwrap();
        let mut pinned = File::open(&f.result).unwrap();
        fs::rename(&f.result, &moved).unwrap();
        fs::create_dir(&f.result).unwrap();
        let error =
            handoff_with(&f.result, &mut pinned, |_, _| panic!("must not detach")).unwrap_err();
        assert!(error.contains("not a regular file"), "{error}");
        assert!(f.result.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn handoff_rejects_identical_replacement_before_detach() {
        let f = Fixture::new();
        let moved = f.dir.join("moved");
        fs::write(&f.result, PONG).unwrap();
        let mut pinned = File::open(&f.result).unwrap();
        fs::rename(&f.result, &moved).unwrap();
        fs::write(&f.result, PONG).unwrap();

        let error =
            handoff_with(&f.result, &mut pinned, |_, _| panic!("must not detach")).unwrap_err();
        assert!(error.contains("ping result identity changed"), "{error}");
        assert_eq!(fs::read(&f.result).unwrap(), PONG);
        assert_eq!(fs::read(moved).unwrap(), PONG);
    }

    #[test]
    fn handoff_rejects_a_result_left_in_place() {
        let f = Fixture::new();
        fs::write(&f.result, PONG).unwrap();
        let mut pinned = File::open(&f.result).unwrap();
        assert!(handoff_with(&f.result, &mut pinned, |_, _| Ok(())).is_err());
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
