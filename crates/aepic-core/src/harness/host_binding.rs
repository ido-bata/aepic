//! Run-local authorization for an E2E panel to use its trigger channel.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

const VERSION: usize = b"aepic-e2e-owner\0".len();
/// Owner-record layout version. v3 binds the grant to the issuing
/// process generation (pid + start token) in addition to the host
/// generation, plugin key, trigger path, and work deadline, so a grant
/// left behind by a dead issuer cannot authorize queued commands.
const RECORD_VERSION: u8 = 3;
/// Suffix length after the trigger path: expiry (8) + issuer pid (4)
/// + issuer start token (8).
const SUFFIX_LEN: u64 = 20;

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

/// `(start token, alive)` of one process generation. The start token
/// alone cannot distinguish a live process from an exited one that is
/// still unreaped: a zombie keeps its start time, so liveness must be
/// read from the same observation. `None` means the generation cannot
/// be proven at all; `alive == false` means the generation is proven
/// but already exited (zombie/dead), which must not authorize.
#[cfg(target_os = "macos")]
fn process_identity(pid: u32) -> Option<(u64, bool)> {
    use std::ffi::c_void;

    const PROC_PIDTBSDINFO: i32 = 3;
    // `pbi_status` values from <sys/proc_info.h>. SZOMB is the only
    // terminal state proc_pidinfo reports: a fully reaped process
    // fails the size check above instead, so every other status —
    // including stopped (SSTOP) — is a live generation.
    const SZOMB: u32 = 5;
    // `struct proc_bsdinfo`: twelve u32 head fields (pbi_status is
    // index 1), 16-byte comm, 32-byte name, six u32 tail fields, then
    // the two u64 start-time fields at offsets 120/128.
    #[repr(C)]
    struct ProcBsdInfo {
        head: [u32; 12],
        _comm: [u8; 16],
        _name: [u8; 32],
        _fields: [u32; 6],
        start_sec: u64,
        start_usec: u64,
    }
    unsafe extern "C" {
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buffer: *mut c_void, size: i32) -> i32;
    }
    let mut info = ProcBsdInfo {
        head: [0; 12],
        _comm: [0; 16],
        _name: [0; 32],
        _fields: [0; 6],
        start_sec: 0,
        start_usec: 0,
    };
    // SAFETY: `info` is a valid out-buffer of the requested size; the
    // pid is only read.
    let written = unsafe {
        proc_pidinfo(
            pid as i32,
            PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut ProcBsdInfo).cast::<c_void>(),
            std::mem::size_of::<ProcBsdInfo>() as i32,
        )
    };
    if written < std::mem::size_of::<ProcBsdInfo>() as i32 {
        return None;
    }
    let start = info.start_sec * 1_000_000 + info.start_usec;
    Some((start, info.head[1] != SZOMB))
}

/// Linux: one read of `/proc/<pid>/stat` yields both the start time
/// (field 22, clock ticks since boot — stable per process and
/// independent of the wall clock) and the state (field 3). A zombie
/// or dead entry keeps the start time, so the state must be checked in
/// the same observation.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn process_identity(pid: u32) -> Option<(u64, bool)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // comm (field 2) may contain spaces and parens; everything after
    // the last ')' is fields 3.., so state is index 0 and starttime
    // (field 22) is index 19.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let state = fields.first()?;
    let alive = !matches!(*state, "Z" | "X" | "x");
    let start = fields.get(19)?.parse().ok()?;
    Some((start, alive))
}

#[cfg(not(any(
    target_os = "macos",
    all(target_os = "linux", target_pointer_width = "64")
)))]
fn process_identity(_pid: u32) -> Option<(u64, bool)> {
    None
}

/// `(pid, start token)` of the calling process — the issuer identity
/// recorded in every v3 grant.
fn own_issuer() -> io::Result<(u32, u64)> {
    let pid = std::process::id();
    let (start, alive) = process_identity(pid).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "cannot prove issuer process generation on this platform",
        )
    })?;
    if !alive {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "issuer process is not alive",
        ));
    }
    Ok((pid, start))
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
/// fresh run directory, bound to the calling process as issuer. Never
/// replaces an existing owner record. Test/dev convenience — production
/// issuance goes through [`grant_until`].
pub fn grant(trigger: &Path, key: &str, token: [u32; 8]) -> io::Result<Grant> {
    write_grant_v3(trigger, key, token, u64::MAX, own_issuer()?)
}

/// Grants access only until the monotonic work deadline.
pub fn grant_until(
    trigger: &Path,
    key: &str,
    token: [u32; 8],
    until: Instant,
) -> io::Result<Grant> {
    let expiry = grant_expiry(until)?;
    write_grant_v3(trigger, key, token, expiry, own_issuer()?)
}

/// [`grant_until`] bound to an arbitrary issuer pid — lets tests hold a
/// grant whose issuer can be stopped independently of the test process.
#[doc(hidden)]
pub fn grant_until_issuer(
    trigger: &Path,
    key: &str,
    token: [u32; 8],
    until: Instant,
    issuer_pid: u32,
) -> io::Result<Grant> {
    let expiry = grant_expiry(until)?;
    let (start, alive) = process_identity(issuer_pid).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "issuer process generation cannot be proven",
        )
    })?;
    if !alive {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "issuer process is not alive",
        ));
    }
    write_grant_v3(trigger, key, token, expiry, (issuer_pid, start))
}

fn grant_expiry(until: Instant) -> io::Result<u64> {
    let uptime = uptime_ns()?;
    let remaining = until.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "E2E grant deadline expired",
        ));
    }
    u64::try_from(remaining.as_nanos())
        .ok()
        .and_then(|ns| uptime.checked_add(ns))
        .ok_or_else(|| io::Error::other("E2E grant deadline overflow"))
}

