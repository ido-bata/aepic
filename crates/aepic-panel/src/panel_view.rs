//! `AepicPanelView`: the `NSView` subclass AE's create-panel hook installs,
//! hosting a [`PanelBackend`] — today the CPUI adapter — inside the panel.
//!
//! Responsibilities kept here, out of the CPUI host:
//!
//! - AppKit event → backend input translation (pointer, buttons, scroll,
//!   keys, modifiers), with y-axis flip into CPUI's top-left space.
//! - Shortcut passthrough (spec US3): while no text widget has focus the
//!   view is not first responder, so Space / Cmd+Z reach AE untouched;
//!   while editing, keys go to CPUI and the previous first responder is
//!   restored afterwards.
//! - Frame presentation: `FrameImage` pixels → `CGImage` →
//!   `CALayer.contents`, plus cursor, clipboard and timed-wake handling.
//! - On-demand rendering only: frames run on input events, geometry
//!   changes and scheduled wakes — never on a display link.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aepic_core::ffi;
use cpui::{App, Key, KeyCode, Mods, Shortcut};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    define_class, msg_send, sel, AnyThread, ClassType, DefinedClass, MainThreadMarker,
    MainThreadOnly,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSEvent, NSEventModifierFlags, NSResponder, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowCollectionBehavior,
};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSObjectNSThreadPerformAdditions, NSObjectProtocol};
use objc2_quartz_core::CATransaction;

use crate::cpui_host::{CpuiHost, FrameImage, FrameOutcome, KeyInput};
use crate::display::Display;
use crate::presentation::{Background, FramePlan, Presentation};

/// Platform-side contract the view drives; implemented by [`CpuiHost`].
pub trait PanelBackend: 'static {
    /// Logical size in points and backing scale factor.
    fn resize(&mut self, width: f32, height: f32, scale: f32);
    fn pointer(&mut self, point: Option<(f32, f32)>);
    fn primary_button(&mut self, down: bool);
    fn secondary_button(&mut self, down: bool);
    fn middle_button(&mut self, down: bool);
    fn scroll(&mut self, dx: f32, dy: f32, precise: bool);
    fn key(&mut self, input: KeyInput);
    fn modifiers(&mut self, shift: bool, command: bool);
    fn frame(&mut self) -> FrameOutcome;
    fn ime_active(&self) -> bool;
    /// Opaque sRGB beneath the transparent frame, or `None` for legacy behavior.
    fn theme_background(&self) -> Option<(f64, f64, f64)> {
        None
    }
    fn retry_image(&mut self) {}
    /// Installs the callback a CPUI `ui.waker()` invokes from any thread;
    /// the view answers it by scheduling a frame on the main thread.
    /// Backends without a waker concept ignore it.
    fn set_wake_sink(&mut self, _sink: Arc<dyn Fn() + Send + Sync>) {}
}

impl<A: App> PanelBackend for CpuiHost<A> {
    fn resize(&mut self, width: f32, height: f32, scale: f32) {
        CpuiHost::resize(self, width, height, scale);
    }
    fn pointer(&mut self, point: Option<(f32, f32)>) {
        CpuiHost::pointer(self, point);
    }
    fn primary_button(&mut self, down: bool) {
        CpuiHost::primary_button(self, down);
    }
    fn secondary_button(&mut self, down: bool) {
        CpuiHost::secondary_button(self, down);
    }
    fn middle_button(&mut self, down: bool) {
        CpuiHost::middle_button(self, down);
    }
    fn scroll(&mut self, dx: f32, dy: f32, precise: bool) {
        CpuiHost::scroll(self, dx, dy, precise);
    }
    fn key(&mut self, input: KeyInput) {
        CpuiHost::key(self, input);
    }
    fn modifiers(&mut self, shift: bool, command: bool) {
        CpuiHost::modifiers(self, shift, command);
    }
    fn frame(&mut self) -> FrameOutcome {
        CpuiHost::frame(self)
    }
    fn ime_active(&self) -> bool {
        CpuiHost::ime_active(self)
    }
    fn theme_background(&self) -> Option<(f64, f64, f64)> {
        CpuiHost::theme_background(self)
    }
    fn retry_image(&mut self) {
        CpuiHost::retry_image(self);
    }
    fn set_wake_sink(&mut self, sink: Arc<dyn Fn() + Send + Sync>) {
        CpuiHost::set_wake_sink(self, sink);
    }
}

struct PanelViewIvars {
    display: Display,
    backend: RefCell<Option<Box<dyn PanelBackend>>>,
    /// First responder to restore when text focus ends.
    saved_first_responder: RefCell<Option<Retained<NSResponder>>>,
    /// Whether the view currently holds first responder for text input.
    text_focus: Cell<bool>,
    /// Earliest scheduled timed redraw.
    wake_deadline: Cell<Option<Instant>>,
    /// Last geometry pushed to the backend: (width, height, scale).
    geometry: Cell<(f32, f32, f32)>,
    /// Frame-presentation decision state; see [`Presentation`].
    presentation: RefCell<Presentation>,
}

