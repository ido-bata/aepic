//! CPUI embedding host: drives `cpui::Context` + `Offscreen` frames from the
//! host application's own event source and hands the resulting pixels to the
//! platform view layer (`panel_view`).
//!
//! This is the reusable framework boundary for Spike B: any `cpui::App` can
//! be hosted inside an After Effects panel without CPUI's winit window
//! layer. Frames are evaluated on demand — the host calls [`CpuiHost::frame`]
//! only when input, geometry or scheduled wakeups require it, so an idle
//! panel costs no CPU.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpui::{App, Context, CursorIcon, Key, KeyCode, Mods, Offscreen, Shortcut, Theme, Waker};

/// One key press as delivered by the platform view layer: the chord record
/// CPUI keeps for keybindings, plus committed text for plain characters.
#[derive(Debug)]
pub struct KeyInput {
    /// The pressed chord with modifiers (named or character key).
    pub shortcut: Shortcut,
    /// Text the key types, already modifier-resolved; `None` for keys that
    /// type nothing (named keys, chords with Command/Control).
    pub text: Option<String>,
}

/// Shared slot for the platform-installed wake callback.
type WakeSink = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;
type PrepareTheme<A> = Box<dyn Fn(&mut A) -> Option<Theme>>;

/// A rendered frame ready for presentation by the platform layer.
pub struct FrameImage {
    /// Physical pixel width.
    pub width: u32,
    /// Physical pixel height.
    pub height: u32,
    /// `0xAARRGGBB`, row-major, top row first.
    pub pixels: Vec<u32>,
}

/// What one [`CpuiHost::frame`] produced; the platform layer applies it.
pub struct FrameOutcome {
    /// New pixels, only when the frame was actually drawn.
    pub image: Option<FrameImage>,
    /// A text-taking widget has focus; the platform layer should route
    /// keyboard input here and make its view first responder.
    pub ime_active: bool,
    /// Pointer shape requested by the hovered widget.
    pub cursor: CursorIcon,
    /// Draw the next frame immediately (state still settling).
    pub repaint: bool,
    /// Earliest time a timed redraw is due, if any.
    pub wake: Option<Instant>,
    /// Text the app copied or cut; the platform layer writes the clipboard.
    pub clipboard: Option<String>,
    /// The app asked to quit (unused by panels; surfaced for completeness).
    pub quit: bool,
}

/// Hosts one `cpui::App` inside a foreign view hierarchy.
///
/// `!Send`: CPUI's `Context`, `Offscreen` and `App` are main-thread types.
/// Every method must be called on the thread that owns the AE panel (the AE
/// main thread).
pub struct CpuiHost<A: App> {
    ctx: Context,
    target: Option<Offscreen>,
    app: A,
    /// Last frame's text-focus state, reported through `ime_active`.
    ime_active: bool,
    logical_size: (f32, f32),
    scale: f32,
    /// Late-bound sink the platform view installs so `ui.waker()` can
    /// request a main-thread frame from any thread.
    wake_sink: WakeSink,
    prepare_theme: Option<PrepareTheme<A>>,
    stopped: bool,
    retry_image: bool,
}

impl<A: App> CpuiHost<A> {
    /// Creates a host rendering `app` into `width`×`height` logical pixels
    /// at `scale` device pixels per point.
    ///
    /// The target keeps per-pixel alpha: CPUI's window background is only
    /// synced to a renderer once, so a transparent target avoids a stale
    /// background after `resize` swaps in a fresh `Offscreen`. Unpainted
    /// pixels stay clear for the platform layer to composite.
    ///
    /// # Errors
    /// Fails when CPUI cannot find a usable font for offscreen rendering.
    pub fn new(app: A, width: f32, height: f32, scale: f32) -> Result<Self, cpui::Error> {
        Self::build(app, width, height, scale, Theme::dark(), None)
    }

    /// Use the resolved theme immediately, and prepare future themes before
    /// building UI. A callback result of `None` permanently stops the host.
    pub fn new_themed(
        app: A,
        width: f32,
        height: f32,
        scale: f32,
        initial_theme: Theme,
        prepare_theme: impl Fn(&mut A) -> Option<Theme> + 'static,
    ) -> Result<Self, cpui::Error> {
        Self::build(
            app,
            width,
            height,
            scale,
            initial_theme,
            Some(Box::new(prepare_theme)),
        )
    }

