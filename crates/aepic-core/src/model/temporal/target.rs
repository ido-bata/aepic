//! Write preconditions independent of any selection subscription. Compare the
//! same evidence as the layer selection contract, then check the exact key.

use super::{require, selection, Entry, TimelineItem};
use crate::context::check;
use crate::{Ae, AeError, Comp, Layer, Property, Result};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Compare-only hints. Neither address is ever dereferenced after dispatch.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ProjectHint {
    project: usize,
    root: usize,
}

impl ProjectHint {
    pub(super) fn capture(ae: &Ae) -> Result<Option<Self>> {
        let projects = ae.proj();
        let count = require(projects.AEGP_GetNumProjects, "AEGP_GetNumProjects")?;
        let mut size = 0;
        // SAFETY: the SDK writes one integer on the main thread.
        unsafe {
            check(ae, "AEGP_GetNumProjects", count(&mut size))?;
        }
        if size != 1 {
            return Ok(None);
        }
        let get = require(projects.AEGP_GetProjectByIndex, "AEGP_GetProjectByIndex")?;
        let folder = require(
            projects.AEGP_GetProjectRootFolder,
            "AEGP_GetProjectRootFolder",
        )?;
        let mut project = std::ptr::null_mut();
        let mut root = std::ptr::null_mut();
        // SAFETY: index 0 is the only open project. Never pass a null project
        // to the folder getter or treat a missing identity as a match.
        unsafe {
            check(ae, "AEGP_GetProjectByIndex", get(0, &mut project))?;
            if project.is_null() {
                return Ok(None);
            }
            check(ae, "AEGP_GetProjectRootFolder", folder(project, &mut root))?;
        }
        Ok((!root.is_null()).then_some(Self {
            project: project as usize,
            root: root as usize,
        }))
    }

    fn agrees(self, current: Option<Self>, active: bool, recent: bool) -> bool {
        Some(self) == current && active && recent
    }

    pub(super) fn confirm(self, ae: &Ae, comp: &Comp) -> Result<()> {
        let current = Self::capture(ae)?;
        let requested = comp.resolve(ae)?;
        let active = require(ae.item().AEGP_GetActiveItem, "AEGP_GetActiveItem")?;
        let recent = require(
            ae.comp().AEGP_GetMostRecentlyUsedComp,
            "AEGP_GetMostRecentlyUsedComp",
        )?;
        let get_item = require(ae.comp().AEGP_GetItemFromComp, "AEGP_GetItemFromComp")?;
        let mut active_item = std::ptr::null_mut();
        let mut recent_comp = std::ptr::null_mut();
        let mut item = std::ptr::null_mut();
        // SAFETY: only freshly resolved handles are compared inside this dispatch.
        unsafe {
            check(ae, "AEGP_GetActiveItem", active(&mut active_item))?;
            check(ae, "AEGP_GetMostRecentlyUsedComp", recent(&mut recent_comp))?;
            check(ae, "AEGP_GetItemFromComp", get_item(requested, &mut item))?;
        }
        if !self.agrees(
            current,
            !item.is_null() && item == active_item,
            requested == recent_comp,
        ) {
            return Err(AeError::local(
                "active item, recent composition or project changed",
            ));
        }
        Ok(())
    }
}

/// A selected key additionally requires the same set of explicit layer entries.
/// Other selected keys never confer authority to edit this one.
#[derive(Clone)]
pub(super) struct SelectedLayers(Arc<BTreeSet<i32>>);

impl SelectedLayers {
    pub(super) fn bind(items: &mut [TimelineItem]) {
        let selected = Self(Arc::new(
            items
                .iter()
                .filter_map(|item| match item {
                    TimelineItem::Layer(layer) => Some(layer.layer_id),
                    _ => None,
                })
                .collect(),
        ));
        for item in items {
            if let TimelineItem::Keyframe(key) = item {
                key.selected = Some(selected.clone());
            }
        }
    }

    pub(super) fn confirm(
        &self,
        ae: &Ae,
        layer: &Layer,
        property: Property,
        index: i32,
    ) -> Result<()> {
        let mut current = BTreeSet::new();
        let mut found = false;
        selection(ae, &layer.comp, |entry| {
            match entry {
                Entry::Layer(raw) => {
                    current.insert(Layer::from_raw(ae, &layer.comp, raw)?.layer_id);
                }
                Entry::Stream(raw, which, Some(key)) if which == property && key == index => {
                    found |= Layer::from_raw(ae, &layer.comp, raw)?.layer_id == layer.layer_id;
                }
                _ => {}
            }
            Ok(())
        })?;
        self.check(&current, found)
    }

    fn check(&self, current: &BTreeSet<i32>, found: bool) -> Result<()> {
        if current != self.0.as_ref() || !found {
            return Err(AeError::local("selected layers or keyframe changed"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_recent_alone_nor_recycled_project_ids_authorize_editing() {
        let shown = ProjectHint {
            project: 1,
            root: 2,
        };
        let reopened = ProjectHint {
            project: 1,
            root: 3,
        };
        assert!(shown.agrees(Some(shown), true, true));
        assert!(!shown.agrees(Some(shown), false, true));
        assert!(!shown.agrees(Some(shown), true, false));
        assert!(!shown.agrees(Some(reopened), true, true));
        assert!(!shown.agrees(None, true, true));
    }

    #[test]
    fn same_key_requires_the_same_layer_set_but_not_its_order() {
        let shown = SelectedLayers(Arc::new([3, 1].into()));
        assert!(shown.check(&[1, 3].into(), true).is_ok());
        assert!(shown.check(&[1, 3].into(), false).is_err());
        assert!(shown.check(&[3].into(), true).is_err());
        assert!(shown.check(&[2, 3].into(), true).is_err());
    }
}
