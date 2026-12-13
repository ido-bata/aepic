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
//! AEGP exposes no invalidation notification, no validity query, and no
//! reverse lookup from a stable ID back to a handle (`AEGP_GetItemID`
//! exists but there is no `AEGP_GetItemFromItemID`; layers have no
//! stable ID at all — indices shift on mutation). The alternatives were
//! weighed against this:
//!
//! - *Persistent-ID re-resolution* — infeasible: no re-resolution API,
//!   and layer identity is not expressible.
//! - *Scoped borrow* (handles die at each dispatch boundary) — rejects
//!   the normal plugin pattern of holding `Project`/`Comp` handles
//!   across idle callbacks.
//! - *Containment invalidation + pointer interning* (this design) —
//!   every delete performed through the safe API kills the object's
//!   node before any descendant handle can reach the SDK.
//!
//! Mutations outside the safe API — deleting in the AE UI, undo,
//! ExtendScript, closing the project — cannot be observed by any AEGP
//! design. Using a handle after such an event is outside the safe
//! contract (caller-beware, same class as
//! [`AeContext::call`](crate::AeContext::call)).
//!
//! Nodes are interned by raw handle pointer ([`HandleState::intern`]):
//! resolving the same AE object twice — `project.item()` then
//! `item.as_comp()` then `comp.layer()`, or two independent
//! `comp.layer(i)` calls — yields handles that share one validity node,
//! so a safe-API delete invalidates every handle denoting that object.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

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

    /// Shared validity node for the AE object at `key` (its raw handle
    /// pointer value) under `parent`.
    ///
    /// AEGP may return the same opaque handle for the same object across
    /// separate resolutions (`project.item()`, `comp.layer()`, ...).
    /// Interning by pointer keeps one node per live object, so a
    /// framework-observable delete invalidates *every* handle that
    /// denotes that object, not only clones of one resolution.
    ///
    /// A dead or parent-mismatched entry is replaced with a fresh node:
    /// after a safe-API delete AE may recycle the pointer for a new
    /// object, which must start out alive. Entries are `Weak`, so nodes
    /// die with their last handle.
    pub(crate) fn intern(key: usize, parent: Option<&Arc<Self>>) -> Arc<Self> {
        struct Entry {
            parent: Option<usize>,
            node: Weak<HandleState>,
        }
        static REGISTRY: OnceLock<Mutex<HashMap<usize, Entry>>> = OnceLock::new();

        let parent_id = parent.map(|p| Arc::as_ptr(p) as usize);
        let registry = REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
        let mut map = registry.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get(&key) {
            if entry.parent == parent_id {
                if let Some(node) = entry.node.upgrade() {
                    if node.ensure_alive().is_ok() {
                        return node;
                    }
                }
            }
        }
        let node = match parent {
            Some(p) => Self::child(p),
            None => Self::root(),
        };
        map.insert(
            key,
            Entry {
                parent: parent_id,
                node: Arc::downgrade(&node),
            },
        );
        node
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

    #[test]
    fn intern_shares_one_node_per_pointer() {
        let a = HandleState::intern(0x1000, None);
        let b = HandleState::intern(0x1000, None);
        assert!(Arc::ptr_eq(&a, &b), "same pointer must share a node");
        a.kill();
        assert!(
            b.ensure_alive().is_err(),
            "delete reaches re-resolved handle"
        );
    }

    #[test]
    fn intern_replaces_dead_node_for_reused_pointer() {
        let dead = HandleState::intern(0x2000, None);
        dead.kill();
        let fresh = HandleState::intern(0x2000, None);
        assert!(fresh.ensure_alive().is_ok());
        assert!(!Arc::ptr_eq(&dead, &fresh));
    }

    #[test]
    fn intern_respects_parent_identity() {
        let item_a = HandleState::root();
        let item_b = HandleState::root();
        let under_a = HandleState::intern(0x3000, Some(&item_a));
        let under_b = HandleState::intern(0x3000, Some(&item_b));
        assert!(!Arc::ptr_eq(&under_a, &under_b));
        item_a.kill();
        assert!(under_a.ensure_alive().is_err());
        assert!(under_b.ensure_alive().is_ok());
    }

    #[test]
    fn intern_under_dead_parent_cannot_resurrect() {
        let parent = HandleState::root();
        let child = HandleState::intern(0x4000, Some(&parent));
        parent.kill();
        // Re-resolving the same pointer under the same (now dead) parent
        // must yield a fresh node that is still dead through the parent
        // chain — interning must not resurrect invalidated objects.
        let again = HandleState::intern(0x4000, Some(&parent));
        assert!(again.ensure_alive().is_err());
        assert!(!Arc::ptr_eq(&child, &again));
    }
}
