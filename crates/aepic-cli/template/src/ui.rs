//! CPUI panel UI — the editable surface of this plugin.
//!
//! The panel is a small layer-label tool plus the three integration
//! routes every aepic project starts with:
//! - Route A (CPUI state): the text input and status line below.
//! - Route B (AEGP direct): `actions::create_null_layer` /
//!   `actions::apply_label_to_selection`.
//! - Route C (TS bridge): `generated::scripts` functions.
//!
//! AE selection state is polled on a timer (`POLL_INTERVAL`) because
//! CPUI only renders on demand; frames with no visual change produce no
//! pixels, so the poll is cheap. Under the `e2e` feature the same state
//! is published to the test boundary (`aepic_core::harness`) so
//! `aepic test --e2e` can assert on it without any UI automation.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use aepic_core::plugin::PluginState;
use aepic_core::{AeContext, LabelId};
use aepic_panel::host_settings::HostSettings;
use aepic_panel::ui::{ghost_button, label_chip, list_row, screen_heading, section_heading, tabs_underline};
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, IconName, Theme, Ui, Waker};
#[cfg(feature = "e2e")]
use cpui::Rect;

use crate::actions;
use crate::catalog::{self, CatalogState};
use crate::generated::config::PLUGIN_MATCH_NAME;
use crate::generated::scripts;
use crate::logic;

/// How often the poller thread re-reads AE selection state. Fast enough
/// that timeline clicks feel live, slow enough that idle polling is cheap.
const POLL_INTERVAL: Duration = Duration::from_millis(400);

/// AEGP project/item/comp reads only return live data inside AEGP's own
/// callbacks (the idle hook the dispatcher drains, panel hooks). Calls
/// made inline from CPUI's `ui()` — an NSView timer/event context — see
/// an empty project list, so all AE reads run on [`AePoller`] instead.

/// Top-level panel screens: the label tool (the app) and the components
/// catalog (the widget gallery).
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Labels,
    Components,
}

impl View {
    /// Snapshot label for the e2e `state` payload.
    #[cfg(feature = "e2e")]
    fn name(self) -> &'static str {
        match self {
            View::Labels => "labels",
            View::Components => "components",
        }
    }
}

/// One selected layer as shown in the panel.
#[derive(Clone, PartialEq)]
struct LayerRow {
    name: String,
    label: Option<LabelId>,
    locked: bool,
}

/// What the panel currently knows about AE. Refreshed by [`AePoller`]
/// on a worker thread; `ui()` only reads the latest snapshot.
#[derive(Clone, Default, PartialEq)]
struct AeSnapshot {
    /// Active comp name; `None` when no comp is active.
    comp_name: Option<String>,
    /// Selected layers of the active comp (empty when none/unavailable).
    layers: Vec<LayerRow>,
    /// Selection-level error (e.g. collection failure), shown muted.
    error: Option<String>,
}

/// State shared between the panel and its AE poller thread.
#[derive(Default)]
struct PollerInner {
    snapshot: Mutex<AeSnapshot>,
    waker: Mutex<Option<Waker>>,
    kick: Mutex<()>,
    kick_cv: Condvar,
}

/// Polls AE selection state on a worker thread. Every `AeContext` call
/// from a foreign thread is queued onto AE's main thread and drained by
/// the AEGP idle hook — the only context where project/item/comp reads
/// return live data. Results are published for `ui()` and a wake is
/// requested when the snapshot changes.
struct AePoller {
    inner: Arc<PollerInner>,
}

impl AePoller {
    fn start(ctx: AeContext) -> Self {
        let poller = AePoller {
            inner: Arc::new(PollerInner::default()),
        };
        let inner = poller.inner.clone();
        std::thread::spawn(move || poller_run(ctx, inner));
        poller
    }