fn write_grant_v3(
    trigger: &Path,
    key: &str,
    token: [u32; 8],
    expiry: u64,
    issuer: (u32, u64),
) -> io::Result<Grant> {
    let mut bytes = record(trigger, key, token);
    bytes[VERSION] = RECORD_VERSION;
    bytes.extend(expiry.to_le_bytes());
    bytes.extend(issuer.0.to_le_bytes());
    bytes.extend(issuer.1.to_le_bytes());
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

/// Requires the complete v3 owner record for this path, plugin binding,
/// host generation, unexpired deadline, and a live issuer process
/// generation. v1/v2 records carry no issuer identity and are refused:
/// an issuer that cannot be proven alive authorizes nothing.
pub fn permits(trigger: &Path, key: &str, token: [u32; 8]) -> bool {
    let path = grant_path(trigger);
    let mut expected = record(trigger, key, token);
    expected[VERSION] = RECORD_VERSION;
    let expected_len = expected.len() as u64 + SUFFIX_LEN;
    let Ok(entry) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !entry.is_file() || entry.len() != expected_len {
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
    let mut bytes = Vec::with_capacity(expected_len as usize);
    if file.take(expected_len + 1).read_to_end(&mut bytes).is_err()
        || bytes.len() as u64 != entry.len()
    {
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
    let (prefix, suffix) = bytes.split_at(expected.len());
    if prefix != expected {
        return false;
    }
    let expiry = u64::from_le_bytes(suffix[..8].try_into().unwrap());
    if !uptime_ns().is_ok_and(|now| now < expiry) {
        return false;
    }
    let issuer_pid = u32::from_le_bytes(suffix[8..12].try_into().unwrap());
    let issuer_start = u64::from_le_bytes(suffix[12..20].try_into().unwrap());
    // Same generation AND still alive: an exited-but-unreaped issuer
    // keeps its start token, so the token match alone is not proof.
    // Guarantee limit: liveness is proven at this instant only — the
    // issuer may exit immediately afterwards, so a permit bounds
    // exposure to the check, not to issuer lifetime. Commands already
    // dispatched cannot be recalled.
    process_identity(issuer_pid) == Some((issuer_start, true))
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
        let cutoff = bytes.len() - SUFFIX_LEN as usize;
        assert_eq!(bytes[VERSION], RECORD_VERSION);
        let expiry = u64::from_le_bytes(bytes[cutoff..cutoff + 8].try_into().unwrap());
        assert!(expiry > uptime_ns().unwrap());
        assert!(permits(&trigger, KEY, TOKEN));
        assert!(!permits(&trigger, "foreign", TOKEN));
        fs::write(&path, &bytes[..cutoff]).unwrap();
        assert!(!permits(&trigger, KEY, TOKEN));
        let mut expired = bytes.clone();
        expired[cutoff..cutoff + 8].copy_from_slice(&uptime_ns().unwrap().to_le_bytes());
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

    /// #153: a grant whose issuer died must not authorize, even with
    /// the deadline far from expiry. The issuer is a real child process
    /// so its generation is provable while alive and gone after kill.
    #[cfg(all(
        unix,
        any(
            target_os = "macos",
            all(target_os = "linux", target_pointer_width = "64")
        )
    ))]
    #[test]
    fn dead_issuer_cannot_permit() {
        let f = Fixture::new();
        let trigger = f.0.join("issuer.trigger");
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let owner = grant_until_issuer(
            &trigger,
            KEY,
            TOKEN,
            Instant::now() + std::time::Duration::from_secs(30),
            pid,
        )
        .unwrap();
        assert!(permits(&trigger, KEY, TOKEN), "live issuer permits");

        child.kill().unwrap();
        child.wait().unwrap();
        assert!(
            !permits(&trigger, KEY, TOKEN),
            "dead issuer must not permit"
        );

        // An issuer pid whose generation cannot be proven fails closed
        // at issuance, not just at check time.
        assert!(grant_until_issuer(
            &trigger,
            KEY,
            TOKEN,
            Instant::now() + std::time::Duration::from_secs(30),
            u32::MAX,
        )
        .is_err());
        drop(owner);
    }

    /// #153 audit counterexample: an issuer that exited but has not
    /// been reaped yet is a zombie. It keeps its start token, so the
    /// generation match alone would still permit — the liveness read
    /// in the same observation is what refuses it. The child is never
    /// waited on until after the assertion, so it stays zombie.
    #[cfg(all(
        unix,
        any(
            target_os = "macos",
            all(target_os = "linux", target_pointer_width = "64")
        )
    ))]
    #[test]
    fn zombie_issuer_cannot_permit() {
        let f = Fixture::new();
        let trigger = f.0.join("zombie.trigger");
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let owner = grant_until_issuer(
            &trigger,
            KEY,
            TOKEN,
            Instant::now() + std::time::Duration::from_secs(30),
            pid,
        )
        .unwrap();
        assert!(permits(&trigger, KEY, TOKEN), "live issuer permits");

        child.kill().unwrap();
        // No wait(): the exit is real but unreaped — the zombie window
        // the audit identified. Poll until the OS reports it dead.
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while process_identity(pid).is_some_and(|(_, alive)| alive) {
            assert!(
                Instant::now() < deadline,
                "killed child never reached an exited state"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Exited-unreaped must never read as a live generation:
        // platforms either report the zombie explicitly (alive=false)
        // or the process is already unobservable (None). Both refuse.
        assert!(
            !matches!(process_identity(pid), Some((_, true))),
            "exited issuer must not read as a live generation"
        );
        assert!(
            !permits(&trigger, KEY, TOKEN),
            "zombie issuer must not permit"
        );

        child.wait().unwrap();
        drop(owner);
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
