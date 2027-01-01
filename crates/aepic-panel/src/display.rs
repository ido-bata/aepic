//! Panel display observations, independent of AE selection identity.
use std::cell::RefCell;
use std::sync::{Arc, Weak};

use aepic_core::{Ae, AeContext, AeError, Result};

thread_local! {
    static CURRENT: RefCell<Option<PanelRequest>> = const { RefCell::new(None) };
}

/// Evidence available for a panel-bound operation, not a visibility poll.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisplayStatus {
    /// Still inside the originating synchronous CPUI frame.
    SameFrame,
    /// The view lost its generation (hide, detach, replacement or drop).
    Expired,
    /// No observed transition, but continuity cannot be established.
    Unknown,
}

/// A weak reference to the originating display and synchronous frame.
/// Holding it neither keeps the panel alive nor registers a callback.
#[derive(Clone)]
pub struct PanelRequest {
    generation: Weak<()>,
    frame: Weak<()>,
}

trait Dispatch {
    type Host;

    fn submit<R: Send + 'static>(
        &self,
        job: impl FnOnce(&Self::Host) -> Result<R> + Send + 'static,
    ) -> Result<R>;
}

impl Dispatch for AeContext {
    type Host = Ae;

    fn submit<R: Send + 'static>(
        &self,
        job: impl FnOnce(&Ae) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.call(job)
    }
}

impl PanelRequest {
    /// Capture at the input that creates the request, never at delivery.
    /// Returns `None` outside a visible, attached native panel frame.
    pub fn capture() -> Option<Self> {
        CURRENT.with(|slot| {
            slot.borrow()
                .as_ref()
                .filter(|request| request.generation.strong_count() != 0)
                .cloned()
        })
    }

    /// A later frame is not proof that the dock stayed open in between.
    pub fn status(&self) -> DisplayStatus {
        if self.generation.strong_count() == 0 {
            DisplayStatus::Expired
        } else if Self::capture().is_some_and(|current| self.frame.ptr_eq(&current.frame)) {
            DisplayStatus::SameFrame
        } else {
            DisplayStatus::Unknown
        }
    }

    /// Require the originating synchronous frame both before submission and
    /// at delivery. Calls from workers fail without enqueueing or waiting for AE.
    /// Re-resolve the target separately and do not pump events before writing.
    pub fn call<R, F>(self, context: &AeContext, action: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Ae) -> Result<R> + Send + 'static,
    {
        self.dispatch(context, action)
    }

    fn dispatch<D: Dispatch, R: Send + 'static>(
        self,
        context: &D,
        action: impl FnOnce(&D::Host) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        // A reentrant queue drain can see the original frame even when the
        // caller could not. Checking only inside the job loses that distinction.
        self.require_same_frame()?;
        context.submit(move |ae| {
            self.require_same_frame()?;
            action(ae)
        })
    }

    fn require_same_frame(&self) -> Result<()> {
        match self.status() {
            DisplayStatus::SameFrame => Ok(()),
            DisplayStatus::Expired => Err(AeError::local("panel display expired")),
            DisplayStatus::Unknown => Err(AeError::local("panel display continuity unknown")),
        }
    }
}

// Native transitions may re-enter during a frame. Only the view owns a
// strong generation reference; a pending request can never revive it.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
#[doc(hidden)]
pub struct Display {
    generation: RefCell<Option<Arc<()>>>,
}

#[cfg(any(target_os = "macos", test))]
impl Display {
    #[doc(hidden)]
    pub fn hide(&self) {
        self.generation.replace(None);
    }

    #[doc(hidden)]
    pub fn show(&self) {
        self.generation.replace(Some(Arc::new(())));
    }

    #[doc(hidden)]
    pub fn frame<R>(&self, visible: bool, render: impl FnOnce() -> R) -> R {
        struct EndFrame;
        impl Drop for EndFrame {
            fn drop(&mut self) {
                CURRENT.set(None);
            }
        }
        if !visible {
            self.hide();
        } else if self.generation.borrow().is_none() {
            self.show();
        }
        let frame = Arc::new(());
        let request = self
            .generation
            .borrow()
            .as_ref()
            .map(|generation| PanelRequest {
                generation: Arc::downgrade(generation),
                frame: Arc::downgrade(&frame),
            });
        // Nested event processing breaks continuity of the suspended frame.
        CURRENT.set(request);
        let _end = EndFrame;
        render()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::mpsc;
    use std::time::Duration;

    fn capture() -> PanelRequest {
        PanelRequest::capture().unwrap()
    }

    #[test]
    fn hide_and_reopen_without_an_intervening_frame() {
        let view = Display::default();
        let old = view.frame(true, capture);
        view.hide();
        view.show();
        view.frame(true, || {
            assert_eq!(old.status(), DisplayStatus::Expired);
            let boundary = Inline::default();
            assert!(old.dispatch(&boundary, record).is_err());
            capture().dispatch(&boundary, record).unwrap();
            assert_eq!((boundary.submissions.get(), boundary.actions.get()), (1, 1));
        });
    }

    #[test]
    fn missed_transition_and_other_view_cannot_authorize_a_write() {
        let view = Display::default();
        let other = Display::default();
        let old = view.frame(true, capture);
        for next in [&view, &other] {
            next.frame(true, || {
                assert_eq!(old.status(), DisplayStatus::Unknown);
                assert!(old.clone().dispatch(&Inline::default(), record).is_err());
            });
        }
        drop(view);
        assert_eq!(old.status(), DisplayStatus::Expired);
    }

    #[test]
    fn hide_during_delivery_invalidates_the_frame() {
        let view = Display::default();
        view.frame(true, || {
            let pending = capture();
            view.hide();
            assert!(PanelRequest::capture().is_none());
            assert!(pending.dispatch(&Inline::default(), record).is_err());
        });
        view.frame(false, || assert!(PanelRequest::capture().is_none()));
        assert!(PanelRequest::capture().is_none());
    }

    #[test]
    fn nested_panel_cannot_restore_the_suspended_frame() {
        Display::default().frame(true, || {
            let suspended = capture();
            Display::default().frame(true, || {
                assert_eq!(suspended.status(), DisplayStatus::Unknown);
                assert_eq!(capture().status(), DisplayStatus::SameFrame);
            });
            assert_eq!(suspended.status(), DisplayStatus::Unknown);
            assert!(PanelRequest::capture().is_none());
        });
    }

    type Job = Box<dyn FnOnce() + Send>;

    struct WorkerQueue(mpsc::Sender<Job>);

    impl Dispatch for WorkerQueue {
        type Host = ();

        fn submit<R: Send + 'static>(
            &self,
            job: impl FnOnce(&()) -> Result<R> + Send + 'static,
        ) -> Result<R> {
            let (reply, result) = mpsc::channel();
            self.0
                .send(Box::new(move || reply.send(job(&())).unwrap()))
                .unwrap();
            result.recv_timeout(Duration::from_secs(5)).unwrap()
        }
    }

