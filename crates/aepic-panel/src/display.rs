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

    /// Validate *inside* the AE dispatcher. Deferred operations are unsupported
    /// without continuous host observations. Re-resolve the editing target
    /// separately and do not yield or pump events before the write.
    pub fn call<R, F>(self, context: &AeContext, action: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Ae) -> Result<R> + Send + 'static,
    {
        context.call(move |ae| self.deliver(|| action(ae)))
    }

    fn deliver<R>(&self, action: impl FnOnce() -> Result<R>) -> Result<R> {
        match self.status() {
            DisplayStatus::SameFrame => action(),
            DisplayStatus::Expired => Err(AeError::local("panel display expired")),
            DisplayStatus::Unknown => Err(AeError::local("panel display continuity unknown")),
        }
    }
}

// Native transitions may re-enter during a frame. Only the view owns a
// strong generation reference; a pending request can never revive it.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub(crate) struct Display {
    generation: RefCell<Option<Arc<()>>>,
}

#[cfg(any(target_os = "macos", test))]
impl Display {
    pub(crate) fn hide(&self) {
        self.generation.replace(None);
    }

    pub(crate) fn show(&self) {
        self.generation.replace(Some(Arc::new(())));
    }

    pub(crate) fn frame<R>(&self, visible: bool, render: impl FnOnce() -> R) -> R {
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
            assert!(old.deliver::<()>(|| panic!("stale write")).is_err());
            assert_eq!(capture().deliver(|| Ok(42)).unwrap(), 42);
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
                assert!(old.deliver::<()>(|| panic!("unverified write")).is_err());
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
            assert!(pending.deliver::<()>(|| panic!("hidden write")).is_err());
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

    #[test]
    fn closing_a_panel_does_not_cancel_unbound_menu_actions() {
        let panel = Display::default();
        let request = panel.frame(true, capture);
        let panel_action = || request.deliver(|| Ok("panel"));
        let menu_action = || Ok::<_, AeError>("menu");
        panel.hide();
        let calls: Vec<_> = [panel_action(), menu_action()]
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(calls, ["menu"]);
    }

    #[test]
    fn worker_and_unwound_frame_cannot_inherit_permission() {
        let view = Display::default();
        let request = view.frame(true, || {
            let request = capture();
            let worker = request.clone();
            std::thread::spawn(move || assert_eq!(worker.status(), DisplayStatus::Unknown))
                .join()
                .unwrap();
            request
        });
        let _ = std::panic::catch_unwind(|| Display::default().frame(true, || panic!("stop")));
        assert!(PanelRequest::capture().is_none());
        assert_eq!(request.status(), DisplayStatus::Unknown);
    }
}
