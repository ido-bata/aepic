//! AEGP operations (route B). Thin wrappers over `aepic_core::actions`;
//! add project-specific operations here.

use aepic_core::plugin::PluginState;
use aepic_core::Result;

/// Creates a null layer named `name` (or the default when blank) in the
/// active comp. Returns the new layer's AEGP handle on success.
pub fn create_null_layer(state: &PluginState, name: &str) -> Result<()> {
    let name = crate::logic::layer_name_or_default(name);
    aepic_core::actions::create_null_layer_in_active_comp(state.ae(), name)?;
    Ok(())
}
