//! Layer handles and operations.

use aepic_sys::*;

use super::time;
use crate::context::{check, AeContext};
use crate::error::{AeError, Result};
use crate::mem::{MemHandle, Utf16Z};
use crate::model::project::Comp;

/// A layer in a composition. 1-based index ordering matches AE's timeline
/// (index 1 is the bottom layer).
#[derive(Clone, Copy)]
pub struct Layer(pub(crate) AEGP_LayerH);

// SAFETY: opaque AE-owned token; only dereferenced on the main thread.
unsafe impl Send for Layer {}
unsafe impl Sync for Layer {}

impl Layer {
    pub(crate) fn new(h: AEGP_LayerH) -> Self {
        Layer(h)
    }

    pub(crate) fn layer_h(&self) -> AEGP_LayerH {
        self.0
    }

    /// Layer name.
    pub fn name(self, ctx: &AeContext) -> Result<String> {
        ctx.call(move |ae| {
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
                    f(ae.plugin_id(), self.layer_h(), &mut name_h, &mut source_h),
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
    pub fn set_name(self, ctx: &AeContext, name: &str) -> Result<()> {
        let name = name.to_string();
        ctx.call(move |ae| {
            let z = Utf16Z::new(&name);
            let f = ae
                .layer()
                .AEGP_SetLayerName
                .ok_or_else(|| AeError::local("AEGP_SetLayerName missing"))?;
            unsafe { check(ae, "AEGP_SetLayerName", f(self.layer_h(), z.as_ptr())) }
        })
    }

    /// 1-based index within its comp.
    pub fn index(self, ctx: &AeContext) -> Result<i32> {
        ctx.call(move |ae| {
            let mut i: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetLayerIndex
                .ok_or_else(|| AeError::local("AEGP_GetLayerIndex missing"))?;
            unsafe { check(ae, "AEGP_GetLayerIndex", f(self.layer_h(), &mut i))? };
            Ok(i)
        })
    }

    /// The comp containing this layer.
    pub fn comp(self, ctx: &AeContext) -> Result<Comp> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetLayerParentComp
                .ok_or_else(|| AeError::local("AEGP_GetLayerParentComp missing"))?;
            unsafe { check(ae, "AEGP_GetLayerParentComp", f(self.layer_h(), &mut h))? };
            if h.is_null() {
                return Err(AeError::local("layer has no parent comp"));
            }
            Ok(Comp::new(h))
        })
    }

    /// Layer flags (`AEGP_LayerFlag_*` bits).
    pub fn flags(self, ctx: &AeContext) -> Result<i32> {
        ctx.call(move |ae| {
            let mut f: AEGP_LayerFlags = 0;
            let get = ae
                .layer()
                .AEGP_GetLayerFlags
                .ok_or_else(|| AeError::local("AEGP_GetLayerFlags missing"))?;
            unsafe { check(ae, "AEGP_GetLayerFlags", get(self.layer_h(), &mut f))? };
            Ok(f)
        })
    }

    /// Set or clear a single layer flag.
    pub fn set_flag(self, ctx: &AeContext, flag: i32, on: bool) -> Result<()> {
        ctx.call(move |ae| {
            let set = ae
                .layer()
                .AEGP_SetLayerFlag
                .ok_or_else(|| AeError::local("AEGP_SetLayerFlag missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_SetLayerFlag",
                    set(self.layer_h(), flag, on as A_Boolean),
                )
            }
        })
    }

    /// Shy state (convenience over [`Self::flags`]).
    pub fn shy(self, ctx: &AeContext) -> Result<bool> {
        Ok(self.flags(ctx)? & AEGP_LayerFlag_SHY as i32 != 0)
    }

    /// Locked state.
    pub fn locked(self, ctx: &AeContext) -> Result<bool> {
        Ok(self.flags(ctx)? & AEGP_LayerFlag_LOCKED as i32 != 0)
    }

    /// In-point in seconds (comp time).
    pub fn in_point_secs(self, ctx: &AeContext) -> Result<f64> {
        ctx.call(move |ae| {
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerInPoint
                .ok_or_else(|| AeError::local("AEGP_GetLayerInPoint missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerInPoint",
                    f(
                        self.layer_h(),
                        AEGP_LTimeMode_CompTime as AEGP_LTimeMode,
                        &mut t,
                    ),
                )?
            };
            Ok(time::time_to_seconds(&t))
        })
    }

    /// Duration in seconds (comp time).
    pub fn duration_secs(self, ctx: &AeContext) -> Result<f64> {
        ctx.call(move |ae| {
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerDuration
                .ok_or_else(|| AeError::local("AEGP_GetLayerDuration missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerDuration",
                    f(
                        self.layer_h(),
                        AEGP_LTimeMode_CompTime as AEGP_LTimeMode,
                        &mut t,
                    ),
                )?
            };
            Ok(time::time_to_seconds(&t))
        })
    }

    /// Delete the layer.
    pub fn delete(self, ctx: &AeContext) -> Result<()> {
        ctx.call(move |ae| {
            let f = ae
                .layer()
                .AEGP_DeleteLayer
                .ok_or_else(|| AeError::local("AEGP_DeleteLayer missing"))?;
            unsafe { check(ae, "AEGP_DeleteLayer", f(self.layer_h())) }
        })
    }

    /// Duplicate the layer (placed directly above the original).
    pub fn duplicate(self, ctx: &AeContext) -> Result<Layer> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_DuplicateLayer
                .ok_or_else(|| AeError::local("AEGP_DuplicateLayer missing"))?;
            unsafe { check(ae, "AEGP_DuplicateLayer", f(self.layer_h(), &mut h))? };
            if h.is_null() {
                return Err(AeError::local("AEGP_DuplicateLayer returned null"));
            }
            Ok(Layer::new(h))
        })
    }
}
