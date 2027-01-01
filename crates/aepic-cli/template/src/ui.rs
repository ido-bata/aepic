//! CPUI panel UI — the editable surface of this plugin.
//!
//! The panel is a small layer-label tool plus the three integration
//! routes every aepic project starts with:
//! - Route A (CPUI state): the text input and status line below.
//! - Route B (AEGP direct): `actions::create_null_to_observed` /
//!   `actions::apply_label_to_observed`.
//! - Route C (TS bridge): `generated::scripts` functions.
//!
//! AE selection state is polled on a timer (`POLL_INTERVAL`) because
//! CPUI only renders on demand; frames with no visual change produce no
//! pixels, so the poll is cheap. The poll runs on [`AePoller`], a worker
//! thread, because `ui()` itself must not touch AEGP. Under the `e2e`
//! feature the same state is published to the test boundary
//! (`aepic_core::harness`) so `aepic test --e2e` can assert on it
//! without any UI automation.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use aepic_core::plugin::PluginState;
use aepic_core::{AeContext, Comp, EditingTarget, LabelId, Layer, LayerSelection};
use aepic_panel::host_settings::HostSettings;
use aepic_panel::ui::{
    ghost_button, label_chip, list_row, screen_heading, section_heading, tabs_underline,
};
use aepic_sys::AEGP_GlobalRefcon;
#[cfg(feature = "e2e")]
use cpui::Rect;
use cpui::{App, IconName, Theme, Ui, Waker};

use crate::actions;
use crate::catalog::{self, CatalogState};
use crate::generated::config::PLUGIN_MATCH_NAME;
use crate::generated::scripts;
use crate::logic;

/// How often the poller thread re-reads AE selection state. Fast enough
/// that timeline clicks feel live, slow enough that idle polling is cheap.
const POLL_INTERVAL: Duration = Duration::from_millis(400);

// AEGP project/item/comp reads only return live data inside AEGP's own
// callbacks (the idle hook the dispatcher drains, panel hooks). Calls
// made inline from CPUI's `ui()` — an NSView timer/event context — see
// an empty project list, so all AE reads run on [`AePoller`] instead.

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

/// Structured classification of the AE editing target for one poll.
/// The UI never infers this from display strings; each variant maps
/// to a distinct headline and edit permission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum TargetState {
    /// No poll has completed yet.
    #[default]
    Pending,
    /// AE reports no project or no comp target.
    NoComp,
    /// Target signals conflict or evidence is incomplete; nothing may
    /// be edited until a poll resolves it.
    Unknown,
    /// A comp resolved. `name` is `None` when only the name read
    /// failed (`name_error` then carries the stage and cause); target
    /// presence never depends on the name.
    Comp {
        name: Option<String>,
        name_error: Option<String>,
        /// Whether the comp is AE's active item. Only then is the
        /// layer selection current enough to offer edits.
        active_item: bool,
    },
    /// The target poll itself failed; `cause` names the failing AEGP
    /// stage and error.
    Failed { cause: String },
}

impl TargetState {
    /// Snapshot label for the e2e `state` payload.
    #[cfg(feature = "e2e")]
    fn tag(&self) -> &'static str {
        match self {
            TargetState::Pending => "pending",
            TargetState::NoComp => "none",
            TargetState::Unknown => "unknown",
            TargetState::Comp { .. } => "comp",
            TargetState::Failed { .. } => "failed",
        }
    }
}

/// Whether the layer selection behind a resolved comp is known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum SelectionState {
    /// Not read: non-comp targets and pending polls.
    #[default]
    Unknown,
    /// Read succeeded; `layers` may legitimately be empty.
    Ready,
    /// The read failed; `cause` explains why no rows are shown.
    Failed { cause: String },
}

/// Actionable widgets whose clicks are bound to the snapshot
/// generation that presented them. Read-only controls (the script
/// demo) are not edit targets and stay unbound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PressTarget {
    Label(LabelId),
    CreateNull,
}

/// A press in progress, captured at the generation that presented it.
struct PendingPress<O> {
    target: PressTarget,
    /// The observed selection at press time — the operation's target
    /// identity carried from input to dispatch.
    observed: Option<O>,
    /// Snapshot generation presented when the press began.
    gen: u64,
}

/// Binds press→release→dispatch to one *displayed* snapshot
/// generation.
///
/// Input events are processed during `ui()` before the frame is
/// painted, so the visuals an event was made against are always the
/// *previous* frame's adopted snapshot — never the one adopted at
/// this frame's start. The tracker therefore records presses against
/// `presented` (last displayed) values: which widget was pressed, at
/// which displayed generation, and with which observed selection. A
/// click dispatches only when widget, displayed generation and press
/// identity still match; any ambiguity — widget mismatch, a snapshot
/// swap between the press's and release's displayed frames, a stale
/// press — rejects with zero writes.
///
/// Undetectable range: a selection change between two poller reads is
/// invisible until the next snapshot, so it can only be caught by the
/// dispatch-side `with_current` revalidation inside the undo group,
/// not by this tracker. Keyboard/assistive and press-less activation
/// carry no press interval and dispatch against the last displayed
/// snapshot.
struct PressTracker<O> {
    pending: Option<PendingPress<O>>,
    /// Whether any tracked widget reported the button held this frame.
    seen: bool,
}

impl<O> Default for PressTracker<O> {
    fn default() -> Self {
        Self {
            pending: None,
            seen: false,
        }
    }
}

impl<O: Clone> PressTracker<O> {
    /// Start a frame: forget last frame's held state.
    fn begin_frame(&mut self) {
        self.seen = false;
    }

    /// A tracked widget reports the primary button held this frame.
    /// The first held frame fixes the press's displayed generation and
    /// target — the snapshot the user actually saw when pressing.
    fn pressed(&mut self, target: PressTarget, observed: Option<O>, gen: u64) {
        self.seen = true;
        if self.pending.is_none() {
            self.pending = Some(PendingPress {
                target,
                observed,
                gen,
            });
        }
    }

