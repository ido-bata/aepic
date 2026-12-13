//! Layer handles and operations.
//!
//! Lifetime contract: see the `lifetime` module — `delete` invalidates
//! the layer and all its clones; layers derived from a `Comp` die with
//! that comp's item.

use std::sync::Arc;

use aepic_sys::*;

use super::lifetime::HandleState;
use super::time;
use crate::context::{check, AeContext};
use crate::error::{AeError, Result};
use crate::mem::{MemHandle, Utf16Z};
use crate::model::project::Comp;

/// A layer in a composition. 1-based index ordering matches AE's timeline
/// (index 1 is the bottom layer).
///
/// `Send + Sync`: the handle is an opaque AE-owned token; it is only
/// dereferenced inside `AeContext::call` on the main thread. The handle
/// is invalidated when the layer is deleted through the safe API, when
/// its comp's item is deleted, or when the dispatcher shuts down.
#[derive(Clone)]
pub struct Layer {
    pub(crate) h: AEGP_LayerH,
    pub(crate) state: Arc<HandleState>,
}

impl Layer {
    /// Root-scoped handle (no tracked container).
    pub(crate) fn new(h: AEGP_LayerH) -> Self {
        Layer {
            h,
            state: HandleState::root(),
        }
    }

    /// Handle whose lifetime is bounded by `parent`'s node (its comp).
    pub(crate) fn child(h: AEGP_LayerH, parent: &Arc<HandleState>) -> Self {
        Layer {
            h,
            state: HandleState::child(parent),
        }
    }

    pub(crate) fn layer_h(&self) -> AEGP_LayerH {
        self.h
    }

    /// Fails once this layer (or a tracked ancestor) has been deleted
    /// through the safe API.
    pub(crate) fn ensure_alive(&self) -> Result<()> {
        self.state.ensure_alive()
    }

