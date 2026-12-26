//! Project / item / composition handles and their safe operations.
//!
//! Handles are **identity tokens, not pointers**: `Project` stores its
//! project index and file path, `Item`/`Comp` store the item's stable
//! `AEGP_GetItemID` value, and `Layer` stores its stable
//! `AEGP_GetLayerID` value inside its comp. No `AEGP_*H` pointer is ever
//! cached across dispatches — every method re-resolves fresh handles on
//! the AE main thread inside [`AeContext::call`], matching the SDK's
//! guidance that handles must not be cached across callbacks (see the
//! SDK Guide's "Data Types" section).
//!
//! Re-resolution makes deletion safe on every path, not only deletes
//! performed through the safe API: a layer deleted in the AE UI, via
//! undo, or via ExtendScript simply fails to resolve and yields a clean
//! [`AeError`] — a stale pointer is never passed to the SDK. Undo can
//! restore a deleted object with the same ID. The project and item
//! identity hints must still agree before the handle can be used.
//!
//! AEGP exposes no unique project instance ID. Compare the project and
//! root folder address hints even for saved projects, since reopening a
//! path can reuse item IDs. These hints are never dereferenced. Full
//! address reuse remains indistinguishable from the original project.

use aepic_sys::*;

use super::time;
use crate::ae::Ae;
use crate::context::check;
use crate::error::{AeError, Result};
use crate::mem::{MemHandle, Utf16Z};
use crate::model::layer::Layer;

/// Heuristic anchor for open projects. Pointer *values* captured at
/// acquisition and compared on resolve — never dereferenced, so they
/// carry no stale-pointer risk. `AEGP_ProjectH` alone is insufficient
/// (AE recycles the slot across `AEGP_NewProject`); the root folder's
/// `AEGP_ItemH` is a fresh per-project allocation that stays stable
/// while the project is open.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ProjectAnchor {
    proj_ptr: usize,
    root_ptr: usize,
}

/// Identity of an open project: its index plus a snapshot of its file
/// path (empty for unsaved projects) and compare-only lifetime hints.
/// Equality is for in-process observations, never persisted identity.
#[derive(Clone, PartialEq, Eq)]
pub struct Project {
    index: i32,
    path: std::sync::Arc<str>,
    anchor: ProjectAnchor,
}

/// How an [`Item`] re-resolves to an `AEGP_ItemH`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemKey {
    /// The project's root folder — resolved directly via
    /// `AEGP_GetProjectRootFolder`.
    RootFolder,
    /// `AEGP_GetItemID` value plus the `AEGP_ItemH` pointer observed at
    /// acquisition. The pointer is a compare-only hint: for untitled
    /// projects it distinguishes a recycled item-ID slot after a
    /// project switch; it is never dereferenced.
    Id { id: A_long, ptr: Option<usize> },
}

/// A project item (comp, footage, folder, ...). Identity is the item's
/// stable `AEGP_GetItemID`; the raw `AEGP_ItemH` exists only inside a
/// single dispatched call.
#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    project: Project,
    key: ItemKey,
}

/// A composition. A comp *is* a project item, so its identity is that
/// item's `AEGP_GetItemID` — stored as the backing [`Item`].
#[derive(Clone, PartialEq, Eq)]
pub struct Comp {
    item: Item,
}

#[cfg(test)]
pub(crate) fn test_comp(path: &str, root_ptr: usize, id: i32) -> Comp {
    let project = Project {
        index: 0,
        path: path.into(),
        anchor: ProjectAnchor {
            proj_ptr: 1,
            root_ptr,
        },
    };
    Comp {
        item: Item {
            project,
            key: ItemKey::Id {
                id,
                ptr: path.is_empty().then_some(100),
            },
        },
    }
}

/// Item kind as reported by `AEGP_GetItemType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    None,
    Folder,
    Comp,
    Footage,
    Other(i16),
}

fn missing(what: &str) -> AeError {
    AeError::local(format!("{what} missing"))
}

