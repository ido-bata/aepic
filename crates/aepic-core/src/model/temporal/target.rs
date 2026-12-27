//! Write preconditions independent of any selection subscription. Compare the
//! same evidence as the layer selection contract, then check the exact key.

use super::{selection, Entry, TimelineItem};
use crate::{Ae, AeError, Layer, Property, Result};
use aepic_sys::AEGP_CompH;
use std::collections::BTreeSet;
use std::sync::Arc;

// Layer already carries the project and item identity. Multiple projects
// at read time must never grant authority if just one remains at commit.
pub(super) fn edit_comp<T>(
    single_project: bool,
    resolve: impl FnOnce() -> Result<Option<T>>,
) -> Result<T> {
    if !single_project {
        return Err(AeError::local("cannot identify a single open project"));
    }
    resolve()?.ok_or_else(|| AeError::local("active item, recent composition or project changed"))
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
        comp: AEGP_CompH,
        layer: &Layer,
        property: Property,
        index: i32,
    ) -> Result<()> {
        let mut current = BTreeSet::new();
        let mut found = false;
        selection(ae, comp, |entry| {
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
    fn ambiguous_capture_or_unconfirmed_comp_disallows_an_edit() {
        assert!(edit_comp::<i32>(false, || panic!("ambiguous capture")).is_err());
        assert!(edit_comp::<i32>(true, || Ok(None)).is_err());
        assert!(edit_comp::<i32>(true, || Err(AeError::local("SDK failed"))).is_err());
        assert_eq!(edit_comp(true, || Ok(Some(7))).unwrap(), 7);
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
