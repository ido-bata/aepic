//! CPUI panel UI — the editable surface of this plugin.
//!
//! Three integration routes live here:
//! - Route A (CPUI state): the text input and status line below.
//! - Route B (AEGP direct): `actions::create_null_layer`.
//! - Route C (TS bridge): `generated::scripts` functions.
//!
//! Under the `e2e` feature the same state is published to the test
//! boundary (`aepic_core::harness`) so `aepic test --e2e` can assert on
//! it without any UI automation.

use aepic_core::plugin::PluginState;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Ui};

use crate::actions;
use crate::generated::config::PANEL_TITLE;
use crate::generated::scripts;
use crate::logic;

/// The panel's CPUI application state.
pub struct PanelApp {
    /// `PluginState` pointer AE handed to the create-panel hook.
    refcon: AEGP_GlobalRefcon,
    /// Text input contents, used as the created layer's name.
    layer_name: String,
    /// Last action outcome, shown under the button.
    status: String,
}

impl PanelApp {
    pub fn new(refcon: AEGP_GlobalRefcon) -> Self {
        #[cfg(feature = "e2e")]
        harness::init(refcon);
        PanelApp {
            refcon,
            layer_name: String::new(),
            status: String::new(),
        }
    }

    fn state(&self) -> &PluginState {
        // SAFETY: `refcon` is the live PluginState for the plugin's
        // lifetime; `ui()` runs on the AE main thread.
        unsafe { PluginState::from_global_refcon(self.refcon) }
    }
}

impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text(PANEL_TITLE);
        let name_input = ui
            .text_input(&mut self.layer_name)
            .placeholder("Null layer name")
            .response();
        let create_button = ui.button("Create Null Layer").primary().response();
        if create_button.clicked() {
            self.status = actions::create_null_layer(self.state(), &self.layer_name)
                .map(|_| format!("Created '{}'", logic::layer_name_or_default(&self.layer_name)))
                .unwrap_or_else(|e| format!("Failed: {e}"));
        }
        let script_button = ui.button("TS: AE version").response();
        if script_button.clicked() {
            self.status = scripts_status(self.state());
        }
        if !self.status.is_empty() {
            ui.text(&self.status);
        }
        #[cfg(not(feature = "e2e"))]
        let _ = name_input;
        #[cfg(feature = "e2e")]
        harness::publish(
            &self.status,
            &self.layer_name,
            name_input.rect(),
            create_button.rect(),
            script_button.rect(),
        );
    }
}

/// Route C smoke call: runs the generated `aeVersion` stub through
/// `AEGP_ExecuteScript` and formats the result for the status line.
fn scripts_status(state: &PluginState) -> String {
    let ctx = aepic_core::script::ScriptContext::new(state.ae());
    match scripts::ae_version(&ctx) {
        Ok(v) => format!("AE version: {v}"),
        Err(e) => format!("Script failed: {e}"),
    }
}

/// E2E test boundary (feature `e2e` only): publishes UI state and
/// named invokers to `aepic_core::harness` for `aepic test --e2e`.
#[cfg(feature = "e2e")]
mod harness {
    use super::*;
    use crate::generated::config::{PLUGIN_ID, PLUGIN_VERSION};
    use aepic_core::harness as boundary;
    use aepic_core::plugin::PluginState;
    use aepic_sys::AEGP_GlobalRefcon;
    use serde_json::{json, Value};
    use std::sync::Mutex;

    static REFCON: Mutex<Option<usize>> = Mutex::new(None);
    static SNAPSHOT: Mutex<Option<Value>> = Mutex::new(None);

