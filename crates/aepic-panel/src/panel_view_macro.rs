//! `define_panel_view!` — emits the `NSView` subclass that AE's
//! create-panel hook hosts, plus its `install_panel` entry point.
//!
//! The Objective-C class name is a macro parameter so every plugin
//! bundle registers a *distinct* class. `define_class!` derives the
//! ObjC name from the Rust ident, which would collide across plugin
//! dylinks loaded into one AE process (each links its own copy of
//! `aepic-panel`); `#[name = ...]` keeps the Rust surface identical
//! while the runtime names differ. See issue #167.
//!
//! Invoke once per plugin crate from generated code:
//!
//! ```ignore
//! aepic_panel::define_panel_view!("AepicPanelView_MyPlugin_0123abcd");
//! ```
//!
//! The expansion lands in whatever module invokes it; `install_panel`
//! is `pub` there and is what `plugin!`'s create-panel hook calls.

#[macro_export]
macro_rules! define_panel_view {
    ($objc_name:literal) => {
        #[allow(unused_imports)]
        use $crate::objc2::rc::Retained;
        #[allow(unused_imports)]
        use $crate::objc2::runtime::AnyObject;
        #[allow(unused_imports)]
        use $crate::objc2::{
            define_class, msg_send, sel, AnyThread, ClassType, DefinedClass, MainThreadMarker,
            MainThreadOnly,
        };
        #[allow(unused_imports)]
        use $crate::objc2_app_kit::{
            NSAutoresizingMaskOptions, NSColor, NSEvent, NSEventModifierFlags, NSResponder,
            NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowCollectionBehavior,
        };
        #[allow(unused_imports)]
        use $crate::objc2_core_foundation::{CFData, CFRetained};
        #[allow(unused_imports)]
        use $crate::objc2_core_graphics::{
            CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage,
            CGImageAlphaInfo, CGImageByteOrderInfo,
        };
        #[allow(unused_imports)]
        use $crate::objc2_foundation::{NSObjectNSThreadPerformAdditions, NSObjectProtocol};
        #[allow(unused_imports)]
        use $crate::objc2_quartz_core::CATransaction;
        #[allow(unused_imports)]
        use $crate::cpui_host::{FrameImage, FrameOutcome, KeyInput};
        #[allow(unused_imports)]
        use $crate::display::Display;
        #[allow(unused_imports)]
        use $crate::presentation::{Background, FramePlan, Presentation};
        #[allow(unused_imports)]
        use $crate::panel_view::{
            cg_image_from_frame, event_characters, key_input, named_key, shortcut_char,
            write_clipboard, PanelBackend,
        };
        #[cfg(feature = "e2e")]
        #[allow(unused_imports)]
        use $crate::panel_view::{
            ansi_key_code, is_modifier_token, key_spec, modifier_flags, named_key_code,
            post_os_key, split_key_tail,
        };
        #[allow(unused_imports)]
        use aepic_core::ffi;
        #[allow(unused_imports)]
        use std::cell::{Cell, RefCell};
        #[allow(unused_imports)]
        use std::sync::Arc;
        #[allow(unused_imports)]
        use std::time::{Duration, Instant};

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
            #[name = $objc_name]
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
                fn set_frame_size(&self, size: $crate::objc2_foundation::NSSize) {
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
                fn tick(&self, _timer: &$crate::objc2_foundation::NSTimer) {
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
                fn poll_trigger(&self, _timer: &$crate::objc2_foundation::NSTimer) {
                    #[cfg(feature = "e2e")]
                    $crate::harness::poll_ready();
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
                    C::Pointer => Some($crate::objc2_app_kit::NSCursor::pointingHandCursor()),
                    C::Text | C::VerticalText => Some($crate::objc2_app_kit::NSCursor::IBeamCursor()),
                    C::Wait | C::Progress => Some($crate::objc2_app_kit::NSCursor::operationNotAllowedCursor()),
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
                use $crate::objc2_app_kit::{NSEventType, NSGraphicsContext};
                use $crate::objc2_foundation::{NSPoint, NSString};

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
                    $crate::objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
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
                $crate::objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    0.4,
                    view.as_any_object(),
                    sel!(pollTrigger:),
                    None,
                    true,
                );
                // The executor keeps the view alive for the plugin's lifetime.
                let executor_view = view.clone();
                $crate::harness::set_executor(Box::new(move |line| executor_view.e2e_execute(line)));
            }

            // Keep the panel reachable on every Space so it stays visible
            // regardless of which desktop After Effects was launched on.
            if let Some(window) = nsview.window() {
                let behavior = window.collectionBehavior() | NSWindowCollectionBehavior::CanJoinAllSpaces;
                window.setCollectionBehavior(behavior);
            }
        }
    };
}