define_class!(
    // SAFETY: NSView subclassing has no extra requirements here; all AE and
    // CPUI objects are touched on the main thread only, and `ivars` holds
    // Rust-owned values that outlive the view.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = PanelViewIvars]
    struct AepicPanelView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for AepicPanelView {}

    impl AepicPanelView {
        #[unsafe(method(viewDidHide))]
        fn view_did_hide(&self) {
            self.ivars().display.hide();
            // SAFETY: NSView lifecycle overrides forward the original selector.
            let _: () = unsafe { msg_send![super(self), viewDidHide] };
        }

        #[unsafe(method(viewDidUnhide))]
        fn view_did_unhide(&self) {
            self.ivars().display.show();
            let _: () = unsafe { msg_send![super(self), viewDidUnhide] };
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, window: Option<&NSWindow>) {
            self.ivars().display.hide();
            let _: () = unsafe { msg_send![super(self), viewWillMoveToWindow: window] };
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: `layout` has no parameters and always succeeds.
            let _: () = unsafe { msg_send![super(self), layout] };
            self.sync_geometry();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: objc2_foundation::NSSize) {
            // SAFETY: `setFrameSize:` takes an NSSize and returns void.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.sync_geometry();
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn view_did_change_backing_properties(&self) {
            // SAFETY: no parameters, returns void.
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            self.sync_geometry();
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            // SAFETY: no parameters, returns void.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            let options = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect;
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    self.bounds(),
                    options,
                    Some(self.as_any_object()),
                    None,
                )
            };
            self.addTrackingArea(&area);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.primary_button(true));
            self.render_frame();
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.primary_button(false));
            self.render_frame();
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.render_frame();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.render_frame();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.render_frame();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.with_backend(|b| b.pointer(None));
            self.render_frame();
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.secondary_button(true));
            self.render_frame();
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.secondary_button(false));
            self.render_frame();
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.render_frame();
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.middle_button(true));
            self.render_frame();
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.with_input_backend(|b| b.middle_button(false));
            self.render_frame();
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &NSEvent) {
            self.pointer_event(event);
            self.render_frame();
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            self.sync_modifiers(event);
            // AppKit reports positive deltas for scroll-up; CPUI wants
            // positive downwards, so negate both axes.
            let precise = event.hasPreciseScrollingDeltas();
            let dx = -event.scrollingDeltaX() as f32;
            let dy = -event.scrollingDeltaY() as f32;
            self.with_input_backend(|b| b.scroll(dx, dy, precise));
            self.render_frame();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            self.dispatch_key_down(event);
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, _event: &NSEvent) {
            // CPUI's Input is press-based; releases carry no state.
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            self.sync_modifiers(event);
            self.render_frame();
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            if !self.backend_ime_active() {
                // SAFETY: `nextResponder` returns nil or a live responder.
                return unsafe { self.nextResponder() }
                    .is_some_and(|next| next.performKeyEquivalent(event))
                    .into();
            }
            self.sync_modifiers(event);
            if let Some(input) = key_input(event) {
                self.with_input_backend(|b| b.key(input));
                self.render_frame();
            }
            true
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &objc2_foundation::NSTimer) {
            self.render_frame();
        }

        /// Main-thread entry for backend wake requests (`ui.waker()`);
        /// delivered via `performSelectorOnMainThread` from any thread.
        #[unsafe(method(renderFrameFromWake:))]
        fn render_frame_from_wake(&self, _sender: Option<&AnyObject>) {
            self.render_frame();
        }

        /// E2E ready-marker poll (`e2e` feature only); a no-op selector
        /// in release builds so the run loop target stays valid either
        /// way. Only marks readiness — commands execute exclusively in
        /// the AEGP idle hook via `harness::poll`, the sole context
        /// where AEGP project access is legal.
        #[unsafe(method(pollTrigger:))]
        fn poll_trigger(&self, _timer: &objc2_foundation::NSTimer) {
            #[cfg(feature = "e2e")]
            crate::harness::poll_ready();
        }

    }
);

