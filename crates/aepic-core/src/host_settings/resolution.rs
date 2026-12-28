use std::time::{Duration, Instant};

use super::{HostRgb, HostThemeName, NativeAppearance, RefreshSchedule, ScriptAppearance};
use crate::Ae;

const VISIBILITY_INTERVAL: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub background: HostRgb,
    pub app_background: HostRgb,
    pub foreground: HostRgb,
    pub muted_foreground: HostRgb,
    pub surface: HostRgb,
    pub muted: HostRgb,
    pub border: HostRgb,
    pub border_strong: HostRgb,
    pub accent: HostRgb,
    pub selection: HostRgb,
    pub selected_hover: HostRgb,
    pub secondary: HostRgb,
    pub secondary_foreground: HostRgb,
    pub danger: HostRgb,
    pub warning: HostRgb,
    pub success: HostRgb,
    pub tooltip: HostRgb,
    pub tooltip_foreground: HostRgb,
}

/// Logical pixels. The native font and AE UI scale are not applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeMetrics {
    pub font_size_base: u8,
    pub font_size_small: u8,
    pub font_size_large: u8,
    pub control_heights: [u8; 3],
    pub row_height: u8,
    pub radii: [u8; 3],
    pub spacing: u8,
    pub panel_padding: u8,
}

/// Complete display values; diagnostic readings never serve as a label palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSnapshot {
    pub colors: ThemeColors,
    pub metrics: ThemeMetrics,
    pub labels: [HostRgb; 17],
    pub native: NativeAppearance,
    pub script: ScriptAppearance,
}

const fn rgb(hex: u32) -> HostRgb {
    [
        ((hex >> 16) & 0xff) as u16 * 257,
        ((hex >> 8) & 0xff) as u16 * 257,
        (hex & 0xff) as u16 * 257,
    ]
}

fn tint(base: HostRgb, overlay: HostRgb, percent: u32) -> HostRgb {
    std::array::from_fn(|i| {
        ((u32::from(base[i]) * (100 - percent) + u32::from(overlay[i]) * percent + 50) / 100) as u16
    })
}