    fn build(
        app: A,
        width: f32,
        height: f32,
        scale: f32,
        initial_theme: Theme,
        prepare_theme: Option<PrepareTheme<A>>,
    ) -> Result<Self, cpui::Error> {
        let target = Offscreen::new_transparent(width.max(1.0), height.max(1.0), scale.max(0.1))?;
        let wake_sink = Arc::new(Mutex::new(Option::<Arc<dyn Fn() + Send + Sync>>::None));
        let mut ctx = Context::new(initial_theme);
        ctx.set_waker(Waker::new({
            let wake_sink = Arc::clone(&wake_sink);
            move || {
                let sink = wake_sink.lock().ok().and_then(|g| g.as_ref().cloned());
                if let Some(sink) = sink {
                    sink();
                }
            }
        }));
        Ok(CpuiHost {
            ctx,
            target: Some(target),
            app,
            ime_active: false,
            logical_size: (width, height),
            scale,
            wake_sink,
            prepare_theme,
            stopped: false,
            retry_image: false,
        })
    }

    pub(crate) fn theme_background(&self) -> Option<(f64, f64, f64)> {
        if self.stopped {
            return None;
        }
        self.prepare_theme.as_ref()?;
        let color = self.ctx.theme().background;
        Some((f64::from(color.r), f64::from(color.g), f64::from(color.b)))
    }

    pub(crate) fn retry_image(&mut self) {
        self.retry_image = true;
        self.ctx.input = Default::default();
    }

    fn prepare_frame(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        if let Some(prepare) = &self.prepare_theme {
            let Some(theme) = prepare(&mut self.app) else {
                self.stopped = true;
                self.ime_active = false;
                if let Ok(mut sink) = self.wake_sink.lock() {
                    *sink = None;
                }
                return false;
            };
            if theme != *self.ctx.theme() {
                self.ctx.set_theme(theme);
            }
        }
        true
    }

    /// Installs the platform callback `ui.waker()` invokes from any thread.
    /// The panel view uses it to schedule a frame on the AE main thread.
    pub(crate) fn set_wake_sink(&self, sink: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.wake_sink.lock() {
            *guard = Some(sink);
        }
    }

    /// Whether a text-taking widget had focus after the last frame.
    pub fn ime_active(&self) -> bool {
        self.ime_active
    }

