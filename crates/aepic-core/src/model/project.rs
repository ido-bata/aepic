//! Project / item / composition handles and their safe operations.
//!
//! `Item`, `Project`, `Comp`, `Layer` are lightweight tokens: they wrap
//! AE-owned opaque handles plus a [`HandleState`] validity node and carry
//! no `&Ae` reference. All methods take `&AeContext` (or run inside
//! `AeContext::call`) so suite access always happens on the AE main
//! thread. See the `lifetime` module for the invalidation contract:
//! framework-observable deletions (`Item::delete`, `Layer::delete`)
//! invalidate the handle and its descendants; mutations made in the AE
//! UI, undo, ExtendScript, or project close are not observable by AEGP.

use std::sync::Arc;

use aepic_sys::*;

use super::lifetime::HandleState;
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
        /// where a `Comp` is expected. The handle is invalidated when its
        /// object is deleted through the safe API (see `lifetime`).
        #[derive(Clone)]
        pub struct $name {
            pub(crate) h: $ffi,
            pub(crate) state: Arc<HandleState>,
        }

        // Constructors are generated uniformly; not every handle kind
        // uses all of them (e.g. `Project` is never re-parented).
        #[allow(dead_code)]
        impl $name {
            /// Root-scoped handle (no tracked container).
            pub(crate) fn new(h: $ffi) -> Self {
                $name {
                    h,
                    state: HandleState::root(),
                }
            }

            /// Handle whose lifetime is bounded by `parent`'s node.
            pub(crate) fn child(h: $ffi, parent: &Arc<HandleState>) -> Self {
                $name {
                    h,
                    state: HandleState::child(parent),
                }
            }

            /// Handle reusing an existing validity node — for derived
            /// handles that denote the same AE object (e.g. `Comp::item`
            /// returning the node the comp already tracks).
            pub(crate) fn with_state(h: $ffi, state: Arc<HandleState>) -> Self {
                $name { h, state }
            }

            /// Fails once this handle's object (or a tracked ancestor)
            /// has been deleted through the safe API.
            pub(crate) fn ensure_alive(&self) -> Result<()> {
                self.state.ensure_alive()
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
        self.h
    }

    /// Item kind.
    pub fn kind(&self, ctx: &crate::context::AeContext) -> Result<ItemKind> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut t: AEGP_ItemType = 0;
            let f = ae
                .item()
                .AEGP_GetItemType
                .ok_or_else(|| AeError::local("AEGP_GetItemType missing"))?;
            unsafe { check(ae, "AEGP_GetItemType", f(h, &mut t))? };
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
    pub fn name(&self, ctx: &crate::context::AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut name_h: AEGP_MemHandle = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetItemName
                .ok_or_else(|| AeError::local("AEGP_GetItemName missing"))?;
            unsafe { check(ae, "AEGP_GetItemName", f(ae.plugin_id(), h, &mut name_h))? };
            let mem = unsafe { MemHandle::new(ae, name_h) };
            mem.read_utf16(ae)
        })
    }

    /// Rename the item.
    pub fn set_name(&self, ctx: &crate::context::AeContext, name: &str) -> Result<()> {
        let name = name.to_string();
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let z = Utf16Z::new(&name);
            let f = ae
                .item()
                .AEGP_SetItemName
                .ok_or_else(|| AeError::local("AEGP_SetItemName missing"))?;
            unsafe { check(ae, "AEGP_SetItemName", f(h, z.as_ptr())) }
        })
    }

    /// Select or deselect the item in the project panel.
    pub fn select(&self, ctx: &crate::context::AeContext, select: bool) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let f = ae
                .item()
                .AEGP_SelectItem
                .ok_or_else(|| AeError::local("AEGP_SelectItem missing"))?;
            unsafe { check(ae, "AEGP_SelectItem", f(h, select as A_Boolean, 0)) }
        })
    }

    /// Whether the item is currently selected.
    pub fn is_selected(&self, ctx: &crate::context::AeContext) -> Result<bool> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut sel: A_Boolean = 0;
            let f = ae
                .item()
                .AEGP_IsItemSelected
                .ok_or_else(|| AeError::local("AEGP_IsItemSelected missing"))?;
            unsafe { check(ae, "AEGP_IsItemSelected", f(h, &mut sel))? };
            Ok(sel != 0)
        })
    }

    /// Interpret the item as a composition. The returned `Comp` shares
    /// this item's validity node: deleting the item invalidates the comp.
    pub fn as_comp(&self, ctx: &crate::context::AeContext) -> Result<Comp> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut comp_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_GetCompFromItem
                .ok_or_else(|| AeError::local("AEGP_GetCompFromItem missing"))?;
            unsafe { check(ae, "AEGP_GetCompFromItem", f(h, &mut comp_h))? };
            if comp_h.is_null() {
                return Err(AeError::local("item is not a composition"));
            }
            Ok(Comp::with_state(
                comp_h,
                HandleState::intern(comp_h as usize, Some(st)),
            ))
        })
    }

    /// Duration in seconds (`None` for items without a duration).
    pub fn duration_secs(&self, ctx: &crate::context::AeContext) -> Result<Option<f64>> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .item()
                .AEGP_GetItemDuration
                .ok_or_else(|| AeError::local("AEGP_GetItemDuration missing"))?;
            match unsafe { f(h, &mut t) } {
                0 => Ok(Some(time::time_to_seconds(&t))),
                // AE returns an error for items without duration.
                _ => Ok(None),
            }
        })
    }

    /// Pixel dimensions for comp/footage items.
    pub fn dimensions(&self, ctx: &crate::context::AeContext) -> Result<(i32, i32)> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut w: i32 = 0;
            let mut h_dim: i32 = 0;
            let f = ae
                .item()
                .AEGP_GetItemDimensions
                .ok_or_else(|| AeError::local("AEGP_GetItemDimensions missing"))?;
            unsafe { check(ae, "AEGP_GetItemDimensions", f(h, &mut w, &mut h_dim))? };
            Ok((w, h_dim))
        })
    }

    /// Delete the item. The item and every handle derived from it
    /// (comps, layers) are invalidated for all clones.
    pub fn delete(&self, ctx: &crate::context::AeContext) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.item_h();
            let st = &this.state;
            st.ensure_alive()?;
            let f = ae
                .item()
                .AEGP_DeleteItem
                .ok_or_else(|| AeError::local("AEGP_DeleteItem missing"))?;
            unsafe { check(ae, "AEGP_DeleteItem", f(h))? };
            st.kill();
            Ok(())
        })
    }
}