impl AepicPanelView {
    /// Builds the view around `backend` (a [`CpuiHost`] in practice).
    pub fn new(mtm: MainThreadMarker, backend: Box<dyn PanelBackend>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PanelViewIvars {
            display: Display::default(),
            backend: RefCell::new(Some(backend)),
            saved_first_responder: RefCell::new(None),
            text_focus: Cell::new(false),
            wake_deadline: Cell::new(None),
            geometry: Cell::new((0.0, 0.0, 1.0)),
            presentation: RefCell::new(Presentation::default()),
        });
        // SAFETY: NSView's `init` signature is correct.
        unsafe { msg_send![super(this), init] }
    }

    fn with_backend<R>(&self, f: impl FnOnce(&mut dyn PanelBackend) -> R) -> Option<R> {
        let mut slot = self.ivars().backend.try_borrow_mut().ok()?;
        slot.as_mut().map(|b| f(&mut **b))
    }

    fn with_input_backend(&self, f: impl FnOnce(&mut dyn PanelBackend)) -> bool {
        self.ivars().presentation.borrow().accepts_input() && self.with_backend(f).is_some()
    }

    fn backend_ime_active(&self) -> bool {
        self.with_backend(|b| b.ime_active()).unwrap_or(false)
    }

    /// Requests one frame pass from any thread: hops to the main run loop
    /// and runs [`Self::render_frame`] there. Installed as the backend's
    /// wake sink so `ui.waker()` works for plugin worker threads.
    fn request_frame_from_any_thread(&self) {
        // SAFETY: `performSelectorOnMainThread` is callable from any thread;
        // `renderFrameFromWake:` takes an optional object we pass as nil.
        unsafe {
            self.performSelectorOnMainThread_withObject_waitUntilDone(
                sel!(renderFrameFromWake:),
                None,
                false,
            );
        }
    }

    /// Pushes the view's current bounds and backing scale to the backend.
    pub(crate) fn sync_geometry(&self) {
        let bounds = self.bounds();
        let scale = self.window().map(|w| w.backingScaleFactor()).unwrap_or(1.0) as f32;
        let geometry = (bounds.size.width as f32, bounds.size.height as f32, scale);
        if self.ivars().geometry.get() == geometry {
            return;
        }
        if self
            .with_backend(|b| b.resize(geometry.0, geometry.1, geometry.2))
            .is_some()
        {
            self.ivars().geometry.set(geometry);
            self.ivars()
                .presentation
                .borrow_mut()
                .note_geometry_change();
            self.render_frame();
        }
    }

    /// Shared `keyDown:` decision: editing keys go to CPUI, everything
    /// else is forwarded down the responder chain (spec US3).
    fn dispatch_key_down(&self, event: &NSEvent) -> bool {
        self.sync_modifiers(event);
        if !self.backend_ime_active() {
            self.forward_key(event);
            return true;
        }
        self.deliver_editing_key(event)
    }

    fn deliver_editing_key(&self, event: &NSEvent) -> bool {
        if let Some(input) = key_input(event) {
            let delivered = self.with_input_backend(|b| b.key(input));
            self.render_frame();
            return delivered;
        }
        false
    }

    /// Runs frames until the outcome settles, applying each result.
    fn render_frame(&self) {
        for _ in 0..8 {
            let view = self.as_super();
            let visible = !view.isHiddenOrHasHiddenAncestor()
                && view.window().is_some_and(|window| window.isVisible());
            let rendered = self.ivars().display.frame(visible, || {
                self.with_backend(|b| {
                    let frame = b.frame();
                    (frame, b.theme_background())
                })
            });
            let Some((outcome, background)) = rendered else {
                return;
            };
            let repaint = outcome.repaint;
            if !self.apply_outcome(outcome, background) || !repaint {
                return;
            }
        }
    }

    fn apply_outcome(&self, outcome: FrameOutcome, background: Option<Background>) -> bool {
        // Copy and cut emit text once, even when this frame needs a presentation retry.
        if let Some(text) = outcome.clipboard {
            write_clipboard(&text);
        }
        let plan = self
            .ivars()
            .presentation
            .borrow_mut()
            .select(outcome.image, background);
        let committed = self.try_present(&plan);
        if self
            .ivars()
            .presentation
            .borrow_mut()
            .settle(plan, committed)
        {
            self.with_backend(|b| b.retry_image());
            self.update_first_responder(outcome.ime_active);
            self.schedule_wake(Instant::now() + Duration::from_millis(100));
            return false;
        }
        self.apply_cursor(outcome.cursor);
        self.update_first_responder(outcome.ime_active);
        match outcome.wake {
            Some(at) => self.schedule_wake(at),
            None => self.ivars().wake_deadline.set(None),
        }
        if outcome.quit {
            ffi::log_line("aepic: cpui app requested quit (ignored in panel)");
        }
        true
    }

    /// Commits the pre-frame fallback background through the same
    /// presentation path as regular frames. The view is not in the window
    /// hierarchy yet, so a missing layer simply leaves the state owed;
    /// the first real frame settles it.
    fn prime_background(&self, background: Option<Background>) {
        let plan = self
            .ivars()
            .presentation
            .borrow_mut()
            .select(None, background);
        let committed = self.try_present(&plan);
        self.ivars()
            .presentation
            .borrow_mut()
            .settle(plan, committed);
    }

    /// Commit the planned pixels and their composition background
    /// together, without animation. Returns `false` when the platform
    /// could not perform the commit; [`Presentation::settle`] decides
    /// what that means for the retry and input gates.
    fn try_present(&self, plan: &FramePlan) -> bool {
        let cg_image = match &plan.image {
            Some(image) => match cg_image_from_frame(image) {
                Some(image) => Some(image),
                None => return false,
            },
            None if plan.require_image => return false,
            None => None,
        };
        if cg_image.is_none() && plan.changed_background.is_none() {
            return true;
        }
        let Some(layer) = self.layer() else {
            return false;
        };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if let Some(cg_image) = cg_image {
            // SAFETY: `CGImage` is toll-free bridged; the pointer is a valid
            // Objective-C object for the duration of the call, and
            // `setContents` retains it.
            let object = unsafe { &*(CFRetained::as_ptr(&cg_image).as_ptr() as *const AnyObject) };
            unsafe { layer.setContents(Some(object)) };
        }
        if let Some((red, green, blue)) = plan.changed_background {
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0);
            layer.setBackgroundColor(Some(&color.CGColor()));
        }
        CATransaction::commit();
        true
    }

    fn apply_cursor(&self, cursor: cpui::CursorIcon) {
        use cpui::CursorIcon as C;
        let ns_cursor = match cursor {
            C::Pointer => Some(objc2_app_kit::NSCursor::pointingHandCursor()),
            C::Text | C::VerticalText => Some(objc2_app_kit::NSCursor::IBeamCursor()),
            C::Wait | C::Progress => Some(objc2_app_kit::NSCursor::operationNotAllowedCursor()),
            _ => None,
        };
        if let Some(cursor) = ns_cursor {
            cursor.set();
        }
    }

    /// Hands first responder to this view while a text widget has CPUI
    /// focus, and restores the previous responder when it lets go — the
    /// mechanism behind spec US3's shortcut passthrough.
    fn update_first_responder(&self, ime_active: bool) {
        if self.ivars().text_focus.replace(ime_active) == ime_active {
            return;
        }
        let Some(window) = self.window() else {
            return;
        };
        if ime_active {
            let current = window.firstResponder();
            let is_self = current
                .as_deref()
                .is_some_and(|r| std::ptr::eq(r, self.responder()));
            if !is_self {
                if self.ivars().saved_first_responder.borrow().is_none() {
                    *self.ivars().saved_first_responder.borrow_mut() = current;
                }
                window.makeFirstResponder(Some(self.responder()));
            }
        } else {
            let saved = self.ivars().saved_first_responder.borrow_mut().take();
            if let Some(saved) = saved {
                if !window.makeFirstResponder(Some(&*saved)) {
                    window.makeFirstResponder(None);
                }
            }
        }
    }

    /// This view as an `NSResponder` (for first-responder calls).
    fn responder(&self) -> &NSResponder {
        self.as_super()
    }

    /// Executes one protocol line; returns `ok ...` or `err ...`.
    #[cfg(feature = "e2e")]
    fn e2e_execute(&self, line: &str) -> String {
        let mut parts = line.split_whitespace();
        let Some(verb) = parts.next() else {
            return "err empty command".into();
        };
        match verb {
            "click" => {
                let (Some(x), Some(y)) = (parts.next(), parts.next()) else {
                    return "err click needs <x> <y>".into();
                };
                match (x.parse::<f32>(), y.parse::<f32>()) {
                    (Ok(x), Ok(y)) => match self.simulate_click(x, y) {
                        Ok(()) => "ok".into(),
                        Err(e) => format!("err {e}"),
                    },
                    _ => "err click coords must be numbers".into(),
                }
            }
            "scroll" => {
                let (Some(x), Some(y), Some(dx), Some(dy)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    return "err scroll needs <x> <y> <dx> <dy>".into();
                };
                match (
                    x.parse::<f32>(),
                    y.parse::<f32>(),
                    dx.parse::<f32>(),
                    dy.parse::<f32>(),
                ) {
                    (Ok(x), Ok(y), Ok(dx), Ok(dy)) => {
                        if !self.with_input_backend(|b| {
                            b.pointer(Some((x, y)));
                            b.scroll(dx, dy, true);
                        }) {
                            return "err scroll not dispatched".into();
                        }
                        self.render_frame();
                        "ok".into()
                    }
                    _ => "err scroll args must be numbers".into(),
                }
            }
            "key" | "key_text" | "key_os" => {
                let Some(spec) = parts.next() else {
                    return format!("err {verb} needs a key name");
                };
                // Remaining text keeps its spaces; a leading modifier token
                // (`cmd`, `cmd+shift`, ...) is consumed as modifiers.
                let rest = line
                    .splitn(3, char::is_whitespace)
                    .nth(2)
                    .unwrap_or("")
                    .trim();
                let (mods, text) = split_key_tail(rest);
                let result = if verb == "key_os" {
                    // OS-level delivery: CGEventPostToPid reaches
                    // NSApp.sendEvent, so menu key equivalents (Cmd+Z)
                    // work — unlike `key`, which stops at the responder
                    // chain. Text is meaningless at this level.
                    post_os_key(spec, mods)
                } else {
                    self.simulate_key(spec, mods, text, verb == "key_text")
                };
                match result {
                    Ok(()) => "ok".into(),
                    Err(e) => format!("err {e}"),
                }
            }
            "state" => match aepic_core::harness::state_json() {
                Some(json) => format!("ok {json}"),
                None => "err no state provider registered".into(),
            },
            "invoke" => {
                let Some(name) = parts.next() else {
                    return "err invoke needs a name".into();
                };
                let args = line
                    .splitn(3, char::is_whitespace)
                    .nth(2)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("null");
                match aepic_core::harness::invoke_json(name, args) {
                    Ok(json) => format!("ok {json}"),
                    Err(e) => format!("err {e}"),
                }
            }
            other => format!("err unknown command `{other}`"),
        }
    }

    /// Primary-button click at logical (top-left origin) panel coords.
    #[cfg(feature = "e2e")]
    fn simulate_click(&self, x: f32, y: f32) -> Result<(), &'static str> {
        if !self.with_input_backend(|b| {
            b.pointer(Some((x, y)));
            b.primary_button(true);
        }) {
            return Err("panel click not dispatched");
        }
        self.render_frame();
        if !self.with_input_backend(|b| b.primary_button(false)) {
            return Err("panel click interrupted after button down");
        }
        self.render_frame();
        Ok(())
    }

    /// Synthetic `keyDown:` normally uses the same focus and forwarding
    /// decision as a real key press (US3). Text-only input never forwards.
    #[cfg(feature = "e2e")]
    fn simulate_key(
        &self,
        name: &str,
        mods: &str,
        text: Option<&str>,
        text_only: bool,
    ) -> Result<(), String> {
        use objc2_app_kit::{NSEventType, NSGraphicsContext};
        use objc2_foundation::{NSPoint, NSString};

        let (key_code, characters) = key_spec(name, text)?;
        let flags = modifier_flags(mods);
        let chars = NSString::from_str(&characters);
        let uchars = NSString::from_str(&characters.to_lowercase());
        let window_number = self.window().map(|w| w.windowNumber()).unwrap_or(0);
        // SAFETY: all arguments are valid for the duration of the call;
        // a nil graphics context is accepted for synthetic events.
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown,
                NSPoint::new(0.0, 0.0),
                flags,
                0.0,
                window_number,
                None::<&NSGraphicsContext>,
                &chars,
                &uchars,
                false,
                key_code,
            )
        .ok_or_else(|| "failed to build synthetic key event".to_string())?;
        let delivered = if text_only {
            if !self.backend_ime_active() {
                return Err("panel text input is not focused".into());
            }
            self.sync_modifiers(&event);
            self.deliver_editing_key(&event)
        } else {
            self.dispatch_key_down(&event)
        };
        if delivered {
            Ok(())
        } else {
            Err("panel key not dispatched".into())
        }
    }

    /// This view as `AnyObject` (for APIs typed on the root class).
    fn as_any_object(&self) -> &AnyObject {
        // SAFETY: upcasting along the class hierarchy never changes the
        // object pointer.
        unsafe { &*(self.as_super() as *const NSView as *const AnyObject) }
    }

    /// Schedules the one-shot `tick:` that runs the next timed frame.
    fn schedule_wake(&self, at: Instant) {
        let deadline = self.ivars().wake_deadline.get();
        if deadline == Some(at) {
            return;
        }
        self.ivars().wake_deadline.set(Some(at));
        let delay = at
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            .max(0.01);
        unsafe {
            objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                delay,
                self.as_any_object(),
                sel!(tick:),
                None,
                false,
            );
        }
    }

    /// NSEvent window point → CPUI logical point (top-left origin, y down).
    fn pointer_event(&self, event: &NSEvent) {
        self.sync_modifiers(event);
        let point = event.locationInWindow();
        // `convertPoint:fromView:` with a nil view converts window
        // coordinates into this view's (bottom-left origin, points).
        let local = self.convertPoint_fromView(point, None);
        let bounds = self.bounds();
        let cpui_point = (local.x as f32, (bounds.size.height - local.y) as f32);
        self.with_input_backend(|b| b.pointer(Some(cpui_point)));
    }

    /// Forwards a key event down the responder chain when CPUI has no
    /// text focus — the other half of spec US3.
    fn forward_key(&self, event: &NSEvent) {
        // SAFETY: `nextResponder` returns nil or a live responder; calling
        // `keyDown:` on it is standard responder-chain forwarding.
        if let Some(next) = unsafe { self.nextResponder() } {
            next.keyDown(event);
        }
    }

    /// Mirrors the event's modifier state into the backend before input.
    fn sync_modifiers(&self, event: &NSEvent) {
        let flags = event.modifierFlags();
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let command = flags.contains(NSEventModifierFlags::Command);
        self.with_backend(|b| b.modifiers(shift, command));
    }
}