/// Read a project's file path (`""` when unsaved).
pub(crate) fn project_path(ae: &Ae, project_h: AEGP_ProjectH) -> Result<String> {
    let mut path_h: AEGP_MemHandle = std::ptr::null_mut();
    let f = ae
        .proj()
        .AEGP_GetProjectPath
        .ok_or_else(|| missing("AEGP_GetProjectPath"))?;
    unsafe { check(ae, "AEGP_GetProjectPath", f(project_h, &mut path_h))? };
    unsafe { MemHandle::new(ae, path_h) }.read_utf16(ae)
}

/// Root folder's `AEGP_ItemH` as an opaque pointer value (never
/// dereferenced — compare-only identity hint).
fn root_folder_ptr(ae: &Ae, project_h: AEGP_ProjectH) -> Result<usize> {
    let mut h = std::ptr::null_mut();
    let f = ae
        .proj()
        .AEGP_GetProjectRootFolder
        .ok_or_else(|| missing("AEGP_GetProjectRootFolder"))?;
    unsafe { check(ae, "AEGP_GetProjectRootFolder", f(project_h, &mut h))? };
    if h.is_null() {
        return Err(AeError::local("project has no root folder"));
    }
    Ok(h as usize)
}

impl Project {
    /// Capture the live project at `index`, including its root folder hint.
    pub(crate) fn new(ae: &Ae, index: i32, h: AEGP_ProjectH, path: String) -> Result<Project> {
        Ok(Project {
            index,
            path: path.into(),
            anchor: ProjectAnchor {
                proj_ptr: h as usize,
                root_ptr: root_folder_ptr(ae, h)?,
            },
        })
    }

    /// Re-resolve with the same project and root folder hints. A project
    /// already saved at acquisition must also have the same path.
    pub(crate) fn resolve(&self, ae: &Ae) -> Result<AEGP_ProjectH> {
        let mut h = std::ptr::null_mut();
        let f = ae
            .proj()
            .AEGP_GetProjectByIndex
            .ok_or_else(|| missing("AEGP_GetProjectByIndex"))?;
        unsafe { check(ae, "AEGP_GetProjectByIndex", f(self.index, &mut h))? };
        if h.is_null() {
            return Err(AeError::local("project is no longer open"));
        }
        if h as usize != self.anchor.proj_ptr
            || root_folder_ptr(ae, h)? != self.anchor.root_ptr
            || (!self.path.is_empty() && project_path(ae, h)? != self.path.as_ref())
        {
            return Err(AeError::local(
                "project was replaced by a different project",
            ));
        }
        Ok(h)
    }

    /// The front project (index 0) with its live path — used when an
    /// operation has no explicit `Project` (e.g. `active_comp`). AE
    /// currently runs a single-project model.
    pub(crate) fn foreground(ae: &Ae) -> Result<Project> {
        let mut h = std::ptr::null_mut();
        let f = ae
            .proj()
            .AEGP_GetProjectByIndex
            .ok_or_else(|| missing("AEGP_GetProjectByIndex"))?;
        unsafe { check(ae, "AEGP_GetProjectByIndex", f(0, &mut h))? };
        if h.is_null() {
            return Err(AeError::local("no project is open"));
        }
        Project::new(ae, 0, h, project_path(ae, h)?)
    }

    /// Root folder item of the project (identity token; resolution is a
    /// direct `AEGP_GetProjectRootFolder` call).
    pub(crate) fn root_folder(&self) -> Item {
        Item {
            project: self.clone(),
            key: ItemKey::RootFolder,
        }
    }

    /// Top-level project items (comps, footage, folders — folder
    /// contents appear in the flat stream too).
    pub(crate) fn items(&self, ae: &Ae) -> Result<Vec<Item>> {
        let proj_h = self.resolve(ae)?;
        let mut out = Vec::new();
        let mut cur: AEGP_ItemH = std::ptr::null_mut();
        let first = ae
            .item()
            .AEGP_GetFirstProjItem
            .ok_or_else(|| missing("AEGP_GetFirstProjItem"))?;
        unsafe { check(ae, "AEGP_GetFirstProjItem", first(proj_h, &mut cur))? };
        while !cur.is_null() {
            out.push(Item::from_raw(ae, self, cur)?);
            let mut next: AEGP_ItemH = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetNextProjItem
                .ok_or_else(|| missing("AEGP_GetNextProjItem"))?;
            unsafe { check(ae, "AEGP_GetNextProjItem", f(proj_h, cur, &mut next))? };
            cur = next;
        }
        Ok(out)
    }

