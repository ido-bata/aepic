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

pub(crate) fn project_theme(snapshot: &ThemeSnapshot) -> Theme {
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

#[cfg(test)]
mod tests {
    use super::*;
    use aepic_core::host_settings::HostFont;
    use cpui::{App, Context, Offscreen, Style, Ui};

    /// Paints every projected theme field so any projection difference
    /// shows up in the pixel buffer.
    struct Probe;

    impl App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let t = ui.theme();
            ui.column().w_fill().h_fill().gap(2).children(|ui| {
                for color in [
                    t.background,
                    t.foreground,
                    t.muted_foreground,
                    t.surface,
                    t.muted,
                    t.border,
                    t.border_strong,
                    t.accent,
                    t.selection,
                    t.secondary,
                    t.secondary_foreground,
                    t.danger,
                    t.warning,
                    t.success,
                    t.tooltip,
                    t.tooltip_foreground,
                    // Not overridden by the projection: they inherit the
                    // light/dark base, so a script theme flip must show.
                    t.accent_hover,
                    t.scrim,
                ] {
                    ui.container(Style::row().w_fill().h(4).bg(color))
                        .children(|_| {});
                }
                ui.text("probe")
                    .text_size(t.font_size)
                    .text_color(t.foreground);
            });
        }
    }

    fn render(theme: Theme) -> Vec<u32> {
        let mut ctx = Context::new(theme);
        let mut target = Offscreen::new_transparent(120.0, 140.0, 1.0).unwrap();
        let mut app = Probe;
        for _ in 0..4 {
            ctx.frame(&mut target, &mut app);
        }
        target.snapshot().pixels.clone()
    }

    fn snapshot() -> ThemeSnapshot {
        HostSettings::default().snapshot().clone()
    }

    #[test]
    fn empty_or_invalid_font_names_stay_diagnostic_and_never_reach_pixels() {
        let base = snapshot();
        let fonts = [
            HostFont {
                name: Vec::new(),
                number: 0,
                size: 12,
                style: 0,
            },
            HostFont {
                name: vec![0xff, 0xfe, 0x00],
                number: -1,
                size: i16::MAX,
                style: i16::MIN,
            },
            HostFont {
                name: vec![b'a'; 4096],
                number: 99,
                size: -5,
                style: 7,
            },
        ];
        for font in fonts {
            let mut next = base.clone();
            next.native.font = Some(font.clone());
            // The reading is retained for diagnostics…
            assert_eq!(next.native.font, Some(font));
            // …but the projection ignores it entirely: identical theme,
            // identical layout, identical pixels, no crash.
            assert_eq!(project_theme(&next), project_theme(&base));
            assert_eq!(render(project_theme(&next)), render(project_theme(&base)));
        }
    }

    #[test]
    fn native_and_script_diagnostics_do_not_change_rendered_pixels() {
        let base = snapshot();
        let mut next = base.clone();
        next.native.label_samples = Some([Some([0, 0, 0]); 17]);
        next.native.font = Some(HostFont {
            name: b"Alternate".to_vec(),
            number: 1,
            size: 20,
            style: 3,
        });
        next.script.reduced_contrast = Some(true);
        next.script.allowed_themes = Some(vec![aepic_core::host_settings::HostThemeName::Dark]);
        assert_eq!(project_theme(&next), project_theme(&base));
        assert_eq!(render(project_theme(&next)), render(project_theme(&base)));
    }

    #[test]
    fn used_metrics_reach_the_theme_and_relayout() {
        let base = snapshot();
        let mut next = base.clone();
        next.metrics.row_height = 40;
        next.metrics.font_size_base = 20;
        let theme = project_theme(&next);
        assert_eq!(theme.row_height, 40.0);
        assert_eq!(theme.font_size, 20.0);
        assert_ne!(render(theme), render(project_theme(&base)));
    }

    /// End of the resolve→render chain: values a late or partial
    /// resolution actually writes into the snapshot — native colors and
    /// the script theme name — must reach the projected theme and the
    /// painted pixels, while the diagnostic-only fields stay inert.
    #[test]
    fn resolved_colors_and_theme_name_reach_pixels() {
        let base = snapshot();
        let mut resolved = base.clone();
        resolved.colors.background = [0x24u16 * 257; 3];
        resolved.colors.app_background = [0x20u16 * 257; 3];
        resolved.colors.foreground = [0xffu16 * 257; 3];
        resolved.script.theme = Some(aepic_core::host_settings::HostThemeName::Dark);
        // The resolved snapshot keeps the same diagnostic readings as
        // the fallback one; they must not be what differs.
        resolved.native.font = base.native.font.clone();
        resolved.native.label_samples = base.native.label_samples;
        let theme = project_theme(&resolved);
        assert_eq!(theme.background, color(resolved.colors.background));
        assert_eq!(theme.foreground, color(resolved.colors.foreground));
        assert_ne!(render(theme), render(project_theme(&base)));

        let mut light = resolved.clone();
        light.script.theme = Some(aepic_core::host_settings::HostThemeName::Light);
        assert_ne!(
            render(project_theme(&light)),
            render(project_theme(&resolved)),
            "script theme flip must repaint"
        );
    }
}
