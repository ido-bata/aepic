//! Main-thread dispatch for AEGP calls.
//!
//! AEGP suite functions are only safe to invoke on AE's main thread.
//! [`Dispatcher`] serializes work onto that thread: foreign threads enqueue
//! a job and block on a channel; the AEGP idle hook (registered by
//! [`crate::plugin`]) drains the queue between AE idle cycles, and
//! `AEGP_CauseIdleRoutinesToBeCalled` wakes AE when work is pending.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

use crate::ae::Ae;
use crate::error::{AeError, Result};

/// A boxed job plus the channel that receives its outcome.
struct Job {
    run: Box<dyn FnOnce(&Ae) + Send>,
}

struct Inner {
    queue: VecDeque<Job>,
}

/// Outcome of a dispatched call: the boxed return value or the error.
type JobOutcome = std::result::Result<Box<dyn Any + Send>, AeError>;

/// Serializes closures onto the AE main thread.
///
/// Created once during plugin init on the main thread; shared with worker
/// threads through [`AeContext`](crate::context::AeContext). The raw `Ae`
/// pointer is only dereferenced inside [`Dispatcher::drain`], which the
/// idle hook invokes on the main thread. `Ae` outlives the dispatcher:
/// both live inside `PluginState`, and the idle hook is unregistered
/// before suites are released.
pub(crate) struct Dispatcher {
    inner: Arc<Mutex<Inner>>,
    /// `*const Ae` is only dereferenced on the main thread.
    ae: *const Ae,
    main_thread: ThreadId,
}

impl Dispatcher {
    /// Create the dispatcher. Must be called on AE's main thread.
    pub(crate) fn new(ae: &Ae) -> Self {
        Dispatcher {
            inner: Arc::new(Mutex::new(Inner {
                queue: VecDeque::new(),
            })),
            ae,
            main_thread: std::thread::current().id(),
        }
    }

    /// Drain queued jobs. Called only from the AEGP idle hook on the main
    /// thread.
    pub(crate) fn drain(&self) {
        loop {
            let job = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.queue.pop_front()
            };
            let Some(job) = job else { break };
            // SAFETY: `drain` runs on the AE main thread via the idle hook;
            // `ae` is valid for the plugin's lifetime.
            unsafe { (job.run)(&*self.ae) };
        }
    }

    /// A cloneable handle usable from any thread.
    pub(crate) fn context(&self) -> DispatchHandle {
        DispatchHandle {
            inner: self.inner.clone(),
            ae: self.ae,
            main_thread: self.main_thread,
        }
    }
}

/// `Send`-able handle to the dispatcher for worker threads.
#[derive(Clone)]
pub(crate) struct DispatchHandle {
    inner: Arc<Mutex<Inner>>,
    ae: *const Ae,
    main_thread: ThreadId,
}

// SAFETY: the handle never dereferences `ae` off the main thread — all
// suite access is funnelled through the queue drained by the idle hook on
// the main thread. `Inner` is a plain mutex-protected queue.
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
            // SAFETY: caller is the main thread; `ae` is valid for the
            // plugin's lifetime. The panic boundary keeps a plugin panic
            // from unwinding into AE's event loop.
            return catch_panic(|| unsafe { f(&*self.ae) });
        }
        let (tx0, rx): (Sender<JobOutcome>, Receiver<JobOutcome>) = channel();
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.queue.push_back(Job {
                run: Box::new(move |ae| {
                    // SAFETY: `run` is only invoked by `drain` on the AE
                    // main thread; `ae` is valid for the plugin's lifetime.
                    let out = catch_panic(|| f(ae)).map(|v| Box::new(v) as Box<dyn Any + Send>);
                    let _ = tx0.send(out);
                }),
            });
        }
        // Wake AE so the idle hook drains the queue promptly. The suite
        // call is documented as safe from non-main threads.
        // SAFETY: `ae` is valid; `cause_idle` only touches the utility suite.
        unsafe { (*self.ae).cause_idle() };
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
