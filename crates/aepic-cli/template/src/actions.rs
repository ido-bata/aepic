//! AEGP operations (route B). Thin wrappers over the typed `aepic_core`
//! safe API (`AeContext` + `Comp`/`Layer`/`Property`); add
//! project-specific operations here.

use aepic_core::plugin::PluginState;
use aepic_core::selection::LayerSelection;
use aepic_core::{AeContext, AeError, LabelId, Layer, Result};

/// Outcome of [`apply_label_to_observed`].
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

/// Applies `label` to the layers captured in `selection`, but only
/// while AE's editing target still matches `selection` exactly. A
/// selection change between the panel's last poll and the click
/// rejects the edit (`Ok(None)`) instead of touching unrelated
/// layers. The check and the writes share one undo group, so a
/// successful batch still reverts with a single Undo.
///
/// Locked layers are skipped rather than failing the batch; the report
/// tells the caller how many were skipped. Fails when the observed
/// selection is empty.
pub fn apply_label_to_observed(
    state: &PluginState,
    selection: &LayerSelection,
    label: LabelId,
) -> Result<Option<LabelApplyReport>> {
    let ctx = state.context().clone();
    let shown = selection.clone();
    ctx.with_undo_group("Set Layer Label", move |ctx| {
        shown.with_current(ctx, move |main, current| {
            apply_label_to_layers(main, current.layers(), label)
        })
    })
}

fn apply_label_to_layers(
    ctx: &AeContext,
    layers: &[Layer],
    label: LabelId,
) -> Result<LabelApplyReport> {
    if layers.is_empty() {
        return Err(AeError::local("no layers selected"));
    }
    let mut report = LabelApplyReport::default();
    for layer in layers {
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
