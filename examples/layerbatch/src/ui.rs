//! CPUI panel UI — the editable surface of this plugin.
//!
//! Route A: text input + status. Route B: `actions::*` batch ops on the
//! comp's layer selection. Route C: `scripts::ramp_times` /
//! `select_layers_by_name` inside `actions::add_opacity_ramp`.

use aepic_core::plugin::PluginState;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Ui};
use std::sync::mpsc;

use crate::actions;
use crate::generated::config::PANEL_TITLE;


/// The panel's CPUI application state.
pub struct PanelApp {
    /// `PluginState` pointer AE handed to the create-panel hook.
    refcon: AEGP_GlobalRefcon,
    /// Rename prefix typed by the user.
    prefix: String,
    /// Last action outcome, shown under the buttons.
    status: String,
    /// Receiver for the background duplicate job, if running.
    bg_rx: Option<mpsc::Receiver<aepic_core::Result<usize>>>,
}

impl PanelApp {
    pub fn new(refcon: AEGP_GlobalRefcon) -> Self {
        #[cfg(feature = "e2e")]
        harness::init(refcon);
        PanelApp {
            refcon,
            prefix: String::new(),
            status: String::new(),
            bg_rx: None,
        }
    }

    fn state(&self) -> &PluginState {
        // SAFETY: `refcon` is the live PluginState for the plugin's
        // lifetime; `ui()` runs on the AE main thread.
        unsafe { PluginState::from_global_refcon(self.refcon) }
    }

    fn run<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce(&PluginState) -> aepic_core::Result<String>,
    {
        self.status = f(self.state()).unwrap_or_else(|e| format!("{label} failed: {e}"));
    }
}

impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text(PANEL_TITLE);
        ui.text("Rename prefix:");
        let prefix_input = ui.text_input(&mut self.prefix).response();

        let rename = ui.button("Rename Selected").primary().response();
        if rename.clicked() {
            let prefix = self.prefix.clone();
            self.run("Rename", move |s| {
                actions::rename_selected(s, &prefix).map(|n| format!("Renamed {n} layer(s)"))
            });
        }
        let opacity = ui.button("Opacity 50%").response();
        if opacity.clicked() {
            self.run("Opacity", |s| {
                actions::set_selected_opacity(s, 50.0).map(|n| format!("Set opacity on {n} layer(s)"))
            });
        }
        let ramp = ui.button("Opacity Ramp").response();
        if ramp.clicked() {
            self.run("Ramp", |s| {
                actions::add_opacity_ramp(s, 8, 100.0, 0.5)
                    .map(|n| format!("Keyframed {n} layer(s)"))
            });
        }
        let dup = ui.button("Duplicate x3 (background)").response();
        if dup.clicked() && self.bg_rx.is_none() {
            match actions::background_duplicate(self.state(), 3, ui.waker()) {
                Ok(rx) => {
                    self.bg_rx = Some(rx);
                    self.status = "Duplicating in background…".into();
                }
                Err(e) => self.status = format!("Duplicate failed: {e}"),
            }
        }
        if let Some(rx) = &self.bg_rx {
            match rx.try_recv() {
                Ok(Ok(n)) => {
                    self.status = format!("Duplicated {n} layer(s)");
                    self.bg_rx = None;
                }
                Ok(Err(e)) => {
                    self.status = format!("Duplicate failed: {e}");
                    self.bg_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.bg_rx = None,
            }
        }
        ui.text(&self.status);

        #[cfg(feature = "e2e")]
        harness::publish(&self.status, &self.prefix, prefix_input.rect(), rename.rect(), opacity.rect(), ramp.rect(), dup.rect());
        #[cfg(not(feature = "e2e"))]
        let _ = (prefix_input, rename, opacity, ramp, dup);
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
    static BG_RX: Mutex<
        Option<std::sync::mpsc::Receiver<aepic_core::Result<usize>>>,
    > = Mutex::new(None);

    pub fn init(refcon: AEGP_GlobalRefcon) {
        if let Ok(mut slot) = REFCON.lock() {
            *slot = Some(refcon as usize);
        }
        aepic_panel::harness::identify(PLUGIN_ID, PLUGIN_VERSION);
        boundary::set_state_provider(state_provider);
        boundary::register_invoker("ping", |_| Ok(json!({ "pong": true })));
        boundary::register_invoker("session_begin", |_| {
            with_script_ctx(|ctx| {
                crate::generated::scripts::session_begin(ctx).map(|_| json!({ "session": "begun" }))
            })
        });
        boundary::register_invoker("session_end", |_| {
            with_script_ctx(|ctx| {
                crate::generated::scripts::session_end(ctx).map(|closed| json!({ "closed": closed }))
            })
        });
        boundary::register_invoker("new_project", |_| with_script_ctx(|ctx| {
            crate::generated::scripts::ensure_project(ctx)
                .map(|created| json!({ "created_project": created }))
        }));
        boundary::register_invoker("new_comp", |args| {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("E2E Comp");
            let width = args.get("width").and_then(Value::as_f64).unwrap_or(320.0);
            let height = args.get("height").and_then(Value::as_f64).unwrap_or(240.0);
            let duration = args.get("duration").and_then(Value::as_f64).unwrap_or(10.0);
            with_script_ctx(|ctx| {
                crate::generated::scripts::new_comp(ctx, name.to_string(), width, height, duration)
                    .map(|ok| json!({ "created_comp": ok }))
            })
        });
        boundary::register_invoker("select_layers", |args| {
            let names: Vec<String> = args
                .get("names")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            with_script_ctx(|ctx| {
                crate::generated::scripts::select_layers_by_name(ctx, names)
                    .map(|n| json!({ "selected": n }))
            })
        });
        boundary::register_invoker("select_layers_native", |args| {
            let names: Vec<String> = args
                .get("names")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            with_state(|s| actions::select_layers_native(s, &names).map(|n| json!({ "selected": n })))
        });
        boundary::register_invoker("selected_layer_names", |_| {
            with_script_ctx(|ctx| {
                crate::generated::scripts::selected_layer_names(ctx)
                    .map(|names| json!({ "names": names }))
            })
        });
        boundary::register_invoker("rename_selected", |args| {
            let prefix = args.get("prefix").and_then(Value::as_str).unwrap_or("pre-");
            with_state(|s| {
                actions::rename_selected(s, prefix).map(|n| json!({ "renamed": n }))
            })
        });
        boundary::register_invoker("set_opacity", |args| {
            let pct = args.get("percent").and_then(Value::as_f64).unwrap_or(50.0);
            with_state(|s| {
                actions::set_selected_opacity(s, pct).map(|n| json!({ "set": n }))
            })
        });
        boundary::register_invoker("comp_layer_names", |_| {
            with_script_ctx(|ctx| {
                crate::generated::scripts::comp_layer_names(ctx).map(|names| json!({ "names": names }))
            })
        });
        boundary::register_invoker("add_solid", |args| {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("Solid");
            with_script_ctx(|ctx| {
                crate::generated::scripts::add_solid_layer(ctx, name.to_string())
                    .map(|ok| json!({ "added": ok }))
            })
        });
        boundary::register_invoker("layer_opacity", |args| {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("");
            with_script_ctx(|ctx| {
                crate::generated::scripts::layer_opacity(ctx, name.to_string())
                    .map(|v| json!({ "opacity": v }))
            })
        });
        boundary::register_invoker("layer_opacity_keyframes", |args| {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("");
            with_script_ctx(|ctx| {
                crate::generated::scripts::layer_opacity_keyframes(ctx, name.to_string())
                    .map(|n| json!({ "keyframes": n }))
            })
        });
        boundary::register_invoker("ramp_times", |args| {
            let count = args.get("count").and_then(Value::as_f64).unwrap_or(4.0);
            let step = args.get("step").and_then(Value::as_f64).unwrap_or(0.5);
            with_script_ctx(|ctx| {
                crate::generated::scripts::ramp_times(ctx, count, step)
                    .map(|times| json!({ "times": times }))
            })
        });
        boundary::register_invoker("add_opacity_ramp", |args| {
            let count = args.get("count").and_then(Value::as_f64).unwrap_or(8.0) as usize;
            let end = args.get("end").and_then(Value::as_f64).unwrap_or(100.0);
            let step = args.get("step").and_then(Value::as_f64).unwrap_or(0.5);
            with_state(|s| {
                actions::add_opacity_ramp(s, count, end, step)
                    .map(|n| json!({ "keyframed": n }))
            })
        });
        // Background duplicate: `duplicate_selected` starts the job and
        // returns immediately (the worker's AEGP calls serialize through
        // the dispatcher); `duplicate_status` polls the result channel.
        boundary::register_invoker("duplicate_selected", |args| {
            let copies = args.get("copies").and_then(Value::as_f64).unwrap_or(1.0) as usize;
            with_state(|s| {
                actions::background_duplicate(s, copies, cpui::Waker::new(|| {}))
                    .map(|rx| {
                        if let Ok(mut slot) = BG_RX.lock() {
                            *slot = Some(rx);
                        }
                        json!({ "started": true, "copies": copies })
                    })
            })
        });
        boundary::register_invoker("duplicate_status", |_| {
            let mut slot = BG_RX.lock().map_err(|_| "bg slot poisoned".to_string())?;
            let Some(rx) = slot.as_mut() else {
                return Ok(json!({ "state": "idle" }));
            };
            match rx.try_recv() {
                Ok(Ok(n)) => {
                    *slot = None;
                    Ok(json!({ "state": "done", "made": n }))
                }
                Ok(Err(e)) => {
                    *slot = None;
                    Ok(json!({ "state": "error", "message": e.to_string() }))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => Ok(json!({ "state": "running" })),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    *slot = None;
                    Ok(json!({ "state": "error", "message": "worker disconnected" }))
                }
            }
        });
        boundary::register_invoker("stale_layer_probe", |_| {
            with_state(actions::stale_layer_probe)
        });
        boundary::register_invoker("deselect_all", |_| {
            with_script_ctx(|ctx| {
                crate::generated::scripts::deselect_all_layers(ctx)
                    .map(|n| json!({ "deselected": n }))
            })
        });
        boundary::register_invoker("untitled_rebind_probe", |args| {
            let phase = args.get("phase").and_then(Value::as_str).unwrap_or("hold");
            with_state(|s| actions::untitled_rebind_probe(s, phase))
        });
        boundary::register_invoker("project_probe", |args| {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("snapshot");
            with_state(|s| {
                let ctx = s.context().clone();
                let probe = match action {
                    "switch" => ctx.call(|ae| boundary::project_switch_probe(ae)),
                    _ => ctx.call(|ae| boundary::project_snapshot(ae)),
                }?;
                Ok(json!({ "probe": probe }))
            })
        });
    }

    fn state() -> Result<&'static PluginState, String> {
        let refcon = REFCON.lock().ok().and_then(|s| *s);
        refcon
            .map(|r| unsafe { PluginState::from_global_refcon(r as AEGP_GlobalRefcon) })
            .ok_or_else(|| "plugin state not initialized".into())
    }

    fn with_state<T>(f: impl FnOnce(&PluginState) -> aepic_core::Result<T>) -> Result<T, String> {
        f(state()?).map_err(|e| e.to_string())
    }

    fn with_script_ctx<T>(
        f: impl FnOnce(
            &aepic_core::script::ScriptContext,
        ) -> Result<T, aepic_core::script::ScriptError>,
    ) -> Result<T, String> {
        let ctx = aepic_core::script::ScriptContext::new(state()?.ae());
        f(&ctx).map_err(|e| e.to_string())
    }

    pub fn publish(
        status: &str,
        prefix: &str,
        prefix_input: cpui::Rect,
        rename: cpui::Rect,
        opacity: cpui::Rect,
        ramp: cpui::Rect,
        dup: cpui::Rect,
    ) {
        if let Ok(mut slot) = SNAPSHOT.lock() {
            *slot = Some(json!({
                "status": status,
                "prefix": prefix,
                "rects": {
                    "prefix_input": rect_json(prefix_input),
                    "rename_button": rect_json(rename),
                    "opacity_button": rect_json(opacity),
                    "ramp_button": rect_json(ramp),
                    "dup_button": rect_json(dup),
                },
            }));
        }
    }

    fn rect_json(rect: cpui::Rect) -> Value {
        json!({ "x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h })
    }

    fn state_provider() -> Value {
        SNAPSHOT.lock().ok().and_then(|s| s.clone()).unwrap_or_else(|| json!({ "status": "unpublished" }))
    }
}
