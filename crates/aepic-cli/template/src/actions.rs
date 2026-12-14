//! AEGP operations (route B). Thin wrappers over the typed `aepic_core`
//! safe API (`AeContext` + `Comp`/`Layer`/`Property`); add
//! project-specific operations here.

use aepic_core::plugin::PluginState;
use aepic_core::Result;

/// Creates a null layer named `name` (or the default when blank) in the
/// most recently used comp, as a single undoable step.
pub fn create_null_layer(state: &PluginState, name: &str) -> Result<()> {
    let name = crate::logic::layer_name_or_default(name).to_string();
    let ctx = state.context().clone();
    ctx.with_undo_group("Create Null Layer", move |ctx| {
        ctx.active_comp()?.create_null(ctx, &name).map(|_| ())
    })
}
