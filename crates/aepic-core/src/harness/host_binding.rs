//! Run-local authorization for an E2E panel to use its trigger channel.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

const VERSION: usize = b"aepic-e2e-owner\0".len();

#[cfg(target_os = "macos")]
fn uptime_ns() -> io::Result<u64> {
    const CLOCK_UPTIME_RAW: i32 = 8;
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: i32) -> u64;
    }
    // SAFETY: CLOCK_UPTIME_RAW is a Darwin clock identifier.
    let now = unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) };
    if now == 0 {
        return Err(io::Error::other("E2E uptime clock unavailable"));
    }
    Ok(now)
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn uptime_ns() -> io::Result<u64> {
    #[repr(C)]
    struct Timespec {
        seconds: i64,
        nanos: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }
    let mut time = Timespec {
        seconds: 0,
        nanos: 0,
    };
    // SAFETY: CLOCK_MONOTONIC is 1 and the output matches the 64-bit ABI.
    if unsafe { clock_gettime(1, &mut time) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(time.seconds as u64 * 1_000_000_000 + time.nanos as u64)
}

#[cfg(not(any(
    target_os = "macos",
    all(target_os = "linux", target_pointer_width = "64")
)))]
fn uptime_ns() -> io::Result<u64> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no shared uptime clock",
    ))
}

/// Owner record alongside the run's trigger file.
pub fn grant_path(trigger: &Path) -> PathBuf {
    let mut path = trigger.as_os_str().to_os_string();
    path.push(".owner");
    path.into()
}

fn record(trigger: &Path, key: &str, token: [u32; 8]) -> Vec<u8> {
    let mut bytes = b"aepic-e2e-owner\0\x01".to_vec();
    for word in token {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend((key.len() as u64).to_le_bytes());
    bytes.extend_from_slice(key.as_bytes());
    bytes.extend_from_slice(trigger.as_os_str().as_encoded_bytes());
    bytes
}

/// Revokes the run's owner record on drop; call [`Self::revoke`] to check for errors.
pub struct Grant {
    path: Option<PathBuf>,
}

impl Grant {
    /// Removes the owner record before cleanup can stop the host.
    pub fn revoke(mut self) -> io::Result<()> {
        if let Some(path) = &self.path {
            fs::remove_file(path)?;
            self.path = None;
        }
        Ok(())
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
        }
    }
}

/// Grants the exact plugin binding to one host generation in a private,
/// fresh run directory. Never replaces an existing owner record.
pub fn grant(trigger: &Path, key: &str, token: [u32; 8]) -> io::Result<Grant> {
    write_grant(trigger, record(trigger, key, token))
}

/// Grants access only until the monotonic work deadline.
pub fn grant_until(
    trigger: &Path,
    key: &str,
    token: [u32; 8],
    until: Instant,
) -> io::Result<Grant> {
    let uptime = uptime_ns()?;
    let remaining = until.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "E2E grant deadline expired",
        ));
    }
    let expiry = u64::try_from(remaining.as_nanos())
        .ok()
        .and_then(|ns| uptime.checked_add(ns))
        .ok_or_else(|| io::Error::other("E2E grant deadline overflow"))?;
    let mut bytes = record(trigger, key, token);
    bytes[VERSION] = 2;
    bytes.extend(expiry.to_le_bytes());
    write_grant(trigger, bytes)
}

fn write_grant(trigger: &Path, bytes: Vec<u8>) -> io::Result<Grant> {
    let path = grant_path(trigger);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&path)?;
    let grant = Grant { path: Some(path) };
    file.write_all(&bytes)?;
    Ok(grant)
}

