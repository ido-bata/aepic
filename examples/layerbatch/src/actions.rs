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

/// Selects layers in the active comp by name through the native AEGP
/// path (`AEGP_SetSelection` + CollectionSuite2), returning how many
/// matched. This is the route-B counterpart of the ExtendScript
/// `select_layers_by_name` bridge.
pub fn select_layers_native(state: &PluginState, names: &[String]) -> Result<usize> {
    let ctx = state.context().clone();
    let wanted: std::collections::HashSet<String> = names.iter().cloned().collect();
    ctx.with_undo_group("LayerBatch: select layers", move |ctx| {
        let comp = ctx.active_comp()?;
        let layers = ctx.layers(comp.clone())?;
        let mut matched = Vec::new();
        for layer in layers {
            if wanted.contains(&layer.name(ctx)?) {
                matched.push(layer);
            }
        }
        comp.set_selected_layers(ctx, &matched)?;
        Ok(matched.len())
    })
}

/// §4.2 proof for the identity-anchored handle model: holds `Layer`
/// and `Comp` handles across out-of-band ExtendScript deletes and
/// verifies every subsequent safe-API call fails with a clean error —
/// identity re-resolution finds nothing, so no stale AEGP pointer is
/// ever dereferenced.
pub fn stale_layer_probe(state: &PluginState) -> Result<serde_json::Value> {
    let ctx = state.context().clone();
    let project = ctx.project()?;
    let comp = ctx.new_comp(project.clone(), "E2E Stale Probe", 64, 64, 1.0, 30.0)?;
    comp.create_null(&ctx, "probe")?;
    // Independent handle to the same layer, minted before the delete.
    // Index 0 is the topmost (only) layer in SDK ordering.
    let held = comp.layer(&ctx, 0)?;
    let es_remove = |body: &str| {
        let script = format!(
            "var p = app.project; for (var i = 1; i <= p.numItems; i++) {{ var it = p.item(i); if (it instanceof CompItem && it.name == 'E2E Stale Probe') {{ {body} }} }}"
        );
        aepic_core::script::execute_script(state.ae(), &script)
            .map_err(|e| aepic_core::AeError::local(format!("es script: {e}")))
    };
    // ES `layer(1)` is top-first; with a single layer it is the null.
    es_remove("if (it.numLayers > 0) { it.layer(1).remove(); }")?;
    let layer_name_err = held.name(&ctx).err().map(|e| e.to_string());
    let layer_index_err = held.index(&ctx).err().map(|e| e.to_string());
    let comp_after_layer_delete = comp
        .num_layers(&ctx)
        .map(|n| serde_json::json!(n))
        .unwrap_or_else(|e| serde_json::json!({ "err": e.to_string() }));
    // Delete the whole comp item out-of-band; the Comp handle must fail too.
    es_remove("it.remove();")?;
    let comp_err = comp.num_layers(&ctx).err().map(|e| e.to_string());
    Ok(serde_json::json!({
        "layer_name_err": layer_name_err,
        "layer_index_err": layer_index_err,
        "comp_layers_after_layer_delete": comp_after_layer_delete,
        "comp_err_after_item_delete": comp_err,
    }))
}

/// #50 proof: holds a `Comp` handle across an untitled-project switch
/// (`project_probe {action:"switch"}`) and verifies the safe API fails
/// cleanly instead of rebinding to the new project's colliding item ID.
/// `phase` is `"hold"` (mint + stash) or `"use"` (resolve the stashed
/// handle and report the outcome).
static HELD_COMP: std::sync::Mutex<Option<aepic_core::Comp>> =
    std::sync::Mutex::new(None);

pub fn untitled_rebind_probe(
    state: &PluginState,
    phase: &str,
) -> Result<serde_json::Value> {
    let ctx = state.context().clone();
    match phase {
        "hold" => {
            let project = ctx.project()?;
            let comp = ctx.new_comp(project, "E2E Held Comp", 64, 64, 1.0, 30.0)?;
            *HELD_COMP
                .lock()
                .map_err(|_| aepic_core::AeError::local("held comp slot poisoned"))? =
                Some(comp);
            Ok(serde_json::json!({ "held": true }))
        }
        "use" => {
            let comp = HELD_COMP
                .lock()
                .map_err(|_| aepic_core::AeError::local("held comp slot poisoned"))?
                .take()
                .ok_or_else(|| aepic_core::AeError::local("no held comp"))?;
            let outcome = comp
                .num_layers(&ctx)
                .map(|n| serde_json::json!({ "ok": n }))
                .unwrap_or_else(|e| serde_json::json!({ "err": e.to_string() }));
            Ok(serde_json::json!({ "use": outcome }))
        }
        other => Err(aepic_core::AeError::local(format!(
            "unknown phase {other:?}"
        ))),
    }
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
