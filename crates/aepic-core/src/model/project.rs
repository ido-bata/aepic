//! Project / item / composition handles and their safe operations.
//!
//! `Item`, `Project`, `Comp`, `Layer`, `Stream` are lightweight tokens:
//! they wrap AE-owned opaque handles and carry no `&Ae` reference. All
//! methods take `&AeContext` (or run inside `AeContext::call`) so suite
//! access always happens on the AE main thread.

use aepic_sys::*;

use super::time;
use crate::ae::Ae;
use crate::context::check;
use crate::error::{AeError, Result};
use crate::mem::{MemHandle, Utf16Z};
use crate::model::layer::Layer;

macro_rules! aegp_handle {
    ($name:ident, $ffi:ty, $doc:literal) => {
        #[doc = $doc]
        ///
        /// `Send + Sync`: the handle is an opaque AE-owned token; it is
        /// only dereferenced inside `AeContext::call` on the main thread.
        /// Handles are not interchangeable — an `Item` cannot be passed
        /// where a `Comp` is expected.
        #[derive(Clone, Copy)]
        pub struct $name(pub(crate) $ffi);

        impl $name {
            pub(crate) fn new(h: $ffi) -> Self {
                $name(h)
            }
        }

        // SAFETY: see struct docs — tokens are only used on the main
        // thread through the dispatcher.
        unsafe impl Send for $name {}
        unsafe impl Sync for $name {}
    };
}

aegp_handle!(
    Item,
    AEGP_ItemH,
    "A project item (comp, footage, folder, ...)."
);
aegp_handle!(Project, AEGP_ProjectH, "An open After Effects project.");
aegp_handle!(Comp, AEGP_CompH, "A composition.");

/// Item kind as reported by `AEGP_GetItemType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    None,
    Folder,
    Comp,
    Footage,
    Other(i16),
}

impl Item {
    pub(crate) fn item_h(&self) -> AEGP_ItemH {
        self.0
    }

    /// Item kind.
    pub fn kind(self, ctx: &crate::context::AeContext) -> Result<ItemKind> {
        ctx.call(move |ae| {
            let mut t: AEGP_ItemType = 0;
            let f = ae
                .item()
                .AEGP_GetItemType
                .ok_or_else(|| AeError::local("AEGP_GetItemType missing"))?;
            unsafe { check(ae, "AEGP_GetItemType", f(self.item_h(), &mut t))? };
            let t = t as i64;
            Ok(if t == AEGP_ItemType_NONE as i64 {
                ItemKind::None
            } else if t == AEGP_ItemType_FOLDER as i64 {
                ItemKind::Folder
            } else if t == AEGP_ItemType_COMP as i64 {
                ItemKind::Comp
            } else if t == AEGP_ItemType_FOOTAGE as i64 {
                ItemKind::Footage
            } else {
                ItemKind::Other(t as i16)
            })
        })
    }

    /// Display name.
    pub fn name(self, ctx: &crate::context::AeContext) -> Result<String> {
        ctx.call(move |ae| {
            let mut h: AEGP_MemHandle = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetItemName
                .ok_or_else(|| AeError::local("AEGP_GetItemName missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetItemName",
                    f(ae.plugin_id(), self.item_h(), &mut h),
                )?
            };
            let mem = unsafe { MemHandle::new(ae, h) };
            mem.read_utf16(ae)
        })
    }

    /// Rename the item.
    pub fn set_name(self, ctx: &crate::context::AeContext, name: &str) -> Result<()> {
        let name = name.to_string();
        ctx.call(move |ae| {
            let z = Utf16Z::new(&name);
            let f = ae
                .item()
                .AEGP_SetItemName
                .ok_or_else(|| AeError::local("AEGP_SetItemName missing"))?;
            unsafe { check(ae, "AEGP_SetItemName", f(self.item_h(), z.as_ptr())) }
        })
    }

    /// Select or deselect the item in the project panel.
    pub fn select(self, ctx: &crate::context::AeContext, select: bool) -> Result<()> {
        ctx.call(move |ae| {
            let f = ae
                .item()
                .AEGP_SelectItem
                .ok_or_else(|| AeError::local("AEGP_SelectItem missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_SelectItem",
                    f(self.item_h(), select as A_Boolean, 0),
                )
            }
        })
    }