    /// Recreates the render target after a geometry or scale change.
    ///
    /// `Offscreen` has a fixed size, so a resize swaps in a fresh target;
    /// `Context` keeps all interface state across the swap.
    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        let (width, height) = (width.max(1.0), height.max(1.0));
        if (width, height, scale) == (self.logical_size.0, self.logical_size.1, self.scale) {
            return;
        }
        self.logical_size = (width, height);
        self.scale = scale;
        match Offscreen::new_transparent(width, height, scale.max(0.1)) {
            Ok(target) => {
                self.target = Some(target);
                self.ctx.input.pointer = None;
            }
            Err(e) => {
                aepic_core::ffi::log_error(
                    "cpui offscreen resize",
                    &aepic_core::AeError::local(e.to_string()),
                );
                self.target = None;
            }
        }
    }

    /// Sets or clears the pointer position in logical pixels, origin
    /// top-left, `y` downwards.
    pub fn pointer(&mut self, point: Option<(f32, f32)>) {
        self.ctx.input.pointer = point;
    }

    /// Primary button state: `down` presses, `!down` releases.
    pub fn primary_button(&mut self, down: bool) {
        let input = &mut self.ctx.input;
        if down {
            input.pressed = true;
            input.down = true;
        } else {
            input.released = true;
            input.down = false;
        }
    }

    /// Secondary (right) button state, edge-triggered per frame.
    pub fn secondary_button(&mut self, down: bool) {
        self.ctx.input.secondary = down;
    }

    /// Middle button state.
    pub fn middle_button(&mut self, down: bool) {
        let input = &mut self.ctx.input;
        if down {
            input.middle_pressed = true;
            input.middle_down = true;
        } else {
            input.middle_released = true;
            input.middle_down = false;
        }
    }

    /// Scroll delta in logical pixels, positive downwards/rightwards.
    /// `precise` marks trackpad-style pixel scrolling over mouse notches.
    pub fn scroll(&mut self, dx: f32, dy: f32, precise: bool) {
        let input = &mut self.ctx.input;
        input.scroll_x = dx;
        input.scroll = dy;
        input.scroll_notches = !precise;
    }

    /// One key press.
    pub fn key(&mut self, key: KeyInput) {
        let input = &mut self.ctx.input;
        let shortcut = key.shortcut;
        input.shortcuts.push(shortcut);
        // Mirror the winit window layer (cpui `View::key`): a paste chord
        // reads the system clipboard into the frame's text.
        if shortcut_pastes(shortcut) {
            if let Some(text) = pasteboard_text() {
                input.text.push_str(&text);
            }
            return;
        }
        if let Some(editing) = shortcut_editing(shortcut) {
            input.push_key(editing);
            if editing == Key::Space {
                input.text.push(' ');
            }
        } else if let Some(text) = key.text {
            input.text.push_str(&text);
        }
    }

    /// Held Shift/Command state, updated on every event and on
    /// `flagsChanged`.
    pub fn modifiers(&mut self, shift: bool, command: bool) {
        self.ctx.input.shift = shift;
        self.ctx.input.command = command;
    }

    /// Evaluates one frame and returns what the platform layer must apply.
    ///
    /// Cheap when nothing changed: CPUI skips painting and reports
    /// `image: None`, so callers may invoke this after every input event
    /// without paying for idle redraws.
    pub fn frame(&mut self) -> FrameOutcome {
        if self.target.is_none() || !self.prepare_frame() {
            return FrameOutcome {
                image: None,
                ime_active: self.ime_active,
                cursor: CursorIcon::Default,
                repaint: false,
                wake: None,
                clipboard: None,
                quit: false,
            };
        }
        let target = self.target.as_mut().expect("prepared frame has a target");
        let out = self.ctx.frame(target, &mut self.app);
        self.ime_active = out.ime;
        // `drawn` stays true even when CPUI skips painting an unchanged
        // frame; `damaged` is the signal that pixels actually changed.
        let image = (out.drawn && (out.damaged > 0.0 || self.retry_image)).then(|| {
            self.retry_image = false;
            let snapshot = target.snapshot();
            FrameImage {
                width: snapshot.width,
                height: snapshot.height,
                pixels: snapshot.pixels.clone(),
            }
        });
        FrameOutcome {
            image,
            ime_active: out.ime,
            cursor: out.cursor,
            repaint: out.repaint,
            wake: out.wake,
            clipboard: out.clipboard,
            quit: out.quit,
        }
    }
}

/// `Shortcut::editing` equivalent for Apple platforms (cpui keeps it
/// crate-private). Maps a chord to the editing key it stands for.
fn shortcut_editing(shortcut: Shortcut) -> Option<Key> {
    let Mods {
        cmd, alt, shift, ..
    } = shortcut.mods;
    let command = cmd; // `Mods::command` is Command on Apple platforms.
    match shortcut.key {
        KeyCode::Named(Key::Left) if cmd => Some(Key::Home),
        KeyCode::Named(Key::Right) if cmd => Some(Key::End),
        KeyCode::Named(Key::Left) if alt => Some(Key::WordLeft),
        KeyCode::Named(Key::Right) if alt => Some(Key::WordRight),
        KeyCode::Named(Key::Space) if command => None,
        KeyCode::Named(key) => Some(key),
        KeyCode::Char('a') if command => Some(Key::SelectAll),
        KeyCode::Char('c') if command => Some(Key::Copy),
        KeyCode::Char('x') if command => Some(Key::Cut),
        KeyCode::Char('z') if command && shift => Some(Key::Redo),
        KeyCode::Char('z') if command => Some(Key::Undo),
        KeyCode::Char('y') if command => None, // Apple: no Cmd+Y redo.
        KeyCode::Char(_) => None,
    }
}

/// `Shortcut::pastes` equivalent for Apple platforms.
fn shortcut_pastes(shortcut: Shortcut) -> bool {
    matches!(shortcut.key, KeyCode::Char('v')) && shortcut.mods.cmd
}