    /// Project name (UTF-8, best effort).
    pub fn name(&self, ctx: &crate::context::AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut buf = [0i8; 256];
            let f = ae
                .proj()
                .AEGP_GetProjectName
                .ok_or_else(|| missing("AEGP_GetProjectName"))?;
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
}

impl Item {
    /// Wrap a live `AEGP_ItemH`, capturing its stable item ID.
    pub(crate) fn from_raw(ae: &Ae, project: &Project, item_h: AEGP_ItemH) -> Result<Item> {
        let mut id: A_long = 0;
        let f = ae
            .item()
            .AEGP_GetItemID
            .ok_or_else(|| missing("AEGP_GetItemID"))?;
        unsafe { check(ae, "AEGP_GetItemID", f(item_h, &mut id))? };
        Ok(Item {
            project: project.clone(),
            key: ItemKey::Id {
                id,
                ptr: project.path.is_empty().then_some(item_h as usize),
            },
        })
    }

    /// Re-resolve the item handle by scanning the project's flat item
    /// stream for a matching `AEGP_GetItemID`.
    pub(crate) fn resolve(&self, ae: &Ae) -> Result<AEGP_ItemH> {
        let proj_h = self.project.resolve(ae)?;
        if let ItemKey::RootFolder = self.key {
            let mut h = std::ptr::null_mut();
            let f = ae
                .proj()
                .AEGP_GetProjectRootFolder
                .ok_or_else(|| missing("AEGP_GetProjectRootFolder"))?;
            unsafe { check(ae, "AEGP_GetProjectRootFolder", f(proj_h, &mut h))? };
            if h.is_null() {
                return Err(AeError::local("project has no root folder"));
            }
            return Ok(h);
        }
        let ItemKey::Id {
            id: want,
            ptr: want_ptr,
        } = self.key
        else {
            unreachable!()
        };
        // Untitled projects have no path identity; item IDs restart per
        // project, so a matching ID alone can belong to a different
        // project. The acquisition-time pointer hint (compare-only)
        // rejects that rebind.
        let mut cur: AEGP_ItemH = std::ptr::null_mut();
        let first = ae
            .item()
            .AEGP_GetFirstProjItem
            .ok_or_else(|| missing("AEGP_GetFirstProjItem"))?;
        unsafe { check(ae, "AEGP_GetFirstProjItem", first(proj_h, &mut cur))? };
        while !cur.is_null() {
            let mut id: A_long = 0;
            let get_id = ae
                .item()
                .AEGP_GetItemID
                .ok_or_else(|| missing("AEGP_GetItemID"))?;
            unsafe { check(ae, "AEGP_GetItemID", get_id(cur, &mut id))? };
            if id == want {
                if want_ptr.is_some_and(|hint| cur as usize != hint) {
                    return Err(AeError::local("project item no longer exists"));
                }
                return Ok(cur);
            }
            let mut next: AEGP_ItemH = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetNextProjItem
                .ok_or_else(|| missing("AEGP_GetNextProjItem"))?;
            unsafe { check(ae, "AEGP_GetNextProjItem", f(proj_h, cur, &mut next))? };
            cur = next;
        }
        Err(AeError::local("project item no longer exists"))
    }

    /// Item kind.
    pub fn kind(&self, ctx: &crate::context::AeContext) -> Result<ItemKind> {
        let this = self.clone();
        ctx.call(move |ae| Self::kind_from_raw(ae, this.resolve(ae)?))
    }

    fn kind_from_raw(ae: &Ae, h: AEGP_ItemH) -> Result<ItemKind> {
        let mut t: AEGP_ItemType = 0;
        let f = ae
            .item()
            .AEGP_GetItemType
            .ok_or_else(|| missing("AEGP_GetItemType"))?;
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
    }