    /// Whether the item is currently selected.
    pub fn is_selected(self, ctx: &crate::context::AeContext) -> Result<bool> {
        ctx.call(move |ae| {
            let mut sel: A_Boolean = 0;
            let f = ae
                .item()
                .AEGP_IsItemSelected
                .ok_or_else(|| AeError::local("AEGP_IsItemSelected missing"))?;
            unsafe { check(ae, "AEGP_IsItemSelected", f(self.item_h(), &mut sel))? };
            Ok(sel != 0)
        })
    }

    /// Interpret the item as a composition.
    pub fn as_comp(self, ctx: &crate::context::AeContext) -> Result<Comp> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_GetCompFromItem
                .ok_or_else(|| AeError::local("AEGP_GetCompFromItem missing"))?;
            unsafe { check(ae, "AEGP_GetCompFromItem", f(self.item_h(), &mut h))? };
            if h.is_null() {
                return Err(AeError::local("item is not a composition"));
            }
            Ok(Comp::new(h))
        })
    }

    /// Duration in seconds (`None` for items without a duration).
    pub fn duration_secs(self, ctx: &crate::context::AeContext) -> Result<Option<f64>> {
        ctx.call(move |ae| {
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .item()
                .AEGP_GetItemDuration
                .ok_or_else(|| AeError::local("AEGP_GetItemDuration missing"))?;
            match unsafe { f(self.item_h(), &mut t) } {
                0 => Ok(Some(time::time_to_seconds(&t))),
                // AE returns an error for items without duration.
                _ => Ok(None),
            }
        })
    }

    /// Pixel dimensions for comp/footage items.
    pub fn dimensions(self, ctx: &crate::context::AeContext) -> Result<(i32, i32)> {
        ctx.call(move |ae| {
            let mut w: i32 = 0;
            let mut h: i32 = 0;
            let f = ae
                .item()
                .AEGP_GetItemDimensions
                .ok_or_else(|| AeError::local("AEGP_GetItemDimensions missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetItemDimensions",
                    f(self.item_h(), &mut w, &mut h),
                )?
            };
            Ok((w, h))
        })
    }

    /// Delete the item.
    pub fn delete(self, ctx: &crate::context::AeContext) -> Result<()> {
        ctx.call(move |ae| {
            let f = ae
                .item()
                .AEGP_DeleteItem
                .ok_or_else(|| AeError::local("AEGP_DeleteItem missing"))?;
            unsafe { check(ae, "AEGP_DeleteItem", f(self.item_h())) }
        })
    }
}

impl Project {
    pub(crate) fn project_h(&self) -> AEGP_ProjectH {
        self.0
    }

    /// Project name (UTF-8, best effort).
    pub fn name(self, ctx: &crate::context::AeContext) -> Result<String> {
        ctx.call(move |ae| {
            let mut buf = [0i8; 256];
            let f = ae
                .proj()
                .AEGP_GetProjectName
                .ok_or_else(|| AeError::local("AEGP_GetProjectName missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetProjectName",
                    f(self.project_h(), buf.as_mut_ptr()),
                )?
            };
            // Guarantee in-bounds NUL termination: if AE fills the whole
            // buffer, CStr::from_ptr would read past the array.
            buf[buf.len() - 1] = 0;
            let s = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            Ok(s)
        })
    }

    /// Root folder item of the project.
    pub(crate) fn root_folder(self, ae: &Ae) -> Result<Item> {
        let mut h = std::ptr::null_mut();
        let f = ae
            .proj()
            .AEGP_GetProjectRootFolder
            .ok_or_else(|| AeError::local("AEGP_GetProjectRootFolder missing"))?;
        unsafe { check(ae, "AEGP_GetProjectRootFolder", f(self.project_h(), &mut h))? };
        if h.is_null() {
            return Err(AeError::local("project has no root folder"));
        }
        Ok(Item::new(h))
    }

