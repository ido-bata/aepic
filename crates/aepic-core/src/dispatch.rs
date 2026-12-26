//! Main-thread dispatch for AEGP calls.
//!
//! AEGP suite functions are only safe to invoke on AE's main thread.
//! [`Dispatcher`] serializes work onto that thread: foreign threads enqueue
//! a job and block on a channel; the AEGP idle hook (registered by
//! [`crate::plugin`]) drains the queue between AE idle cycles, and
//! `AEGP_CauseIdleRoutinesToBeCalled` wakes AE when work is pending.
//!
//! # Shutdown contract
//!
//! [`Dispatcher::shutdown`] runs once, on the AE main thread, from the
//! plugin death hook before `PluginState` (and the `Ae` it borrows) is
//! dropped. After shutdown:
//!
//! - new [`DispatchHandle::call`]s fail immediately with
//!   [`AeError::local`], before any `Ae` dereference;
//! - jobs still queued are failed with the same error, releasing every
//!   blocked worker;
//! - the queue mutex orders shutdown against in-flight enqueues, so a
//!   foreign thread can never observe `shutdown == false`, enqueue, and
//!   then call `AEGP_CauseIdleRoutinesToBeCalled` on a freed `Ae`.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

use crate::ae::Ae;
use crate::error::{AeError, Result};
use crate::selection::SelectionWatch;

/// Outcome of a dispatched call: the boxed return value or the error.
type JobOutcome = std::result::Result<Box<dyn Any + Send>, AeError>;

/// A boxed job plus the channel that receives its outcome. The responder
/// lives outside the closure so [`Inner::shutdown`] can fail queued jobs
/// without running them.
struct Job {
    run: Box<dyn FnOnce(&Ae) -> JobOutcome + Send>,
    respond: Sender<JobOutcome>,
}

/// Wakes AE so the idle hook drains the queue promptly. In production this
/// calls `AEGP_CauseIdleRoutinesToBeCalled`; abstracted so shutdown and
/// enqueue ordering are testable without the SDK.
type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Send+Sync carrier for the `*const Ae` captured by the wake closure.
/// SAFETY: only dereferenced inside `Inner`'s mutex critical section,
/// which `shutdown` orders before `Ae` is freed (see module docs).
struct WakePtr(*const Ae);
unsafe impl Send for WakePtr {}
unsafe impl Sync for WakePtr {}

impl WakePtr {
    /// SAFETY: caller upholds the `Inner` mutex ordering documented on
    /// `WakePtr` — `Ae` is alive for every call.
    fn wake(&self) {
        unsafe { (*self.0).cause_idle() }
    }
}

struct Inner {
    queue: VecDeque<Job>,
    /// Set once, under this mutex, by [`Dispatcher::shutdown`]. Enqueue
    /// and wake happen inside the same critical section, so a thread that
    /// observes `shutdown == false` is guaranteed the `Ae` outlives its
    /// wake call.
    shutdown: bool,
    wake: WakeFn,
}

/// Serializes closures onto the AE main thread.
///
/// Created once during plugin init on the main thread; shared with worker
/// threads through [`AeContext`](crate::context::AeContext). The raw `Ae`
/// pointer is only dereferenced inside [`Dispatcher::drain`], which the
/// idle hook invokes on the main thread, and inside `DispatchHandle::call`
/// on the main thread — both before [`Dispatcher::shutdown`] can run,
/// because shutdown itself executes on that same thread.
pub(crate) struct Dispatcher {
    inner: Arc<Mutex<Inner>>,
    selection: Arc<SelectionWatch>,
    /// `*const Ae` is only dereferenced on the main thread.
    ae: *const Ae,
    main_thread: ThreadId,
}

impl Dispatcher {
    /// Create the dispatcher. Must be called on AE's main thread.
    pub(crate) fn new(ae: &Ae) -> Self {
        // Method call captures all of `wp` (not the disjoint `wp.0`
        // field), keeping the closure `Send + Sync`.
        let wp = WakePtr(ae as *const Ae);
        let wake: WakeFn = Arc::new(move || wp.wake());
        Dispatcher {
            selection: Arc::new(SelectionWatch::new()),
            inner: Arc::new(Mutex::new(Inner {
                queue: VecDeque::new(),
                shutdown: false,
                wake,
            })),
            ae,
            main_thread: std::thread::current().id(),
        }
    }

    /// Fail every pending and future call. Called from `Drop` (plugin
    /// death) on the AE main thread; idempotent.
    pub(crate) fn shutdown(&self) {
        let jobs = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.shutdown {
                return;
            }
            inner.shutdown = true;
            self.selection.shutdown();
            inner.queue.drain(..).collect::<Vec<_>>()
        };
        for job in jobs {
            let _ = job
                .respond
                .send(Err(AeError::local("AEGP dispatcher shut down")));
        }
    }

    /// Drain queued jobs. Called only from the AEGP idle hook on the main
    /// thread.
    pub(crate) fn drain(&self) {
        loop {
            let job = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.shutdown {
                    return;
                }
                inner.queue.pop_front()
            };
            let Some(job) = job else { break };
            // SAFETY: `drain` runs on the AE main thread via the idle hook;
            // `ae` is valid until `shutdown`, which cannot run concurrently
            // (same thread).
            let out = unsafe { catch_panic(|| (job.run)(&*self.ae)) };
            let _ = job.respond.send(out);
        }
    }

    /// A cloneable handle usable from any thread.
    pub(crate) fn context(&self) -> DispatchHandle {
        DispatchHandle {
            selection: self.selection.clone(),
            inner: self.inner.clone(),
            ae: self.ae,
            main_thread: self.main_thread,
        }
    }
}

