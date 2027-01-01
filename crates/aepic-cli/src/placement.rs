#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use native::InstallGuard;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) use unsupported::InstallGuard;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod unsupported {
    use std::path::Path;

    pub(crate) struct InstallGuard;

    impl InstallGuard {
        pub(crate) fn arm_at(
            _: &str,
            _: &Path,
            _: impl Fn() -> Result<(), String> + 'static,
        ) -> Result<Self, String> {
            Err("E2E plug-in placement is unsupported on this platform".into())
        }

        pub(crate) fn install(&mut self, _: &Path, _: &str) -> Result<Vec<u8>, String> {
            Err("E2E plug-in placement is unsupported on this platform".into())
        }

        pub(crate) fn restore(self) -> Result<(), String> {
            Err("E2E plug-in placement is unsupported on this platform".into())
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native {
    use std::collections::BTreeMap;
    use std::ffi::{CString, OsStr};
    use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
    use std::io::{self, Read};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::{Component, Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub(crate) struct InstallGuard {
        dest: PathBuf,
        backup: PathBuf,
        workspace: Directory,
        original: Option<Tree>,
        installed: Option<Tree>,
        require_idle: Box<dyn Fn() -> Result<(), String>>,
    }

    impl InstallGuard {
        pub(crate) fn arm_at(
            plugin_name: &str,
            dir: &Path,
            require_idle: impl Fn() -> Result<(), String> + 'static,
        ) -> Result<Self, String> {
            safe_component(plugin_name).map_err(|e| e.to_string())?;
            let dest = dir.join(format!("{plugin_name}.bundle"));
            let backup = dir.join(format!("{plugin_name}.aepic-e2e-backup"));
            require_idle()?;
            fs::create_dir_all(dir).map_err(|e| at("cannot create plug-in directory", dir, e))?;
            if metadata_if_present(&backup)
                .map_err(|e| at("cannot inspect", &backup, e))?
                .is_some()
            {
                return Err(format!("stale e2e backup at {}", backup.display()));
            }
            let original =
                Tree::capture_if_present(&dest).map_err(|e| at("cannot inspect", &dest, e))?;
            let workspace =
                new_workspace(dir).map_err(|e| at("cannot open private workspace in", dir, e))?;
            let guard = Self {
                dest,
                backup,
                workspace,
                original,
                installed: None,
                require_idle: Box::new(require_idle),
            };

            guard.verify_workspace().map_err(|e| guard.locate(e))?;
            if let Some(original) = &guard.original {
                if let Err(e) = (guard.require_idle)() {
                    return Err(guard.locate(append_cleanup(e, guard.remove_empty_workspace())));
                }
                if let Err(e) = rename_exclusive(&guard.dest, &guard.backup) {
                    let cleanup = guard.remove_empty_workspace();
                    return Err(guard.locate(append_cleanup(
                        at("cannot protect existing plug-in", &guard.dest, e),
                        cleanup,
                    )));
                }
                if let Err(e) = original.verify(&guard.backup) {
                    let rollback = rename_exclusive(&guard.backup, &guard.dest)
                        .map_err(|err| at("cannot return displaced bundle to", &guard.dest, err));
                    let cleanup = rollback.and_then(|()| guard.remove_empty_workspace());
                    return Err(guard.locate(append_cleanup(
                        at("cannot verify displaced plug-in", &guard.backup, e),
                        cleanup,
                    )));
                }
            }
            Ok(guard)
        }

        pub(crate) fn install(&mut self, source: &Path, exe: &str) -> Result<Vec<u8>, String> {
            self.install_inner(source, exe).map_err(|e| self.locate(e))
        }

        fn install_inner(&mut self, source: &Path, exe: &str) -> Result<Vec<u8>, String> {
            if self.installed.is_some() {
                return Err("E2E plug-in is already installed by this guard".into());
            }
            let exe = safe_component(exe).map_err(|e| e.to_string())?;
            self.verify_workspace()?;
            self.verify_backup()?;
            require_absent(&self.dest)?;
            let source_tree =
                Tree::capture(source).map_err(|e| at("cannot inspect build output", source, e))?;
            self.verify_workspace()?;
            let stage_path = self.workspace.path.join("candidate");
            create_private_dir(&stage_path)
                .map_err(|e| at("cannot create staging directory", &stage_path, e))?;
            let stage = Directory::open(&stage_path)
                .map_err(|e| at("cannot identify staging directory", &stage_path, e))?;
            let mut copied = BTreeMap::new();
            let staged = self.stage_and_publish(source, &source_tree, &stage, exe, &mut copied);
            if staged.is_err() && self.installed.is_none() {
                return staged.map_err(|error| {
                    append_cleanup(
                        error,
                        self.remove_private_copy(&stage, &copied, &source_tree),
                    )
                });
            }
            staged
        }

        fn stage_and_publish(
            &mut self,
            source: &Path,
            source_tree: &Tree,
            stage: &Directory,
            exe: &OsStr,
            copied: &mut BTreeMap<PathBuf, (u64, u64)>,
        ) -> Result<Vec<u8>, String> {
            let root = stage
                .verify()
                .map_err(|e| at("cannot verify staging directory", &stage.path, e))?;
            copied.insert(PathBuf::new(), (root.dev(), root.ino()));
            source_tree
                .copy_into(&stage.path, copied)
                .map_err(|e| at("cannot stage plug-in at", &stage.path, e))?;
            stage
                .verify()
                .map_err(|e| at("staging directory changed", &stage.path, e))?;
            let candidate = Tree::capture(&stage.path)
                .map_err(|e| at("cannot inspect staged plug-in", &stage.path, e))?;
            if !candidate.matches_copy(copied) {
                return Err(at(
                    "staging contains unverified entries",
                    &stage.path,
                    changed(),
                ));
            }
            if !source_tree.same_contents(&candidate) {
                return Err(at(
                    "staged plug-in differs from build output",
                    &stage.path,
                    changed(),
                ));
            }
            let exe_path = Path::new("Contents/MacOS").join(exe);
            let bytes = match candidate.entries.get(&exe_path).map(|entry| &entry.content) {
                Some(Content::File(bytes)) => bytes.clone(),
                _ => {
                    return Err(format!(
                        "missing regular executable at {}",
                        stage.path.join(exe_path).display()
                    ))
                }
            };
            source_tree
                .verify(source)
                .map_err(|e| at("build output changed while staging", source, e))?;
            self.verify_backup()?;
            self.verify_workspace()?;
            candidate
                .verify(&stage.path)
                .map_err(|e| at("staged plug-in changed before publication", &stage.path, e))?;
            (self.require_idle)()?;
            rename_exclusive(&stage.path, &self.dest)
                .map_err(|e| at("cannot publish E2E plug-in to", &self.dest, e))?;
            self.installed
                .insert(candidate)
                .verify(&self.dest)
                .map_err(|e| at("cannot verify published E2E plug-in", &self.dest, e))?;
            Ok(bytes)
        }

        pub(crate) fn restore(self) -> Result<(), String> {
            self.restore_inner().map_err(|e| self.locate(e))
        }

        fn restore_inner(&self) -> Result<(), String> {
            self.verify_workspace()?;
            self.verify_backup()?;
            let retired = self.workspace.path.join("retired");
            if let Some(installed) = &self.installed {
                self.detach_installed(installed, &retired)?;
            } else {
                require_absent(&self.dest)?;
            }
            if let Some(original) = &self.original {
                self.restore_original(original)?;
            } else {
                require_absent(&self.dest)?;
            }
            require_absent(&self.backup)?;
            if let Some(installed) = &self.installed {
                self.verify_workspace()?;
                installed
                    .verify(&retired)
                    .map_err(|e| at("will not delete unverified detached plug-in", &retired, e))?;
                self.verify_workspace()?;
                installed
                    .remove_recorded(&retired, &self.workspace)
                    .map_err(|e| at("cannot remove detached E2E plug-in", &retired, e))?;
            }
            self.remove_empty_workspace()
        }

        fn restore_original(&self, original: &Tree) -> Result<(), String> {
            original
                .verify(&self.backup)
                .map_err(|e| at("cannot verify backup before restoration", &self.backup, e))?;
            self.verify_workspace()?;
            let recovery = self.workspace.path.join("original");
            rename_exclusive(&self.backup, &recovery)
                .map_err(|e| at("cannot move backup into private workspace", &recovery, e))?;
            let publish = self.verify_workspace().and_then(|()| {
                original
                    .verify(&recovery)
                    .map_err(|e| at("cannot verify backup after detaching it", &recovery, e))?;
                rename_exclusive(&recovery, &self.dest)
                    .map_err(|e| at("cannot restore original plug-in to", &self.dest, e))
            });
            if let Err(e) = publish {
                let rollback = self.verify_workspace().and_then(|()| {
                    rename_exclusive(&recovery, &self.backup)
                        .map_err(|err| at("cannot return backup to", &self.backup, err))
                });
                return Err(append_cleanup(e, rollback));
            }
            original
                .verify(&self.dest)
                .map_err(|e| at("cannot verify restored plug-in", &self.dest, e))
        }

        fn detach_installed(&self, installed: &Tree, retired: &Path) -> Result<(), String> {
            installed
                .verify(&self.dest)
                .map_err(|e| at("will not detach unverified E2E plug-in", &self.dest, e))?;
            self.verify_workspace()?;
            rename_exclusive(&self.dest, retired)
                .map_err(|e| at("cannot detach E2E plug-in to", retired, e))?;
            if let Err(e) = installed.verify(retired) {
                let rollback = self.verify_workspace().and_then(|()| {
                    rename_exclusive(retired, &self.dest)
                        .map_err(|err| at("cannot return detached bundle to", &self.dest, err))
                });
                return Err(append_cleanup(
                    at("cannot verify detached E2E plug-in", retired, e),
                    rollback,
                ));
            }
            Ok(())
        }

        fn verify_backup(&self) -> Result<(), String> {
            match &self.original {
                Some(original) => original
                    .verify(&self.backup)
                    .map_err(|e| at("cannot verify original plug-in at", &self.backup, e)),
                None => require_absent(&self.backup),
            }
        }

        fn verify_workspace(&self) -> Result<(), String> {
            self.workspace
                .verify()
                .and_then(|meta| {
                    if meta.mode() & 0o7777 == 0o700 {
                        Ok(())
                    } else {
                        Err(changed())
                    }
                })
                .map_err(|e| at("cannot verify private workspace", &self.workspace.path, e))
        }

        fn remove_empty_workspace(&self) -> Result<(), String> {
            self.verify_workspace()?;
            fs::remove_dir(&self.workspace.path)
                .map_err(|e| at("cannot remove private workspace", &self.workspace.path, e))
        }

        fn remove_private_copy(
            &self,
            dir: &Directory,
            copied: &BTreeMap<PathBuf, (u64, u64)>,
            source: &Tree,
        ) -> Result<(), String> {
            self.verify_workspace()?;
            dir.verify()
                .map_err(|e| at("will not delete unverified staging directory", &dir.path, e))?;
            let actual = Tree::capture(&dir.path)
                .map_err(|e| at("cannot verify partial private copy", &dir.path, e))?;
            if !actual.matches_copy(copied)
                || !actual.entries.iter().all(|(path, entry)| {
                    source
                        .entries
                        .get(path)
                        .is_some_and(|expected| expected.content == entry.content)
                })
            {
                return Err(at(
                    "will not delete unverified partial copy",
                    &dir.path,
                    changed(),
                ));
            }
            self.verify_workspace()?;
            dir.verify()
                .map_err(|e| at("staging directory changed before cleanup", &dir.path, e))?;
            actual
                .remove_recorded(&dir.path, &self.workspace)
                .map_err(|e| at("cannot remove partial private copy", &dir.path, e))
        }

        fn locate(&self, error: String) -> String {
            format!(
                "{error}; destination: {}; backup: {}; private workspace: {}",
                self.dest.display(),
                self.backup.display(),
                self.workspace.path.display()
            )
        }
    }

    struct Directory {
        path: PathBuf,
        handle: File,
    }

    impl Directory {
        fn open(path: &Path) -> io::Result<Self> {
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a real directory",
                ));
            }
            let handle = File::open(path)?;
            if !same_node(&meta, &handle.metadata()?) {
                return Err(changed());
            }
            Ok(Self {
                path: path.to_path_buf(),
                handle,
            })
        }

        fn verify(&self) -> io::Result<Metadata> {
            let meta = fs::symlink_metadata(&self.path)?;
            if !meta.is_dir() || !same_node(&meta, &self.handle.metadata()?) {
                return Err(changed());
            }
            Ok(meta)
        }
    }

    #[derive(PartialEq, Eq)]
    enum Content {
        Directory,
        File(Vec<u8>),
        Symlink(PathBuf),
    }

    #[derive(PartialEq, Eq)]
    struct Entry {
        identity: (u64, u64),
        mode: u32,
        modified: (i64, i64),
        changed: Option<(i64, i64)>,
        content: Content,
    }

    struct Tree {
        root: Directory,
        entries: BTreeMap<PathBuf, Entry>,
    }

    impl Tree {
        fn capture_if_present(path: &Path) -> io::Result<Option<Self>> {
            if metadata_if_present(path)?.is_some() {
                Self::capture(path).map(Some)
            } else {
                Ok(None)
            }
        }

        fn capture(path: &Path) -> io::Result<Self> {
            let root = Directory::open(path)?;
            let mut entries = BTreeMap::new();
            capture_entries(path, Path::new(""), &mut entries)?;
            let meta = root.verify()?;
            if entries.get(Path::new("")).map(|entry| entry.identity)
                != Some((meta.dev(), meta.ino()))
            {
                return Err(changed());
            }
            Ok(Self { root, entries })
        }

        fn verify(&self, path: &Path) -> io::Result<()> {
            let actual = Self::capture(path)?;
            if !same_node(
                &self.root.handle.metadata()?,
                &actual.root.handle.metadata()?,
            ) || actual.entries != self.entries
            {
                return Err(changed());
            }
            Ok(())
        }

        fn remove_recorded(&self, path: &Path, workspace: &Directory) -> io::Result<()> {
            if path.parent() != Some(workspace.path.as_path()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "recorded tree must be directly inside its private workspace",
                ));
            }
            let root = self.root.handle.metadata()?;
            for (index, (relative, expected)) in self.entries.iter().rev().enumerate() {
                workspace.verify()?;
                let current = fs::symlink_metadata(path)?;
                if !current.is_dir() || !same_node(&root, &current) {
                    return Err(changed());
                }

                let mut parent = PathBuf::new();
                for component in relative.parent().into_iter().flat_map(Path::components) {
                    parent.push(component);
                    let meta = fs::symlink_metadata(path.join(&parent))?;
                    self.verify_recorded_directory(&parent, &meta)?;
                }

                let target = if relative.as_os_str().is_empty() {
                    path.to_path_buf()
                } else {
                    path.join(relative)
                };
                let slot = path.with_file_name(format!(".retire-{}-{index}", std::process::id()));
                retire_entry(&target, &slot, expected)?;
            }
            Ok(())
        }

        fn verify_recorded_directory(&self, relative: &Path, meta: &Metadata) -> io::Result<()> {
            if meta.is_dir()
                && self.entries.get(relative).is_some_and(|entry| {
                    entry.identity == (meta.dev(), meta.ino())
                        && entry.content == Content::Directory
                })
            {
                Ok(())
            } else {
                Err(changed())
            }
        }

        fn same_contents(&self, other: &Self) -> bool {
            self.entries.len() == other.entries.len()
                && self.entries.iter().all(|(path, entry)| {
                    other.entries.get(path).is_some_and(|copy| {
                        copy.mode == entry.mode && copy.content == entry.content
                    })
                })
        }

        fn matches_copy(&self, copied: &BTreeMap<PathBuf, (u64, u64)>) -> bool {
            self.entries.len() == copied.len()
                && self
                    .entries
                    .iter()
                    .all(|(path, entry)| copied.get(path) == Some(&entry.identity))
        }

        fn copy_into(
            &self,
            root: &Path,
            copied: &mut BTreeMap<PathBuf, (u64, u64)>,
        ) -> io::Result<()> {
            for (relative, entry) in &self.entries {
                let to = root.join(relative);
                match &entry.content {
                    Content::Directory if !relative.as_os_str().is_empty() => {
                        create_private_dir(&to)?;
                        let meta = fs::symlink_metadata(&to)?;
                        if !meta.is_dir() {
                            return Err(changed());
                        }
                        copied.insert(relative.clone(), (meta.dev(), meta.ino()));
                    }
                    Content::Directory => {}
                    Content::File(bytes) => {
                        let mut out = OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .mode(0o600)
                            .open(&to)?;
                        let meta = out.metadata()?;
                        copied.insert(relative.clone(), (meta.dev(), meta.ino()));
                        io::copy(&mut bytes.as_slice(), &mut out)?;
                        out.set_permissions(Permissions::from_mode(entry.mode & 0o7777))?;
                    }
                    Content::Symlink(_) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!("build output contains symlink {}", relative.display()),
                        ))
                    }
                }
            }
            for (relative, entry) in self.entries.iter().rev() {
                if matches!(entry.content, Content::Directory) {
                    fs::set_permissions(
                        root.join(relative),
                        Permissions::from_mode(entry.mode & 0o7777),
                    )?;
                }
            }
            Ok(())
        }
    }

    fn capture_entries(
        path: &Path,
        relative: &Path,
        entries: &mut BTreeMap<PathBuf, Entry>,
    ) -> io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        if meta.is_dir() {
            for child in fs::read_dir(path)? {
                let child = child?;
                capture_entries(&child.path(), &relative.join(child.file_name()), entries)?;
            }
        }
        entries.insert(
            relative.to_path_buf(),
            capture_entry(path, relative, &meta)?,
        );
        Ok(())
    }

    fn retire_entry(target: &Path, slot: &Path, expected: &Entry) -> io::Result<()> {
        let meta = fs::symlink_metadata(target)?;
        let is_dir = match &expected.content {
            Content::Directory if meta.is_dir() => true,
            Content::File(_) if meta.is_file() => false,
            _ => return Err(changed()),
        };
        if expected.identity != (meta.dev(), meta.ino()) {
            return Err(changed());
        }
        let pinned = File::open(target)?;
        if !same_observation(&meta, &pinned.metadata()?)
            || !same_observation(&meta, &fs::symlink_metadata(target)?)
        {
            return Err(changed());
        }
        if is_dir {
            if fs::read_dir(target)?.next().transpose()?.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::DirectoryNotEmpty,
                    "recorded directory is not empty",
                ));
            }
        } else if capture_entry(target, target, &meta)? != *expected {
            return Err(changed());
        }

        rename_exclusive(target, slot)?;
        let remove = || {
            let meta = fs::symlink_metadata(slot)?;
            if !same_node(&meta, &pinned.metadata()?) {
                return Err(changed());
            }
            if is_dir && meta.is_dir() {
                return fs::remove_dir(slot);
            }
            if !is_dir && meta.is_file() {
                let detached = capture_entry(slot, Path::new(""), &meta)?;
                if detached.mode == expected.mode
                    && detached.modified == expected.modified
                    && detached.content == expected.content
                {
                    return fs::remove_file(slot);
                }
            }
            Err(changed())
        };
        match remove() {
            Ok(()) => Ok(()),
            Err(error) => match rename_exclusive(slot, target) {
                Ok(()) => Err(error),
                Err(rollback) => Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{error}; cannot return {} to {}: {rollback}",
                        slot.display(),
                        target.display()
                    ),
                )),
            },
        }
    }

    fn capture_entry(path: &Path, relative: &Path, meta: &Metadata) -> io::Result<Entry> {
        let content = if meta.is_dir() {
            Content::Directory
        } else if meta.file_type().is_symlink() {
            Content::Symlink(fs::read_link(path)?)
        } else if meta.is_file() {
            let mut file = File::open(path)?;
            if !same_observation(meta, &file.metadata()?) {
                return Err(changed());
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            if !same_observation(meta, &file.metadata()?) {
                return Err(changed());
            }
            Content::File(bytes)
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unsupported file type at {}", path.display()),
            ));
        };
        if !same_observation(meta, &fs::symlink_metadata(path)?) {
            return Err(changed());
        }
        Ok(Entry {
            identity: (meta.dev(), meta.ino()),
            mode: meta.mode(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            // Renaming the root can change its ctime without changing the bundle.
            changed: (!relative.as_os_str().is_empty()).then(|| (meta.ctime(), meta.ctime_nsec())),
            content,
        })
    }

    fn same_node(a: &Metadata, b: &Metadata) -> bool {
        a.dev() == b.dev() && a.ino() == b.ino()
    }

    fn same_observation(a: &Metadata, b: &Metadata) -> bool {
        same_node(a, b)
            && (
                a.mode(),
                a.len(),
                a.mtime(),
                a.mtime_nsec(),
                a.ctime(),
                a.ctime_nsec(),
            ) == (
                b.mode(),
                b.len(),
                b.mtime(),
                b.mtime_nsec(),
                b.ctime(),
                b.ctime_nsec(),
            )
    }

    fn changed() -> io::Error {
        io::Error::other("identity or contents changed")
    }

    fn metadata_if_present(path: &Path) -> io::Result<Option<Metadata>> {
        match fs::symlink_metadata(path) {
            Ok(meta) => Ok(Some(meta)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn require_absent(path: &Path) -> Result<(), String> {
        match metadata_if_present(path).map_err(|e| at("cannot inspect", path, e))? {
            None => Ok(()),
            Some(_) => Err(format!(
                "refusing to replace existing path {}",
                path.display()
            )),
        }
    }

    fn safe_component(value: &str) -> io::Result<&OsStr> {
        let mut components = Path::new(value).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) if name == OsStr::new(value) => Ok(name),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a single normal path component",
            )),
        }
    }

    fn create_private_dir(path: &Path) -> io::Result<()> {
        DirBuilder::new().mode(0o700).create(path)
    }

    fn new_workspace(parent: &Path) -> io::Result<Directory> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".aepic-e2e-{pid}-{nanos}-{serial}"));
        create_private_dir(&path)?;
        Directory::open(&path).map_err(|e| {
            io::Error::new(e.kind(), at("cannot identify created directory", &path, e))
        })
    }

    fn at(action: &str, path: &Path, error: io::Error) -> String {
        format!("{action} {}: {error}", path.display())
    }

    fn append_cleanup(error: String, cleanup: Result<(), String>) -> String {
        match cleanup {
            Ok(()) => error,
            Err(other) => format!("{error}; {other}"),
        }
    }

    fn rename_exclusive(src: &Path, dst: &Path) -> io::Result<()> {
        let src = CString::new(src.as_os_str().as_bytes())?;
        let dst = CString::new(dst.as_os_str().as_bytes())?;
        #[cfg(target_os = "macos")]
        let result = {
            use std::ffi::c_char;
            const RENAME_EXCL: u32 = 4;
            unsafe extern "C" {
                fn renamex_np(src: *const c_char, dst: *const c_char, flags: u32) -> i32;
            }
            // SAFETY: Both NUL-terminated paths remain alive through the call.
            unsafe { renamex_np(src.as_ptr(), dst.as_ptr(), RENAME_EXCL) }
        };
        #[cfg(target_os = "linux")]
        let result = {
            use std::ffi::c_char;
            const AT_FDCWD: i32 = -100;
            const RENAME_NOREPLACE: u32 = 1;
            unsafe extern "C" {
                fn renameat2(
                    src_fd: i32,
                    src: *const c_char,
                    dst_fd: i32,
                    dst: *const c_char,
                    flags: u32,
                ) -> i32;
            }
            // SAFETY: Both NUL-terminated paths remain alive through the call.
            unsafe {
                renameat2(
                    AT_FDCWD,
                    src.as_ptr(),
                    AT_FDCWD,
                    dst.as_ptr(),
                    RENAME_NOREPLACE,
                )
            }
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::InstallGuard;
        use super::*;
        use std::os::unix::fs::symlink;
        use std::sync::atomic::AtomicUsize;

        const NAME: &str = "Fixture";
        const EXE: &str = "fixture";
        const BIN: &str = "Contents/MacOS/fixture";
        const RESOURCE: &str = "Contents/Resources/data";

        struct Fixture {
            root: Directory,
            plugins: PathBuf,
            dest: PathBuf,
            backup: PathBuf,
            source: PathBuf,
        }

        impl Fixture {
            fn new() -> Self {
                let parent =
                    Path::new(option_env!("CARGO_MANIFEST_DIR").unwrap_or("crates/aepic-cli"))
                        .join("../../.tmp");
                fs::create_dir_all(&parent).unwrap();
                let root = new_workspace(&parent).unwrap();
                let plugins = root.path.join("plugins");
                fs::create_dir(&plugins).unwrap();
                fs::write(plugins.join("unrelated"), b"keep").unwrap();
                let dest = plugins.join("Fixture.bundle");
                let backup = plugins.join("Fixture.aepic-e2e-backup");
                let source = root.path.join("build.bundle");
                write_bundle(&source, b"new binary", b"new resource");
                Self {
                    root,
                    plugins,
                    dest,
                    backup,
                    source,
                }
            }

            fn arm(&self) -> InstallGuard {
                InstallGuard::arm_at(NAME, &self.plugins, || Ok(())).unwrap()
            }

            fn install(&self, guard: &mut InstallGuard) {
                assert_eq!(guard.install(&self.source, EXE).unwrap(), b"new binary");
                assert_bundle(&self.dest, b"new binary", b"new resource");
            }
        }

        impl Drop for Fixture {
            fn drop(&mut self) {
                if self.root.verify().is_ok() {
                    let _ = fs::remove_dir_all(&self.root.path);
                }
            }
        }

        fn write_bundle(path: &Path, bin: &[u8], resource: &[u8]) {
            fs::create_dir(path).unwrap();
            fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
            fs::create_dir_all(path.join("Contents/Resources")).unwrap();
            fs::write(path.join(BIN), bin).unwrap();
            fs::set_permissions(path.join(BIN), Permissions::from_mode(0o755)).unwrap();
            fs::write(path.join(RESOURCE), resource).unwrap();
        }

        fn assert_bundle(path: &Path, bin: &[u8], resource: &[u8]) {
            assert_eq!(fs::read(path.join(BIN)).unwrap(), bin);
            assert_eq!(fs::read(path.join(RESOURCE)).unwrap(), resource);
            assert_eq!(fs::metadata(path.join(BIN)).unwrap().mode() & 0o777, 0o755);
        }

        #[test]
        fn clean_install_and_restore_with_original() {
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            symlink("missing-target", f.dest.join("link")).unwrap();
            let original = Tree::capture(&f.dest).unwrap();
            let mut guard = f.arm();
            let workspace = guard.workspace.path.clone();
            assert!(metadata_if_present(&f.dest).unwrap().is_none());
            original.verify(&f.backup).unwrap();
            f.install(&mut guard);
            guard.restore().unwrap();
            original.verify(&f.dest).unwrap();
            assert_bundle(&f.dest, b"old binary", b"old resource");
            assert_eq!(
                fs::read_link(f.dest.join("link")).unwrap(),
                Path::new("missing-target")
            );
            assert!(!f.backup.exists());
            assert!(!workspace.exists());
            assert_eq!(fs::read(f.plugins.join("unrelated")).unwrap(), b"keep");
        }

        #[test]
        fn idle_refusal_leaves_missing_plugins_directory_absent() {
            let f = Fixture::new();
            let dir = f.root.path.join("missing");
            let error = InstallGuard::arm_at(NAME, &dir, || Err("unknown AE state".into()))
                .err()
                .unwrap();
            assert_eq!(error, "unknown AE state");
            assert!(metadata_if_present(&dir).unwrap().is_none());
        }

        #[test]
        fn idle_refusal_before_displacement_preserves_original() {
            static CHECKS: AtomicUsize = AtomicUsize::new(0);
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            let original = Tree::capture(&f.dest).unwrap();
            let entry_count = fs::read_dir(&f.plugins).unwrap().count();
            let error = InstallGuard::arm_at(NAME, &f.plugins, || {
                if CHECKS.fetch_add(1, Ordering::Relaxed) == 0 {
                    Ok(())
                } else {
                    Err("busy before displacement".into())
                }
            })
            .err()
            .unwrap();
            assert!(error.contains("busy before displacement"), "{error}");
            assert_eq!(CHECKS.load(Ordering::Relaxed), 2);
            original.verify(&f.dest).unwrap();
            assert!(metadata_if_present(&f.backup).unwrap().is_none());
            assert_eq!(fs::read_dir(&f.plugins).unwrap().count(), entry_count);
        }

        #[test]
        fn idle_refusal_before_publication_leaves_destination_absent_until_restore() {
            static ALLOWED: AtomicUsize = AtomicUsize::new(0);
            for with_original in [false, true] {
                let f = Fixture::new();
                let original = with_original.then(|| {
                    write_bundle(&f.dest, b"old binary", b"old resource");
                    Tree::capture(&f.dest).unwrap()
                });
                ALLOWED.store(1 + usize::from(with_original), Ordering::Relaxed);
                let mut guard = InstallGuard::arm_at(NAME, &f.plugins, || {
                    if ALLOWED
                        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                            left.checked_sub(1)
                        })
                        .is_ok()
                    {
                        Ok(())
                    } else {
                        Err("busy before publication".into())
                    }
                })
                .unwrap();
                let workspace = guard.workspace.path.clone();
                let error = guard.install(&f.source, EXE).unwrap_err();
                assert!(error.contains("busy before publication"), "{error}");
                assert!(metadata_if_present(&f.dest).unwrap().is_none());
                guard.restore().unwrap();
                if let Some(original) = original {
                    original.verify(&f.dest).unwrap();
                } else {
                    assert!(metadata_if_present(&f.dest).unwrap().is_none());
                }
                assert!(metadata_if_present(&f.backup).unwrap().is_none());
                assert!(metadata_if_present(&workspace).unwrap().is_none());
                assert_eq!(fs::read(f.plugins.join("unrelated")).unwrap(), b"keep");
            }
        }

        #[test]
        fn clean_install_and_restore_without_original() {
            let f = Fixture::new();
            let mut guard = f.arm();
            let workspace = guard.workspace.path.clone();
            f.install(&mut guard);
            guard.restore().unwrap();
            assert!(!f.dest.exists());
            assert!(!f.backup.exists());
            assert!(!workspace.exists());
            assert_eq!(fs::read(f.plugins.join("unrelated")).unwrap(), b"keep");
        }

        #[test]
        fn abort_before_install_restores_original() {
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            let original = Tree::capture(&f.dest).unwrap();
            f.arm().restore().unwrap();
            original.verify(&f.dest).unwrap();
            assert!(!f.backup.exists());
        }

        #[test]
        fn stale_backup_including_dangling_link_blocks_arm() {
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            symlink("missing-target", &f.backup).unwrap();
            let err = InstallGuard::arm_at(NAME, &f.plugins, || Ok(()))
                .err()
                .unwrap();
            assert!(err.contains("stale e2e backup"), "{err}");
            assert_bundle(&f.dest, b"old binary", b"old resource");
            assert_eq!(
                fs::read_link(&f.backup).unwrap(),
                Path::new("missing-target")
            );
        }

        #[test]
        fn publication_and_restore_refuse_late_destination() {
            for has_original in [false, true] {
                let f = Fixture::new();
                if has_original {
                    write_bundle(&f.dest, b"old binary", b"old resource");
                }
                let mut guard = f.arm();
                write_bundle(&f.dest, b"third-party binary", b"third-party resource");
                let error = guard.install(&f.source, EXE).unwrap_err();
                assert!(error.contains("refusing to replace"), "{error}");
                let error = guard.restore().unwrap_err();
                assert!(error.contains("refusing to replace"), "{error}");
                assert_bundle(&f.dest, b"third-party binary", b"third-party resource");
                if has_original {
                    assert_bundle(&f.backup, b"old binary", b"old resource");
                } else {
                    assert!(!f.backup.exists());
                }
                assert_eq!(fs::read(f.plugins.join("unrelated")).unwrap(), b"keep");
            }
        }

        #[test]
        fn exclusive_rename_does_not_replace_even_an_empty_directory() {
            let f = Fixture::new();
            fs::create_dir(&f.dest).unwrap();
            let dest = Directory::open(&f.dest).unwrap();
            assert_eq!(
                rename_exclusive(&f.source, &f.dest).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            dest.verify().unwrap();
            assert_bundle(&f.source, b"new binary", b"new resource");
        }

        #[test]
        fn restore_refuses_identical_replacement() {
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            let mut guard = f.arm();
            f.install(&mut guard);
            let moved = f.root.path.join("moved-candidate");
            fs::rename(&f.dest, &moved).unwrap();
            write_bundle(&f.dest, b"new binary", b"new resource");
            let err = guard.restore().unwrap_err();
            assert!(err.contains("will not detach"), "{err}");
            assert_bundle(&moved, b"new binary", b"new resource");
            assert_bundle(&f.dest, b"new binary", b"new resource");
            assert_bundle(&f.backup, b"old binary", b"old resource");
        }

        #[test]
        fn restore_refuses_changes_to_resources_and_executable() {
            for change in [RESOURCE, "Contents/Resources/added", BIN] {
                let f = Fixture::new();
                let mut guard = f.arm();
                f.install(&mut guard);
                fs::write(f.dest.join(change), b"third-party").unwrap();
                let err = guard.restore().unwrap_err();
                assert!(err.contains("will not detach"), "{err}");
                assert_eq!(fs::read(f.dest.join(change)).unwrap(), b"third-party");
                assert_eq!(fs::read(f.plugins.join("unrelated")).unwrap(), b"keep");
            }
        }

        #[test]
        fn restore_refuses_replaced_or_edited_backup() {
            for replace in [false, true] {
                let f = Fixture::new();
                write_bundle(&f.dest, b"old binary", b"old resource");
                let mut guard = f.arm();
                f.install(&mut guard);
                let old_backup = f.root.path.join("moved-original");
                if replace {
                    fs::rename(&f.backup, &old_backup).unwrap();
                    write_bundle(&f.backup, b"old binary", b"third-party");
                } else {
                    fs::write(f.backup.join(RESOURCE), b"third-party").unwrap();
                }
                let err = guard.restore().unwrap_err();
                assert!(err.contains("cannot verify original"), "{err}");
                assert_bundle(&f.backup, b"old binary", b"third-party");
                assert_bundle(&f.dest, b"new binary", b"new resource");
                if replace {
                    assert_bundle(&old_backup, b"old binary", b"old resource");
                }
            }
        }

        #[test]
        fn non_directory_metadata_error_is_not_absence() {
            let f = Fixture::new();
            let file = f.plugins.join("unrelated");
            assert_eq!(
                metadata_if_present(&file.join("child")).unwrap_err().kind(),
                io::ErrorKind::NotADirectory
            );
            assert!(require_absent(&file.join("child")).is_err());
            assert!(InstallGuard::arm_at(NAME, &file, || Ok(())).is_err());
            assert_eq!(fs::read(file).unwrap(), b"keep");
        }

        #[test]
        fn partial_copy_aborts_without_publishing() {
            let f = Fixture::new();
            write_bundle(&f.dest, b"old binary", b"old resource");
            symlink(f.source.join(BIN), f.source.join("last-symlink")).unwrap();
            let mut guard = f.arm();
            let workspace = guard.workspace.path.clone();
            let error = guard.install(&f.source, EXE).unwrap_err();
            assert!(error.contains("build output contains symlink"), "{error}");
            assert!(!workspace.join("candidate").exists());
            assert!(!f.dest.exists());
            assert_bundle(&f.backup, b"old binary", b"old resource");
            guard.restore().unwrap();
            assert_bundle(&f.dest, b"old binary", b"old resource");
            assert!(!workspace.exists());
        }

        #[test]
        fn missing_executable_aborts_without_publishing() {
            let f = Fixture::new();
            let mut guard = f.arm();
            let workspace = guard.workspace.path.clone();
            assert!(guard
                .install(&f.source, "wrong-name")
                .unwrap_err()
                .contains("missing regular executable"));
            assert!(!f.dest.exists());
            guard.restore().unwrap();
            assert!(!workspace.exists());
        }

        #[test]
        fn replaced_workspace_is_not_used_or_deleted() {
            let f = Fixture::new();
            let mut guard = f.arm();
            let workspace = guard.workspace.path.clone();
            let moved = f.root.path.join("moved-workspace");
            fs::rename(&workspace, &moved).unwrap();
            fs::create_dir(&workspace).unwrap();
            fs::write(workspace.join("foreign"), b"keep").unwrap();
            assert!(guard
                .install(&f.source, EXE)
                .unwrap_err()
                .contains("cannot verify private workspace"));
            assert!(guard
                .restore()
                .unwrap_err()
                .contains("cannot verify private workspace"));
            assert_eq!(fs::read(workspace.join("foreign")).unwrap(), b"keep");
            assert!(!f.dest.exists());
        }

        #[test]
        fn partial_copy_cleanup_preserves_untracked_entries() {
            let f = Fixture::new();
            let guard = f.arm();
            let stage_path = guard.workspace.path.join("candidate");
            create_private_dir(&stage_path).unwrap();
            let stage = Directory::open(&stage_path).unwrap();
            let meta = stage.verify().unwrap();
            let copied = BTreeMap::from([(PathBuf::new(), (meta.dev(), meta.ino()))]);
            fs::write(stage_path.join("foreign"), b"keep").unwrap();
            let source = Tree::capture(&f.source).unwrap();
            assert!(guard.remove_private_copy(&stage, &copied, &source).is_err());
            assert_eq!(fs::read(stage_path.join("foreign")).unwrap(), b"keep");
        }

        #[test]
        fn partial_copy_cleanup_preserves_modified_file() {
            let f = Fixture::new();
            let guard = f.arm();
            let stage_path = guard.workspace.path.join("candidate");
            create_private_dir(&stage_path).unwrap();
            let stage = Directory::open(&stage_path).unwrap();
            let meta = stage.verify().unwrap();
            let mut copied = BTreeMap::from([(PathBuf::new(), (meta.dev(), meta.ino()))]);
            let source = Tree::capture(&f.source).unwrap();
            source.copy_into(&stage_path, &mut copied).unwrap();
            let resource = stage_path.join(RESOURCE);
            fs::write(&resource, b"third party").unwrap();
            assert!(Tree::capture(&stage_path).unwrap().matches_copy(&copied));
            assert!(guard.remove_private_copy(&stage, &copied, &source).is_err());
            assert_eq!(fs::read(resource).unwrap(), b"third party");
        }

        #[test]
        fn recorded_removal_preserves_late_nested_addition() {
            let f = Fixture::new();
            let tree = Tree::capture(&f.source).unwrap();
            let foreign = f.source.join("Contents/Resources/foreign/nested");
            fs::create_dir_all(&foreign).unwrap();
            fs::write(foreign.join("file"), b"keep").unwrap();

            assert!(tree.remove_recorded(&f.source, &f.root).is_err());
            assert_eq!(fs::read(foreign.join("file")).unwrap(), b"keep");
        }

        #[test]
        fn recorded_removal_preserves_replaced_leaf_with_identical_bytes() {
            let f = Fixture::new();
            let tree = Tree::capture(&f.source).unwrap();
            let resource = f.source.join(RESOURCE);
            let moved = f.root.path.join("moved-resource");
            fs::rename(&resource, &moved).unwrap();
            fs::write(&resource, b"new resource").unwrap();
            let replacement = fs::symlink_metadata(&resource).unwrap();
            assert!(!same_node(
                &replacement,
                &fs::symlink_metadata(&moved).unwrap()
            ));

            assert!(tree.remove_recorded(&f.source, &f.root).is_err());
            assert!(same_node(
                &replacement,
                &fs::symlink_metadata(&resource).unwrap()
            ));
            assert_eq!(fs::read(resource).unwrap(), b"new resource");
        }

        #[test]
        fn recorded_removal_does_not_follow_replaced_parent() {
            let f = Fixture::new();
            let tree = Tree::capture(&f.source).unwrap();
            let parent = f.source.join("Contents/Resources");
            let moved = f.root.path.join("moved-resources");
            fs::rename(&parent, &moved).unwrap();
            let moved = moved.canonicalize().unwrap();
            symlink(&moved, &parent).unwrap();

            assert!(tree.remove_recorded(&f.source, &f.root).is_err());
            assert_eq!(fs::read_link(parent).unwrap(), moved);
            assert_eq!(fs::read(moved.join("data")).unwrap(), b"new resource");
        }

        #[test]
        fn refuses_unsafe_names_and_symlink_bundle_root() {
            let f = Fixture::new();
            for name in ["", ".", "..", "a/b", "a/", "/a"] {
                assert!(
                    InstallGuard::arm_at(name, &f.plugins, || Ok(())).is_err(),
                    "{name}"
                );
            }
            symlink(&f.source, &f.dest).unwrap();
            assert!(InstallGuard::arm_at(NAME, &f.plugins, || Ok(())).is_err());
            assert_eq!(fs::read_link(&f.dest).unwrap(), f.source);
        }

        #[test]
        fn retirement_refuses_replacement_after_snapshot() {
            let f = Fixture::new();
            let tree = Tree::capture(&f.source).unwrap();
            let expected = &tree.entries[Path::new(RESOURCE)];
            let resource = f.source.join(RESOURCE);
            let moved = f.root.path.join("moved-resource");
            let slot = f.root.path.join("retire-slot");
            fs::rename(&resource, &moved).unwrap();
            fs::write(&resource, b"new resource").unwrap();
            let replacement = fs::symlink_metadata(&resource).unwrap();

            assert!(retire_entry(&resource, &slot, expected).is_err());
            assert!(same_node(
                &replacement,
                &fs::symlink_metadata(&resource).unwrap()
            ));
            assert_eq!(fs::read(resource).unwrap(), b"new resource");
            assert_eq!(fs::read(moved).unwrap(), b"new resource");
            assert!(!slot.exists());
        }

        #[test]
        fn retirement_refuses_occupied_slot() {
            let f = Fixture::new();
            let tree = Tree::capture(&f.source).unwrap();
            let expected = &tree.entries[Path::new(RESOURCE)];
            let resource = f.source.join(RESOURCE);
            let slot = f.root.path.join("retire-slot");
            fs::write(&slot, b"keep").unwrap();

            let error = retire_entry(&resource, &slot, expected).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(resource).unwrap(), b"new resource");
            assert_eq!(fs::read(slot).unwrap(), b"keep");
        }
    }
}