    /// Display name.
    pub fn name(&self, ctx: &crate::context::AeContext) -> Result<String> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut name_h: AEGP_MemHandle = std::ptr::null_mut();
            let f = ae
                .item()
                .AEGP_GetItemName
                .ok_or_else(|| missing("AEGP_GetItemName"))?;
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
            let h = this.resolve(ae)?;
            let z = Utf16Z::new(&name);
            let f = ae
                .item()
                .AEGP_SetItemName
                .ok_or_else(|| missing("AEGP_SetItemName"))?;
            unsafe { check(ae, "AEGP_SetItemName", f(h, z.as_ptr())) }
        })
    }

    /// Select or deselect the item in the project panel.
    pub fn select(&self, ctx: &crate::context::AeContext, select: bool) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let f = ae
                .item()
                .AEGP_SelectItem
                .ok_or_else(|| missing("AEGP_SelectItem"))?;
            unsafe { check(ae, "AEGP_SelectItem", f(h, select as A_Boolean, 0)) }
        })
    }

    /// Whether the item is currently selected.
    pub fn is_selected(&self, ctx: &crate::context::AeContext) -> Result<bool> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut sel: A_Boolean = 0;
            let f = ae
                .item()
                .AEGP_IsItemSelected
                .ok_or_else(|| missing("AEGP_IsItemSelected"))?;
            unsafe { check(ae, "AEGP_IsItemSelected", f(h, &mut sel))? };
            Ok(sel != 0)
        })
    }

    /// Interpret the item as a composition. Fails for non-comp items;
    /// the returned `Comp` shares this item's identity.
    pub fn as_comp(&self, ctx: &crate::context::AeContext) -> Result<Comp> {
        if let ItemKey::RootFolder = self.key {
            return Err(AeError::local("the root folder is not a composition"));
        }
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut comp_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_GetCompFromItem
                .ok_or_else(|| missing("AEGP_GetCompFromItem"))?;
            unsafe { check(ae, "AEGP_GetCompFromItem", f(h, &mut comp_h))? };
            if comp_h.is_null() {
                return Err(AeError::local("item is not a composition"));
            }
            Ok(Comp { item: this })
        })
    }

    /// Duration in seconds (`None` for items without a duration).
    pub fn duration_secs(&self, ctx: &crate::context::AeContext) -> Result<Option<f64>> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let mut t = A_Time { value: 0, scale: 0 };
            let f = ae
                .item()
                .AEGP_GetItemDuration
                .ok_or_else(|| missing("AEGP_GetItemDuration"))?;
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
            let h = this.resolve(ae)?;
            let mut w: i32 = 0;
            let mut h_dim: i32 = 0;
            let f = ae
                .item()
                .AEGP_GetItemDimensions
                .ok_or_else(|| missing("AEGP_GetItemDimensions"))?;
            unsafe { check(ae, "AEGP_GetItemDimensions", f(h, &mut w, &mut h_dim))? };
            Ok((w, h_dim))
        })
    }

    /// Delete the item. Afterwards every handle derived from it (comps,
    /// layers) fails resolution with a clean error — including handles
    /// created before the delete, on any thread.
    pub fn delete(&self, ctx: &crate::context::AeContext) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let h = this.resolve(ae)?;
            let f = ae
                .item()
                .AEGP_DeleteItem
                .ok_or_else(|| missing("AEGP_DeleteItem"))?;
            unsafe { check(ae, "AEGP_DeleteItem", f(h)) }
        })
    }
}

impl Comp {
    /// The open project observed with this comp. No AE call is made.
    pub fn project(&self) -> &Project {
        &self.item.project
    }

    /// Read only the active project item if it is a composition.
    pub(crate) fn active_item(ae: &Ae, project: &Project) -> Result<Option<Comp>> {
        let mut item_h = std::ptr::null_mut();
        let active = ae
            .item()
            .AEGP_GetActiveItem
            .ok_or_else(|| missing("AEGP_GetActiveItem"))?;
        unsafe { check(ae, "AEGP_GetActiveItem", active(&mut item_h))? };
        if item_h.is_null() {
            return Ok(None);
        }
        if Item::kind_from_raw(ae, item_h)? != ItemKind::Comp {
            return Ok(None);
        }
        Ok(Some(Comp {
            item: Item::from_raw(ae, project, item_h)?,
        }))
    }