    /// Latest snapshot; cheap clone of a small struct.
    fn snapshot(&self) -> AeSnapshot {
        self.inner
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Record the CPUI waker so the poller can request a frame.
    fn set_waker(&self, waker: Waker) {
        *self.inner.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    /// Ask the poller to re-read AE state immediately (e.g. after this
    /// panel just mutated AE) instead of waiting out the interval.
    fn kick(&self) {
        let guard = self.inner.kick.lock().unwrap_or_else(|e| e.into_inner());
        self.inner.kick_cv.notify_one();
        drop(guard);
    }
}

fn poller_run(ctx: AeContext, inner: Arc<PollerInner>) {
    loop {
        let snapshot = read_ae_snapshot(&ctx);
        let changed = {
            let mut slot = inner.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if *slot == snapshot {
                false
            } else {
                *slot = snapshot;
                true
            }
        };
        if changed {
            let waker = inner.waker.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(waker) = waker {
                waker.wake();
            }
        }
        let guard = inner.kick.lock().unwrap_or_else(|e| e.into_inner());
        let _ = inner
            .kick_cv
            .wait_timeout(guard, POLL_INTERVAL)
            .unwrap_or_else(|e| e.into_inner());
    }
}

/// Reads the active comp and its selected layers through `ctx`. Runs on
/// the poller thread, so every call dispatches through the idle hook.
fn read_ae_snapshot(ctx: &AeContext) -> AeSnapshot {
    let comp = match ctx.active_comp() {
        Ok(comp) => comp,
        Err(_) => return AeSnapshot::default(),
    };
    let comp_name = comp.name(ctx).ok();
    let mut snapshot = AeSnapshot {
        comp_name,
        layers: Vec::new(),
        error: None,
    };
    match comp.selected_layers(ctx) {
        Ok(selected) => {
            for layer in selected {
                snapshot.layers.push(LayerRow {
                    name: layer.name(ctx).unwrap_or_else(|_| "?".to_string()),
                    label: layer.label(ctx).ok(),
                    // Fail closed: an unreadable lock state is treated
                    // as locked so the label picker cannot offer edits
                    // AE may reject.
                    locked: layer.locked(ctx).unwrap_or(true),
                });
            }
        }
        Err(e) => snapshot.error = Some(format!("selection: {e}")),
    }
    snapshot
}

/// The panel's CPUI application state.
pub struct PanelApp {
    /// `PluginState` pointer AE handed to the create-panel hook.
    refcon: AEGP_GlobalRefcon,
    host_settings: HostSettings,
    /// Text input contents, used as the created layer's name.
    layer_name: String,
    /// Last action outcome, shown under the controls.
    status: String,
    /// AE snapshot cache for the current frame; refreshed from
    /// [`Self::poller`] at the top of every `ui()` pass.
    ae: AeSnapshot,
    /// Active screen; see [`View`].
    view: View,
    /// Catalog widget state; see [`catalog`].
    catalog: CatalogState,
    /// Worker thread that reads AE state through the dispatcher queue.
    poller: AePoller,
    /// Named widget rects from the last rendered frame, for the e2e
    /// boundary (`e2e` feature only). Keys match the `rects` map the
    /// `state` protocol command returns (`label_7`, `nav_components`,
    /// `name_input`, ...).
    #[cfg(feature = "e2e")]
    widget_rects: Vec<(String, Rect)>,
}

impl PanelApp {
    pub fn new(refcon: AEGP_GlobalRefcon) -> Self {
        let mut host_settings = HostSettings::with_label_samples();
        // The create-panel hook provides the live main-thread refcon.
        let state = unsafe { PluginState::from_global_refcon(refcon) };
        host_settings.resolve(state.ae());
        #[cfg(feature = "e2e")]
        harness::init(refcon);
        let poller = AePoller::start(state.context().clone());
        PanelApp {
            refcon,
            host_settings,
            layer_name: String::new(),
            status: String::new(),
            ae: AeSnapshot::default(),
            view: View::Labels,
            catalog: CatalogState::default(),
            poller,
            #[cfg(feature = "e2e")]
            widget_rects: Vec::new(),
        }
    }

    pub(crate) fn initial_theme(&self) -> Theme {
        self.host_settings.cpui_theme()
    }

    pub(crate) fn prepare_theme(&mut self) -> Theme {
        let refcon = self.refcon;
        // The macro checks plugin lifetime before invoking this callback.
        let state = unsafe { PluginState::from_global_refcon(refcon) };
        self.host_settings.refresh(state.ae(), PLUGIN_MATCH_NAME);
        self.initial_theme()
    }

    fn state(&self) -> &PluginState {
        // SAFETY: `refcon` is the live PluginState for the plugin's
        // lifetime; `ui()` runs on the AE main thread.
        unsafe { PluginState::from_global_refcon(self.refcon) }
    }

    /// Apply `label` to the current selection and report the outcome.
    fn apply_label(&mut self, label: LabelId) {
        self.status = match actions::apply_label_to_selection(self.state(), label) {
            Ok(report) => {
                let mut msg = format!("Label {} applied to {} layer(s)", logic::label_name(label), report.applied);
                if report.skipped_locked > 0 {
                    msg.push_str(&format!(", {} locked skipped", report.skipped_locked));
                }
                msg
            }
            Err(e) => format!("Failed: {e}"),
        };
        self.poller.kick();
    }

    /// Layer-label section: comp/selection summary, per-layer rows and
    /// the label chip picker.
    fn render_labels(&mut self, ui: &mut Ui<'_>) {
        screen_heading(ui, "Layer Labels");
        // The picker edits every selected layer, so it needs at least
        // one unlocked (editable) row.
        let editable = self.ae.layers.iter().any(|row| !row.locked);
        // Fold per-layer labels into the picker highlight state; a
        // mixed selection highlights nothing and says so explicitly.
        let labels: Vec<Option<LabelId>> = self.ae.layers.iter().map(|l| l.label).collect();
        let label_summary = logic::summarize_labels(&labels);
        let uniform = match label_summary {
            logic::LabelSummary::Uniform(id) => Some(id),
            _ => None,
        };
        ui.column().gap(2).children(|ui| {
            match &self.ae.comp_name {
                Some(name) => {
                    ui.text(format!("Comp: {name}"));
                }
                None => {
                    ui.text("No active composition").muted();
                }
            }
            let count = self.ae.layers.len();
            let summary = if count == 1 {
                "1 layer selected".to_string()
            } else {
                format!("{count} layers selected")
            };
            ui.text(summary).text_sm().muted();
            if matches!(label_summary, logic::LabelSummary::Mixed) {
                ui.text("Mixed labels across the selection.")
                    .text_sm()
                    .muted();
            }
            if count > 0 && !editable {
                ui.text("All selected layers are locked; unlock one to edit labels.")
                    .text_sm()
                    .muted();
            }
            if let Some(err) = &self.ae.error {
                ui.text(err).text_sm().muted();
            }
        });

        // Per-layer rows: name, current label, lock marker.
        if !self.ae.layers.is_empty() {
            ui.scroll()
                .max_h(140.0)
                .gap(1)
                .children(|ui| {
                    for row in &self.ae.layers {
                        list_row(ui, self.host_settings.snapshot(), true, |ui| {
                            let name = row.name.clone();
                            ui.text(name).text_sm().w_fill().truncate();
                            let label_text = row
                                .label
                                .map(logic::label_name)
                                .unwrap_or_else(|| "?".to_string());
                            ui.text(format!("Label: {label_text}")).text_sm().muted();
                            if row.locked {
                                ui.text("locked").text_sm().muted();
                            }
                        });
                    }
                });
        }

        // Label chips: click applies to the whole selection in one
        // undoable step. The chip matching the uniform current label is
        // highlighted; mixed selections highlight nothing (the note
        // above says why). The whole row is disabled when nothing in
        // the selection can be edited.
        section_heading(ui, "Apply label");
        let mut action = None;
        ui.row()
            .flex_wrap()
            .gap(4)
            .children(|ui| {
                for id in LabelId::ALL {
                    let active = uniform == Some(id);
                    let response = label_chip(ui, self.host_settings.snapshot(), id, active, !editable);
                    #[cfg(feature = "e2e")]
                    self.widget_rects
                        .push((format!("label_{}", id.raw()), response.rect()));
                    if response.clicked() && editable {
                        action = Some(id);
                    }
                }
            });
        if let Some(id) = action {
            self.apply_label(id);
        }
        ui.text("Match labels by number. AE colors may differ.")
            .text_sm()
            .muted();
    }

    /// Top-level screen switcher shared with the Components example.
    fn render_nav(&mut self, ui: &mut Ui<'_>) {
        let _tabs = tabs_underline(ui, &mut self.view, [
            (View::Labels, "Labels"), (View::Components, "Components"),
        ]);
        #[cfg(feature = "e2e")]
        for (key, tab) in ["nav_labels", "nav_components"].into_iter().zip(_tabs) {
            self.widget_rects.push((key.to_owned(), tab.rect()));
        }
    }

    /// Layer tools section: the A/B/C integration examples every
    /// generated project starts with.
    fn render_routes(&mut self, ui: &mut Ui<'_>) {
        ui.separator();
        section_heading(ui, "Layer tools");
        ui.column().gap(4).children(|ui| {
            let name_input = ui
                .text_input(&mut self.layer_name)
                .placeholder("Null layer name")
                .response();
            // Creating a layer needs an active comp, so the button is
            // disabled until the poll reports one.
            let has_comp = self.ae.comp_name.is_some();
            let create_button = ui
                .button("Create Null Layer")
                .icon(IconName::Plus)
                .primary()
                .disabled(!has_comp)
                .response();
            if create_button.clicked() && has_comp {
                self.status = actions::create_null_layer(self.state(), &self.layer_name)
                    .map(|_| format!("Created '{}'", logic::layer_name_or_default(&self.layer_name)))
                    .unwrap_or_else(|e| format!("Failed: {e}"));
                self.poller.kick();
            }
            let script_button = ghost_button(ui, "Show AE version", None, false);
            if script_button.clicked() {
                self.status = scripts_status(self.state());
            }
            if !self.status.is_empty() {
                ui.text(&self.status).text_sm();
            }
            #[cfg(feature = "e2e")]
            {
                self.widget_rects.push((
                    "name_input".to_string(),
                    name_input.rect(),
                ));
                self.widget_rects.push((
                    "create_button".to_string(),
                    create_button.rect(),
                ));
                self.widget_rects.push((
                    "script_button".to_string(),
                    script_button.rect(),
                ));
            }
            #[cfg(not(feature = "e2e"))]
            let _ = (name_input, create_button, script_button);
        });
    }
}

impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Hand the poller a way to request frames, then pick up whatever
        // AE state it last read. `ui()` itself must not touch AEGP —
        // project/item/comp reads only work inside AEGP callbacks.
        self.poller.set_waker(ui.waker());
        self.ae = self.poller.snapshot();

        #[cfg(feature = "e2e")]
        self.widget_rects.clear();

        ui.column().w_fill().px(12).pt(8).children(|ui| {
            self.render_nav(ui);
        });
        match self.view {
            // Only the view content scrolls; the title and nav stay
            // pinned so the switcher is always reachable.
            View::Labels => {
                ui.scroll().w_fill().h_fill().p(12).gap(8).children(|ui| {
                    self.render_labels(ui);
                    self.render_routes(ui);
                });
            }
            View::Components => catalog::render(ui, &mut self.catalog, self.host_settings.snapshot()),
        }

        #[cfg(feature = "e2e")]
        harness::publish(
            &self.status,
            &self.layer_name,
            self.view,
            &self.ae,
            &self.widget_rects,
            &self.catalog,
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
        boundary::register_invoker("comp_context", |_| {
            // Correlated cross-API view for e2e failure triage: the
            // ExtendScript DOM's project/active item next to the AEGP
            // project names, MRU comp, and editing-target
            // classification the panel actually uses, collected in one
            // response. The reads are sequential dispatches, NOT a
            // simultaneous snapshot — AE state may move between them,
            // so cross-field agreement is approximate evidence only.
            // Never fails — diagnostics must survive partial AE state,
            // and every field distinguishes query failure from
            // no-target from a named-but-different target: errors are
            // reported as {"error": ...} or {"status": "error", ...}
            // instead of collapsing to null/[] (a mid-switch null, a
            // failed read, and an empty project list must stay
            // distinguishable).
            let es_project = match with_script_ctx(|ctx| scripts::project_name(ctx)) {
                Ok(v) => v.map(Value::from).unwrap_or(Value::Null),
                Err(e) => json!({ "error": e }),
            };
            let es_item = match with_script_ctx(|ctx| scripts::active_item_info(ctx)) {
                Ok(Some(v)) => serde_json::to_value(&v)
                    .unwrap_or_else(|e| json!({ "error": format!("encode active_item_info: {e}") })),
                Ok(None) => Value::Null,
                Err(e) => json!({ "error": e }),
            };
            let aegp = with_plugin_state(|state| {
                let ctx = state.context().clone();
                // Best-effort name read: Ok -> string, Err -> {"error"}
                // so a failed name query never impersonates a missing
                // or differently-named target.
                let name_of = |r: aepic_core::Result<String>| match r {
                    Ok(n) => Value::from(n),
                    Err(e) => json!({ "error": e.to_string() }),
                };
                let comp_diag = |comp: &aepic_core::Comp| {
                    json!({
                        "name": name_of(comp.name(&ctx)),
                        "project": name_of(comp.project().name(&ctx)),
                    })
                };
                let err_json = |e: &aepic_core::AeError| {
                    json!({
                        "status": "error",
                        // 0 = Rust-side/local failure (incl. documented
                        // no-target cases); nonzero = AE-reported A_Err.
                        "aegp_code": e.code,
                        "error": e.to_string(),
                    })
                };
                let projects = match ctx.projects() {
                    Ok(ps) => json!({
                        "status": "ok",
                        // Per-project entries keep a name-read failure
                        // visible instead of dropping the project, and
                        // the index disambiguates same-name projects.
                        "items": ps
                            .iter()
                            .enumerate()
                            .map(|(i, p)| {
                                json!({ "index": i, "name": name_of(p.name(&ctx)) })
                            })
                            .collect::<Vec<_>>(),
                    }),
                    Err(e) => err_json(&e),
                };
                let active_comp = match ctx.active_comp() {
                    Ok(c) => {
                        let mut d = comp_diag(&c);
                        d["status"] = Value::from("ok");
                        d
                    }
                    Err(e) => err_json(&e),
                };
                let editing_target = match ctx.editing_target() {
                    Ok(t) => match t {
                        aepic_core::EditingTarget::Active(sel) => {
                            let mut d = comp_diag(sel.comp());
                            d["status"] = Value::from("ok");
                            d["kind"] = Value::from("active");
                            d
                        }
                        aepic_core::EditingTarget::Recent(c) => {
                            let mut d = comp_diag(&c);
                            d["status"] = Value::from("ok");
                            d["kind"] = Value::from("recent");
                            d
                        }
                        aepic_core::EditingTarget::None => {
                            json!({ "status": "ok", "kind": "none" })
                        }
                        aepic_core::EditingTarget::Unknown => {
                            json!({ "status": "ok", "kind": "unknown" })
                        }
                    },
                    Err(e) => err_json(&e),
                };
                Ok::<_, String>(json!({
                    "projects": projects,
                    "active_comp": active_comp,
                    "editing_target": editing_target,
                }))
            })
            .unwrap_or_else(|e| json!({ "error": e }));
            Ok(json!({
                "es_project": es_project,
                "es_active_item": es_item,
                "aegp": aegp,
            }))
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
        boundary::register_invoker("layer_labels", |_| {
            with_script_ctx(|ctx| {
                scripts::layer_labels(ctx).map(|labels| json!({ "labels": labels }))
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
            with_plugin_state(|state| {
                actions::create_null_layer(state, name)
                    .map(|_| json!({ "created": name }))
                    .map_err(|e| e.to_string())
            })
        });
        boundary::register_invoker("apply_label", |args| {
            let raw = args.get("label").and_then(Value::as_i64).unwrap_or(-1);
            let Some(label) = i8::try_from(raw).ok().and_then(LabelId::new) else {
                return Err(format!("invalid label slot {raw}"));
            };
            with_plugin_state(|state| {
                actions::apply_label_to_selection(state, label)
                    .map(|r| json!({ "applied": r.applied, "skipped_locked": r.skipped_locked }))
                    .map_err(|e| e.to_string())
            })
        });
        boundary::register_invoker("select_layers", |args| {
            // Select layers of the active comp by name through the safe
            // API so e2e can build multi-layer selections deterministically.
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
            with_plugin_state(|state| select_layers_by_name(state, &names))
        });
        boundary::register_invoker("set_layer_locked", |args| {
            // Test surface: lock or unlock one layer by name so e2e can
            // build locked and mixed selections deterministically. The
            // UI itself never mutates lock state.
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "set_layer_locked needs a name".to_string())?;
            let locked = args.get("locked").and_then(Value::as_bool).unwrap_or(true);
            with_plugin_state(|state| {
                let ctx = state.context().clone();
                let comp = ctx.active_comp().map_err(|e| e.to_string())?;
                let layer = ctx
                    .layers(comp)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .find(|l| l.name(&ctx).map(|n| n == name).unwrap_or(false))
                    .ok_or_else(|| format!("no layer named {name:?}"))?;
                layer
                    .set_flag(&ctx, aepic_sys::AEGP_LayerFlag_LOCKED as i32, locked)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "name": name, "locked": locked }))
            })
        });
    }

    /// Runs `f` with the plugin state reconstructed from the stored
    /// refcon. Same safety contract as `PanelApp::state`.
    fn with_plugin_state<T>(
        f: impl FnOnce(&PluginState) -> Result<T, String>,
    ) -> Result<T, String> {
        let refcon = REFCON.lock().ok().and_then(|s| *s);
        let Some(refcon) = refcon else {
            return Err("plugin state not initialized".into());
        };
        // SAFETY: same contract as `PanelApp::state`.
        let state = unsafe { PluginState::from_global_refcon(refcon as AEGP_GlobalRefcon) };
        f(state)
    }

    /// Replace the active comp's layer selection with the layers named
    /// in `names` (matched against display names). Returns the count.
    fn select_layers_by_name(
        state: &PluginState,
        names: &[String],
    ) -> Result<Value, String> {
        let ctx = state.context().clone();
        let comp = ctx.active_comp().map_err(|e| e.to_string())?;
        let all = ctx.layers(comp.clone()).map_err(|e| e.to_string())?;
        let mut picked = Vec::new();
        for want in names {
            let found = all
                .iter()
                .find(|l| l.name(&ctx).map(|n| n == *want).unwrap_or(false))
                .cloned();
            match found {
                Some(l) => picked.push(l),
                None => return Err(format!("no layer named {want:?}")),
            }
        }
        comp.set_selected_layers(&ctx, &picked)
            .map_err(|e| e.to_string())?;
        Ok(json!({ "selected": picked.len() }))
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
    /// Widget rects come from this frame's layout; `aepic test` clicks
    /// their centers to drive the real input path.
    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        status: &str,
        layer_name: &str,
        view: View,
        ae: &AeSnapshot,
        widget_rects: &[(String, cpui::Rect)],
        catalog: &CatalogState,
    ) {
        if let Ok(mut slot) = SNAPSHOT.lock() {
            let layers: Vec<Value> = ae
                .layers
                .iter()
                .map(|l| {
                    json!({
                        "name": l.name,
                        "label": l.label.map(|id| id.raw()),
                        "locked": l.locked,
                    })
                })
                .collect();
            let mut rects = json!({});
            if let Value::Object(map) = &mut rects {
                for (name, rect) in widget_rects {
                    map.insert(name.clone(), rect_json(*rect));
                }
                // Catalog rects are only fresh while the catalog view is
                // on screen; elsewhere they would be stale coordinates.
                if matches!(view, View::Components) {
                    for (name, rect) in &catalog.rects {
                        map.insert(name.clone(), rect_json(*rect));
                    }
                }
            }
            *slot = Some(json!({
                "status": status,
                "layer_name": layer_name,
                "view": view.name(),
                "comp": ae.comp_name,
                "selection_error": ae.error,
                "layers": layers,
                "catalog": {
                    "checked": catalog.checked,
                    "toggle_on": catalog.toggle_on,
                    "switch_on": catalog.switch_on,
                    "radio": catalog.radio,
                    "select": catalog.select,
                    "count": catalog.count,
                    "level": catalog.level,
                    "tab": catalog.tab,
                    "clicks": catalog.clicks,
                    "fit": catalog.fit,
                    "text_len": catalog.text.len(),
                },
                "rects": rects,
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