/// `Retained<AepicPanelView>` wrapper for the wake sink: the sink is
/// `Send + Sync` because it only calls
/// `performSelectorOnMainThread`, which is documented for any thread and
/// delivers `renderFrameFromWake:` on the main run loop.
struct WakeView(Retained<AepicPanelView>);
unsafe impl Send for WakeView {}
unsafe impl Sync for WakeView {}

impl WakeView {
    /// Method receiver keeps closures capturing the whole `WakeView`
    /// (disjoint capture would otherwise grab the `!Send` `Retained`).
    fn request_frame(&self) {
        self.0.request_frame_from_any_thread();
    }
}

/// Installs a panel view hosting `backend` into AE's container view and
/// draws the first frame. Called from the create-panel hook on the AE main
/// thread; the container retains the view.
pub fn install_panel(container: &NSView, mtm: MainThreadMarker, backend: Box<dyn PanelBackend>) {
    let view = AepicPanelView::new(mtm, backend);
    // `ui.waker()` → main-thread frame request. The sink retains the view,
    // forming a cycle the framework already accepts: no delete-panel hook
    // exists, so the view lives until the plugin unloads (process exit),
    // matching the e2e executor's "plugin lifetime" retention.
    let wake_view = WakeView(view.clone());
    view.with_backend(|b| b.set_wake_sink(Arc::new(move || wake_view.request_frame())));
    let nsview = view.as_super();
    let bounds = container.bounds();
    nsview.setFrame(bounds);
    nsview.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    // The CPUI frame presents through `layer.contents`; a fallback dark
    // background covers the gap before the first frame lands.
    nsview.setWantsLayer(true);
    let initial_background = view.with_backend(|b| b.theme_background()).flatten();
    view.prime_background(initial_background.or(Some((24.0 / 255.0, 24.0 / 255.0, 27.0 / 255.0))));

    container.addSubview(nsview);
    // The window (and its backing scale) is known only after the view is
    // in the hierarchy; push the real geometry and draw the first frame.
    view.sync_geometry();

    // E2E builds keep a run-loop timer only to publish the ready marker;
    // the selector is a no-op without the `e2e` feature. The AEGP idle
    // hook (registered by the plugin entry point) executes protocol
    // commands — the only context where AEGP project access is legal.
    #[cfg(feature = "e2e")]
    unsafe {
        objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
            0.4,
            view.as_any_object(),
            sel!(pollTrigger:),
            None,
            true,
        );
        // The executor keeps the view alive for the plugin's lifetime.
        let executor_view = view.clone();
        crate::harness::set_executor(Box::new(move |line| executor_view.e2e_execute(line)));
    }

    // Keep the panel reachable on every Space so it stays visible
    // regardless of which desktop After Effects was launched on.
    if let Some(window) = nsview.window() {
        let behavior = window.collectionBehavior() | NSWindowCollectionBehavior::CanJoinAllSpaces;
        window.setCollectionBehavior(behavior);
    }
}

