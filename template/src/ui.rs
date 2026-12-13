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
        ui.text_input(&mut self.layer_name)
            .placeholder("Null layer name");
        if ui.button("Create Null Layer").primary().clicked() {
            self.status = actions::create_null_layer(self.state(), &self.layer_name)
                .map(|_| format!("Created '{}'", logic::layer_name_or_default(&self.layer_name)))
                .unwrap_or_else(|e| format!("Failed: {e}"));
        }
        if ui.button("TS: AE version").clicked() {
            self.status = scripts_status(self.state());
        }
        if !self.status.is_empty() {
            ui.text(&self.status);
        }
        #[cfg(feature = "e2e")]
        harness::publish(&self.status, &self.layer_name);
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
        boundary::set_state_provider(state_provider);
        boundary::register_invoker("ping", |_| Ok(json!({ "pong": true })));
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
    pub fn publish(status: &str, layer_name: &str) {
        if let Ok(mut slot) = SNAPSHOT.lock() {
            *slot = Some(json!({
                "status": status,
                "layer_name": layer_name,
            }));
        }
    }

    fn state_provider() -> Value {
        SNAPSHOT
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or_else(|| json!({ "status": "unpublished" }))
    }
}
