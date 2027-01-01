//! Per-dispatcher, bounded change delivery. No SDK calls under the lock.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

use super::EditingTarget;
use crate::{AeError, Result};

#[derive(Default)]
struct Slot {
    delivered: Option<Arc<EditingTarget>>,
    pending: Option<Arc<EditingTarget>>,
}

#[derive(Default)]
struct State {
    stopped: bool,
    next_id: u64,
    sample_id: u64,
    slots: HashMap<u64, Slot>,
}

pub(crate) struct SelectionWatch {
    main_thread: ThreadId,
    state: Mutex<State>,
    changed: Condvar,
}

impl SelectionWatch {
    pub(crate) fn new() -> Self {
        Self {
            main_thread: std::thread::current().id(),
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn subscribe(self: &Arc<Self>) -> Result<SelectionSubscription> {
        let mut state = self.lock();
        if state.stopped {
            return Err(AeError::local("AEGP dispatcher shut down"));
        }
        let id = state.next_id;
        state.next_id = id
            .checked_add(1)
            .ok_or_else(|| AeError::local("selection subscription IDs exhausted"))?;
        state.slots.insert(id, Slot::default());
        Ok(SelectionSubscription {
            watch: self.clone(),
            id,
        })
    }

    pub(super) fn sample(&self, read: impl FnOnce() -> Result<EditingTarget>) {
        let (sample, end) = {
            let mut state = self.lock();
            if state.slots.is_empty() {
                return;
            }
            state.sample_id = state.sample_id.wrapping_add(1);
            (state.sample_id, state.next_id)
        };
        let current = Arc::new(read().unwrap_or(EditingTarget::Unknown));
        let mut state = self.lock();
        // A nested idle can supersede this read. A subscriber added
        // during the read must wait for its own first fresh sample.
        if state.stopped || state.sample_id != sample {
            return;
        }
        let mut wake = false;
        for (&id, slot) in &mut state.slots {
            if id >= end {
                continue;
            }
            if slot.delivered.as_ref() == Some(&current) {
                slot.pending = None;
            } else if slot.pending.as_ref() != Some(&current) {
                slot.pending = Some(current.clone());
                wake = true;
            }
        }
        if wake {
            self.changed.notify_all();
        }
    }

    pub(crate) fn shutdown(&self) {
        let mut state = self.lock();
        state.stopped = true;
        state.slots.clear();
        self.changed.notify_all();
    }
}

/// A single-reader, latest-value subscription. Drop or unsubscribe to
/// stop. An observation never authorizes an edit by itself. Revalidate
/// the selected layers on AE's main thread immediately before writing.
pub struct SelectionSubscription {
    watch: Arc<SelectionWatch>,
    id: u64,
}

impl SelectionSubscription {
    fn take(&self, state: &mut State) -> Result<Option<EditingTarget>> {
        let slot = state
            .slots
            .get_mut(&self.id)
            .ok_or_else(|| AeError::local("selection subscription closed"))?;
        Ok(slot.pending.take().map(|current| {
            let value = (*current).clone();
            slot.delivered = Some(current);
            value
        }))
    }

    /// Take the latest changed state without reading AE. Returns `None`
    /// if unchanged and an error after unsubscribe or dispatcher shutdown.
    pub fn try_recv(&self) -> Result<Option<EditingTarget>> {
        self.take(&mut self.watch.lock())
    }

    /// Wait for a change on a worker thread. Closing the subscription
    /// or unloading the plugin releases waiters with an error.
    pub fn recv(&self) -> Result<EditingTarget> {
        if std::thread::current().id() == self.watch.main_thread {
            return Err(AeError::local("cannot wait on AE's main thread"));
        }
        let mut state = self.watch.lock();
        loop {
            if let Some(current) = self.take(&mut state)? {
                return Ok(current);
            }
            state = self
                .watch
                .changed
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Stop delivery and discard any queued observation. Idempotent.
    pub fn unsubscribe(&self) {
        if self.watch.lock().slots.remove(&self.id).is_some() {
            self.watch.changed.notify_all();
        }
    }
}

impl Drop for SelectionSubscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}