    /// Wrap a live `AEGP_CompH`, capturing its item's stable ID.
    pub(crate) fn from_raw(ae: &Ae, project: &Project, comp_h: AEGP_CompH) -> Result<Comp> {
        let mut item_h = std::ptr::null_mut();
        let f = ae
            .comp()
            .AEGP_GetItemFromComp
            .ok_or_else(|| missing("AEGP_GetItemFromComp"))?;
        unsafe { check(ae, "AEGP_GetItemFromComp", f(comp_h, &mut item_h))? };
        if item_h.is_null() {
            return Err(AeError::local("comp has no item"));
        }
        Ok(Comp {
            item: Item::from_raw(ae, project, item_h)?,
        })
    }

    /// Re-resolve the comp handle through its item identity.
    pub(crate) fn resolve(&self, ae: &Ae) -> Result<AEGP_CompH> {
        let item_h = self.item.resolve(ae)?;
        let mut comp_h = std::ptr::null_mut();
        let f = ae
            .comp()
            .AEGP_GetCompFromItem
            .ok_or_else(|| missing("AEGP_GetCompFromItem"))?;
        unsafe { check(ae, "AEGP_GetCompFromItem", f(item_h, &mut comp_h))? };
        if comp_h.is_null() {
            return Err(AeError::local("item is not a composition"));
        }
        Ok(comp_h)
    }

