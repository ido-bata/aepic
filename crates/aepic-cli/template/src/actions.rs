//! AEGP operations (route B). Thin wrappers over the typed `aepic_core`
//! safe API (`AeContext` + `Comp`/`Layer`/`Property`); add
//! project-specific operations here.

use aepic_core::plugin::PluginState;
use aepic_core::{AeContext, LabelId, Result};

/// Outcome of [`apply_label_to_selection`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabelApplyReport {
    /// Layers whose label was set.
    pub applied: usize,
    /// Selected layers skipped because they are locked.
    pub skipped_locked: usize,
}

/// Creates a null layer named `name` (or the default when blank) in the
/// most recently used comp, as a single undoable step.
pub fn create_null_layer(state: &PluginState, name: &str) -> Result<()> {
    let name = crate::logic::layer_name_or_default(name).to_string();
    let ctx = state.context().clone();
    ctx.with_undo_group("Create Null Layer", move |ctx| {
        ctx.active_comp()?.create_null(ctx, &name).map(|_| ())
    })
}

/// Applies `label` to every unlocked layer selected in the active comp,
/// as a single undoable step (one Edit > Undo reverts the batch).
///
/// Locked layers are skipped rather than failing the batch; the report
/// tells the caller how many were skipped. Fails when no comp is active
/// or nothing is selected.
pub fn apply_label_to_selection(
    state: &PluginState,
    label: LabelId,
) -> Result<LabelApplyReport> {
    let ctx = state.context().clone();
    ctx.with_undo_group("Set Layer Label", move |ctx| {
        apply_label(ctx, label)
    })
}

fn apply_label(ctx: &AeContext, label: LabelId) -> Result<LabelApplyReport> {
    let comp = ctx.active_comp()?;
    let layers = comp.selected_layers(ctx)?;
    if layers.is_empty() {
        return Err(aepic_core::AeError::local("no layers selected"));
    }
    let mut report = LabelApplyReport::default();
    for layer in &layers {
        // Locked layers cannot be relabeled; skip them so one locked
        // layer does not block the rest of the selection.
        if layer.locked(ctx)? {
            report.skipped_locked += 1;
            continue;
        }
        layer.set_label(ctx, label)?;
        report.applied += 1;
    }
    Ok(report)
}