    /// A tracked widget completed a click this frame. `presented` is
    /// the snapshot displayed during the release's input interval —
    /// the frame before this one. `Ok` carries the observed selection
    /// the dispatch must use; `Err` rejects the click (status text is
    /// the caller's job) after clearing the stale press.
    fn clicked(
        &mut self,
        target: PressTarget,
        presented_gen: u64,
        presented: Option<&O>,
    ) -> Result<Option<O>, ()> {
        match self.pending.take() {
            Some(p) if p.target == target && p.gen == presented_gen => {
                Ok(p.observed.or_else(|| presented.cloned()))
            }
            Some(_) => Err(()),
            // No pending press: same-frame or keyboard activation —
            // the whole gesture happened under `presented`.
            None => Ok(presented.cloned()),
        }
    }

    /// End of frame: a press nobody held is stale (released off-widget
    /// or cancelled) and must not bind a later click.
    fn end_frame(&mut self) {
        if !self.seen {
            self.pending = None;
        }
    }
}

/// What the panel currently knows about AE. Refreshed by [`AePoller`]
/// on a worker thread; `ui()` only reads the latest snapshot.
#[derive(Clone, Default, PartialEq)]
struct AeSnapshot {
    /// Structured target classification; see [`TargetState`].
    target: TargetState,
    /// Selection read state; see [`SelectionState`].
    selection: SelectionState,
    /// Selected layers, populated only when `selection` is `Ready`.
    /// Empty for a genuine empty selection and for every unknown state.
    layers: Vec<LayerRow>,
    /// The observed active selection, kept for the guarded apply in
    /// [`PanelApp::apply_label`]. `Some` only for snapshots built from
    /// `EditingTarget::Active`.
    observed: Option<LayerSelection>,
    /// The selection also contained non-layer items.
    selection_mixed: bool,
}

impl AeSnapshot {
    /// Label editing requires an active-item comp whose selection was
    /// read successfully and contains at least one unlocked layer.
    /// Unknown targets and stale observations never enable edits.
    fn editable(&self) -> bool {
        self.can_create() && self.layers.iter().any(|row| !row.locked)
    }