    #[test]
    fn worker_cannot_reenter_the_originating_frame() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        Display::default().frame(true, || {
            let request = capture();
            let (sender, queue) = mpsc::channel();
            let worker = WorkerQueue(sender);
            let actions = Arc::new(AtomicUsize::new(0));
            let count = actions.clone();
            let caller = std::thread::spawn(move || {
                assert_eq!(request.status(), DisplayStatus::Unknown);
                request.dispatch(&worker, move |_| {
                    count.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                })
            });
            // Pump the queue before joining. Rejection drops the only sender.
            let submissions = match queue.recv_timeout(Duration::from_secs(5)) {
                Ok(job) => {
                    job();
                    1
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => 0,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!("worker stalled"),
            };
            let result = caller.join().unwrap();
            assert_eq!((submissions, actions.load(Ordering::Relaxed)), (0, 0));
            assert!(result.is_err());
        });
    }

    #[derive(Default, Clone, Copy)]
    enum Transition<'a> {
        #[default]
        None,
        Hide(&'a Display),
        Reopen(&'a Display),
        Shutdown,
    }

    #[derive(Default)]
    struct Inline<'a> {
        submissions: Cell<usize>,
        actions: Cell<usize>,
        stopped: Cell<bool>,
        on_submit: Transition<'a>,
    }

    impl Dispatch for Inline<'_> {
        type Host = Cell<usize>;

        fn submit<R: Send + 'static>(
            &self,
            job: impl FnOnce(&Self::Host) -> Result<R> + Send + 'static,
        ) -> Result<R> {
            self.submissions.set(self.submissions.get() + 1);
            match self.on_submit {
                Transition::None => {}
                Transition::Hide(view) => view.hide(),
                Transition::Reopen(view) => {
                    view.hide();
                    view.show();
                }
                Transition::Shutdown => self.stopped.set(true),
            }
            if self.stopped.get() {
                return Err(AeError::local("dispatcher shut down"));
            }
            job(&self.actions)
        }
    }

    fn record(actions: &Cell<usize>) -> Result<()> {
        actions.set(actions.get() + 1);
        Ok(())
    }

    #[test]
    fn recheck_after_submission_before_action() {
        let view = Display::default();
        for (on_submit, expected) in [
            (Transition::None, 1),
            (Transition::Hide(&view), 0),
            (Transition::Reopen(&view), 0),
            (Transition::Shutdown, 0),
        ] {
            let boundary = Inline {
                on_submit,
                ..Default::default()
            };
            let result = view.frame(true, || capture().dispatch(&boundary, record));
            assert_eq!(boundary.submissions.get(), 1);
            assert_eq!(boundary.actions.get(), expected);
            assert_eq!(result.is_ok(), expected == 1);
        }
    }

    #[test]
    fn menu_bypasses_display_but_not_shutdown() {
        let view = Display::default();
        let boundary = Inline::default();
        let stale = view.frame(true, capture);
        view.hide();
        assert!(stale.dispatch(&boundary, record).is_err());
        assert_eq!((boundary.submissions.get(), boundary.actions.get()), (0, 0));
        boundary.submit(record).unwrap();
        assert_eq!((boundary.submissions.get(), boundary.actions.get()), (1, 1));

        view.frame(true, || {
            let pending = capture();
            boundary.stopped.set(true);
            assert!(pending.dispatch(&boundary, record).is_err());
            assert_eq!((boundary.submissions.get(), boundary.actions.get()), (2, 1));
            assert!(boundary.submit(record).is_err());
            assert_eq!((boundary.submissions.get(), boundary.actions.get()), (3, 1));
        });
    }

    #[test]
    fn unwound_frame_cannot_inherit_permission() {
        let view = Display::default();
        let request = view.frame(true, capture);
        let _ = std::panic::catch_unwind(|| Display::default().frame(true, || panic!("stop")));
        assert!(PanelRequest::capture().is_none());
        assert_eq!(request.status(), DisplayStatus::Unknown);
    }
}
