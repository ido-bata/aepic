//! Spike-B proof UI: a CPUI text input bound to the layer name and a
//! button that runs the same AEGP null-layer action as the flyout command.
//!
//! AEGP calls run synchronously inside `ui()` on the AE main thread, the
//! same context the Spike-A `NSButton` action used. `clicked()` is true for
//! exactly one layout pass, so the action fires once per click.

use std::panic::{catch_unwind, AssertUnwindSafe};

use aepic_core::plugin::PluginState;
use aepic_core::{actions, ffi};
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Ui};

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
        PanelApp {
            refcon,
            layer_name: String::new(),
            status: String::new(),
        }
    }
}

impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("Aepic Spike B");
        ui.text_input(&mut self.layer_name)
            .placeholder("Null layer name");
        if ui.button("Create Null Layer").primary().clicked() {
            self.status = create_null_layer(self.refcon, &self.layer_name);
        }
        if !self.status.is_empty() {
            ui.text(&self.status);
        }
    }
}

/// Runs the Spike proof action and returns a one-line status for the panel.
fn create_null_layer(refcon: AEGP_GlobalRefcon, layer_name: &str) -> String {
    let name = {
        let trimmed = layer_name.trim();
        if trimmed.is_empty() {
            "Null"
        } else {
            trimmed
        }
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `refcon` is the live PluginState registered at entry; this
        // runs on the AE main thread inside the panel's event dispatch.
        let state = unsafe { PluginState::from_global_refcon(refcon) };
        actions::create_null_layer_in_active_comp(state.ae(), name)
    }));
    match result {
        Ok(Ok(_)) => format!("Created null layer '{name}'"),
        Ok(Err(e)) => {
            ffi::log_error("cpui button action", &e);
            format!("Failed: {e}")
        }
        Err(_) => {
            ffi::log_line("aepic: cpui button action panicked");
            "Failed: internal error".to_string()
        }
    }
}
