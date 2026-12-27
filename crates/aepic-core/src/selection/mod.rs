//! Read-only, same-session observations of AE's editing target.
//!
//! A sample records agreement between AE's active item and most recently
//! used comp. It cannot establish frontmost viewer or keyboard focus.

use std::sync::Arc;

use crate::context::{project_count, recent_comp};
use crate::{Ae, AeContext, Comp, Layer, Project, Result};
use aepic_sys::AEGP_CompH;

mod watch;
pub use watch::SelectionSubscription;
pub(crate) use watch::SelectionWatch;

/// Evidence available in one main-thread callback. Only `Active` has
/// a layer snapshot. Consumers decide which operations are appropriate.
#[derive(Clone, PartialEq, Eq)]
pub enum EditingTarget {
    /// AE's active item and most recently used comp agree.
    Active(LayerSelection),
    /// AE reports a recent comp without an active comp item.
    Recent(Comp),
    /// No project, or neither an active comp item nor a recent comp.
    None,
    /// Conflicting, incomplete or unavailable evidence.
    Unknown,
}

/// Identity of an active comp and its explicit layer selection.
#[derive(Clone, PartialEq, Eq)]
pub struct LayerSelection {
    comp: Comp,
    layers: Arc<[Layer]>,
    other_items: bool,
}

impl LayerSelection {
    fn new(comp: Comp, mut layers: Vec<Layer>, other_items: bool) -> Self {
        layers.sort_unstable_by_key(Layer::id);
        layers.dedup_by_key(|layer| layer.id());
        Self {
            comp,
            layers: layers.into(),
            other_items,
        }
    }

    /// The composition, including the identity of its open project.
    pub fn comp(&self) -> &Comp {
        &self.comp
    }

    /// Selected layer entries, deduplicated in ID order, independent
    /// of layer names, stacking order or selection order.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// True when the selection also includes any non-layer entries.
    /// Their identities are outside the scope of this observation.
    pub fn contains_other_items(&self) -> bool {
        self.other_items
    }

    fn matching<'a>(&self, current: &'a EditingTarget) -> Option<&'a LayerSelection> {
        match current {
            EditingTarget::Active(fresh) if fresh == self => Some(fresh),
            _ => None,
        }
    }

    /// Read AE again and require the same active target. For a guarded
    /// operation prefer [`Self::with_current`] to avoid a second dispatch.
    pub fn is_current(&self, ctx: &AeContext) -> Result<bool> {
        self.with_current(ctx, |_, _| Ok(())).map(|v| v.is_some())
    }

    /// Re-read AE and run `operation` on the main thread in the same
    /// dispatch only if the observed target still matches. Returns
    /// `Ok(None)` when stale or ambiguous. This is an identity check,
    /// with no rollback and no guarantee across reentrant AE calls.
    ///
    /// ```no_run
    /// use aepic_core::{AeContext, EditingTarget, Result, SelectionSubscription};
    ///
    /// fn refresh(ctx: &AeContext, updates: &SelectionSubscription) -> Result<Option<Vec<String>>> {
    ///     let Some(EditingTarget::Active(shown)) = updates.try_recv()? else {
    ///         return Ok(None);
    ///     };
    ///     shown.with_current(ctx, |main, current| {
    ///         current.layers().iter().map(|layer| layer.name(main)).collect()
    ///     })
    /// }
    /// ```
    pub fn with_current<R, F>(&self, ctx: &AeContext, operation: F) -> Result<Option<R>>
    where
        R: Send + 'static,
        F: FnOnce(&AeContext, &LayerSelection) -> Result<R> + Send + 'static,
    {
        let shown = self.clone();
        let main = ctx.clone();
        ctx.call(move |ae| {
            let Some(h) = shown.comp.resolve_active(ae)? else {
                return Ok(None);
            };
            let Some(current) = read_layers(ae, shown.comp.clone(), h)? else {
                return Ok(None);
            };
            shown.run_if_matching(EditingTarget::Active(current), |fresh| {
                operation(&main, fresh)
            })
        })
    }

    fn run_if_matching<R>(
        &self,
        current: EditingTarget,
        operation: impl FnOnce(&LayerSelection) -> Result<R>,
    ) -> Result<Option<R>> {
        self.matching(&current).map(operation).transpose()
    }
}

/// Classify current signals once, independently of the collection a caller needs.
enum Focus {
    Active(Comp),
    Recent(Comp),
    None,
    Unknown,
}

impl Focus {
    fn classify(active: Option<&Comp>, recent: Option<Comp>) -> Self {
        match (active, recent) {
            (None, None) => Self::None,
            (None, Some(comp)) => Self::Recent(comp),
            (Some(item), Some(comp)) if item == &comp => Self::Active(comp),
            _ => Self::Unknown,
        }
    }

    // The second value is the fresh handle for this callback only.
    fn observe(ae: &Ae) -> Result<(Self, AEGP_CompH)> {
        match project_count(ae)? {
            0 => return Ok((Self::None, std::ptr::null_mut())),
            1 => {}
            _ => return Ok((Self::Unknown, std::ptr::null_mut())),
        }
        let project = Project::foreground(ae)?;
        let active = Comp::active_item(ae, &project)?;
        let h = recent_comp(ae)?;
        let recent = (!h.is_null())
            .then(|| Comp::from_raw(ae, &project, h))
            .transpose()?;
        Ok((Self::classify(active.as_ref(), recent), h))
    }

    fn matches(&self, shown: &Comp, same_handle: impl FnOnce() -> Result<bool>) -> Result<bool> {
        if matches!(self, Self::Active(current) if current == shown) {
            same_handle()
        } else {
            Ok(false)
        }
    }

    fn selection(
        self,
        read: impl FnOnce(Comp) -> Result<Option<LayerSelection>>,
    ) -> Result<EditingTarget> {
        Ok(match self {
            Self::None => EditingTarget::None,
            Self::Recent(comp) => EditingTarget::Recent(comp),
            Self::Active(comp) => read(comp)?.map_or(EditingTarget::Unknown, EditingTarget::Active),
            Self::Unknown => EditingTarget::Unknown,
        })
    }
}

impl Comp {
    /// Resolve the displayed project and comp immediately before an edit.
    /// Only compare live handles within this callback. The caller still has
    /// to check the specific layer, property or key before it may write.
    pub(crate) fn resolve_active(&self, ae: &Ae) -> Result<Option<AEGP_CompH>> {
        let (focus, h) = Focus::observe(ae)?;
        Ok(focus
            .matches(self, || Ok(self.resolve(ae)? == h))?
            .then_some(h))
    }
}

fn read_layers(ae: &Ae, comp: Comp, h: AEGP_CompH) -> Result<Option<LayerSelection>> {
    Ok(comp
        .read_selection(ae, h)?
        .map(|(layers, other)| LayerSelection::new(comp, layers, other)))
}

impl AeContext {
    /// Observe changes on AE's existing idle cycle. The initial sample
    /// arrives on the next idle and multiple changes may coalesce.
    pub fn subscribe_selection(&self) -> Result<SelectionSubscription> {
        self.handle.selection.subscribe()
    }

    pub(crate) fn sample_selection(&self) {
        self.handle.selection.sample(|| self.editing_target());
    }

    /// Read the editing target without changing focus or selection.
    /// Reads only the selection collection when the two comp signals
    /// agree. SDK call failures are returned to the caller.
    pub fn editing_target(&self) -> Result<EditingTarget> {
        self.call(|ae| {
            let (focus, h) = Focus::observe(ae)?;
            focus.selection(|comp| read_layers(ae, comp, h))
        })
    }
}

#[cfg(test)]
mod tests;
