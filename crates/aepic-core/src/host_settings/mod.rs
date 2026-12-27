//! Host appearance sampling and scheduling for one panel.
//!
//! The panel calls this before building the UI, on the AE main thread.
//! A deadline measures the last attempt, including a failed one. The
//! caller replaces failed fields with fallbacks when publishing a snapshot.

use std::cell::Cell;
use std::time::{Duration, Instant};

use aepic_sys::*;

use crate::{script, Ae};

mod resolution;
pub use resolution::{HostSettings, HostSettingsState, ThemeColors, ThemeMetrics, ThemeSnapshot};

/// A host color before normalization to the renderer's channel range.
pub type HostRgb = [u16; 3];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostFont {
    /// SDK bytes without the trailing NUL; the host encoding is unverified.
    pub name: Vec<u8>,
    pub number: i16,
    pub size: i16,
    pub style: i16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeAppearance {
    pub panel_background: Option<HostRgb>,
    pub app_background: Option<HostRgb>,
    pub foreground: Option<HostRgb>,
    /// Diagnostic readings of the SDK identifiers, not a display palette.
    pub label_samples: Option<[Option<HostRgb>; 17]>,
    pub font: Option<HostFont>,
}

impl NativeAppearance {
    /// Read only the supported display candidates and requested diagnostics.
    pub fn read(ae: &Ae, sample_labels: bool) -> Self {
        if !SDK_PRESENT {
            return Self::default();
        }
        let Some(suite) = ae.appearance() else {
            return Self::default();
        };
        let color = |kind| {
            let get = suite.PF_AppGetColor?;
            read_rgb(|out| unsafe { get(kind, out) })
        };
        let label_samples = sample_labels.then(|| {
            [
                PF_App_Color_LABEL_0,
                PF_App_Color_LABEL_1,
                PF_App_Color_LABEL_2,
                PF_App_Color_LABEL_3,
                PF_App_Color_LABEL_4,
                PF_App_Color_LABEL_5,
                PF_App_Color_LABEL_6,
                PF_App_Color_LABEL_7,
                PF_App_Color_LABEL_8,
                PF_App_Color_LABEL_9,
                PF_App_Color_LABEL_10,
                PF_App_Color_LABEL_11,
                PF_App_Color_LABEL_12,
                PF_App_Color_LABEL_13,
                PF_App_Color_LABEL_14,
                PF_App_Color_LABEL_15,
                PF_App_Color_LABEL_16,
            ]
            .map(|kind| color(kind as PF_App_ColorType))
        });
        Self {
            panel_background: color(PF_App_Color_PANEL_BACKGROUND as PF_App_ColorType),
            app_background: suite
                .PF_AppGetBgColor
                .and_then(|get| read_rgb(|out| unsafe { get(out) })),
            foreground: color(PF_App_Color_TEXT as PF_App_ColorType),
            label_samples,
            font: read_font(suite),
        }
    }
}

fn read_rgb(get: impl FnOnce(&mut PF_App_Color) -> i32) -> Option<HostRgb> {
    let mut out = PF_App_Color {
        red: 0,
        green: 0,
        blue: 0,
    };
    (get(&mut out) == 0).then_some([out.red, out.green, out.blue])
}

fn read_font(suite: &PFAppSuite4) -> Option<HostFont> {
    let get = suite.PF_GetFontStyleSheet?;
    let mut name = PF_FontName {
        font_nameAC: [0; 256],
    };
    let (mut number, mut size, mut style) = (0, 0, 0);
    let status = unsafe {
        get(
            PF_FontStyle_APP as PF_FontStyleSheet,
            &mut name,
            &mut number,
            &mut size,
            &mut style,
        )
    };
    (status == 0).then(|| HostFont {
        name: name
            .font_nameAC
            .into_iter()
            .take_while(|&byte| byte != 0)
            .map(|byte| byte as u8)
            .collect(),
        number,
        size,
        style,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostThemeName {
    Light,
    Dark,
    Darkest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptAppearance {
    pub theme: Option<HostThemeName>,
    pub reduced_contrast: Option<bool>,
    /// Recognized names returned by the optional feature, in host order.
    pub allowed_themes: Option<Vec<HostThemeName>>,
}

// Return only fixed protocol tokens: ExtendScript need not provide JSON,
// and arbitrary host strings must not be able to create a second field.
const READ_APPEARANCE: &str = r#"(function () {
    var theme = "?", contrast = "?", allowed = "?";
    function knownTheme(value) {
        if (typeof value !== "string") return "?";
        value = value.toLowerCase();
        return value === "light" || value === "dark" || value === "darkest" ? value : "?";
    }
    try {
        if (typeof app.getAppTheme === "function") {
            theme = knownTheme(app.getAppTheme());
        }
    } catch (_) {}
    try {
        if (typeof app.getUseReducedContrast === "function") {
            var value = app.getUseReducedContrast();
            if (typeof value === "boolean") contrast = value ? "true" : "false";
        }
    } catch (_) {}
    try {
        if (typeof app.getAllowedAppThemes === "function") {
            var values = app.getAllowedAppThemes();
            if (values instanceof Array) {
                var names = [];
                for (var i = 0; i < values.length; i++) {
                    var name = knownTheme(values[i]);
                    if (name !== "?") names.push(name);
                }
                allowed = names.join(",");
            }
        }
    } catch (_) {}
    return theme + "|" + contrast + "|" + allowed;
}())"#;

impl HostThemeName {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "darkest" => Some(Self::Darkest),
            _ => None,
        }
    }
}

impl ScriptAppearance {
    pub fn read(ae: &Ae) -> Self {
        if !matches!(script::scripting_available(ae), Ok(true)) {
            return Self::default();
        }
        script::execute_script(ae, READ_APPEARANCE)
            .ok()
            .flatten()
            .as_deref()
            .map_or_else(Self::default, Self::parse)
    }

    fn parse(result: &str) -> Self {
        let mut fields = result.split('|');
        let (Some(theme), Some(contrast), Some(allowed), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Self::default();
        };
        Self {
            theme: HostThemeName::parse(theme),
            reduced_contrast: match contrast {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            allowed_themes: (allowed != "?").then(|| {
                allowed
                    .split(',')
                    .filter_map(HostThemeName::parse)
                    .collect()
            }),
        }
    }
}

const NATIVE_INTERVAL: Duration = Duration::from_secs(2);
const SCRIPT_INTERVAL: Duration = Duration::from_secs(30);

/// Which sources to sample together before publishing one snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPlan {
    pub native: bool,
    pub script: bool,
}

/// Per-panel clock. No AE handles, timers or background threads.
#[derive(Default)]
pub struct RefreshSchedule {
    native: Cell<Option<Instant>>,
    script: Cell<Option<Instant>>,
    hidden: Cell<bool>,
    requested: Cell<bool>,
    resolving: Cell<bool>,
}

impl RefreshSchedule {
    /// Coalesce requests, including those received while resolving.
    pub fn request_refresh(&self) {
        self.requested.set(true);
    }

    /// Run at most one resolution. Pass the current visibility observation
    /// (None if unavailable). An unknown result does not suppress deadlines
    /// or consume a previously observed hidden-to-shown transition.
    /// The callback must finish publishing before it returns.
    pub fn refresh_if_due<T>(
        &self,
        now: Instant,
        shown: Option<bool>,
        resolve: impl FnOnce(RefreshPlan) -> T,
    ) -> Option<T> {
        if shown == Some(false) {
            self.hidden.set(true);
            return None;
        }
        if self.resolving.get() {
            return None;
        }

        let resumed = shown == Some(true) && self.hidden.replace(false);
        let forced = self.requested.replace(false) || resumed;
        let due = |last: Option<Instant>, interval| {
            forced || last.is_none_or(|t| now.saturating_duration_since(t) >= interval)
        };
        let plan = RefreshPlan {
            native: due(self.native.get(), NATIVE_INTERVAL),
            script: due(self.script.get(), SCRIPT_INTERVAL),
        };
        if !plan.native && !plan.script {
            return None;
        }

        struct Reset<'a>(&'a Cell<bool>);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }

        self.resolving.set(true);
        let _reset = Reset(&self.resolving);
        if plan.native {
            self.native.set(Some(now));
        }
        if plan.script {
            self.script.set(Some(now));
        }
        Some(resolve(plan))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: RefreshPlan = RefreshPlan {
        native: true,
        script: true,
    };

    #[test]
    fn script_fields_fail_independently() {
        let read = ScriptAppearance::parse;
        assert_eq!(read("darkest|?|?").theme, Some(HostThemeName::Darkest));
        assert_eq!(read("darkest|?|?").reduced_contrast, None);
        assert_eq!(read("?|false|?").reduced_contrast, Some(false));
        assert_eq!(read("?|true|?").reduced_contrast, Some(true));
        assert_eq!(read("unsupported|garbage|?"), ScriptAppearance::default());
        assert_eq!(read("dark|?|").allowed_themes, Some(vec![]));
        assert_eq!(
            read("?|?|light,dark").allowed_themes,
            Some(vec![HostThemeName::Light, HostThemeName::Dark])
        );
        assert_eq!(read(""), ScriptAppearance::default());
    }

    #[test]
    fn failed_color_ignores_output_and_black_is_valid() {
        assert_eq!(
            read_rgb(|out| {
                out.red = u16::MAX;
                -1
            }),
            None
        );
        assert_eq!(read_rgb(|_| 0), Some([0; 3]));
    }

    #[test]
    fn independent_deadlines_include_failed_attempts() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let failed = schedule.refresh_if_due(t, None, |p| {
            assert_eq!(p, BOTH);
            Err::<(), _>("unavailable")
        });
        assert_eq!(failed, Some(Err("unavailable")));
        let at = |ms| schedule.refresh_if_due(t + Duration::from_millis(ms), None, |p| p);
        let native_only = RefreshPlan {
            script: false,
            ..BOTH
        };
        let script_only = RefreshPlan {
            native: false,
            ..BOTH
        };
        assert_eq!(at(1999), None);
        assert_eq!(at(2000), Some(native_only));
        assert_eq!(at(29999), Some(native_only));
        assert_eq!(at(30000), Some(script_only));
        assert_eq!(at(61000), Some(BOTH));
    }

    #[test]
    fn observed_resume_and_manual_request_coalesce() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let at = |shown| schedule.refresh_if_due(t, shown, |p| p);
        assert_eq!(at(Some(true)), Some(BOTH));
        assert_eq!(at(Some(false)), None);
        assert_eq!(at(None), None);
        assert_eq!(at(Some(true)), Some(BOTH));
        schedule.request_refresh();
        assert_eq!(at(Some(false)), None);
        assert_eq!(at(Some(true)), Some(BOTH));
        assert_eq!(at(Some(true)), None);
    }

    #[test]
    fn reentry_is_suppressed_but_a_new_request_survives() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let at = || schedule.refresh_if_due(t, Some(true), |p| p);
        let first = schedule.refresh_if_due(t, Some(true), |p| {
            schedule.request_refresh();
            assert_eq!(at(), None);
            p
        });
        assert_eq!(first, Some(BOTH));
        assert_eq!(at(), Some(BOTH));
        assert_eq!(at(), None);
    }

    #[test]
    fn hidden_observation_during_resolution_forces_resume() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        assert_eq!(
            schedule.refresh_if_due(t, Some(true), |plan| {
                assert_eq!(schedule.refresh_if_due(t, Some(false), |_| ()), None);
                plan
            }),
            Some(BOTH)
        );
        assert_eq!(
            schedule.refresh_if_due(t + Duration::from_millis(1), Some(true), |plan| plan),
            Some(BOTH)
        );
    }
}