    /// Top-level project items.
    pub(crate) fn items(self, ae: &Ae) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        let mut cur: AEGP_ItemH = std::ptr::null_mut();
        let first = ae
            .item()
            .AEGP_GetFirstProjItem
            .ok_or_else(|| AeError::local("AEGP_GetFirstProjItem missing"))?;
        unsafe {
            check(
                ae,
                "AEGP_GetFirstProjItem",
                first(self.project_h(), &mut cur),
            )?
        };
        while !cur.is_null() {
            out.push(Item::new(cur));
            let mut next: AEGP_ItemH = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetNextProjItem
                .ok_or_else(|| AeError::local("AEGP_GetNextProjItem missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetNextProjItem",
                    f(self.project_h(), cur, &mut next),
                )?
            };
            cur = next;
        }
        Ok(out)
    }
}

impl Comp {
    pub(crate) fn comp_h(&self) -> AEGP_CompH {
        self.0
    }

    /// The item this comp belongs to.
    pub fn item(self, ctx: &crate::context::AeContext) -> Result<Item> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_GetItemFromComp
                .ok_or_else(|| AeError::local("AEGP_GetItemFromComp missing"))?;
            unsafe { check(ae, "AEGP_GetItemFromComp", f(self.comp_h(), &mut h))? };
            if h.is_null() {
                return Err(AeError::local("comp has no item"));
            }
            Ok(Item::new(h))
        })
    }

    /// Composition name (via its item).
    pub fn name(self, ctx: &crate::context::AeContext) -> Result<String> {
        self.item(ctx)?.name(ctx)
    }

    /// Frame size in pixels.
    pub fn dimensions(self, ctx: &crate::context::AeContext) -> Result<(i32, i32)> {
        self.item(ctx)?.dimensions(ctx)
    }

    /// Frame rate.
    pub fn fps(self, ctx: &crate::context::AeContext) -> Result<f64> {
        ctx.call(move |ae| {
            let mut fps: f64 = 0.0;
            let f = ae
                .comp()
                .AEGP_GetCompFramerate
                .ok_or_else(|| AeError::local("AEGP_GetCompFramerate missing"))?;
            unsafe { check(ae, "AEGP_GetCompFramerate", f(self.comp_h(), &mut fps))? };
            Ok(fps)
        })
    }

    /// Duration in seconds.
    pub fn duration_secs(self, ctx: &crate::context::AeContext) -> Result<f64> {
        self.item(ctx)?.duration_secs(ctx).map(|d| d.unwrap_or(0.0))
    }

    /// Number of layers.
    pub fn num_layers(self, ctx: &crate::context::AeContext) -> Result<i32> {
        ctx.call(move |ae| {
            let mut n: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| AeError::local("AEGP_GetCompNumLayers missing"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", f(self.comp_h(), &mut n))? };
            Ok(n)
        })
    }

    /// All layers, bottom to top.
    pub(crate) fn layers(self, ae: &Ae) -> Result<Vec<Layer>> {
        let n = {
            let mut n: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| AeError::local("AEGP_GetCompNumLayers missing"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", f(self.comp_h(), &mut n))? };
            n
        };
        let mut out = Vec::with_capacity(n.max(0) as usize);
        for i in 1..=n {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetCompLayerByIndex
                .ok_or_else(|| AeError::local("AEGP_GetCompLayerByIndex missing"))?;
            unsafe { check(ae, "AEGP_GetCompLayerByIndex", f(self.comp_h(), i, &mut h))? };
            if !h.is_null() {
                out.push(Layer::new(h));
            }
        }
        Ok(out)
    }

    /// Layer at 1-based `index` (AE's layer ordering: 1 = bottom).
    pub fn layer(self, ctx: &crate::context::AeContext, index: i32) -> Result<Layer> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetCompLayerByIndex
                .ok_or_else(|| AeError::local("AEGP_GetCompLayerByIndex missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetCompLayerByIndex",
                    f(self.comp_h(), index, &mut h),
                )?
            };
            if h.is_null() {
                return Err(AeError::local(format!("no layer at index {index}")));
            }
            Ok(Layer::new(h))
        })
    }

    /// Currently active layer in this comp's timeline, if any.
    pub fn active_layer(self, ctx: &crate::context::AeContext) -> Result<Option<Layer>> {
        ctx.call(move |ae| {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetActiveLayer
                .ok_or_else(|| AeError::local("AEGP_GetActiveLayer missing"))?;
            unsafe { check(ae, "AEGP_GetActiveLayer", f(&mut h))? };
            Ok(if h.is_null() {
                None
            } else {
                Some(Layer::new(h))
            })
        })
    }

    /// Create a null layer in this comp.
    pub fn create_null(self, ctx: &crate::context::AeContext, name: &str) -> Result<Layer> {
        let name = name.to_string();
        ctx.call(move |ae| {
            let z = Utf16Z::new(&name);
            let mut h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_CreateNullInComp
                .ok_or_else(|| AeError::local("AEGP_CreateNullInComp missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_CreateNullInComp",
                    f(z.as_ptr(), self.comp_h(), std::ptr::null(), &mut h),
                )?
            };
            if h.is_null() {
                return Err(AeError::local("AEGP_CreateNullInComp returned null"));
            }
            Ok(Layer::new(h))
        })
    }

    /// Layers currently selected in this comp's timeline.
    ///
    /// Uses `AEGP_GetNewCollectionFromCompSelection`; the collection is
    /// disposed before returning. Non-layer items are skipped.
    pub fn selected_layers(self, ctx: &crate::context::AeContext) -> Result<Vec<Layer>> {
        ctx.call(move |ae| {
            let mut coll: AEGP_Collection2H = std::ptr::null_mut();
            let get = ae
                .comp()
                .AEGP_GetNewCollectionFromCompSelection
                .ok_or_else(|| AeError::local("AEGP_GetNewCollectionFromCompSelection missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetNewCollectionFromCompSelection",
                    get(ae.plugin_id(), self.comp_h(), &mut coll),
                )?
            };
            if coll.is_null() {
                return Ok(Vec::new());
            }
            let result = (|| {
                let suite = ae.collection();
                let num_items = suite
                    .AEGP_GetCollectionNumItems
                    .ok_or_else(|| AeError::local("AEGP_GetCollectionNumItems missing"))?;
                let get_item = suite
                    .AEGP_GetCollectionItemByIndex
                    .ok_or_else(|| AeError::local("AEGP_GetCollectionItemByIndex missing"))?;
                let mut count: A_u_long = 0;
                unsafe {
                    check(
                        ae,
                        "AEGP_GetCollectionNumItems",
                        num_items(coll, &mut count),
                    )?
                };
                let mut out = Vec::with_capacity(count.min(4096) as usize);
                for i in 0..count {
                    let mut item: AEGP_CollectionItemV2 = unsafe { std::mem::zeroed() };
                    unsafe {
                        check(
                            ae,
                            "AEGP_GetCollectionItemByIndex",
                            get_item(coll, i, &mut item),
                        )?
                    };
                    if item.type_ == AEGP_CollectionItemType_LAYER as i8 {
                        let h = unsafe { item.u.layer.layerH };
                        if !h.is_null() {
                            out.push(Layer::new(h));
                        }
                    }
                }
                Ok(out)
            })();
            let dispose = ae
                .collection()
                .AEGP_DisposeCollection
                .ok_or_else(|| AeError::local("AEGP_DisposeCollection missing"));
            if let Ok(d) = dispose {
                unsafe {
                    let _ = d(coll);
                }
            }
            result
        })
    }

    /// Resize the comp (pixels).
    pub fn set_dimensions(self, ctx: &crate::context::AeContext, w: i32, h: i32) -> Result<()> {
        ctx.call(move |ae| {
            let f = ae
                .comp()
                .AEGP_SetCompDimensions
                .ok_or_else(|| AeError::local("AEGP_SetCompDimensions missing"))?;
            unsafe { check(ae, "AEGP_SetCompDimensions", f(self.comp_h(), w, h)) }
        })
    }

    /// Set the comp duration.
    pub fn set_duration_secs(self, ctx: &crate::context::AeContext, secs: f64) -> Result<()> {
        ctx.call(move |ae| {
            let t = time::seconds_to_time(secs);
            let f = ae
                .comp()
                .AEGP_SetCompDuration
                .ok_or_else(|| AeError::local("AEGP_SetCompDuration missing"))?;
            unsafe { check(ae, "AEGP_SetCompDuration", f(self.comp_h(), &t)) }
        })
    }
}
