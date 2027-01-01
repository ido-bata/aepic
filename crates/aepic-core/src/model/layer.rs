//! Layer handles and operations.
//!
//! Lifetime contract: see the `project` module — a `Layer` stores its
//! comp plus the layer's stable `AEGP_LayerIDVal` ("never changes during
//! the lifetime of the project"). Every method re-resolves a fresh
//! `AEGP_LayerH` on the AE main thread, so a layer deleted anywhere —
//! safe API, AE UI, undo, ExtendScript — fails resolution with a clean
//! [`AeError`] instead of dereferencing a stale pointer.

use aepic_sys::*;

use super::time;
use crate::ae::Ae;
use crate::context::{check, AeContext};
use crate::error::{AeError, Result};
use crate::mem::{MemHandle, Utf16Z};
use crate::model::project::Comp;

fn missing(what: &str) -> AeError {
    AeError::local(format!("{what} missing"))
}

/// An AE label slot (`AEGP_LabelID`): `0` is "no label", `1..=16` are
/// the label colors AE offers in its label menus.
///
/// AE exposes no API for the user-configured label colors or names, so
/// consumers should present labels by number rather than claiming a
/// color/name matches the user's AE preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LabelId(i8);

impl LabelId {
    /// "No label" (`AEGP_Label_NO_LABEL`).
    pub const NO_LABEL: LabelId = LabelId(0);
    /// Highest valid label slot (`AEGP_Label_16`).
    pub const MAX: i8 = 16;
    /// Every settable label: no-label first, then the 16 color slots.
    pub const ALL: [LabelId; 17] = [
        LabelId(0),
        LabelId(1),
        LabelId(2),
        LabelId(3),
        LabelId(4),
        LabelId(5),
        LabelId(6),
        LabelId(7),
        LabelId(8),
        LabelId(9),
        LabelId(10),
        LabelId(11),
        LabelId(12),
        LabelId(13),
        LabelId(14),
        LabelId(15),
        LabelId(16),
    ];

    /// Validate a raw `AEGP_LabelID` value; `None` for out-of-range
    /// values such as the `AEGP_Label_NONE` (-1) sentinel.
    pub const fn new(raw: i8) -> Option<LabelId> {
        if raw >= 0 && raw <= Self::MAX {
            Some(LabelId(raw))
        } else {
            None
        }
    }

    /// The raw `AEGP_LabelID` value.
    pub const fn raw(self) -> i8 {
        self.0
    }
}

/// AE's stable layer number, scoped to the lifetime of its project.
/// Compare [`Layer`] values when the project or composition may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(AEGP_LayerIDVal);

impl LayerId {
    /// The numeric identifier reported by AE, independent of name and index.
    pub const fn raw(self) -> i32 {
        self.0
    }
}

/// A layer in a composition. Index ordering is the SDK's: 0-based with
/// index 0 = the topmost layer (`AEGP_GetCompLayerByIndex` semantics).
///
/// `Send + Sync`: the handle is an identity token (comp + stable layer
/// ID), not an `AEGP_LayerH` pointer; raw handles exist only inside a
/// dispatched call on the AE main thread.
#[derive(Clone, PartialEq, Eq)]
pub struct Layer {
    pub(crate) comp: Comp,
    pub(crate) layer_id: AEGP_LayerIDVal,
}

impl Layer {
    /// Return the captured identity without resolving or touching AE.
    pub fn id(&self) -> LayerId {
        LayerId(self.layer_id)
    }

    /// Wrap a live `AEGP_LayerH`, capturing its stable layer ID.
    pub(crate) fn from_raw(ae: &Ae, comp: &Comp, layer_h: AEGP_LayerH) -> Result<Layer> {
        let mut id: AEGP_LayerIDVal = 0;
        let f = ae
            .layer()
            .AEGP_GetLayerID
            .ok_or_else(|| missing("AEGP_GetLayerID"))?;
        unsafe { check(ae, "AEGP_GetLayerID", f(layer_h, &mut id))? };
        Ok(Layer {
            comp: comp.clone(),
            layer_id: id,
        })
    }

    /// Re-resolve the layer handle: comp identity → `AEGP_CompH`, then
    /// `AEGP_GetLayerFromLayerID`.
    pub(crate) fn resolve(&self, ae: &Ae) -> Result<AEGP_LayerH> {
        let comp_h = self.comp.resolve(ae)?;
        let mut h = std::ptr::null_mut();
        let f = ae
            .layer()
            .AEGP_GetLayerFromLayerID
            .ok_or_else(|| missing("AEGP_GetLayerFromLayerID"))?;
        // A nonzero A_Err here means the layer ID is not in the comp
        // (deleted via any path); surface it as a clean not-found error
        // rather than a generic suite failure.
        let err = unsafe { f(comp_h, self.layer_id, &mut h) };
        if err != 0 || h.is_null() {
            return Err(AeError::local(format!(
                "layer no longer exists in its comp (AEGP_GetLayerFromLayerID A_Err {err})"
            )));
        }
        Ok(h)
    }

