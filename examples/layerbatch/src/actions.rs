//! AEGP operations (route B). Thin wrappers over the typed `aepic_core`
//! safe API; add project-specific operations here.

use aepic_core::{Property, StreamValue};
use aepic_core::plugin::PluginState;
use aepic_core::Result;
use std::sync::mpsc;

/// Renames every layer in the active comp's selection with `prefix`
/// prepended, as a single undoable step.
pub fn rename_selected(state: &PluginState, prefix: &str) -> Result<usize> {
    let prefix = prefix.to_string();
    let ctx = state.context().clone();
    ctx.with_undo_group("LayerBatch: rename selected", move |ctx| {
        let comp = ctx.active_comp()?;
        let layers = comp.selected_layers(ctx)?;
        for layer in &layers {
            let name = layer.name(ctx)?;
            layer.set_name(ctx, &crate::logic::prefixed(&prefix, &name))?;
        }
        Ok(layers.len())
    })
}

/// Sets opacity (percent) on every selected layer, one undo step.
pub fn set_selected_opacity(state: &PluginState, percent: f64) -> Result<usize> {
    let ctx = state.context().clone();
    ctx.with_undo_group("LayerBatch: set opacity", move |ctx| {
        let comp = ctx.active_comp()?;
        let layers = comp.selected_layers(ctx)?;
        for layer in &layers {
            layer.set_property(
                ctx,
                Property::Opacity,
                StreamValue::Scalar(percent),
                0.0,
                false,
            )?;
        }
        Ok(layers.len())
    })
}

/// Adds an opacity ramp (0 -> `end_percent`) across the selected layers,
/// staggering start times by `step_secs`. Keyframe times come from the
/// typed TS bridge (`scripts::ramp_times`), so this exercises route C
/// inside a route-B undo group.
pub fn add_opacity_ramp(
    state: &PluginState,
    count: usize,
    end_percent: f64,
    step_secs: f64,
) -> Result<usize> {
    let ctx = state.context().clone();
    let times = crate::generated::scripts::ramp_times(
        &aepic_core::script::ScriptContext::new(state.ae()),
        count as f64,
        step_secs,
    )
    .map_err(|e| aepic_core::AeError::local(format!("ramp_times: {e}")))?;
    ctx.with_undo_group("LayerBatch: opacity ramp", move |ctx| {
        let comp = ctx.active_comp()?;
        let layers = comp.selected_layers(ctx)?;
        for (i, layer) in layers.iter().enumerate().take(times.len()) {
            let t = times[i];
            let v = crate::logic::ramp_value(i, layers.len(), end_percent);
            layer.set_keyframe(ctx, Property::Opacity, StreamValue::Scalar(v), t)?;
        }
        Ok(layers.len().min(times.len()))
    })
}

/// Duplicates every selected layer `copies` times. Runs on a background
/// thread — `AeContext` is `Send`, so AEGP calls serialize through the
/// dispatcher while the UI stays responsive. `wake` is invoked on
/// completion so the panel repaints the result without waiting for the
/// next input event (pass `cpui::Waker::new(|| {})` outside the UI).
pub fn background_duplicate(
    state: &PluginState,
    copies: usize,
    wake: cpui::Waker,
) -> Result<mpsc::Receiver<Result<usize>>> {
    let ctx = state.context().clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = ctx.with_undo_group("LayerBatch: duplicate selected", move |ctx| {
            let comp = ctx.active_comp()?;
            let layers = comp.selected_layers(ctx)?;
            let mut made = 0usize;
            for _ in 0..copies {
                for layer in &layers {
                    layer.duplicate(ctx)?;
                    made += 1;
                }
            }
            Ok(made)
        });
        let _ = tx.send(result);
        wake.wake();
    });
    Ok(rx)
}