/// Reads `NSPasteboard` general text, mirroring cpui's own `clipboard_text`
/// (which is crate-private but compiled for the same process).
#[cfg(target_os = "macos")]
fn pasteboard_text() -> Option<String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};

    // SAFETY: `NSPasteboardTypeString` is a valid static NSString pointer.
    let string = unsafe { NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString) };
    string.map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::Ui;

    /// Minimal app: paints nothing, so any drawn frame is uniform.
    struct EmptyApp;

    impl App for EmptyApp {
        fn ui(&mut self, _ui: &mut Ui<'_>) {}
    }

    fn named(name: Key) -> KeyInput {
        KeyInput {
            shortcut: Shortcut::new(name),
            text: None,
        }
    }

    fn host() -> CpuiHost<EmptyApp> {
        CpuiHost::new(EmptyApp, 64.0, 32.0, 1.0).expect("offscreen host")
    }

    #[test]
    fn first_frame_produces_pixels() {
        let mut host = host();
        let out = host.frame();
        let image = out.image.expect("first frame should draw");
        assert_eq!((image.width, image.height), (64, 32));
        assert_eq!(image.pixels.len(), 64 * 32);
        assert!(!out.ime_active);
    }

    #[test]
    fn themed_frame_samples_before_build_and_never_builds_after_stop() {
        #[derive(Default)]
        struct ThemedApp {
            prepared: usize,
            observed: Vec<cpui::Color>,
        }

        impl App for ThemedApp {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let background = ui.theme().background;
                self.observed.push(background);
                ui.column()
                    .w_fill()
                    .h_fill()
                    .bg(background)
                    .children(|_| {});
            }
        }

        let initial = Theme::dark();
        let next = Theme::light();
        let mut host =
            CpuiHost::new_themed(ThemedApp::default(), 64.0, 32.0, 1.0, initial, move |app| {
                app.prepared += 1;
                (app.prepared <= 2).then_some(next)
            })
            .unwrap();
        let bg = initial.background;
        assert_eq!(
            host.theme_background(),
            Some((f64::from(bg.r), f64::from(bg.g), f64::from(bg.b)))
        );
        assert!(host.frame().image.is_some());
        assert_eq!(host.app.observed.last(), Some(&next.background));
        let observed = host.app.observed.len();
        host.frame();
        assert!(host.app.observed.len() >= observed);
        let observed = host.app.observed.len();
        for _ in 0..2 {
            let stopped = host.frame();
            assert!(stopped.image.is_none());
            assert!(stopped.wake.is_none());
            assert!(!stopped.repaint);
        }
        assert_eq!(host.app.observed.len(), observed);
        assert_eq!(host.app.prepared, 3);
    }

    #[test]
    fn failed_presentation_can_retry_an_unchanged_image() {
        let mut host = host();
        assert!((0..8).any(|_| host.frame().image.is_none()));
        host.retry_image();
        assert!(host.frame().image.is_some());
    }

    #[test]
    fn idle_frame_does_not_redraw() {
        let mut host = host();
        // The first frames may repaint while element state settles; once
        // idle, CPUI must stop producing pixels.
        let mut settled = false;
        for _ in 0..8 {
            if host.frame().image.is_none() {
                settled = true;
                break;
            }
        }
        assert!(settled, "idle frames should stop drawing");
        assert!(host.frame().image.is_none());
    }

    #[test]
    fn pointer_and_key_input_render() {
        let mut host = host();
        host.pointer(Some((10.0, 10.0)));
        host.primary_button(true);
        host.primary_button(false);
        host.key(named(Key::Tab));
        host.modifiers(false, true);
        host.key(KeyInput {
            shortcut: Shortcut::command('z'),
            text: None,
        });
        let out = host.frame();
        assert!(out.image.is_some());
        host.resize(128.0, 64.0, 2.0);
        let out = host.frame();
        let image = out.image.expect("resize forces a redraw");
        assert_eq!((image.width, image.height), (256, 128));
    }

    #[test]
    fn editing_chords_map_to_keys() {
        assert_eq!(shortcut_editing(Shortcut::command('z')), Some(Key::Undo));
        assert_eq!(
            shortcut_editing(Shortcut::command('z').shift()),
            Some(Key::Redo)
        );
        assert_eq!(shortcut_editing(Shortcut::command('c')), Some(Key::Copy));
        assert_eq!(shortcut_editing(Shortcut::command('v')), None);
        assert_eq!(
            shortcut_editing(Shortcut::command(Key::Left)),
            Some(Key::Home)
        );
        assert_eq!(
            shortcut_editing(Shortcut::new(Key::Right).alt()),
            Some(Key::WordRight)
        );
        assert_eq!(shortcut_editing(Shortcut::command('q')), None);
    }
}
