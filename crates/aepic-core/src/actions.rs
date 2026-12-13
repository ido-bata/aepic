//! AEGP business operations exposed to panel UI code.
//!
//! Every function here must be called on the AE main thread (panel event
//! handlers qualify). Mutating calls are wrapped in an undo group so the
//! user gets a single Cmd+Z step.

use aepic_sys::*;

use crate::ae::{Ae, UndoGroup};
use crate::error::{check_aerr, AeError, Result};

/// The comp AE currently has open, if the active item is a comp.
pub fn active_comp(ae: &Ae) -> Result<Option<AEGP_CompH>> {
    let item_suite = ae.item();
    let mut item: AEGP_ItemH = std::ptr::null_mut();
    let get_active = item_suite
        .AEGP_GetActiveItem
        .ok_or_else(|| AeError::local("AEGP_GetActiveItem missing"))?;
    unsafe { check_aerr("AEGP_GetActiveItem", get_active(&mut item))? };
    if item.is_null() {
        return Ok(None);
    }

    let mut item_type: AEGP_ItemType = 0;
    let get_type = item_suite
        .AEGP_GetItemType
        .ok_or_else(|| AeError::local("AEGP_GetItemType missing"))?;
    unsafe { check_aerr("AEGP_GetItemType", get_type(item, &mut item_type))? };
    if item_type != AEGP_ItemType_COMP as AEGP_ItemType {
        return Ok(None);
    }

    let mut comp: AEGP_CompH = std::ptr::null_mut();
    let get_comp = ae
        .comp()
        .AEGP_GetCompFromItem
        .ok_or_else(|| AeError::local("AEGP_GetCompFromItem missing"))?;
    unsafe { check_aerr("AEGP_GetCompFromItem", get_comp(item, &mut comp))? };
    if comp.is_null() {
        return Ok(None);
    }
    Ok(Some(comp))
}

/// Create one null layer in the active comp, inside an undo group.
///
/// Returns the new layer handle, or an error when no comp is active or the
/// AEGP call fails.
pub fn create_null_layer_in_active_comp(ae: &Ae, name: &str) -> Result<AEGP_LayerH> {
    let _undo = UndoGroup::begin(ae, "Create Null Layer")?;

    let comp = active_comp(ae)?.ok_or_else(|| AeError::local("no active comp"))?;

    let name16: Vec<A_UTF16Char> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let create_null = ae
        .comp()
        .AEGP_CreateNullInComp
        .ok_or_else(|| AeError::local("AEGP_CreateNullInComp missing"))?;

    let mut layer: AEGP_LayerH = std::ptr::null_mut();
    unsafe {
        check_aerr(
            "AEGP_CreateNullInComp",
            create_null(name16.as_ptr(), comp, std::ptr::null(), &mut layer),
        )?;
    }
    if layer.is_null() {
        return Err(AeError::local("AEGP_CreateNullInComp returned null layer"));
    }
    Ok(layer)
}