    /// Layer name.
    pub fn name(&self, ctx: &AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut name_h: AEGP_MemHandle = std::ptr::null_mut();
            let mut source_h: AEGP_MemHandle = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetLayerName
                .ok_or_else(|| AeError::local("AEGP_GetLayerName missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerName",
                    f(ae.plugin_id(), h, &mut name_h, &mut source_h),
                )?
            };
            // AEGP_GetLayerName returns two owned handles; both must be
            // freed or every name lookup leaks a mem handle. Guard
            // against AE aliasing the two outputs into one handle.
            let source_mem = if source_h != name_h {
                Some(unsafe { MemHandle::new(ae, source_h) })
            } else {
                None
            };
            let name = unsafe { MemHandle::new(ae, name_h) }.read_utf16(ae)?;
            // `utf_layer_name` is empty until the layer is explicitly
            // renamed; the display name then lives in `utf_source_name`
            // (same fallback the SDK's ProjDumper sample uses).
            if !name.is_empty() {
                return Ok(name);
            }
            match &source_mem {
                Some(mem) => mem.read_utf16(ae),
                None => Ok(name),
            }
        })
    }

    /// Rename the layer.
    pub fn set_name(&self, ctx: &AeContext, name: &str) -> Result<()> {
        let name = name.to_string();
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let z = Utf16Z::new(&name);
            let f = ae
                .layer()
                .AEGP_SetLayerName
                .ok_or_else(|| AeError::local("AEGP_SetLayerName missing"))?;
            unsafe { check(ae, "AEGP_SetLayerName", f(h, z.as_ptr())) }
        })
    }

    /// 1-based index within its comp.
    pub fn index(&self, ctx: &AeContext) -> Result<i32> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut i: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetLayerIndex
                .ok_or_else(|| AeError::local("AEGP_GetLayerIndex missing"))?;
            unsafe { check(ae, "AEGP_GetLayerIndex", f(h, &mut i))? };
            Ok(i)
        })
    }

    /// The comp containing this layer. When the layer was obtained from a
    /// `Comp`, the returned comp reuses that comp's validity node.
    pub fn comp(&self, ctx: &AeContext) -> Result<Comp> {
        let this = self.clone();
        let comp_node = self.state.parent().cloned();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut comp_h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetLayerParentComp
                .ok_or_else(|| AeError::local("AEGP_GetLayerParentComp missing"))?;
            unsafe { check(ae, "AEGP_GetLayerParentComp", f(h, &mut comp_h))? };
            if comp_h.is_null() {
                return Err(AeError::local("layer has no parent comp"));
            }
            Ok(match comp_node {
                Some(node) => Comp::with_state(comp_h, node),
                // No tracked comp: give the comp a fresh item node so
                // `comp.item().delete()` still invalidates it.
                None => {
                    let item_node = HandleState::root();
                    Comp::child(comp_h, &item_node)
                }
            })
        })
    }

    /// Layer flags (`AEGP_LayerFlag_*` bits).
    pub fn flags(&self, ctx: &AeContext) -> Result<i32> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut f: AEGP_LayerFlags = 0;
            let get = ae
                .layer()
                .AEGP_GetLayerFlags
                .ok_or_else(|| AeError::local("AEGP_GetLayerFlags missing"))?;
            unsafe { check(ae, "AEGP_GetLayerFlags", get(h, &mut f))? };
            Ok(f)
        })
    }

    /// Set or clear a single layer flag.
    pub fn set_flag(&self, ctx: &AeContext, flag: i32, on: bool) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let set = ae
                .layer()
                .AEGP_SetLayerFlag
                .ok_or_else(|| AeError::local("AEGP_SetLayerFlag missing"))?;
            unsafe { check(ae, "AEGP_SetLayerFlag", set(h, flag, on as A_Boolean)) }
        })
    }

    /// Shy state (convenience over [`Self::flags`]).
    pub fn shy(&self, ctx: &AeContext) -> Result<bool> {
        Ok(self.flags(ctx)? & AEGP_LayerFlag_SHY as i32 != 0)
    }

    /// Locked state.
    pub fn locked(&self, ctx: &AeContext) -> Result<bool> {
        Ok(self.flags(ctx)? & AEGP_LayerFlag_LOCKED as i32 != 0)
    }

    /// In-point in seconds (comp time).
    pub fn in_point_secs(&self, ctx: &AeContext) -> Result<f64> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerInPoint
                .ok_or_else(|| AeError::local("AEGP_GetLayerInPoint missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerInPoint",
                    f(h, AEGP_LTimeMode_CompTime as AEGP_LTimeMode, &mut t),
                )?
            };
            Ok(time::time_to_seconds(&t))
        })
    }

    /// Duration in seconds (comp time).
    pub fn duration_secs(&self, ctx: &AeContext) -> Result<f64> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerDuration
                .ok_or_else(|| AeError::local("AEGP_GetLayerDuration missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerDuration",
                    f(h, AEGP_LTimeMode_CompTime as AEGP_LTimeMode, &mut t),
                )?
            };
            Ok(time::time_to_seconds(&t))
        })
    }

    /// Delete the layer. The layer and all its clones are invalidated.
    pub fn delete(&self, ctx: &AeContext) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let f = ae
                .layer()
                .AEGP_DeleteLayer
                .ok_or_else(|| AeError::local("AEGP_DeleteLayer missing"))?;
            unsafe { check(ae, "AEGP_DeleteLayer", f(h))? };
            st.kill();
            Ok(())
        })
    }

    /// Duplicate the layer (placed directly above the original). The
    /// duplicate inherits this layer's comp as its tracked container.
    pub fn duplicate(&self, ctx: &AeContext) -> Result<Layer> {
        let this = self.clone();
        let parent = self.state.parent().cloned();
        ctx.call(move |ae| {
            let h = this.layer_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut dup_h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_DuplicateLayer
                .ok_or_else(|| AeError::local("AEGP_DuplicateLayer missing"))?;
            unsafe { check(ae, "AEGP_DuplicateLayer", f(h, &mut dup_h))? };
            if dup_h.is_null() {
                return Err(AeError::local("AEGP_DuplicateLayer returned null"));
            }
            Ok(match parent {
                Some(node) => Layer::child(dup_h, &node),
                None => Layer::new(dup_h),
            })
        })
    }
}

// SAFETY: see struct docs — tokens are only used on the main thread
// through the dispatcher.
unsafe impl Send for Layer {}
unsafe impl Sync for Layer {}