impl Project {
    pub(crate) fn project_h(&self) -> AEGP_ProjectH {
        self.h
    }

    /// Project name (UTF-8, best effort).
    pub fn name(&self, ctx: &crate::context::AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.project_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut buf = [0i8; 256];
            let f = ae
                .proj()
                .AEGP_GetProjectName
                .ok_or_else(|| AeError::local("AEGP_GetProjectName missing"))?;
            unsafe { check(ae, "AEGP_GetProjectName", f(h, buf.as_mut_ptr()))? };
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
    pub(crate) fn root_folder(&self, ae: &Ae) -> Result<Item> {
        self.ensure_alive()?;
        let mut h = std::ptr::null_mut();
        let f = ae
            .proj()
            .AEGP_GetProjectRootFolder
            .ok_or_else(|| AeError::local("AEGP_GetProjectRootFolder missing"))?;
        unsafe { check(ae, "AEGP_GetProjectRootFolder", f(self.project_h(), &mut h))? };
        if h.is_null() {
            return Err(AeError::local("project has no root folder"));
        }
        Ok(Item::with_state(h, HandleState::intern(h as usize, None)))
    }

    /// Top-level project items.
    pub(crate) fn items(&self, ae: &Ae) -> Result<Vec<Item>> {
        self.ensure_alive()?;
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
            out.push(Item::with_state(
                cur,
                HandleState::intern(cur as usize, None),
            ));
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
    /// Resolve a raw comp handle into a `Comp` whose validity chain is
    /// interned: the item node (keyed by item pointer) parents the comp
    /// node (keyed by comp pointer), so repeated resolutions share the
    /// same nodes as `Item`/`as_comp`/`comp.item()` and deletions
    /// propagate across independently obtained handles.
    pub(crate) fn resolve(ae: &Ae, comp_h: AEGP_CompH) -> Result<Comp> {
        let mut item_h = std::ptr::null_mut();
        if let Some(f) = ae.comp().AEGP_GetItemFromComp {
            unsafe { check(ae, "AEGP_GetItemFromComp", f(comp_h, &mut item_h))? };
        }
        let item_node = if item_h.is_null() {
            HandleState::root()
        } else {
            HandleState::intern(item_h as usize, None)
        };
        let node = HandleState::intern(comp_h as usize, Some(&item_node));
        Ok(Comp::with_state(comp_h, node))
    }

    pub(crate) fn comp_h(&self) -> AEGP_CompH {
        self.h
    }

    /// The item this comp belongs to. The returned `Item` shares the
    /// validity node the comp tracks, so `item.delete()` invalidates the
    /// comp (and its layers) as well.
    pub fn item(&self, ctx: &crate::context::AeContext) -> Result<Item> {
        let this = self.clone();
        // The comp's parent node *is* its item's validity node.
        let item_state = self
            .state
            .parent()
            .cloned()
            .unwrap_or_else(HandleState::root);
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut item_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_GetItemFromComp
                .ok_or_else(|| AeError::local("AEGP_GetItemFromComp missing"))?;
            unsafe { check(ae, "AEGP_GetItemFromComp", f(h, &mut item_h))? };
            if item_h.is_null() {
                return Err(AeError::local("comp has no item"));
            }
            Ok(Item::with_state(item_h, item_state))
        })
    }

    /// Composition name (via its item).
    pub fn name(&self, ctx: &crate::context::AeContext) -> Result<String> {
        self.item(ctx)?.name(ctx)
    }

    /// Frame size in pixels.
    pub fn dimensions(&self, ctx: &crate::context::AeContext) -> Result<(i32, i32)> {
        self.item(ctx)?.dimensions(ctx)
    }