/// Builds a `CGImage` view of the frame's `0xAARRGGBB` pixels.
///
/// Little-endian memory of `0xAARRGGBB` is `B,G,R,A` bytes, which is
/// exactly `kCGImageByteOrder32Little | kCGImageAlphaPremultipliedFirst`.
fn cg_image_from_frame(image: &FrameImage) -> Option<CFRetained<CGImage>> {
    let len = image.pixels.len().checked_mul(4)?;
    // SAFETY: `pixels` is a live `Vec<u32>`; the byte view covers it exactly.
    let bytes = unsafe { std::slice::from_raw_parts(image.pixels.as_ptr().cast::<u8>(), len) };
    let data = CFData::from_bytes(bytes);
    let provider = CGDataProvider::with_cf_data(Some(data.as_ref()))?;
    let space = CGColorSpace::new_device_rgb()?;
    let info = CGBitmapInfo(
        CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
    );
    // SAFETY: all arguments are valid for the duration of the call.
    unsafe {
        CGImage::new(
            image.width as usize,
            image.height as usize,
            8,
            32,
            image.width as usize * 4,
            Some(space.as_ref()),
            info,
            Some(provider.as_ref()),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// Writes text to the general pasteboard (CPUI copy/cut output).
fn write_clipboard(text: &str) {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    let string = NSString::from_str(text);
    // SAFETY: `NSPasteboardTypeString` is a valid static NSString pointer.
    unsafe { board.setString_forType(&string, NSPasteboardTypeString) };
}

/// Maps an `NSEvent` key press to CPUI input, mirroring the semantics of
/// cpui's own winit `View::key` (which we bypass): every press produces a
/// `Shortcut` record; plain characters additionally carry their committed
/// text (the host resolves editing keys and paste chords).
fn key_input(event: &NSEvent) -> Option<KeyInput> {
    let flags = event.modifierFlags();
    let mods = Mods {
        cmd: flags.contains(NSEventModifierFlags::Command),
        ctrl: flags.contains(NSEventModifierFlags::Control),
        alt: flags.contains(NSEventModifierFlags::Option),
        shift: flags.contains(NSEventModifierFlags::Shift),
    };
    let key = match named_key(event.keyCode()) {
        Some(key) => KeyCode::Named(key),
        None => KeyCode::Char(shortcut_char(event)?),
    };
    let shortcut = Shortcut { mods, key };
    // Characters without Command/Control type text (`types_text` in cpui);
    // the host ignores `text` when the chord resolves to an editing key.
    let text = match key {
        KeyCode::Char(_) if !mods.cmd && !mods.ctrl => event_characters(event),
        _ => None,
    };
    Some(KeyInput { shortcut, text })
}

/// `NSEvent` virtual keycode → CPUI named key.
fn named_key(key_code: u16) -> Option<Key> {
    Some(match key_code {
        36 | 76 => Key::Enter, // Return, keypad Enter
        48 => Key::Tab,
        49 => Key::Space,
        51 => Key::Backspace, // Delete (backspace)
        117 => Key::Delete,   // Forward Delete
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        53 => Key::Escape,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        122 => Key::F1,
        120 => Key::F2,
        99 => Key::F3,
        118 => Key::F4,
        96 => Key::F5,
        97 => Key::F6,
        98 => Key::F7,
        100 => Key::F8,
        101 => Key::F9,
        109 => Key::F10,
        103 => Key::F11,
        111 => Key::F12,
        _ => return None,
    })
}

/// The unmodified character a key stands for, lowercased — used for the
/// `Shortcut` record (Cmd+Shift+S must still name `s`).
fn shortcut_char(event: &NSEvent) -> Option<char> {
    let text = event.charactersIgnoringModifiers()?;
    text.to_string()
        .chars()
        .next()
        .map(|c| c.to_ascii_lowercase())
}

/// The committed text for plain character keys (`characters` applies
/// Shift/Option, so `A` types `A` and Option chords type their glyphs).
fn event_characters(event: &NSEvent) -> Option<String> {
    let text = event.characters()?;
    let s = text.to_string();
    if s.chars().any(char::is_control) {
        return None;
    }
    Some(s)
}

/// Splits a `key` command tail into `(modifiers, text)`: a leading token
/// made only of modifier names (`cmd`, `cmd+shift`, ...) is the modifier
/// set; everything after it is literal text to type.
#[cfg(feature = "e2e")]
fn split_key_tail(rest: &str) -> (&str, Option<&str>) {
    let rest = rest.trim_start();
    if rest.is_empty() {
        return ("", None);
    }
    let (first, tail) = match rest.find(char::is_whitespace) {
        Some(i) => (&rest[..i], rest[i..].trim_start()),
        None => (rest, ""),
    };
    if is_modifier_token(first) {
        (first, (!tail.is_empty()).then_some(tail))
    } else {
        ("", Some(rest))
    }
}

#[cfg(feature = "e2e")]
fn is_modifier_token(token: &str) -> bool {
    !token.is_empty()
        && token.split('+').all(|m| {
            matches!(
                m.trim().to_ascii_lowercase().as_str(),
                "cmd" | "command" | "ctrl" | "control" | "alt" | "opt" | "option" | "shift"
            )
        })
}

/// `key`/`key_os` command name → virtual keyCode for named (non-printable)
/// keys. Printable characters return `None`; callers fall back to
/// character-based (`key`) or ANSI-table (`key_os`) handling.
#[cfg(feature = "e2e")]
fn named_key_code(lower: &str) -> Option<u16> {
    Some(match lower {
        "enter" | "return" => 36,
        "tab" => 48,
        "space" => 49,
        "backspace" | "delete" => 51,
        "forwarddelete" => 117,
        "home" => 115,
        "end" => 119,
        "pageup" => 116,
        "pagedown" => 121,
        "escape" | "esc" => 53,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "f1" => 122,
        "f2" => 120,
        "f3" => 99,
        "f4" => 118,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f8" => 100,
        "f9" => 101,
        "f10" => 109,
        "f11" => 103,
        "f12" => 111,
        _ => return None,
    })
}

/// `key` command name → `(virtual keyCode, characters)`. Printable
/// single characters use keyCode 0 with the character in `characters`;
/// `charactersIgnoringModifiers` is derived by lowercasing.
#[cfg(feature = "e2e")]
fn key_spec(name: &str, text: Option<&str>) -> Result<(u16, String), String> {
    let lower = name.to_ascii_lowercase();
    let code = match named_key_code(&lower) {
        Some(code) => code,
        None if lower.chars().count() == 1 => 0,
        None => return Err(format!("unknown key `{name}`")),
    };
    let characters = match (code, text) {
        (0, Some(t)) if !t.is_empty() => t.to_string(),
        (0, _) => name.to_string(),
        (_, Some(t)) if !t.is_empty() => t.to_string(),
        _ => String::new(),
    };
    Ok((code, characters))
}

/// `cmd+shift`-style modifier list → `NSEventModifierFlags`.
#[cfg(feature = "e2e")]
fn modifier_flags(mods: &str) -> NSEventModifierFlags {
    let mut flags = NSEventModifierFlags::empty();
    for m in mods.split('+') {
        flags |= match m.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" => NSEventModifierFlags::Command,
            "ctrl" | "control" => NSEventModifierFlags::Control,
            "alt" | "opt" | "option" => NSEventModifierFlags::Option,
            "shift" => NSEventModifierFlags::Shift,
            _ => NSEventModifierFlags::empty(),
        };
    }
    flags
}

/// Posts a synthetic key event at OS level: `CGEventPostToPid` into
/// this process (AE). The event travels `NSApp.sendEvent`, so menu key
/// equivalents — Cmd+Z undo, Cmd+S save — resolve exactly as they would
/// for a hardware key. This is the injection level `key` cannot reach:
/// `key` stops at the responder chain, below menu-equivalent dispatch.
#[cfg(feature = "e2e")]
fn post_os_key(name: &str, mods: &str) -> Result<(), String> {
    use objc2_core_graphics::{CGEvent, CGEventFlags};

    let lower = name.to_ascii_lowercase();
    let code = named_key_code(&lower)
        .or_else(|| ansi_key_code(&lower))
        .ok_or_else(|| format!("unknown key `{name}`"))?;
    let mut flags = CGEventFlags::empty();
    for m in mods.split('+') {
        flags |= match m.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" => CGEventFlags::MaskCommand,
            "ctrl" | "control" => CGEventFlags::MaskControl,
            "alt" | "opt" | "option" => CGEventFlags::MaskAlternate,
            "shift" => CGEventFlags::MaskShift,
            _ => CGEventFlags::empty(),
        };
    }
    // A real key press is a down/up pair; post both with the modifier
    // state held so the menu equivalent sees Cmd held on key-down.
    for key_down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, code, key_down)
            .ok_or_else(|| "failed to create CGEvent".to_string())?;
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post_to_pid(std::process::id() as _, Some(&event));
    }
    Ok(())
}

