//! Run from the repository root with a fresh, private fixture directory.
#[path = "../../crates/aepic-cli/src/idle_probe.rs"]
mod idle_probe;

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

fn reply(trigger: &Path, result: &Path, command: &str, answer: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline, "missing {command}");
        match fs::read_to_string(trigger) {
            Ok(line) if line == command => break,
            Ok(line) => assert!(command.starts_with(&line), "unexpected request: {line:?}"),
            Err(e) => assert_eq!(e.kind(), io::ErrorKind::NotFound),
        }
        thread::sleep(Duration::from_millis(5));
    }
    fs::remove_file(trigger).unwrap();
    fs::write(result, answer).unwrap();
}

fn main() {
    let root = fs::canonicalize(std::env::args_os().nth(1).unwrap()).unwrap();
    assert!(root.starts_with(fs::canonicalize(".tmp").unwrap()));
    let channel = root.join("channel");
    fs::create_dir(&channel).unwrap();
    let trigger = channel.join("starter.trigger");
    let result = channel.join("starter.trigger.result");
    thread::scope(|scope| {
        let host = scope.spawn(|| {
            reply(&trigger, &result, "invoke ping\n", "ok {\"pong\":true}\n");
            // A distinct refusal lets the real runner exit before any mutation.
            reply(
                &trigger,
                &result,
                "invoke session_begin\n",
                "err fixture-refusal\n",
            );
        });
        let started = idle_probe::start_smoke(
            &trigger,
            &result,
            Duration::from_secs(5),
            || true,
            || {
                let output = Command::new("node")
                    .arg("crates/aepic-cli/template/tests/smoke.mjs")
                    .env("AE_E2E_TRIGGER", &trigger)
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(1));
                let log = String::from_utf8(output.stdout).unwrap();
                assert!(
                    log.contains("invoke session_begin  ->  err fixture-refusal"),
                    "{log}"
                );
                assert!(!log.contains("pong"), "{log}");
                assert!(!trigger.exists());
                false
            },
        );
        assert_eq!(started, Ok(false));
        host.join().unwrap();
    });
    println!("Starter consumed only the fixture refusal after ping handoff");
}
