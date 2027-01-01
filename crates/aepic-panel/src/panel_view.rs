//! Shared pieces of the panel view: the [`PanelBackend`] contract the
//! CPUI host implements, plus the AppKit-event → backend-input
//! translation helpers. The `NSView` subclass itself is emitted per
//! plugin by [`crate::define_panel_view!`] (see `panel_view_macro`),
//! which is where `install_panel` lives — the ObjC class name must be
//! unique per plugin bundle (issue #167).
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

use std::sync::Arc;

use cpui::{App, Key, KeyCode, Mods, Shortcut};
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};

use crate::cpui_host::{CpuiHost, FrameImage, FrameOutcome, KeyInput};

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

/// Builds a `CGImage` view of the frame's `0xAARRGGBB` pixels.
///
/// Little-endian memory of `0xAARRGGBB` is `B,G,R,A` bytes, which is
/// exactly `kCGImageByteOrder32Little | kCGImageAlphaPremultipliedFirst`.
#[doc(hidden)]
pub fn cg_image_from_frame(image: &FrameImage) -> Option<CFRetained<CGImage>> {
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
#[doc(hidden)]
pub fn write_clipboard(text: &str) {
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
#[doc(hidden)]
pub fn key_input(event: &NSEvent) -> Option<KeyInput> {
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
#[doc(hidden)]
pub fn named_key(key_code: u16) -> Option<Key> {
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
#[doc(hidden)]
pub fn shortcut_char(event: &NSEvent) -> Option<char> {
    let text = event.charactersIgnoringModifiers()?;
    text.to_string()
        .chars()
        .next()
        .map(|c| c.to_ascii_lowercase())
}

/// The committed text for plain character keys (`characters` applies
/// Shift/Option, so `A` types `A` and Option chords type their glyphs).
#[doc(hidden)]
pub fn event_characters(event: &NSEvent) -> Option<String> {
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
#[doc(hidden)]
pub fn split_key_tail(rest: &str) -> (&str, Option<&str>) {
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
#[doc(hidden)]
pub fn is_modifier_token(token: &str) -> bool {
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
#[doc(hidden)]
pub fn named_key_code(lower: &str) -> Option<u16> {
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
#[doc(hidden)]
pub fn key_spec(name: &str, text: Option<&str>) -> Result<(u16, String), String> {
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
#[doc(hidden)]
pub fn modifier_flags(mods: &str) -> NSEventModifierFlags {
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
#[doc(hidden)]
pub fn post_os_key(name: &str, mods: &str) -> Result<(), String> {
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
#[doc(hidden)]
pub fn ansi_key_code(lower: &str) -> Option<u16> {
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