    /// The item this comp belongs to (same identity; no dispatch
    /// needed).
    pub fn item(&self, _ctx: &crate::context::AeContext) -> Result<Item> {
        Ok(self.item.clone())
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
            let h = this.resolve(ae)?;
            let mut fps: f64 = 0.0;
            let f = ae
                .comp()
                .AEGP_GetCompFramerate
                .ok_or_else(|| missing("AEGP_GetCompFramerate"))?;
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
            let h = this.resolve(ae)?;
            let mut n: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| missing("AEGP_GetCompNumLayers"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", f(h, &mut n))? };
            Ok(n)
        })
    }

    /// All layers in SDK order: index 0 is the topmost layer
    /// (`AEGP_GetCompLayerByIndex` semantics), down to the bottom layer.
    pub(crate) fn layers(&self, ae: &Ae) -> Result<Vec<Layer>> {
        let comp_h = self.resolve(ae)?;
        let n = {
            let mut n: i32 = 0;
            let f = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| missing("AEGP_GetCompNumLayers"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", f(comp_h, &mut n))? };
            n
        };
        let mut out = Vec::with_capacity(n.max(0) as usize);
        for i in 0..n {
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetCompLayerByIndex
                .ok_or_else(|| missing("AEGP_GetCompLayerByIndex"))?;
            unsafe { check(ae, "AEGP_GetCompLayerByIndex", f(comp_h, i, &mut h))? };
            if !h.is_null() {
                out.push(Layer::from_raw(ae, self, h)?);
            }
        }
        Ok(out)
    }

    /// Layer at 0-based `index` (SDK order: 0 = topmost layer, matching
    /// `AEGP_GetCompLayerByIndex`). Out-of-range indices are rejected
    /// before the FFI call — AE reports out-of-range layer indices via
    /// its plugin verification path, which raises a modal dialog.
    pub fn layer(&self, ctx: &crate::context::AeContext, index: i32) -> Result<Layer> {
        let this = self.clone();
        ctx.call(move |ae| {
            let comp_h = this.resolve(ae)?;
            let mut n: i32 = 0;
            let num = ae
                .layer()
                .AEGP_GetCompNumLayers
                .ok_or_else(|| missing("AEGP_GetCompNumLayers"))?;
            unsafe { check(ae, "AEGP_GetCompNumLayers", num(comp_h, &mut n))? };
            if index < 0 || index >= n {
                return Err(AeError::local(format!(
                    "layer index {index} out of range (comp has {n} layers)"
                )));
            }
            let mut layer_h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetCompLayerByIndex
                .ok_or_else(|| missing("AEGP_GetCompLayerByIndex"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetCompLayerByIndex",
                    f(comp_h, index, &mut layer_h),
                )?
            };
            if layer_h.is_null() {
                return Err(AeError::local(format!("no layer at index {index}")));
            }
            Layer::from_raw(ae, &this, layer_h)
        })
    }

    /// Currently active layer in this comp's timeline, if any.
    ///
    /// `AEGP_GetActiveLayer` is comp-agnostic (it reports the front-most
    /// comp's active layer), so the result is verified against this
    /// comp's item ID via `AEGP_GetLayerParentComp`; a layer belonging
    /// to another comp yields `None` rather than a wrong binding.
    pub fn active_layer(&self, ctx: &crate::context::AeContext) -> Result<Option<Layer>> {
        let this = self.clone();
        ctx.call(move |ae| {
            this.resolve(ae)?;
            let mut h = std::ptr::null_mut();
            let f = ae
                .layer()
                .AEGP_GetActiveLayer
                .ok_or_else(|| missing("AEGP_GetActiveLayer"))?;
            unsafe { check(ae, "AEGP_GetActiveLayer", f(&mut h))? };
            if h.is_null() {
                return Ok(None);
            }
            let ItemKey::Id { id: want_item, .. } = this.item.key else {
                return Ok(None);
            };
            let mut parent_comp = std::ptr::null_mut();
            let get_pc = ae
                .layer()
                .AEGP_GetLayerParentComp
                .ok_or_else(|| missing("AEGP_GetLayerParentComp"))?;
            unsafe { check(ae, "AEGP_GetLayerParentComp", get_pc(h, &mut parent_comp))? };
            if parent_comp.is_null() {
                return Ok(None);
            }
            let mut item_h = std::ptr::null_mut();
            let get_item = ae
                .comp()
                .AEGP_GetItemFromComp
                .ok_or_else(|| missing("AEGP_GetItemFromComp"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetItemFromComp",
                    get_item(parent_comp, &mut item_h),
                )?
            };
            if item_h.is_null() {
                return Ok(None);
            }
            let mut item_id: A_long = 0;
            let get_id = ae
                .item()
                .AEGP_GetItemID
                .ok_or_else(|| missing("AEGP_GetItemID"))?;
            unsafe { check(ae, "AEGP_GetItemID", get_id(item_h, &mut item_id))? };
            if item_id != want_item {
                return Ok(None);
            }
            Layer::from_raw(ae, &this, h).map(Some)
        })
    }

    /// Create a null layer in this comp.
    pub fn create_null(&self, ctx: &crate::context::AeContext, name: &str) -> Result<Layer> {
        let name = name.to_string();
        let this = self.clone();
        ctx.call(move |ae| {
            let comp_h = this.resolve(ae)?;
            let z = Utf16Z::new(&name);
            let mut layer_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_CreateNullInComp
                .ok_or_else(|| missing("AEGP_CreateNullInComp"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_CreateNullInComp",
                    f(z.as_ptr(), comp_h, std::ptr::null(), &mut layer_h),
                )?
            };
            if layer_h.is_null() {
                return Err(AeError::local("AEGP_CreateNullInComp returned null"));
            }
            Layer::from_raw(ae, &this, layer_h)
        })
    }

    /// Layers currently selected in this comp's timeline.
    ///
    /// Uses `AEGP_GetNewCollectionFromCompSelection`; the collection is
    /// disposed before returning. Non-layer items are skipped.
    pub fn selected_layers(&self, ctx: &crate::context::AeContext) -> Result<Vec<Layer>> {
        let this = self.clone();
        ctx.call(move |ae| {
            let comp_h = this.resolve(ae)?;
            Ok(this
                .read_selection(ae, comp_h)?
                .map(|(layers, _)| layers)
                .unwrap_or_default())
        })
    }

    /// Preserve absence separately from an empty collection. Only explicit layer
    /// entries count; a selected stream does not imply its parent is selected.
    pub(crate) fn read_selection(
        &self,
        ae: &Ae,
        comp_h: AEGP_CompH,
    ) -> Result<Option<(Vec<Layer>, bool)>> {
        let dispose = ae
            .collection()
            .AEGP_DisposeCollection
            .ok_or_else(|| missing("AEGP_DisposeCollection"))?;
        let mut coll: AEGP_Collection2H = std::ptr::null_mut();
        let get = ae
            .comp()
            .AEGP_GetNewCollectionFromCompSelection
            .ok_or_else(|| missing("AEGP_GetNewCollectionFromCompSelection"))?;
        unsafe {
            check(
                ae,
                "AEGP_GetNewCollectionFromCompSelection",
                get(ae.plugin_id(), comp_h, &mut coll),
            )?
        };
        if coll.is_null() {
            return Ok(None);
        }
        let result = (|| {
            let suite = ae.collection();
            let num_items = suite
                .AEGP_GetCollectionNumItems
                .ok_or_else(|| missing("AEGP_GetCollectionNumItems"))?;
            let get_item = suite
                .AEGP_GetCollectionItemByIndex
                .ok_or_else(|| missing("AEGP_GetCollectionItemByIndex"))?;
            let mut count: A_u_long = 0;
            unsafe {
                check(
                    ae,
                    "AEGP_GetCollectionNumItems",
                    num_items(coll, &mut count),
                )?
            };
            let mut out = Vec::with_capacity(count.min(4096) as usize);
            let mut mixed = false;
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
                    if layer_h.is_null() {
                        return Err(AeError::local("selection contains a null layer"));
                    }
                    out.push(Layer::from_raw(ae, self, layer_h)?);
                } else {
                    mixed = true;
                }
            }
            Ok(Some((out, mixed)))
        })();
        unsafe { check(ae, "AEGP_DisposeCollection", dispose(coll))? };
        result
    }

    /// Replace this comp's layer selection with `layers`.
    ///
    /// Uses `AEGP_NewCollection` + `AEGP_CollectionPushBack` +
    /// `AEGP_SetSelection` (CompSuite13 / CollectionSuite2). Every layer
    /// is re-resolved fresh on the AE main thread, and layers belonging
    /// to a different comp are rejected before any SDK mutation. The
    /// collection is disposed after `AEGP_SetSelection`, which does not
    /// adopt it.
    pub fn set_selected_layers(
        &self,
        ctx: &crate::context::AeContext,
        layers: &[Layer],
    ) -> Result<()> {
        let this = self.clone();
        let layers = layers.to_vec();
        ctx.call(move |ae| {
            let comp_h = this.resolve(ae)?;
            for l in &layers {
                if l.comp != this {
                    return Err(AeError::local("layer belongs to a different comp"));
                }
            }
            let suite = ae.collection();
            let new = suite
                .AEGP_NewCollection
                .ok_or_else(|| missing("AEGP_NewCollection"))?;
            let mut coll: AEGP_Collection2H = std::ptr::null_mut();
            unsafe { check(ae, "AEGP_NewCollection", new(ae.plugin_id(), &mut coll))? };
            if coll.is_null() {
                return Err(AeError::local("AEGP_NewCollection returned null"));
            }
            let result = (|| {
                let push = suite
                    .AEGP_CollectionPushBack
                    .ok_or_else(|| missing("AEGP_CollectionPushBack"))?;
                for l in &layers {
                    let layer_h = l.resolve(ae)?;
                    let mut item: AEGP_CollectionItemV2 = unsafe { std::mem::zeroed() };
                    item.type_ = AEGP_CollectionItemType_LAYER as i8;
                    item.u.layer.layerH = layer_h;
                    item.stream_refH = std::ptr::null_mut();
                    unsafe {
                        check(ae, "AEGP_CollectionPushBack", push(coll, &item))?;
                    }
                }
                let set = ae
                    .comp()
                    .AEGP_SetSelection
                    .ok_or_else(|| missing("AEGP_SetSelection"))?;
                unsafe { check(ae, "AEGP_SetSelection", set(comp_h, coll)) }
            })();
            let dispose = suite
                .AEGP_DisposeCollection
                .ok_or_else(|| missing("AEGP_DisposeCollection"));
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
            let ch = this.resolve(ae)?;
            let f = ae
                .comp()
                .AEGP_SetCompDimensions
                .ok_or_else(|| missing("AEGP_SetCompDimensions"))?;
            unsafe { check(ae, "AEGP_SetCompDimensions", f(ch, w, h)) }
        })
    }

    /// Set the comp duration.
    pub fn set_duration_secs(&self, ctx: &crate::context::AeContext, secs: f64) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let ch = this.resolve(ae)?;
            let t = time::seconds_to_time(secs);
            let f = ae
                .comp()
                .AEGP_SetCompDuration
                .ok_or_else(|| missing("AEGP_SetCompDuration"))?;
            unsafe { check(ae, "AEGP_SetCompDuration", f(ch, &t)) }
        })
    }
}