/// Requires the complete owner record for this path, plugin binding, and host.
pub fn permits(trigger: &Path, key: &str, token: [u32; 8]) -> bool {
    let path = grant_path(trigger);
    let mut expected = record(trigger, key, token);
    let v1 = expected.len() as u64;
    let v2 = v1 + 8;
    let Ok(entry) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !entry.is_file() || ![v1, v2].contains(&entry.len()) {
        return false;
    }
    let Ok(file) = File::open(&path) else {
        return false;
    };
    let Ok(opened) = file.metadata() else {
        return false;
    };
    if !opened.is_file() || opened.len() != entry.len() {
        return false;
    }
    #[cfg(unix)]
    if (entry.dev(), entry.ino()) != (opened.dev(), opened.ino()) {
        return false;
    }
    let mut bytes = Vec::with_capacity(v2 as usize);
    if file.take(v2 + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 != entry.len() {
        return false;
    }
    let Ok(current) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !current.is_file() || current.len() != entry.len() {
        return false;
    }
    #[cfg(unix)]
    if (current.dev(), current.ino()) != (entry.dev(), entry.ino()) {
        return false;
    }
    if bytes.len() as u64 == v1 {
        return bytes == expected;
    }
    expected[VERSION] = 2;
    let (prefix, expiry) = bytes.split_at(expected.len());
    prefix == expected
        && uptime_ns().is_ok_and(|now| now < u64::from_le_bytes(expiry.try_into().unwrap()))
}

/// Returns the audit token of the process running the panel.
#[cfg(target_os = "macos")]
pub fn current_token() -> Option<[u32; 8]> {
    const TASK_AUDIT_TOKEN: i32 = 15;
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(port: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    }
    let mut token = [0u32; 8];
    let mut count = token.len() as u32;
    // SAFETY: The self port is borrowed; the token buffer holds all eight words.
    let status = unsafe {
        task_info(
            mach_task_self_,
            TASK_AUDIT_TOKEN,
            token.as_mut_ptr().cast(),
            &mut count,
        )
    };
    (status == 0 && count == token.len() as u32).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    const KEY: &str = "AE_E2E_TRIGGER_V3_build_61";
    const TOKEN: [u32; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let parent =
                Path::new(option_env!("CARGO_MANIFEST_DIR").unwrap_or("crates/aepic-core"))
                    .join("../../.tmp");
            fs::create_dir_all(&parent).unwrap();
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let index = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(
                "host-binding-{}-{nanos}-{index}",
                std::process::id()
            ));
            let mut builder = fs::DirBuilder::new();
            builder.recursive(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_the_current_process_token() {
        assert!(current_token().is_some());
    }

    #[test]
    fn grant_requires_exact_run_binding_and_host_generation() {
        let f = Fixture::new();
        let source = f.0.join("first");
        let target = f.0.join("second");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        let trigger = source.join("a.trigger");
        let other = target.join("a.trigger");
        assert!(!permits(&trigger, KEY, TOKEN));
        let owner = grant(&trigger, KEY, TOKEN).unwrap();
        assert!(permits(&trigger, KEY, TOKEN));
        let mut foreign = TOKEN;
        foreign[7] += 1;
        assert!(!permits(&trigger, KEY, foreign));
        assert!(!permits(&trigger, "AE_E2E_TRIGGER_V3_build_62", TOKEN));
        fs::copy(grant_path(&trigger), grant_path(&other)).unwrap();
        assert!(!permits(&other, KEY, TOKEN));
        owner.revoke().unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
    }

    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", target_pointer_width = "64")
    ))]
    #[test]
    fn expiring_record_requires_full_prefix_and_refuses_expired_or_revoked_grants() {
        let f = Fixture::new();
        let trigger = f.0.join("expiring.trigger");
        let owner = grant_until(
            &trigger,
            KEY,
            TOKEN,
            Instant::now() + std::time::Duration::from_secs(5),
        )
        .unwrap();
        let path = grant_path(&trigger);
        let bytes = fs::read(&path).unwrap();
        let cutoff = bytes.len() - 8;
        assert_eq!(bytes[VERSION], 2);
        let expiry = u64::from_le_bytes(bytes[cutoff..].try_into().unwrap());
        assert!(expiry > uptime_ns().unwrap());
        assert!(permits(&trigger, KEY, TOKEN));
        assert!(!permits(&trigger, "foreign", TOKEN));
        fs::write(&path, &bytes[..cutoff]).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        let mut expired = bytes.clone();
        expired[cutoff..].copy_from_slice(&uptime_ns().unwrap().to_le_bytes());
        fs::write(&path, expired).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        fs::write(&path, bytes).unwrap();
        owner.revoke().unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        assert_eq!(
            grant_until(&trigger, KEY, TOKEN, Instant::now())
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(!path.exists());
    }

    #[test]
    fn exclusive_grant_and_drop_do_not_authorize_incomplete_or_foreign_records() {
        let f = Fixture::new();
        let trigger = f.0.join("a.trigger");
        let owner = grant(&trigger, KEY, TOKEN).unwrap();
        let duplicate = grant(&trigger, KEY, [0; 8]).err().unwrap();
        assert_eq!(duplicate.kind(), io::ErrorKind::AlreadyExists);
        assert!(permits(&trigger, KEY, TOKEN));
        drop(owner);
        let path = grant_path(&trigger);
        assert!(!path.exists());
        let mut bytes = record(&trigger, KEY, TOKEN);
        bytes[0] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        let bytes = record(&trigger, KEY, TOKEN);
        fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_directory_owner_entries_do_not_authorize() {
        let f = Fixture::new();
        let trigger = f.0.join("a.trigger");
        let path = grant_path(&trigger);
        let bytes = f.0.join("bytes");
        fs::write(&bytes, record(&trigger, KEY, TOKEN)).unwrap();
        std::os::unix::fs::symlink(bytes.canonicalize().unwrap(), &path).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
    }
}