    /// Frame rate.
    pub fn fps(&self, ctx: &crate::context::AeContext) -> Result<f64> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut fps: f64 = 0.0;
            let f = ae
                .comp()
                .AEGP_GetCompFramerate
                .ok_or_else(|| AeError::local("AEGP_GetCompFramerate missing"))?;
            unsafe { check(ae, "AEGP_GetCompFramerate", f(h, &mut fps))? };
            Ok(fps)
        })
    }

    /// Duration in seconds.
    pub fn duration_secs(&self, ctx: &crate::context::AeContext) -> Result<f64> {
        self.item(ctx)?.duration_secs(ctx).map(|d| d.unwrap_or(0.0))
    }

    /// Number of layers.
    pub fn num_layers(&self, ctx: &crate::context::AeContext) -> Result<i32> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut n: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| AeError::local("AEGP_GetCompNumLayers missing"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", f(h, &mut n))? };
            Ok(n)
        })
    }

    /// All layers, bottom to top.
    pub(crate) fn layers(&self, ae: &Ae) -> Result<Vec<Layer>> {
        self.ensure_alive()?;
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
                out.push(Layer::with_state(
                    h,
                    HandleState::intern(h as usize, Some(&self.state)),
                ));
            }
        }
        Ok(out)
    }

    /// Layer at 1-based `index` (AE's layer ordering: 1 = bottom).
    pub fn layer(&self, ctx: &crate::context::AeContext, index: i32) -> Result<Layer> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut layer_h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetCompLayerByIndex
                .ok_or_else(|| AeError::local("AEGP_GetCompLayerByIndex missing"))?;
            unsafe { check(ae, "AEGP_GetCompLayerByIndex", f(h, index, &mut layer_h))? };
            if layer_h.is_null() {
                return Err(AeError::local(format!("no layer at index {index}")));
            }
            Ok(Layer::with_state(
                layer_h,
                HandleState::intern(layer_h as usize, Some(st)),
            ))
        })
    }

    /// Currently active layer in this comp's timeline, if any.
    pub fn active_layer(&self, ctx: &crate::context::AeContext) -> Result<Option<Layer>> {
        let this = self.clone();
        ctx.call(move |ae| {
            let st = &this.state;
            st.ensure_alive()?;
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetActiveLayer
                .ok_or_else(|| AeError::local("AEGP_GetActiveLayer missing"))?;
            unsafe { check(ae, "AEGP_GetActiveLayer", f(&mut h))? };
            Ok(if h.is_null() {
                None
            } else {
                Some(Layer::with_state(
                    h,
                    HandleState::intern(h as usize, Some(st)),
                ))
            })
        })
    }

    /// Create a null layer in this comp.
    pub fn create_null(&self, ctx: &crate::context::AeContext, name: &str) -> Result<Layer> {
        let name = name.to_string();
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let z = Utf16Z::new(&name);
            let mut layer_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_CreateNullInComp
                .ok_or_else(|| AeError::local("AEGP_CreateNullInComp missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_CreateNullInComp",
                    f(z.as_ptr(), h, std::ptr::null(), &mut layer_h),
                )?
            };
            if layer_h.is_null() {
                return Err(AeError::local("AEGP_CreateNullInComp returned null"));
            }
            Ok(Layer::with_state(
                layer_h,
                HandleState::intern(layer_h as usize, Some(st)),
            ))
        })
    }

    /// Layers currently selected in this comp's timeline.
    ///
    /// Uses `AEGP_GetNewCollectionFromCompSelection`; the collection is
    /// disposed before returning. Non-layer items are skipped.
    pub fn selected_layers(&self, ctx: &crate::context::AeContext) -> Result<Vec<Layer>> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let mut coll: AEGP_Collection2H = std::ptr::null_mut();
            let get = ae
                .comp()
                .AEGP_GetNewCollectionFromCompSelection
                .ok_or_else(|| AeError::local("AEGP_GetNewCollectionFromCompSelection missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetNewCollectionFromCompSelection",
                    get(ae.plugin_id(), h, &mut coll),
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
                        let layer_h = unsafe { item.u.layer.layerH };
                        if !layer_h.is_null() {
                            out.push(Layer::with_state(
                                layer_h,
                                HandleState::intern(layer_h as usize, Some(st)),
                            ));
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
    pub fn set_dimensions(&self, ctx: &crate::context::AeContext, w: i32, h: i32) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let ch = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let f = ae
                .comp()
                .AEGP_SetCompDimensions
                .ok_or_else(|| AeError::local("AEGP_SetCompDimensions missing"))?;
            unsafe { check(ae, "AEGP_SetCompDimensions", f(ch, w, h)) }
        })
    }

    /// Set the comp duration.
    pub fn set_duration_secs(&self, ctx: &crate::context::AeContext, secs: f64) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let ch = this.comp_h();
            let st = &this.state;
            st.ensure_alive()?;
            let t = time::seconds_to_time(secs);
            let f = ae
                .comp()
                .AEGP_SetCompDuration
                .ok_or_else(|| AeError::local("AEGP_SetCompDuration missing"))?;
            unsafe { check(ae, "AEGP_SetCompDuration", f(ch, &t)) }
        })
    }
}
