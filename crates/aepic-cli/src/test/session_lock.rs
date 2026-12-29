use std::fs::File;
use std::path::Path;

#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
use std::{
    fs::{self, Metadata, OpenOptions, TryLockError},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
const LEGACY_LOCK: &str = "aepic-e2e.lock";
#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
const SESSION_LOCK: &str = "aepic-e2e-v3.lock";

#[cfg(target_os = "macos")]
pub fn acquire(run_tmp: &Path) -> Result<File, String> {
    let root =
        system_temp_dir().map_err(|e| format!("cannot resolve Darwin user temp dir: {e}"))?;
    acquire_at(&root, run_tmp).map_err(|e| format!("E2E session lock {SESSION_LOCK}: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn acquire(_: &Path) -> Result<File, String> {
    Err("E2E session locking is only supported on macOS".into())
}

#[cfg(target_os = "macos")]
fn system_temp_dir() -> io::Result<std::path::PathBuf> {
    use std::ffi::{c_char, c_int, CStr, OsString};
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;

    const DARWIN_USER_TEMP_DIR: c_int = 65537;
    unsafe extern "C" {
        fn confstr(name: c_int, buf: *mut c_char, len: usize) -> usize;
    }

    let mut buf = [0u8; 4096];
    // SAFETY: `buf` is writable for the supplied length; confstr returns
    // the required size including its terminating NUL.
    let len = unsafe { confstr(DARWIN_USER_TEMP_DIR, buf.as_mut_ptr().cast(), buf.len()) };
    if len == 0 {
        return Err(io::Error::other(
            "confstr did not return a user temp directory",
        ));
    }
    let path = buf
        .get(..len)
        .and_then(|bytes| CStr::from_bytes_with_nul(bytes).ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid user temp directory"))?;
    let path = PathBuf::from(OsString::from_vec(path.to_bytes().to_vec()));
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "user temp directory is not absolute",
        ));
    }
    Ok(path)
}

#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
fn reject_legacy_lock(dir: &Path) -> io::Result<()> {
    let path = dir.join(LEGACY_LOCK);
    match fs::symlink_metadata(&path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("legacy lock {LEGACY_LOCK} exists; inspect the Darwin and run temp directories manually"),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
fn validate_lock(entry: &Metadata) -> io::Result<()> {
    if !entry.is_file() || entry.len() != 0 || entry.nlink() != 1 || entry.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected an empty regular lock file with one link and no group or other permissions",
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
pub(super) fn acquire_at(root: &Path, run_tmp: &Path) -> io::Result<File> {
    #[cfg(target_os = "macos")]
    const OPEN_FLAGS: i32 = 0x100 | 0x4; // O_NOFOLLOW | O_NONBLOCK
    #[cfg(target_os = "linux")]
    const OPEN_FLAGS: i32 = 0x20000 | 0x800; // O_NOFOLLOW | O_NONBLOCK

    reject_legacy_lock(root)?;
    reject_legacy_lock(run_tmp)?;
    let path = root.join(SESSION_LOCK);
    match fs::symlink_metadata(&path) {
        Ok(entry) => validate_lock(&entry)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(OPEN_FLAGS)
        .open(&path)?;
    validate_lock(&file.metadata()?)?;
    file.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock,
            "another aepic E2E session holds the lock",
        ),
        TryLockError::Error(e) => e,
    })?;
    let opened = file.metadata()?;
    let entry = fs::symlink_metadata(&path)?;
    validate_lock(&opened)?;
    validate_lock(&entry)?;
    if (opened.dev(), opened.ino()) != (entry.dev(), entry.ino()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session lock entry was replaced",
        ));
    }
    reject_legacy_lock(root)?;
    reject_legacy_lock(run_tmp)?;
    Ok(file)
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(tag: &str) -> Self {
            let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
            fs::create_dir_all(&parent).unwrap();
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = parent.join(format!("lock-fixture-{tag}-{}-{nanos}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            Self(dir)
        }

        fn subdir(&self, name: &str) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir(&dir).unwrap();
            dir
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reacquires_without_removing_the_lock_entry() {
        let fixture = Fixture::new("reacquire");
        let lock = acquire_at(&fixture.0, &fixture.0).unwrap();
        let inode = lock.metadata().unwrap().ino();
        let path = fixture.0.join(SESSION_LOCK);
        assert!(fs::read(&path).unwrap().is_empty());
        drop(lock);
        assert_eq!(fs::symlink_metadata(&path).unwrap().ino(), inode);
        assert_eq!(
            acquire_at(&fixture.0, &fixture.0)
                .unwrap()
                .metadata()
                .unwrap()
                .ino(),
            inode
        );
    }

    #[test]
    fn rejects_and_preserves_legacy_entries_in_both_directories() {
        let fixture = Fixture::new("legacy");
        let root = fixture.subdir("root");
        let run_tmp = fixture.subdir("run");
        for dir in [&root, &run_tmp] {
            let legacy = dir.join(LEGACY_LOCK);
            for bytes in [b"".as_slice(), b"not a pid".as_slice()] {
                fs::write(&legacy, bytes).unwrap();
                assert_eq!(
                    acquire_at(&root, &run_tmp).unwrap_err().kind(),
                    io::ErrorKind::AlreadyExists
                );
                assert_eq!(fs::read(&legacy).unwrap(), bytes);
                assert!(!root.join(SESSION_LOCK).exists());
                fs::remove_file(&legacy).unwrap();
            }
            symlink("missing", &legacy).unwrap();
            assert_eq!(
                acquire_at(&root, &run_tmp).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert_eq!(fs::read_link(&legacy).unwrap(), Path::new("missing"));
            fs::remove_file(&legacy).unwrap();
            fs::create_dir(&legacy).unwrap();
            assert_eq!(
                acquire_at(&root, &run_tmp).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert!(legacy.is_dir());
            fs::remove_dir(&legacy).unwrap();
        }
    }

    #[test]
    fn rejects_and_preserves_invalid_new_entries() {
        let fixture = Fixture::new("invalid");
        let path = fixture.0.join(SESSION_LOCK);
        let target = fixture.0.join("target");
        fs::write(&target, b"").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        symlink("target", &path).unwrap();
        assert!(acquire_at(&fixture.0, &fixture.0).is_err());
        assert_eq!(fs::read_link(&path).unwrap(), Path::new("target"));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(acquire_at(&fixture.0, &fixture.0).is_err());
        assert!(path.is_dir());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, b"foreign contents").unwrap();
        assert!(acquire_at(&fixture.0, &fixture.0).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"foreign contents");
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        assert!(acquire_at(&fixture.0, &fixture.0).is_err());
        assert_eq!(fs::symlink_metadata(&path).unwrap().nlink(), 2);
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(acquire_at(&fixture.0, &fixture.0).is_err());
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o777, 0o640);
    }

    fn child_test(name: &str) -> Command {
        let (_, module) = module_path!().split_once("::").unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", &format!("{module}::{name}"), "--nocapture"]);
        cmd
    }

    fn require_child(mut cmd: Command, sentinel: &str) {
        let output = cmd.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(sentinel),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn cross_process_lock_ignores_distinct_run_temp_dirs() {
        const ROOT: &str = "AEPIC_TEST_SESSION_LOCK_ROOT";
        const PHASE: &str = "AEPIC_TEST_SESSION_LOCK_PHASE";
        const SENTINEL: &str = "private session lock child verified";
        if let Some(root) = std::env::var_os(ROOT) {
            let root = PathBuf::from(root);
            let run_tmp = PathBuf::from(std::env::var_os("TMPDIR").unwrap());
            assert_ne!(root, run_tmp);
            let lock = acquire_at(&root, &run_tmp);
            match std::env::var(PHASE).unwrap().as_str() {
                "held" => assert_eq!(lock.unwrap_err().kind(), io::ErrorKind::WouldBlock),
                "exit" => {
                    let _held = lock.unwrap();
                    println!("{SENTINEL}");
                    std::process::exit(0);
                }
                "released" => assert!(lock.is_ok()),
                phase => panic!("unexpected test phase {phase}"),
            }
            println!("{SENTINEL}");
            return;
        }

        let fixture = Fixture::new("process");
        let root = fixture.subdir("root");
        let parent_tmp = fixture.subdir("parent");
        let child_tmp = fixture.subdir("child");
        let lock = acquire_at(&root, &parent_tmp).unwrap();
        let child = |phase| {
            let mut cmd = child_test("cross_process_lock_ignores_distinct_run_temp_dirs");
            cmd.env(ROOT, &root)
                .env("TMPDIR", &child_tmp)
                .env(PHASE, phase);
            require_child(cmd, SENTINEL);
        };
        child("held");
        drop(lock);
        child("exit");
        child("released");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn darwin_temp_root_does_not_follow_tmpdir() {
        const ROOT: &str = "AEPIC_TEST_DARWIN_TEMP_ROOT";
        const SENTINEL: &str = "Darwin temp root verified";
        if let Some(expected) = std::env::var_os(ROOT) {
            assert_eq!(system_temp_dir().unwrap(), PathBuf::from(expected));
            println!("{SENTINEL}");
            return;
        }

        let fixture = Fixture::new("darwin");
        let root = system_temp_dir().unwrap();
        assert_ne!(root, fixture.0);
        let mut cmd = child_test("darwin_temp_root_does_not_follow_tmpdir");
        cmd.env(ROOT, root).env("TMPDIR", &fixture.0);
        require_child(cmd, SENTINEL);
    }
}
