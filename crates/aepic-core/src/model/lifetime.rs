//! Handle lifetime tracking for the safe AEGP model.
//!
//! [`HandleState`] is the validity node every model handle
//! ([`Item`](super::Item), [`Comp`](super::Comp), [`Layer`](super::Layer))
//! carries. It forms a parent chain mirroring containment — an `Item`
//! owns its `Comp`, a `Comp` owns its `Layer`s — so a deletion
//! invalidates the whole subtree:
//!
//! - `Item::delete` / `Layer::delete` kill that handle's node; every
//!   descendant handle fails [`HandleState::ensure_alive`] with a clean
//!   [`AeError`] instead of passing a stale pointer to the SDK.
//! - Clones share the node, so invalidation reaches every copy.
//!
//! # Boundary
//!
//! AEGP exposes no invalidation notification and no validity query, so
//! mutations made outside the safe API — deleting in the AE UI, undo,
//! ExtendScript, or closing the project — cannot be observed. Handles
//! used after such events are best-effort: AE reports errors for most
//! stale accesses but the SDK does not guarantee it. The
//! [`AeContext::call`](crate::AeContext::call) escape hatch is explicitly
//! caller-beware for the same reason. Derive handles from each other
//! (`comp.item()`, `item.as_comp()`, `comp.layers()`) rather than
//! re-resolving, so the invalidation chain stays connected.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{AeError, Result};

/// Validity node shared by a handle and its clones; parent links encode
/// containment so killing a container kills its descendants.
pub(crate) struct HandleState {
    alive: AtomicBool,
    parent: Option<Arc<HandleState>>,
}

impl HandleState {
    /// A root node (no tracked container).
    pub(crate) fn root() -> Arc<Self> {
        Arc::new(HandleState {
            alive: AtomicBool::new(true),
            parent: None,
        })
    }

    /// A node whose lifetime is bounded by `parent`.
    pub(crate) fn child(parent: &Arc<Self>) -> Arc<Self> {
        Arc::new(HandleState {
            alive: AtomicBool::new(true),
            parent: Some(parent.clone()),
        })
    }

    /// The containing object's node, if any.
    pub(crate) fn parent(&self) -> Option<&Arc<Self>> {
        self.parent.as_ref()
    }

    /// Fails when this node or any ancestor was killed.
    pub(crate) fn ensure_alive(&self) -> Result<()> {
        let mut node = Some(self);
        while let Some(n) = node {
            if !n.alive.load(Ordering::Acquire) {
                return Err(AeError::local(
                    "AEGP handle is no longer valid (its object was deleted)",
                ));
            }
            node = n.parent.as_deref();
        }
        Ok(())
    }

    /// Mark this node dead; descendants fail `ensure_alive` through the
    /// parent chain. Idempotent.
    pub(crate) fn kill(&self) {
        self.alive.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kill_propagates_to_descendants_only() {
        let item = HandleState::root();
        let comp = HandleState::child(&item);
        let layer = HandleState::child(&comp);
        let sibling = HandleState::child(&comp);

        comp.kill();
        assert!(layer.ensure_alive().is_err());
        assert!(sibling.ensure_alive().is_err());
        assert!(item.ensure_alive().is_ok(), "parent must survive");
    }

    #[test]
    fn kill_is_idempotent_and_clones_share_state() {
        let state = HandleState::root();
        let alias = state.clone();
        state.kill();
        state.kill();
        assert!(alias.ensure_alive().is_err());
    }
}