/// ANSI virtual keycode for a single printable character (`key_os`
/// needs real codes; `key` carries text in `characters` instead).
#[cfg(feature = "e2e")]
fn ansi_key_code(lower: &str) -> Option<u16> {
    let ch = lower.chars().next()?;
    if lower.chars().count() != 1 {
        return None;
    }
    Some(match ch {
        'a' => 0,
        's' => 1,
        'd' => 2,
        'f' => 3,
        'h' => 4,
        'g' => 5,
        'z' => 6,
        'x' => 7,
        'c' => 8,
        'v' => 9,
        'b' => 11,
        'q' => 12,
        'w' => 13,
        'e' => 14,
        'r' => 15,
        'y' => 16,
        't' => 17,
        '1' => 18,
        '2' => 19,
        '3' => 20,
        '4' => 21,
        '6' => 22,
        '5' => 23,
        '=' => 24,
        '9' => 25,
        '7' => 26,
        '-' => 27,
        '8' => 28,
        '0' => 29,
        ']' => 30,
        'o' => 31,
        'u' => 32,
        '[' => 33,
        'i' => 34,
        'p' => 35,
        'l' => 37,
        'j' => 38,
        '\'' => 39,
        'k' => 40,
        ';' => 41,
        '\\' => 42,
        ',' => 43,
        '/' => 44,
        'n' => 45,
        'm' => 46,
        '.' => 47,
        '`' => 50,
        _ => return None,
    })
}