    pub fn init(refcon: AEGP_GlobalRefcon) {
        if let Ok(mut slot) = REFCON.lock() {
            *slot = Some(refcon as usize);
        }
        // Bind the file protocol to this plugin build so `aepic test`
        // can prove it is driving this exact plugin (per-plugin trigger
        // path + identity-checked ready marker).
        aepic_panel::harness::identify(PLUGIN_ID, PLUGIN_VERSION);
        boundary::set_state_provider(state_provider);
        boundary::register_invoker("ping", |_| Ok(json!({ "pong": true })));
        boundary::register_invoker("session_begin", |_| {
            with_script_ctx(|ctx| {
                scripts::session_begin(ctx).map(|_| json!({ "session": "begun" }))
            })
        });
        boundary::register_invoker("session_end", |_| {
            with_script_ctx(|ctx| {
                scripts::session_end(ctx).map(|closed| json!({ "closed": closed }))
            })
        });
        boundary::register_invoker("ae_counts", |_| {
            with_script_ctx(|ctx| {
                scripts::ae_counts(ctx).map(|c| json!({ "items": c.items, "comps": c.comps }))
            })
        });
        boundary::register_invoker("comp_layer_count", |_| {
            with_script_ctx(|ctx| scripts::comp_layer_count(ctx).map(|n| json!({ "layers": n })))
        });
        boundary::register_invoker("comp_layer_names", |_| {
            with_script_ctx(|ctx| {
                scripts::comp_layer_names(ctx).map(|names| json!({ "names": names }))
            })
        });
        boundary::register_invoker("comp_info", |_| {
            with_script_ctx(|ctx| {
                scripts::comp_info(ctx).and_then(|c| {
                    serde_json::to_value(c)
                        .map_err(|e| aepic_core::script::ScriptError {
                            aegp_code: 0,
                            script_error: None,
                            message: format!("encode comp_info: {e}"),
                        })
                })
            })
        });
        boundary::register_invoker("layers_by_name", |args| {
            let names: Vec<String> = args
                .get("names")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            with_script_ctx(|ctx| {
                scripts::layers_by_name(ctx, names).map(|n| json!({ "names": n }))
            })
        });
        boundary::register_invoker("new_project", |_| {
            with_script_ctx(|ctx| {
                scripts::ensure_project(ctx)
                    .map(|created| json!({ "created_project": created }))
            })
        });
        boundary::register_invoker("new_comp", |args| {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("E2E Comp");
            let width = args.get("width").and_then(Value::as_f64).unwrap_or(320.0);
            let height = args.get("height").and_then(Value::as_f64).unwrap_or(240.0);
            let duration = args.get("duration").and_then(Value::as_f64).unwrap_or(10.0);
            with_script_ctx(|ctx| {
                scripts::new_comp(ctx, name.to_string(), width, height, duration)
                    .map(|ok| json!({ "created_comp": ok, "name": name }))
            })
        });
        boundary::register_invoker("create_null", |args| {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("E2E Null");
            let refcon = REFCON.lock().ok().and_then(|s| *s);
            let Some(refcon) = refcon else {
                return Err("plugin state not initialized".into());
            };
            // SAFETY: same contract as `PanelApp::state`.
            let state =
                unsafe { PluginState::from_global_refcon(refcon as AEGP_GlobalRefcon) };
            actions::create_null_layer(state, name)
                .map(|_| json!({ "created": name }))
                .map_err(|e| e.to_string())
        });
    }

    /// Runs `f` with a `ScriptContext` built from the stored refcon.
    fn with_script_ctx<T>(
        f: impl FnOnce(
            &aepic_core::script::ScriptContext,
        ) -> Result<T, aepic_core::script::ScriptError>,
    ) -> Result<T, String> {
        let refcon = REFCON.lock().ok().and_then(|s| *s);
        let Some(refcon) = refcon else {
            return Err("plugin state not initialized".into());
        };
        // SAFETY: same contract as `PanelApp::state`.
        let state = unsafe { PluginState::from_global_refcon(refcon as AEGP_GlobalRefcon) };
        let ctx = aepic_core::script::ScriptContext::new(state.ae());
        f(&ctx).map_err(|e| e.to_string())
    }

    /// Called from `ui()` every frame; keeps the published snapshot cheap.
    /// Widget rects come from last frame's layout (empty on frame one);
    /// `aepic test` clicks their centers to drive the real input path.
    pub fn publish(
        status: &str,
        layer_name: &str,
        name_input: cpui::Rect,
        create_button: cpui::Rect,
        script_button: cpui::Rect,
    ) {
        if let Ok(mut slot) = SNAPSHOT.lock() {
            *slot = Some(json!({
                "status": status,
                "layer_name": layer_name,
                "rects": {
                    "name_input": rect_json(name_input),
                    "create_button": rect_json(create_button),
                    "script_button": rect_json(script_button),
                },
            }));
        }
    }

    fn rect_json(rect: cpui::Rect) -> Value {
        json!({ "x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h })
    }

    fn state_provider() -> Value {
        SNAPSHOT
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or_else(|| json!({ "status": "unpublished" }))
    }
}
