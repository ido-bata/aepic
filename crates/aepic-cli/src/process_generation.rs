#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct Generation([u32; 8]);

impl Generation {
    pub(crate) fn words(self) -> [u32; 8] {
        self.0
    }
}

#[cfg(target_os = "macos")]
mod darwin {
    use super::Generation;

    const TASK_AUDIT_TOKEN: i32 = 15;

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_name_for_pid(task: u32, pid: i32, port: *mut u32) -> i32;
        fn task_info(port: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
        fn mach_port_deallocate(task: u32, name: u32) -> i32;
        fn proc_signal_with_audittoken(token: *mut Generation, sig: i32) -> i32;
    }

    impl Generation {
        pub(crate) fn capture(pid: u32) -> Option<Self> {
            let pid = i32::try_from(pid).ok()?;
            if pid <= 0 {
                return None;
            }
            let mut port = 0;
            let mut token = Self([0; 8]);
            let mut count = 8;
            // SAFETY: The task-name right is released after the query;
            // TASK_AUDIT_TOKEN fills eight natural_t words.
            unsafe {
                let task = mach_task_self_;
                if task_name_for_pid(task, pid, &mut port) != 0 {
                    return None;
                }
                let status = task_info(
                    port,
                    TASK_AUDIT_TOKEN,
                    token.0.as_mut_ptr().cast(),
                    &mut count,
                );
                mach_port_deallocate(task, port);
                (status == 0 && count == 8).then_some(token)
            }
        }

        pub(crate) fn signal(mut self, sig: i32) -> bool {
            // SAFETY: Use the captured token, not a fresh PID lookup,
            // so the kernel checks the same generation at delivery.
            unsafe { proc_signal_with_audittoken(&mut self, sig) == 0 }
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Generation {
    pub(crate) fn capture(_: u32) -> Option<Self> {
        None
    }

    pub(crate) fn signal(self, _: i32) -> bool {
        false
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn generation_is_live_only_for_its_child() {
    const SIGWINCH: i32 = 28;
    let mut child = std::process::Command::new("/bin/cat")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let token = Generation::capture(child.id());
    let same = Generation::capture(child.id());
    let live = token.is_some_and(|t| t.signal(SIGWINCH));
    drop(child.stdin.take());
    let status = child.wait().unwrap();
    assert!(status.success());
    assert!(token == same);
    assert!(live);
    assert!(!token.unwrap().signal(SIGWINCH));
}