impl Drop for Dispatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// `Send`-able handle to the dispatcher for worker threads.
#[derive(Clone)]
pub(crate) struct DispatchHandle {
    inner: Arc<Mutex<Inner>>,
    pub(crate) selection: Arc<SelectionWatch>,
    ae: *const Ae,
    main_thread: ThreadId,
}

// SAFETY: the handle never dereferences `ae` off the main thread — all
// suite access is funnelled through the queue drained by the idle hook on
// the main thread, and the wake call is ordered against `shutdown` by the
// shared mutex. `Inner` is a plain mutex-protected queue.
unsafe impl Send for DispatchHandle {}
unsafe impl Sync for DispatchHandle {}

impl DispatchHandle {
    /// Enqueue `f` for the main thread and block for its result.
    /// Same contract as [`Dispatcher::call`].
    pub(crate) fn call<R, F>(&self, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Ae) -> Result<R> + Send + 'static,
    {
        if std::thread::current().id() == self.main_thread {
            // Reject after shutdown before touching `ae`; on the main
            // thread no shutdown can interleave between this check and
            // the call itself.
            {
                let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.shutdown {
                    return Err(AeError::local("AEGP dispatcher shut down"));
                }
            }
            // SAFETY: caller is the main thread; `ae` is valid until
            // `shutdown`, which only runs on this thread. The panic
            // boundary keeps a plugin panic from unwinding into AE's
            // event loop.
            return catch_panic(|| unsafe { f(&*self.ae) });
        }
        let (tx, rx): (Sender<JobOutcome>, Receiver<JobOutcome>) = channel();
        {
            // The wake call stays inside the critical section: shutdown
            // takes the same mutex before `Ae` is freed, so `wake` can
            // never run against a dead `Ae`.
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.shutdown {
                return Err(AeError::local("AEGP dispatcher shut down"));
            }
            inner.queue.push_back(Job {
                run: Box::new(move |ae| {
                    catch_panic(|| f(ae)).map(|v| Box::new(v) as Box<dyn Any + Send>)
                }),
                respond: tx,
            });
            (inner.wake)();
        }
        match rx
            .recv()
            .map_err(|_| AeError::local("AEGP dispatcher channel closed"))?
        {
            Ok(v) => v
                .downcast::<R>()
                .map(|b| *b)
                .map_err(|_| AeError::local("AEGP dispatcher return type mismatch")),
            Err(e) => Err(e),
        }
    }
}

/// Run `f`, converting a panic into an [`AeError`] so plugin panics never
/// unwind through AE's C callbacks or the idle hook.
fn catch_panic<R, F>(f: F) -> Result<R>
where
    F: FnOnce() -> Result<R>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(res) => res,
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            Err(AeError::local(format!(
                "plugin panic on AE main thread: {msg}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    /// A dispatcher whose `ae` is null and whose wake is a test counter.
    /// Only exercises paths that never dereference `ae`: shutdown checks,
    /// enqueue ordering, and waiter release. Job execution itself is
    /// covered by the real-AE e2e suite.
    fn test_dispatcher() -> (Dispatcher, Arc<AtomicUsize>) {
        let wakes = Arc::new(AtomicUsize::new(0));
        let w = wakes.clone();
        (
            Dispatcher {
                selection: Arc::new(SelectionWatch::new()),
                inner: Arc::new(Mutex::new(Inner {
                    queue: VecDeque::new(),
                    shutdown: false,
                    wake: Arc::new(move || {
                        w.fetch_add(1, Ordering::SeqCst);
                    }),
                })),
                ae: std::ptr::null(),
                main_thread: std::thread::current().id(),
            },
            wakes,
        )
    }

    #[test]
    fn dispatch_shutdown_closes_subscriptions_held_by_worker_contexts() {
        let (d, _) = test_dispatcher();
        let ctx = crate::AeContext::new(d.context());
        ctx.sample_selection(); // No observers: must not dereference the null test AE.
        let observer = ctx.subscribe_selection().unwrap();
        d.shutdown();
        assert!(observer.try_recv().is_err());
        assert!(ctx.subscribe_selection().is_err());
        ctx.sample_selection();
    }

    #[test]
    fn call_after_shutdown_fails_without_touching_ae() {
        let (d, _) = test_dispatcher();
        d.shutdown();
        let handle = d.context();
        // Foreign-thread path: would enqueue + wake; must fail first.
        let err = std::thread::spawn(move || handle.call(|_| Ok::<(), AeError>(())).unwrap_err())
            .join()
            .unwrap();
        assert!(err.to_string().contains("shut down"), "{err}");
    }

    #[test]
    fn shutdown_releases_blocked_workers() {
        let (d, wakes) = test_dispatcher();
        let handle = d.context();
        let worker =
            std::thread::spawn(move || handle.call(|_| Ok::<(), AeError>(())).unwrap_err());
        // Wait until the job is queued and the worker is blocked on recv.
        for _ in 0..100 {
            if wakes.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(wakes.load(Ordering::SeqCst) > 0, "job was never enqueued");
        d.shutdown();
        let err = worker.join().unwrap();
        assert!(err.to_string().contains("shut down"), "{err}");
    }

    #[test]
    fn shutdown_twice_is_idempotent() {
        let (d, _) = test_dispatcher();
        d.shutdown();
        d.shutdown();
    }

    #[test]
    fn drop_shuts_down() {
        let (d, _) = test_dispatcher();
        let handle = d.context();
        drop(d);
        let err = std::thread::spawn(move || handle.call(|_| Ok::<(), AeError>(())).unwrap_err())
            .join()
            .unwrap();
        assert!(err.to_string().contains("shut down"), "{err}");
    }
}