    fn can_create(&self) -> bool {
        matches!(
            self.target,
            TargetState::Comp {
                active_item: true,
                ..
            }
        ) && matches!(self.selection, SelectionState::Ready)
    }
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
            let waker = inner
                .waker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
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

/// Reads AE state through `ctx`. Runs on the poller thread, so every
/// call dispatches through the idle hook.
///
/// The poll classifies AE's editing target structurally
/// ([`EditingTarget`]) instead of collapsing every failure into
/// "no comp": absent, ambiguous, failed and name-only-failed states
/// stay distinct, and a failed poll clears layers and the observed
/// selection so nothing edits stale values. A later successful poll
/// replaces the snapshot and clears the failure.
fn read_ae_snapshot(ctx: &AeContext) -> AeSnapshot {
    match ctx.editing_target() {
        Ok(EditingTarget::None) => AeSnapshot {
            target: TargetState::NoComp,
            ..AeSnapshot::default()
        },
        Ok(EditingTarget::Unknown) => AeSnapshot {
            target: TargetState::Unknown,
            ..AeSnapshot::default()
        },
        Ok(EditingTarget::Recent(comp)) => {
            // A comp exists but is not the active item: show it,
            // read its selection for display, but keep edits off.
            let (name, name_error) = read_comp_name(ctx, &comp);
            let (selection, layers) = read_selection_rows(ctx, &comp);
            AeSnapshot {
                target: TargetState::Comp {
                    name,
                    name_error,
                    active_item: false,
                },
                selection,
                layers,
                ..AeSnapshot::default()
            }
        }
        Ok(EditingTarget::Active(observed)) => {
            let comp = observed.comp().clone();
            let (name, name_error) = read_comp_name(ctx, &comp);
            let mut snapshot = AeSnapshot {
                target: TargetState::Comp {
                    name,
                    name_error,
                    active_item: true,
                },
                selection: SelectionState::Ready,
                selection_mixed: observed.contains_other_items(),
                observed: Some(observed.clone()),
                ..AeSnapshot::default()
            };
            snapshot.layers = layer_rows(ctx, observed.layers());
            snapshot
        }
        Err(e) => AeSnapshot {
            target: TargetState::Failed {
                cause: e.to_string(),
            },
            ..AeSnapshot::default()
        },
    }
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
    /// Generation of `ae` — bumped each time a *different* snapshot is
    /// adopted, so presses can be bound to the generation that
    /// presented them. See [`PressTracker`].
    ae_gen: u64,
    /// The snapshot last *displayed* to the user — this frame's
    /// pre-adoption values. Input events processed during `ui()` were
    /// made against these, not against the snapshot adopted below.
    presented_gen: u64,
    presented_observed: Option<LayerSelection>,
    /// In-progress edit press bound to the displayed generation; see
    /// [`PressTracker`].
    press: PressTracker<LayerSelection>,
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
    #[cfg(feature = "e2e")]
    name_input_focused: bool,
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
            ae_gen: 0,
            presented_gen: 0,
            presented_observed: None,
            press: PressTracker::default(),
            view: View::Labels,
            catalog: CatalogState::default(),
            poller,
            #[cfg(feature = "e2e")]
            widget_rects: Vec::new(),
            #[cfg(feature = "e2e")]
            name_input_focused: false,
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

    /// Apply `label` to `observed` — the selection captured from the
    /// snapshot last *displayed* when the click's press began (or for
    /// press-less activation), never whatever the poller published
    /// most recently.
    /// The edit runs only while AE's editing target still matches
    /// that selection inside the dispatch; a changed selection,
    /// swapped project/comp, or lost active item is rejected instead
    /// of touching unrelated layers.
    fn apply_label(&mut self, label: LabelId, observed: Option<LayerSelection>) {
        let Some(observed) = observed else {
            self.status = "Failed: no current layer selection".to_string();
            return;
        };
        self.status = match actions::apply_label_to_observed(self.state(), &observed, label) {
            Ok(Some(report)) => {
                let mut msg = format!(
                    "Label {}: {} applied",
                    logic::label_name(label),
                    report.applied
                );
                if report.skipped_locked > 0 {
                    msg.push_str(&format!(", {} locked skipped", report.skipped_locked));
                }
                if report.stopped.is_some() {
                    // A partial batch is not a bare failure: name the
                    // confirmed/unknown/unprocessed split so the user
                    // can re-check the selection and retry or Undo.
                    msg.push_str(&format!(
                        "; {} unconfirmed, {} not attempted — re-check the selection, then retry or Undo",
                        report.unconfirmed, report.unprocessed
                    ));
                }
                msg
            }
            Ok(None) => "Selection changed before the edit; nothing was applied".to_string(),
            Err(e) => format!("Failed: {e}"),
        };
        self.poller.kick();
    }

    /// Layer-label section: comp/selection summary, per-layer rows and
    /// the label chip picker.
    fn render_labels(&mut self, ui: &mut Ui<'_>) {
        screen_heading(ui, "Layer Labels");
        // The picker edits the observed selection, so it needs an
        // active-item comp with at least one unlocked (editable) row.
        let editable = self.ae.editable();
        // Fold per-layer labels into the picker highlight state; a
        // mixed selection highlights nothing and says so explicitly.
        let labels: Vec<Option<LabelId>> = self.ae.layers.iter().map(|l| l.label).collect();
        let label_summary = logic::summarize_labels(&labels);
        let uniform = match label_summary {
            logic::LabelSummary::Uniform(id) => Some(id),
            _ => None,
        };
        ui.column().gap(2).children(|ui| {
            match &self.ae.target {
                TargetState::Pending => {
                    ui.text("Reading AE state…").muted();
                }
                TargetState::NoComp => {
                    ui.text("No active composition").muted();
                }
                TargetState::Unknown => {
                    ui.text("AE selection state is unknown").muted();
                    ui.text("Conflicting or incomplete target signals; edits are disabled.")
                        .text_sm()
                        .muted();
                }
                TargetState::Comp {
                    name,
                    name_error,
                    active_item,
                } => {
                    match name {
                        Some(name) => {
                            ui.text(format!("Comp: {name}"));
                        }
                        None => {
                            ui.text("Comp: (name unavailable)").muted();
                            if let Some(err) = name_error {
                                ui.text(err).text_sm().muted();
                            }
                        }
                    }
                    if !active_item {
                        ui.text("Comp is not the active item; activate it to edit labels.")
                            .text_sm()
                            .muted();
                    }
                }
                TargetState::Failed { cause } => {
                    ui.text("AE state unavailable").muted();
                    ui.text(cause).text_sm().muted();
                }
            }
            if matches!(self.ae.selection, SelectionState::Ready) {
                let count = self.ae.layers.len();
                let summary = if count == 1 {
                    "1 layer selected".to_string()
                } else {
                    format!("{count} layers selected")
                };
                ui.text(summary).text_sm().muted();
            }
            if let SelectionState::Failed { cause } = &self.ae.selection {
                ui.text(format!("Selection unavailable: {cause}"))
                    .text_sm()
                    .muted();
            }
            if matches!(label_summary, logic::LabelSummary::Mixed) {
                ui.text("Mixed labels across the selection.")
                    .text_sm()
                    .muted();
            }
            if self.ae.selection_mixed {
                ui.text("Selection includes non-layer items.")
                    .text_sm()
                    .muted();
            }
            let all_locked =
                !self.ae.layers.is_empty() && self.ae.layers.iter().all(|row| row.locked);
            if all_locked {
                ui.text("All selected layers are locked; unlock one to edit labels.")
                    .text_sm()
                    .muted();
            }
        });

        // Per-layer rows: name, current label, lock marker. An empty
        // selection is a state, not a selected row — it gets a plain
        // muted line with no selection or hover styling, and only when
        // the selection was actually read (other states already explain
        // themselves above).
        section_heading(ui, "Selected layers");
        if !self.ae.layers.is_empty() {
            ui.scroll().max_h(140.0).gap(1).children(|ui| {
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
        } else if matches!(self.ae.selection, SelectionState::Ready) {
            let snapshot = self.host_settings.snapshot();
            ui.row()
                .w_fill()
                .h(f32::from(snapshot.metrics.row_height))
                .px(f32::from(snapshot.metrics.spacing))
                .items_center()
                .children(|ui| {
                    ui.text("No layers selected").text_sm().muted();
                });
        }

        // Label chips: click applies to the whole selection in one
        // undoable step. The chip matching the uniform current label is
        // highlighted; mixed selections highlight nothing (the note
        // above says why). The whole row is disabled when nothing in
        // the selection can be edited.
        section_heading(ui, "Apply label");
        let mut action = None;
        let mut rejected = false;
        ui.row().flex_wrap().gap(4).children(|ui| {
            for id in LabelId::ALL {
                let active = uniform == Some(id);
                let response = label_chip(ui, self.host_settings.snapshot(), id, active, !editable);
                #[cfg(feature = "e2e")]
                self.widget_rects
                    .push((format!("label_{}", id.raw()), response.rect()));
                let target = PressTarget::Label(id);
                if response.pressed() {
                    self.press
                        .pressed(target, self.presented_observed.clone(), self.presented_gen);
                }
                if response.clicked() && editable {
                    match self.press.clicked(
                        target,
                        self.presented_gen,
                        self.presented_observed.as_ref(),
                    ) {
                        Ok(observed) => action = Some((id, observed)),
                        Err(()) => rejected = true,
                    }
                }
            }
        });
        if rejected {
            self.status = "Target changed during the click; nothing was applied".to_string();
        }
        if let Some((id, observed)) = action {
            self.apply_label(id, observed);
        }
        ui.text("Match labels by number. AE colors may differ.")
            .text_sm()
            .muted();
    }

    /// Top-level screen switcher shared with the Components example.
    fn render_nav(&mut self, ui: &mut Ui<'_>) {
        let _tabs = tabs_underline(
            ui,
            &mut self.view,
            [(View::Labels, "Labels"), (View::Components, "Components")],
        );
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
            let observed = self.ae.observed.as_ref().filter(|_| self.ae.can_create());
            let create_button = ui
                .button("Create Null Layer")
                .icon(IconName::Plus)
                .primary()
                .disabled(observed.is_none())
                .response();
            if create_button.pressed() {
                self.press.pressed(
                    PressTarget::CreateNull,
                    self.presented_observed.clone(),
                    self.presented_gen,
                );
            }
            if create_button.clicked() {
                match self.press.clicked(
                    PressTarget::CreateNull,
                    self.presented_gen,
                    self.presented_observed.as_ref(),
                ) {
                    Ok(Some(shown)) if self.ae.can_create() => {
                        self.status = match actions::create_null_to_observed(
                            self.state(),
                            &shown,
                            &self.layer_name,
                        ) {
                            Ok(Some(())) => format!(
                                "Created '{}'",
                                logic::layer_name_or_default(&self.layer_name)
                            ),
                            Ok(None) => {
                                "Selection changed before the edit; nothing was created".to_string()
                            }
                            Err(e) => format!("Failed: {e}"),
                        };
                        self.poller.kick();
                    }
                    Ok(_) => {}
                    Err(()) => {
                        self.status =
                            "Target changed during the click; nothing was created".to_string();
                    }
                }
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
                self.name_input_focused = name_input.focused();
                self.widget_rects
                    .push(("name_input".to_string(), name_input.rect()));
                self.widget_rects
                    .push(("create_button".to_string(), create_button.rect()));
                self.widget_rects
                    .push(("script_button".to_string(), script_button.rect()));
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
        // Input events this frame were made against the last displayed
        // frame — capture it before adopting a newer snapshot.
        self.presented_gen = self.ae_gen;
        self.presented_observed = self.ae.observed.clone();
        let snapshot = self.poller.snapshot();
        if snapshot != self.ae {
            self.ae_gen += 1;
            self.ae = snapshot;
        }
        self.press.begin_frame();

        #[cfg(feature = "e2e")]
        {
            self.widget_rects.clear();
            self.name_input_focused = false;
        }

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
            View::Components => {
                catalog::render(ui, &mut self.catalog, self.host_settings.snapshot())
            }
        }

        #[cfg(feature = "e2e")]
        harness::publish(
            &self.status,
            &self.layer_name,
            self.name_input_focused,
            self.view,
            &self.ae,
            &self.widget_rects,
            &self.catalog,
        );
        self.press.end_frame();
    }
}

/// Read the comp name, keeping a failure as data: a name error must
/// not hide that a comp exists, and its cause stays visible.
fn read_comp_name(ctx: &AeContext, comp: &Comp) -> (Option<String>, Option<String>) {
    match comp.name(ctx) {
        Ok(name) => (Some(name), None),
        Err(e) => (None, Some(e.to_string())),
    }
}

/// Read a non-active comp's selection for display only. The result is
/// `(selection state, rows)`; a failed read yields no rows.
fn read_selection_rows(ctx: &AeContext, comp: &Comp) -> (SelectionState, Vec<LayerRow>) {
    match comp.selected_layers(ctx) {
        Ok(layers) => (SelectionState::Ready, layer_rows(ctx, &layers)),
        Err(e) => (
            SelectionState::Failed {
                cause: e.to_string(),
            },
            Vec::new(),
        ),
    }
}

/// Project AE layers into display rows. Per-field read failures
/// degrade the row, not the poll: an unreadable name shows `?`, an
/// unreadable label shows none, and an unreadable lock state fails
/// closed as locked so the picker cannot offer edits AE may reject.
fn layer_rows(ctx: &AeContext, layers: &[Layer]) -> Vec<LayerRow> {
    layers
        .iter()
        .map(|layer| LayerRow {
            name: layer.name(ctx).unwrap_or_else(|_| "?".to_string()),
            label: layer.label(ctx).ok(),
            locked: layer.locked(ctx).unwrap_or(true),
        })
        .collect()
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
    use crate::fixture::{check_target, check_text_target, required_text_focus, Command, Fixture};
    use crate::generated::config::{PLUGIN_ID, PLUGIN_VERSION};
    use aepic_core::harness as boundary;
    use aepic_core::plugin::PluginState;
    use aepic_core::script::ScriptContext;
    use aepic_core::{ItemKind, Project};
    use aepic_sys::AEGP_GlobalRefcon;
    use serde_json::{json, Value};
    use std::sync::Mutex;

    static REFCON: Mutex<Option<usize>> = Mutex::new(None);
    static SNAPSHOT: Mutex<Option<Value>> = Mutex::new(None);
    type StarterFixture = Fixture<Project, Comp>;
    static FIXTURE: Mutex<StarterFixture> = Mutex::new(Fixture::Idle);

    fn fixture_snapshot() -> Result<StarterFixture, String> {
        FIXTURE
            .lock()
            .map(|fixture| fixture.clone())
            .map_err(|_| "E2E fixture lock poisoned".into())
    }

    fn observe_fixture(ctx: &AeContext) -> Result<(Project, Option<Comp>), String> {
        let mut projects = ctx.projects().map_err(|e| e.to_string())?;
        if projects.len() != 1 {
            return Err("E2E fixture requires exactly one open project".into());
        }
        let project = projects.remove(0);
        let mut comp = None;
        for item in ctx
            .project_items(project.clone())
            .map_err(|e| e.to_string())?
        {
            if item.kind(ctx).map_err(|e| e.to_string())? == ItemKind::Comp {
                if comp.is_some() {
                    return Err("E2E fixture contains more than one composition".into());
                }
                comp = Some(item.as_comp(ctx).map_err(|e| e.to_string())?);
            }
        }
        Ok((project, comp))
    }

    fn observe_empty_fixture(
        ctx: &AeContext,
        script: &ScriptContext,
    ) -> Result<(Project, Option<Comp>), String> {
        if !scripts::is_unsaved_project(script).map_err(|e| e.to_string())? {
            return Err("E2E fixture requires an unsaved project".into());
        }
        let counts = scripts::ae_counts(script).map_err(|e| e.to_string())?;
        let (project, comp) = observe_fixture(ctx)?;
        if counts.items != 0.0 || counts.comps != 0.0 || comp.is_some() {
            return Err("E2E fixture project is not empty".into());
        }
        Ok((project, comp))
    }

    fn guard_command(line: &str) -> Result<(), String> {
        let command = Command::parse(line);
        if command == Command::Diagnostic {
            return Ok(());
        }
        let fixture = fixture_snapshot()?;
        let mut observed = false;
        let result = fixture.authorize(command, || {
            observed = true;
            with_plugin_state(|state| {
                let ctx = state.context();
                if !scripts::is_unsaved_project(&ScriptContext::new(state.ae()))
                    .map_err(|e| e.to_string())?
                {
                    return Err("E2E fixture requires an unsaved project".into());
                }
                let (project, comp) = observe_fixture(ctx)?;
                if command == Command::Edit {
                    let expected = comp
                        .as_ref()
                        .ok_or("E2E fixture composition was not observed")?;
                    let (target, recent, has_active_item) = match ctx
                        .editing_target()
                        .map_err(|e| e.to_string())?
                    {
                        EditingTarget::Active(selection) => (selection.comp().clone(), false, true),
                        EditingTarget::Recent(comp) => (
                            comp,
                            true,
                            boundary::has_active_item(state.ae()).map_err(|e| e.to_string())?,
                        ),
                        EditingTarget::None | EditingTarget::Unknown => {
                            return Err("E2E editing target could not be verified".into());
                        }
                    };
                    let dom = scripts::active_item_info(&ScriptContext::new(state.ae()))
                        .map_err(|e| e.to_string())?;
                    check_target(
                        expected,
                        &target,
                        recent,
                        has_active_item,
                        dom.as_ref().map(|i| i.r#type.as_str()),
                    )?;
                }
                Ok((project, comp))
            })
        });
        if observed && result.is_err() {
            *FIXTURE.lock().map_err(|_| "E2E fixture lock poisoned")? = Fixture::Refused;
        }
        result?;
        if let Some(expected_focus) = required_text_focus(line) {
            let s = state_provider();
            check_text_target(
                s["view"].as_str(),
                s["name_input_focused"].as_bool(),
                expected_focus,
            )?;
        }
        Ok(())
    }

    fn fixture_transition(
        apply: impl FnOnce(
            StarterFixture,
            &AeContext,
            &ScriptContext,
        ) -> Result<(StarterFixture, Value), String>,
    ) -> Result<Value, String> {
        let fixture = {
            let mut fixture = FIXTURE.lock().map_err(|_| "E2E fixture lock poisoned")?;
            std::mem::replace(&mut *fixture, Fixture::Refused)
        };
        let (next, result) = with_plugin_state(|state| {
            apply(fixture, state.context(), &ScriptContext::new(state.ae()))
        })?;
        *FIXTURE.lock().map_err(|_| "E2E fixture lock poisoned")? = next;
        Ok(result)
    }

    fn fixture_diagnostics() -> Value {
        let fixture = match fixture_snapshot() {
            Ok(fixture) => fixture,
            Err(e) => return json!({ "error": e }),
        };
        let stage = fixture.stage();
        match with_plugin_state(|state| observe_fixture(state.context())) {
            Ok((project, comp)) => {
                let (project_matches, comp_matches) = fixture.matches(&project, comp.as_ref());
                json!({ "stage": stage, "project_matches": project_matches, "comp_matches": comp_matches })
            }
            Err(e) => json!({ "stage": stage, "error": e }),
        }
    }

    pub fn init(refcon: AEGP_GlobalRefcon) {
        if let Ok(mut slot) = REFCON.lock() {
            *slot = Some(refcon as usize);
        }
        // Bind the file protocol to this plugin build so `aepic test`
        // can prove it is driving this exact plugin (per-plugin trigger
        // path + identity-checked ready marker).
        aepic_panel::harness::set_command_guard(guard_command);
        aepic_panel::harness::identify(PLUGIN_ID, PLUGIN_VERSION);
        boundary::set_state_provider(state_provider);
        boundary::register_invoker("ping", |_| Ok(json!({ "pong": true })));
        boundary::register_invoker("session_begin", |_| {
            fixture_transition(|fixture, ctx, script| {
                fixture.authorize(Command::Begin, || observe_fixture(ctx))?;
                if !scripts::session_begin(script).map_err(|e| e.to_string())? {
                    return Err("E2E session did not begin".into());
                }
                let (project, _) = observe_empty_fixture(ctx, script)?;
                Ok((fixture.begin(project)?, json!({ "session": "begun" })))
            })
        });
        boundary::register_invoker("session_end", |_| {
            fixture_transition(|fixture, ctx, script| {
                let empty = matches!(&fixture, Fixture::Empty(_));
                let next = fixture.finish(|| {
                    if empty {
                        observe_empty_fixture(ctx, script)
                    } else {
                        observe_fixture(ctx)
                    }
                })?;
                let closed = scripts::session_end(script).map_err(|e| e.to_string())?;
                Ok((next, json!({ "closed": closed })))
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
                    serde_json::to_value(c).map_err(|e| aepic_core::script::ScriptError {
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
                Ok(Some(v)) => serde_json::to_value(&v).unwrap_or_else(
                    |e| json!({ "error": format!("encode active_item_info: {e}") }),
                ),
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
                "fixture": fixture_diagnostics(),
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
            fixture_transition(|fixture, ctx, script| {
                fixture.authorize(Command::NewProject, || observe_empty_fixture(ctx, script))?;
                let created = scripts::ensure_project(script).map_err(|e| e.to_string())?;
                if created {
                    return Err("E2E fixture project was replaced".into());
                }
                fixture.authorize(Command::NewProject, || observe_empty_fixture(ctx, script))?;
                Ok((fixture, json!({ "created_project": created })))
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
            fixture_transition(|fixture, ctx, script| {
                fixture.authorize(Command::NewComp, || observe_empty_fixture(ctx, script))?;
                if !scripts::new_comp(script, name.to_string(), width, height, duration)
                    .map_err(|e| e.to_string())?
                {
                    return Err("E2E fixture composition was not created".into());
                }
                let (project, comp) = observe_fixture(ctx)?;
                Ok((
                    fixture.bind(project, comp)?,
                    json!({ "created_comp": true, "name": name }),
                ))
            })
        });
        boundary::register_invoker("create_null", |args| {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("E2E Null");
            with_plugin_state(|state| {
                let EditingTarget::Active(selection) = state
                    .context()
                    .editing_target()
                    .map_err(|e| e.to_string())?
                else {
                    return Err("no active composition".into());
                };
                let Fixture::Ready(_, expected) = fixture_snapshot()? else {
                    return Err("fixture not ready".into());
                };
                if selection.comp() != &expected {
                    return Err("fixture composition changed".into());
                }
                actions::create_null_to_observed(state, &selection, name)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "selection changed before creation".to_string())?;
                Ok(json!({ "created": name }))
            })
        });
        boundary::register_invoker("apply_label", |args| {
            let raw = args.get("label").and_then(Value::as_i64).unwrap_or(-1);
            let Some(label) = i8::try_from(raw).ok().and_then(LabelId::new) else {
                return Err(format!("invalid label slot {raw}"));
            };
            with_plugin_state(|state| {
                // Same guarded path as the UI: sample the editing target
                // now, then require it to still match inside the undo
                // group so a selection change cannot relabel other layers.
                let ctx = state.context().clone();
                let target = ctx.editing_target().map_err(|e| e.to_string())?;
                let EditingTarget::Active(selection) = target else {
                    return Err("no active layer selection".to_string());
                };
                actions::apply_label_to_observed(state, &selection, label)
                    .map(|outcome| match outcome {
                        Some(r) => json!({
                            "applied": r.applied,
                            "skipped_locked": r.skipped_locked,
                            "unconfirmed": r.unconfirmed,
                            "unprocessed": r.unprocessed,
                            "stopped": r.stopped,
                        }),
                        None => json!({ "stale": true }),
                    })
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
    fn select_layers_by_name(state: &PluginState, names: &[String]) -> Result<Value, String> {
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
        f: impl FnOnce(&aepic_core::script::ScriptContext) -> Result<T, aepic_core::script::ScriptError>,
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
        name_input_focused: bool,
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
            let (comp_name, comp_name_error, active_item) = match &ae.target {
                TargetState::Comp {
                    name,
                    name_error,
                    active_item,
                } => (name.clone(), name_error.clone(), *active_item),
                _ => (None, None, false),
            };
            let selection_error = match &ae.selection {
                SelectionState::Failed { cause } => Some(cause.clone()),
                _ => None,
            };
            let selection_tag = match &ae.selection {
                SelectionState::Unknown => "unknown",
                SelectionState::Ready => "ready",
                SelectionState::Failed { .. } => "failed",
            };
            *slot = Some(json!({
                "status": status,
                "layer_name": layer_name,
                "name_input_focused": name_input_focused,
                "view": view.name(),
                "target": ae.target.tag(),
                "comp": comp_name,
                "comp_name_error": comp_name_error,
                "active_item": active_item,
                "selection": selection_tag,
                "selection_error": selection_error,
                "selection_mixed": ae.selection_mixed,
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

#[cfg(test)]
mod tests {
    use super::*;
    use aepic_panel::host_settings::HostSettings;
    use cpui::{App, Context, Offscreen, Rect};

    fn row(locked: bool) -> LayerRow {
        LayerRow {
            name: "Layer".to_string(),
            label: None,
            locked,
        }
    }

    fn snapshot(
        target: TargetState,
        selection: SelectionState,
        layers: Vec<LayerRow>,
    ) -> AeSnapshot {
        AeSnapshot {
            target,
            selection,
            layers,
            observed: None,
            selection_mixed: false,
        }
    }

    fn comp(active_item: bool) -> TargetState {
        TargetState::Comp {
            name: Some("Comp".to_string()),
            name_error: None,
            active_item,
        }
    }

    #[test]
    fn only_active_comp_with_ready_unlocked_selection_is_editable() {
        for target in [
            TargetState::Pending,
            TargetState::NoComp,
            TargetState::Unknown,
            TargetState::Failed {
                cause: "poll failed".to_string(),
            },
        ] {
            let s = snapshot(target.clone(), SelectionState::Ready, vec![row(false)]);
            assert!(!s.editable(), "{target:?} must not edit");
            assert!(!s.can_create(), "{target:?} must not create");
        }
        // A resolved but non-active comp is shown, never edited.
        let s = snapshot(comp(false), SelectionState::Ready, vec![row(false)]);
        assert!(!s.can_create());
        assert!(!s.editable());
        // Active comp + ready selection + an unlocked layer edits.
        let s = snapshot(comp(true), SelectionState::Ready, vec![row(false)]);
        assert!(s.can_create());
        assert!(s.editable());
    }

    #[test]
    fn creation_requires_ready_selection_but_no_unlocked_layer() {
        for layers in [vec![], vec![row(true), row(true)]] {
            let s = snapshot(comp(true), SelectionState::Ready, layers);
            assert!(s.can_create());
            assert!(!s.editable());
        }
        for selection in [
            SelectionState::Unknown,
            SelectionState::Failed {
                cause: "read failed".to_string(),
            },
        ] {
            let s = snapshot(comp(true), selection, vec![row(false)]);
            assert!(!s.can_create());
            assert!(!s.editable());
        }
    }

    #[test]
    fn name_failure_does_not_hide_the_comp() {
        let s = snapshot(
            TargetState::Comp {
                name: None,
                name_error: Some("AEGP_GetItemName failed".to_string()),
                active_item: true,
            },
            SelectionState::Ready,
            vec![row(false)],
        );
        assert!(s.can_create());
        assert!(s.editable());
    }

    #[test]
    fn failed_poll_recovers_on_the_next_success() {
        // A failed poll produces an empty, non-editable snapshot; the
        // next successful poll replaces it whole, so recovery needs no
        // explicit reset and cannot leave stale layers behind.
        let failed = snapshot(
            TargetState::Failed {
                cause: "AEGP_GetMostRecentlyUsedComp failed with A_Err -1".to_string(),
            },
            SelectionState::Unknown,
            vec![],
        );
        assert!(!failed.editable());
        assert!(!failed.can_create());
        let recovered = snapshot(comp(true), SelectionState::Ready, vec![row(false)]);
        assert!(recovered.editable());
    }

    /// `u32` stands in for the observed selection: the tracker only
    /// needs Clone + equality of the captured identity.
    ///
    /// The generation arguments model *displayed* generations: `pressed`
    /// receives the generation shown during the press interval and
    /// `clicked` the one shown during the release interval.
    #[test]
    fn click_within_one_generation_dispatches_the_pressed_target() {
        let mut press = PressTracker::<u32>::default();
        press.begin_frame();
        press.pressed(PressTarget::Label(LabelId::new(1).unwrap()), Some(7), 3);
        press.end_frame();
        press.begin_frame();
        // Same generation, same widget: dispatch the press's own
        // observed selection even though `current` moved on.
        assert_eq!(
            press
                .clicked(PressTarget::Label(LabelId::new(1).unwrap()), 3, Some(&9))
                .unwrap(),
            Some(7)
        );
    }

    #[test]
    fn generation_change_between_press_and_click_rejects() {
        let mut press = PressTracker::<u32>::default();
        press.begin_frame();
        press.pressed(PressTarget::Label(LabelId::new(1).unwrap()), Some(7), 3);
        press.end_frame();
        // Snapshot swapped (A→B selection) before release.
        press.begin_frame();
        assert!(press
            .clicked(PressTarget::Label(LabelId::new(1).unwrap()), 4, Some(&9))
            .is_err());
        // The stale press is consumed; nothing dispatched.
        press.begin_frame();
        assert!(press
            .clicked(PressTarget::Label(LabelId::new(1).unwrap()), 4, Some(&9))
            .is_ok());
    }

    #[test]
    fn press_on_one_widget_cannot_release_on_another() {
        let mut press = PressTracker::<u32>::default();
        press.begin_frame();
        press.pressed(PressTarget::Label(LabelId::new(1).unwrap()), Some(7), 3);
        press.end_frame();
        press.begin_frame();
        assert!(press.clicked(PressTarget::CreateNull, 3, Some(&9)).is_err());
    }

    #[test]
    fn released_off_widget_leaves_no_pending_press() {
        let mut press = PressTracker::<u32>::default();
        press.begin_frame();
        press.pressed(PressTarget::CreateNull, Some(7), 3);
        press.end_frame(); // still held: pending kept
        press.begin_frame();
        press.end_frame(); // released off-widget: no pressed() this frame
        press.begin_frame();
        // A later keyboard-style click has no pending press and uses
        // the currently presented snapshot.
        assert_eq!(
            press.clicked(PressTarget::CreateNull, 3, Some(&9)).unwrap(),
            Some(9)
        );
    }

    #[test]
    fn held_press_survives_frames_until_release() {
        let mut press = PressTracker::<u32>::default();
        press.begin_frame();
        press.pressed(PressTarget::Label(LabelId::new(2).unwrap()), Some(7), 3);
        press.end_frame(); // still held: pressed() was seen, pending kept
        press.begin_frame();
        press.pressed(PressTarget::Label(LabelId::new(2).unwrap()), Some(8), 3);
        press.end_frame();
        press.begin_frame();
        // pending keeps the FIRST press's identity (gen 3, observed 7)
        // even though a later frame offered a different observed value.
        assert_eq!(
            press
                .clicked(PressTarget::Label(LabelId::new(2).unwrap()), 3, Some(&8))
                .unwrap(),
            Some(7)
        );
    }

    /// #151 audit fixture: the real `label_chip` widgets and create
    /// button driven by real CPUI pointer input, with a controllable
    /// snapshot source and a dispatch recorder standing in for
    /// `apply_label`/`create_null_to_observed` writes. The wiring
    /// mirrors [`PanelApp::ui`] — presented (last displayed) values
    /// feed `pressed`/`clicked`, never the just-adopted snapshot.
    struct LabelsGate {
        host: HostSettings,
        /// Selection the test publishes on the next frame.
        inject: Option<u32>,
        observed: Option<u32>,
        gen: u64,
        presented_gen: u64,
        presented_observed: Option<u32>,
        press: PressTracker<u32>,
        rects: Vec<(String, Rect)>,
        dispatches: Vec<u32>,
        rejects: usize,
    }

    impl LabelsGate {
        fn new() -> Self {
            Self {
                host: HostSettings::with_label_samples(),
                inject: None,
                observed: None,
                gen: 0,
                presented_gen: 0,
                presented_observed: None,
                press: PressTracker::default(),
                rects: Vec::new(),
                dispatches: Vec::new(),
                rejects: 0,
            }
        }

        fn rect(&self, id: &str) -> Rect {
            self.rects
                .iter()
                .find(|(name, _)| name == id)
                .unwrap_or_else(|| panic!("{id} not rendered"))
                .1
        }

        fn settle(&mut self, ctx: &mut Context, target: &mut Offscreen, frames: usize) {
            for _ in 0..frames {
                ctx.frame(target, self);
            }
        }

        fn pointer(
            &mut self,
            ctx: &mut Context,
            target: &mut Offscreen,
            x: f32,
            y: f32,
            down: bool,
        ) {
            ctx.input.pointer = Some((x, y));
            ctx.input.down = down;
            ctx.input.pressed = down;
            ctx.input.released = !down;
            ctx.frame(target, self);
        }

        fn click(&mut self, ctx: &mut Context, target: &mut Offscreen, id: &str) {
            let rect = self.rect(id);
            let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            self.pointer(ctx, target, x, y, true);
            self.pointer(ctx, target, x, y, false);
        }
    }

    impl App for LabelsGate {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.presented_gen = self.gen;
            self.presented_observed = self.observed;
            if let Some(v) = self.inject.take() {
                self.observed = Some(v);
                self.gen += 1;
            }
            self.press.begin_frame();
            self.rects.clear();
            ui.row().children(|ui| {
                for raw in 1..=3i8 {
                    let id = LabelId::new(raw).unwrap();
                    let response = label_chip(ui, self.host.snapshot(), id, false, false);
                    self.rects.push((format!("label_{raw}"), response.rect()));
                    let target = PressTarget::Label(id);
                    if response.pressed() {
                        self.press
                            .pressed(target, self.presented_observed, self.presented_gen);
                    }
                    if response.clicked() {
                        match self.press.clicked(
                            target,
                            self.presented_gen,
                            self.presented_observed.as_ref(),
                        ) {
                            Ok(obs) => self.dispatches.push(obs.unwrap_or(0)),
                            Err(()) => self.rejects += 1,
                        }
                    }
                }
                let create = ui
                    .button("Create Null")
                    .disabled(self.observed.is_none())
                    .response();
                self.rects.push(("create".to_string(), create.rect()));
                if create.pressed() {
                    self.press.pressed(
                        PressTarget::CreateNull,
                        self.presented_observed,
                        self.presented_gen,
                    );
                }
                if create.clicked() {
                    match self.press.clicked(
                        PressTarget::CreateNull,
                        self.presented_gen,
                        self.presented_observed.as_ref(),
                    ) {
                        Ok(obs) => self.dispatches.push(obs.unwrap_or(0)),
                        Err(()) => self.rejects += 1,
                    }
                }
            });
            self.press.end_frame();
        }
    }

    fn gate_ctx() -> (Context, Offscreen) {
        let host = HostSettings::with_label_samples();
        let ctx = Context::new(host.cpui_theme());
        let target = Offscreen::new_transparent(360.0, 200.0, 1.0).unwrap();
        (ctx, target)
    }

    #[test]
    fn real_click_dispatches_the_displayed_selection() {
        let mut gate = LabelsGate::new();
        gate.inject = Some(10);
        let (mut ctx, mut target) = gate_ctx();
        gate.settle(&mut ctx, &mut target, 4);
        gate.click(&mut ctx, &mut target, "label_1");
        gate.click(&mut ctx, &mut target, "create");
        assert_eq!(gate.dispatches, vec![10, 10]);
        assert_eq!(gate.rejects, 0);
    }

    #[test]
    fn snapshot_swap_between_press_and_release_writes_nothing() {
        let mut gate = LabelsGate::new();
        gate.inject = Some(10);
        let (mut ctx, mut target) = gate_ctx();
        gate.settle(&mut ctx, &mut target, 4);
        // Press under selection A, then B is published and displayed
        // before release: the displayed generation changed mid-gesture.
        let rect = gate.rect("label_2");
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        gate.pointer(&mut ctx, &mut target, x, y, true);
        gate.inject = Some(20);
        gate.settle(&mut ctx, &mut target, 2);
        gate.pointer(&mut ctx, &mut target, x, y, false);
        gate.settle(&mut ctx, &mut target, 2);
        assert!(gate.dispatches.is_empty(), "{:?}", gate.dispatches);
        assert_eq!(gate.rejects, 1);
        // The same mid-gesture swap on the create button is refused.
        let rect = gate.rect("create");
        let (x, y) = (rect.x + 4.0, rect.y + rect.h / 2.0);
        gate.pointer(&mut ctx, &mut target, x, y, true);
        gate.inject = Some(30);
        gate.settle(&mut ctx, &mut target, 2);
        gate.pointer(&mut ctx, &mut target, x, y, false);
        gate.settle(&mut ctx, &mut target, 2);
        assert!(gate.dispatches.is_empty());
        assert_eq!(gate.rejects, 2);
    }

    #[test]
    fn swap_after_draw_before_input_binds_the_displayed_target() {
        let mut gate = LabelsGate::new();
        gate.inject = Some(10);
        let (mut ctx, mut target) = gate_ctx();
        gate.settle(&mut ctx, &mut target, 4);
        // Press under displayed selection A. B is published before the
        // release frame, but the release interval still showed A —
        // B is adopted during that frame's render, not yet displayed.
        let rect = gate.rect("label_1");
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        gate.pointer(&mut ctx, &mut target, x, y, true);
        gate.inject = Some(20);
        gate.pointer(&mut ctx, &mut target, x, y, false);
        gate.settle(&mut ctx, &mut target, 2);
        // Dispatch goes to the last displayed selection (10), never
        // the just-adopted 20 the user could not have seen pressed.
        assert_eq!(gate.dispatches, vec![10]);
        assert_eq!(gate.rejects, 0);
    }

    #[test]
    fn panel_width_does_not_retarget_a_click() {
        for width in [230.0, 640.0] {
            let mut gate = LabelsGate::new();
            gate.inject = Some(10);
            let host = HostSettings::with_label_samples();
            let mut ctx = Context::new(host.cpui_theme());
            let mut target = Offscreen::new_transparent(width, 200.0, 1.0).unwrap();
            gate.settle(&mut ctx, &mut target, 4);
            gate.click(&mut ctx, &mut target, "label_3");
            assert_eq!(gate.dispatches, vec![10], "width {width}");
        }
    }
}