    /// Layer name.
    pub fn name(&self, ctx: &AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut name_h: AEGP_MemHandle = std::ptr::null_mut();
            let mut source_h: AEGP_MemHandle = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetLayerName
                .ok_or_else(|| missing("AEGP_GetLayerName"))?;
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
            let h = this.resolve(ae)?;
            let z = Utf16Z::new(&name);
            let f = ae
                .layer()
                .AEGP_SetLayerName
                .ok_or_else(|| missing("AEGP_SetLayerName"))?;
            unsafe { check(ae, "AEGP_SetLayerName", f(h, z.as_ptr())) }
        })
    }

    /// 0-based index within its comp (0 = topmost layer, matching
    /// `AEGP_GetLayerIndex`).
    pub fn index(&self, ctx: &AeContext) -> Result<i32> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut i: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetLayerIndex
                .ok_or_else(|| missing("AEGP_GetLayerIndex"))?;
            unsafe { check(ae, "AEGP_GetLayerIndex", f(h, &mut i))? };
            Ok(i)
        })
    }

    /// The comp containing this layer (same identity; no dispatch).
    pub fn comp(&self, _ctx: &AeContext) -> Result<Comp> {
        Ok(self.comp.clone())
    }

    /// Layer flags (`AEGP_LayerFlag_*` bits).
    pub fn flags(&self, ctx: &AeContext) -> Result<i32> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut f: AEGP_LayerFlags = 0;
            let get = ae
                .layer()
                .AEGP_GetLayerFlags
                .ok_or_else(|| missing("AEGP_GetLayerFlags"))?;
            unsafe { check(ae, "AEGP_GetLayerFlags", get(h, &mut f))? };
            Ok(f)
        })
    }

    /// Set or clear a single layer flag.
    pub fn set_flag(&self, ctx: &AeContext, flag: i32, on: bool) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let set = ae
                .layer()
                .AEGP_SetLayerFlag
                .ok_or_else(|| missing("AEGP_SetLayerFlag"))?;
            unsafe { check(ae, "AEGP_SetLayerFlag", set(h, flag, on as A_Boolean)) }
        })
    }

    /// Current label slot (`AEGP_GetLayerLabel`).
    pub fn label(&self, ctx: &AeContext) -> Result<LabelId> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut raw: AEGP_LabelID = 0;
            let f = ae
                .layer()
                .AEGP_GetLayerLabel
                .ok_or_else(|| missing("AEGP_GetLayerLabel"))?;
            unsafe { check(ae, "AEGP_GetLayerLabel", f(h, &mut raw))? };
            LabelId::new(raw).ok_or_else(|| {
                AeError::local(format!("AEGP_GetLayerLabel returned invalid label {raw}"))
            })
        })
    }

    /// Set the label slot (`AEGP_SetLayerLabel`, undoable). Invalid
    /// slots are rejected before dispatch; a stale layer fails
    /// resolution inside [`Self::resolve`] before any mutation.
    pub fn set_label(&self, ctx: &AeContext, label: LabelId) -> Result<()> {
        if LabelId::new(label.raw()).is_none() {
            return Err(AeError::local(format!(
                "invalid label slot {}",
                label.raw()
            )));
        }
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let f = ae
                .layer()
                .AEGP_SetLayerLabel
                .ok_or_else(|| missing("AEGP_SetLayerLabel"))?;
            unsafe { check(ae, "AEGP_SetLayerLabel", f(h, label.raw())) }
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
            let h = this.resolve(ae)?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerInPoint
                .ok_or_else(|| missing("AEGP_GetLayerInPoint"))?;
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
            let h = this.resolve(ae)?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .layer()
                .AEGP_GetLayerDuration
                .ok_or_else(|| missing("AEGP_GetLayerDuration"))?;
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

    /// Delete the layer. Afterwards the layer and all its clones fail
    /// resolution with a clean error.
    pub fn delete(&self, ctx: &AeContext) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let f = ae
                .layer()
                .AEGP_DeleteLayer
                .ok_or_else(|| missing("AEGP_DeleteLayer"))?;
            unsafe { check(ae, "AEGP_DeleteLayer", f(h)) }
        })
    }

    /// Duplicate the layer (placed directly above the original).
    pub fn duplicate(&self, ctx: &AeContext) -> Result<Layer> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut dup_h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_DuplicateLayer
                .ok_or_else(|| missing("AEGP_DuplicateLayer"))?;
            unsafe { check(ae, "AEGP_DuplicateLayer", f(h, &mut dup_h))? };
            if dup_h.is_null() {
                return Err(AeError::local("AEGP_DuplicateLayer returned null"));
            }
            Layer::from_raw(ae, &this.comp, dup_h)
        })
    }
}
