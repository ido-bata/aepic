//! CPUI projection of the core host appearance snapshot.

use aepic_core::{host_settings, Ae};
use cpui::{Color, Theme};

pub use host_settings::{HostSettingsState, ThemeSnapshot};

#[derive(Default)]
pub struct HostSettings(host_settings::HostSettings);

impl HostSettings {
    pub fn with_label_samples() -> Self {
        Self(host_settings::HostSettings::with_label_samples())
    }

    pub fn resolve(&mut self, ae: &Ae) {
        self.0.resolve(ae);
    }

    pub fn refresh(&mut self, ae: &Ae, match_name: &str) {
        self.0.refresh(ae, match_name);
    }

    pub fn request_refresh(&mut self) {
        self.0.request_refresh();
    }

    pub fn state(&self) -> HostSettingsState {
        self.0.state()
    }

    pub fn snapshot(&self) -> &ThemeSnapshot {
        self.0.snapshot()
    }

    pub fn cpui_theme(&self) -> Theme {
        project_theme(self.snapshot())
    }
}

pub fn color(rgb: host_settings::HostRgb) -> Color {
    let [r, g, b] = rgb.map(|channel| f32::from(channel) / f32::from(u16::MAX));
    Color { r, g, b, a: 1.0 }
}

fn project_theme(snapshot: &ThemeSnapshot) -> Theme {
    let c = snapshot.colors;
    let m = snapshot.metrics;
    let base = if snapshot.script.theme == Some(host_settings::HostThemeName::Light) {
        Theme::light()
    } else {
        Theme::dark()
    }
    .with_accent(color(c.accent));
    Theme {
        background: color(c.background),
        foreground: color(c.foreground),
        muted_foreground: color(c.muted_foreground),
        surface: color(c.surface),
        muted: color(c.muted),
        border: color(c.border),
        border_strong: color(c.border_strong),
        ring: color(c.accent),
        selection: color(c.selection),
        secondary: color(c.secondary),
        secondary_foreground: color(c.secondary_foreground),
        danger: color(c.danger),
        warning: color(c.warning),
        success: color(c.success),
        tooltip: color(c.tooltip),
        tooltip_foreground: color(c.tooltip_foreground),
        font_size: f32::from(m.font_size_base),
        font_size_sm: f32::from(m.font_size_small),
        font_size_heading: f32::from(m.font_size_base),
        font_size_title: f32::from(m.font_size_large),
        radius_sm: f32::from(m.radii[0]),
        radius: f32::from(m.radii[1]),
        radius_lg: f32::from(m.radii[2]),
        control_height_sm: f32::from(m.control_heights[0]),
        control_height: f32::from(m.control_heights[1]),
        control_height_lg: f32::from(m.control_heights[2]),
        row_height: f32::from(m.row_height),
        spacing: f32::from(m.spacing),
        motion: 0.0,
        ..base
    }
}