fn luminance(color: HostRgb) -> f64 {
    let linear = color.map(|channel| {
        let channel = f64::from(channel) / f64::from(u16::MAX);
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722
}

fn readable(background: HostRgb, foreground: HostRgb) -> bool {
    let a = luminance(background);
    let b = luminance(foreground);
    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5
}

impl ThemeSnapshot {
    fn resolve(native: NativeAppearance, script: ScriptAppearance) -> Self {
        // Dark/Darkest are the design reference rows. Light is an
        // approximation until the aepic palette is compared with AE.
        let (bg, fg, muted, surface, border, strong, danger, warning, success, selected, hover) =
            match script.theme {
                Some(HostThemeName::Light) => (
                    0xf0f0f0, 0x262626, 0x595959, 0xffffff, 0xc9c9c9, 0x828282, 0xb31925, 0x8c4900,
                    0x0a704f, 15, 25,
                ),
                Some(HostThemeName::Darkest) => (
                    0x1f1f1f, 0xc7c7c7, 0xa3a3a3, 0x2e2e2e, 0x2b2b2b, 0x383838, 0xd63840, 0xd97c11,
                    0x278f6c, 20, 30,
                ),
                Some(HostThemeName::Dark) | None => (
                    0x333333, 0xe3e3e3, 0xbababa, 0x262626, 0x3d3d3d, 0x4a4a4a, 0xe34950, 0xe68619,
                    0x2e9e79, 15, 25,
                ),
            };
        let proposed_background = native.panel_background.unwrap_or(rgb(bg));
        let proposed_foreground = native.foreground.unwrap_or(rgb(fg));
        let (background, foreground, muted_foreground) =
            if readable(proposed_background, proposed_foreground)
                && readable(proposed_background, rgb(muted))
            {
                (proposed_background, proposed_foreground, rgb(muted))
            } else {
                (rgb(bg), rgb(fg), rgb(muted))
            };
        let accent = rgb(0x1573e6);
        let hover_overlay = if script.theme == Some(HostThemeName::Light) {
            rgb(0x000000)
        } else {
            rgb(0xffffff)
        };
        Self {
            colors: ThemeColors {
                background,
                app_background: native.app_background.unwrap_or(background),
                foreground,
                muted_foreground,
                surface: rgb(surface),
                muted: tint(background, hover_overlay, 8),
                border: rgb(border),
                border_strong: rgb(strong),
                accent,
                selection: tint(background, accent, selected),
                selected_hover: tint(background, accent, hover),
                secondary: background,
                secondary_foreground: foreground,
                danger: rgb(danger),
                warning: rgb(warning),
                success: rgb(success),
                tooltip: rgb(0x737373),
                tooltip_foreground: rgb(0xffffff),
            },
            metrics: ThemeMetrics {
                font_size_base: 13,
                font_size_small: 11,
                font_size_large: 15,
                control_heights: [24, 32, 40],
                row_height: 24,
                radii: [2, 4, 4],
                spacing: 8,
                panel_padding: 12,
            },
            labels: [
                0x595959, 0xb53838, 0xe4d84c, 0xa9cbc7, 0xe5bcc9, 0xa9a9ca, 0xe7c19e, 0xb3c7b3,
                0x677de0, 0x4aa44c, 0x8e2c9a, 0xe8920d, 0x7f452a, 0xf46dd6, 0x3da2a5, 0xa89677,
                0x1e401e,
            ]
            .map(rgb),
            native,
            script,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostSettingsState {
    Uninit,
    Stale,
    Resolving,
    Resolved,
    Degraded,
}

/// Per-panel owner of the published snapshot and cached source samples.
/// It never retains an AE suite or script handle.
pub struct HostSettings {
    schedule: RefreshSchedule,
    state: HostSettingsState,
    snapshot: ThemeSnapshot,
    visibility: Option<(Instant, Option<bool>)>,
    sample_labels: bool,
}

impl Default for HostSettings {
    fn default() -> Self {
        Self {
            schedule: RefreshSchedule::default(),
            state: HostSettingsState::Uninit,
            snapshot: ThemeSnapshot::resolve(
                NativeAppearance::default(),
                ScriptAppearance::default(),
            ),
            visibility: None,
            sample_labels: false,
        }
    }
}

impl HostSettings {
    /// Enable native label diagnostics on panels that display labels.
    pub fn with_label_samples() -> Self {
        Self {
            sample_labels: true,
            ..Self::default()
        }
    }

    pub fn snapshot(&self) -> &ThemeSnapshot {
        &self.snapshot
    }

    pub fn state(&self) -> HostSettingsState {
        self.state
    }

    pub fn resolve(&mut self, ae: &Ae) {
        self.schedule.request_refresh();
        self.sample(ae, Instant::now(), None);
    }

    pub fn request_refresh(&mut self) {
        self.schedule.request_refresh();
        self.state = HostSettingsState::Stale;
    }

    /// Called on the AE main thread before a visible frame is built.
    pub fn refresh(&mut self, ae: &Ae, match_name: &str) {
        let now = Instant::now();
        let observation = match self.visibility {
            Some(cached) if now.saturating_duration_since(cached.0) < VISIBILITY_INTERVAL => cached,
            _ => (
                now,
                ae.panel_visibility(match_name).ok().map(|(shown, _)| shown),
            ),
        };
        self.visibility = Some(observation);
        self.sample(ae, now, observation.1);
    }

    fn sample(&mut self, ae: &Ae, now: Instant, shown: Option<bool>) {
        let sample_labels = self.sample_labels;
        self.resolve_if_due(
            now,
            shown,
            || NativeAppearance::read(ae, sample_labels),
            || ScriptAppearance::read(ae),
        );
    }

    fn resolve_if_due(
        &mut self,
        now: Instant,
        shown: Option<bool>,
        native: impl FnOnce() -> NativeAppearance,
        script: impl FnOnce() -> ScriptAppearance,
    ) {
        let Self {
            schedule,
            snapshot,
            state,
            sample_labels,
            ..
        } = self;
        if shown == Some(false) && *state != HostSettingsState::Uninit {
            *state = HostSettingsState::Stale;
        }
        schedule.refresh_if_due(now, shown, |plan| {
            *state = HostSettingsState::Resolving;
            let native = if plan.native {
                native()
            } else {
                snapshot.native.clone()
            };
            let script = if plan.script {
                script()
            } else {
                snapshot.script.clone()
            };
            let complete = native.panel_background.is_some()
                && native.app_background.is_some()
                && native.foreground.is_some()
                && native.font.is_some()
                && (!*sample_labels
                    || native
                        .label_samples
                        .as_ref()
                        .is_some_and(|colors| colors.iter().all(Option::is_some)))
                && script.theme.is_some()
                && script.reduced_contrast.is_some();
            let next = ThemeSnapshot::resolve(native, script);
            if *snapshot != next {
                *snapshot = next;
            }
            *state = if complete {
                HostSettingsState::Resolved
            } else {
                HostSettingsState::Degraded
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_settings::HostFont;

    fn script_theme(theme: HostThemeName) -> ScriptAppearance {
        ScriptAppearance {
            theme: Some(theme),
            reduced_contrast: Some(false),
            allowed_themes: None,
        }
    }

    #[test]
    fn known_theme_switch_and_unknown_contrast_are_independent() {
        let time = Instant::now();
        let mut settings = HostSettings::default();
        let native = || NativeAppearance {
            app_background: Some(rgb(0x808080)),
            ..NativeAppearance::default()
        };
        settings.resolve_if_due(time, Some(true), native, || {
            script_theme(HostThemeName::Light)
        });
        assert_eq!(settings.snapshot().colors.background, rgb(0xf0f0f0));
        settings.resolve_if_due(time + Duration::from_secs(29), Some(true), native, || {
            panic!("script not due")
        });
        settings.resolve_if_due(
            time + Duration::from_secs(30),
            Some(true),
            || panic!("native not due"),
            || ScriptAppearance {
                reduced_contrast: None,
                ..script_theme(HostThemeName::Darkest)
            },
        );
        assert_eq!(settings.snapshot().colors.background, rgb(0x1f1f1f));
        assert_eq!(settings.snapshot().colors.app_background, rgb(0x808080));
        assert_eq!(settings.snapshot().script.reduced_contrast, None);
        assert_eq!(settings.state(), HostSettingsState::Degraded);
    }

    #[test]
    fn initial_failure_and_unobserved_resume_retry_all_overdue_sources() {
        let t = Instant::now();
        let mut settings = HostSettings::default();
        let fallback = settings.snapshot().clone();
        settings.resolve_if_due(
            t,
            None,
            NativeAppearance::default,
            ScriptAppearance::default,
        );
        assert_eq!(*settings.snapshot(), fallback);
        assert_eq!(settings.state(), HostSettingsState::Degraded);
        settings.resolve_if_due(
            t + Duration::from_secs(3600),
            None,
            || NativeAppearance {
                panel_background: Some(rgb(0x242424)),
                app_background: Some(rgb(0x202020)),
                foreground: Some(rgb(0xffffff)),
                font: Some(HostFont {
                    name: b"Test".to_vec(),
                    number: 0,
                    size: 12,
                    style: 0,
                }),
                ..NativeAppearance::default()
            },
            || script_theme(HostThemeName::Dark),
        );
        assert_eq!(settings.snapshot().colors.background, rgb(0x242424));
        assert_eq!(settings.state(), HostSettingsState::Resolved);
    }

    #[test]
    fn recovery_with_one_failed_path_stays_degraded_until_both_sources_return() {
        let t = Instant::now();
        let mut settings = HostSettings::default();
        // First resolution: every source fails, the fallback snapshot is
        // kept and the state is Degraded.
        settings.resolve_if_due(
            t,
            Some(true),
            NativeAppearance::default,
            ScriptAppearance::default,
        );
        assert_eq!(settings.state(), HostSettingsState::Degraded);
        let fallback = settings.snapshot().clone();

        let native_ok = || NativeAppearance {
            panel_background: Some(rgb(0x242424)),
            app_background: Some(rgb(0x202020)),
            foreground: Some(rgb(0xffffff)),
            font: Some(HostFont {
                name: b"Test".to_vec(),
                number: 0,
                size: 12,
                style: 0,
            }),
            ..NativeAppearance::default()
        };
        // At the native deadline only the native path runs; the script
        // read still fails, so native colors apply but the state must
        // remain Degraded — a partial recovery is not Resolved.
        settings.resolve_if_due(t + Duration::from_secs(2), Some(true), native_ok, || {
            panic!("script not due")
        });
        assert_eq!(settings.snapshot().colors.background, rgb(0x242424));
        assert_eq!(settings.snapshot().colors.app_background, rgb(0x202020));
        assert_eq!(settings.snapshot().script.theme, None);
        assert_eq!(settings.state(), HostSettingsState::Degraded);
        assert_ne!(*settings.snapshot(), fallback);

        // Between deadlines nothing runs at all.
        settings.resolve_if_due(
            t + Duration::from_secs(3),
            Some(true),
            || panic!("native not due"),
            || panic!("script not due"),
        );
        // At the script deadline both paths are due again (the native
        // interval divides it); the script read finally succeeds and the
        // state reaches Resolved.
        settings.resolve_if_due(t + Duration::from_secs(30), Some(true), native_ok, || {
            script_theme(HostThemeName::Dark)
        });
        assert_eq!(settings.snapshot().script.theme, Some(HostThemeName::Dark));
        assert_eq!(settings.snapshot().colors.background, rgb(0x242424));
        assert_eq!(settings.state(), HostSettingsState::Resolved);
    }

    #[test]
    fn failed_or_unreadable_colors_fall_back_and_diagnostic_changes_do_not_draw() {
        let initial =
            ThemeSnapshot::resolve(NativeAppearance::default(), ScriptAppearance::default());
        let next = ThemeSnapshot::resolve(
            NativeAppearance {
                panel_background: Some(rgb(0xffffff)),
                foreground: Some(rgb(0xffffff)),
                label_samples: Some([Some(rgb(0x000000)); 17]),
                font: Some(HostFont {
                    name: b"Alternate".to_vec(),
                    number: 1,
                    size: 13,
                    style: 0,
                }),
                ..NativeAppearance::default()
            },
            ScriptAppearance {
                reduced_contrast: Some(true),
                ..ScriptAppearance::default()
            },
        );
        assert_ne!(initial.native, next.native);
        assert_eq!(initial.colors, next.colors);
        assert_eq!(initial.metrics, next.metrics);
        assert_eq!(initial.labels, next.labels);
    }
}
