//! AEGP operations (route B). Thin wrappers over the typed `aepic_core`
//! safe API (`AeContext` + `Comp`/`Layer`/`Property`); add
//! project-specific operations here.

use aepic_core::plugin::PluginState;
use aepic_core::selection::LayerSelection;
use aepic_core::{AeContext, AeError, LabelId, Layer, Result};

/// Outcome of [`apply_label_to_observed`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelApplyReport {
    /// Layers whose label write returned success.
    pub applied: usize,
    /// Selected layers skipped because they are locked.
    pub skipped_locked: usize,
    /// The one eligible layer whose write failed. Its outcome is
    /// unconfirmed: the AEGP error does not prove the label was not
    /// applied before the failure.
    pub unconfirmed: usize,
    /// Eligible layers never attempted after the batch stopped early.
    pub unprocessed: usize,
    /// Why the batch stopped early, when it did.
    pub stopped: Option<String>,
}

/// Creates a null layer in the observed active comp as one undoable step.
/// Uses the default name when blank. Returns `Ok(None)` without creating
/// a layer if the active comp or selection no longer matches.
pub fn create_null_to_observed(
    state: &PluginState,
    selection: &LayerSelection,
    name: &str,
) -> Result<Option<()>> {
    let name = crate::logic::layer_name_or_default(name).to_string();
    let ctx = state.context().clone();
    let shown = selection.clone();
    ctx.with_undo_group("Create Null Layer", move |ctx| {
        shown.with_current(ctx, move |main, current| {
            current.comp().create_null(main, &name).map(|_| ())
        })
    })
}

/// Applies `label` to the layers captured in `selection`, but only
/// while AE's editing target still matches `selection` exactly. A
/// selection change between the panel's last poll and the click
/// rejects the edit (`Ok(None)`) instead of touching unrelated
/// layers. The check and the writes share one undo group, so a
/// successful batch still reverts with a single Undo.
///
/// Locked layers are skipped rather than failing the batch; the report
/// tells the caller how many were skipped. Fails when the observed
/// selection is empty.
pub fn apply_label_to_observed(
    state: &PluginState,
    selection: &LayerSelection,
    label: LabelId,
) -> Result<Option<LabelApplyReport>> {
    let ctx = state.context().clone();
    let shown = selection.clone();
    ctx.with_undo_group("Set Layer Label", move |ctx| {
        shown.with_current(ctx, move |main, current| {
            apply_label_to_layers(main, current.layers(), label)
        })
    })
}

fn apply_label_to_layers(
    ctx: &AeContext,
    layers: &[Layer],
    label: LabelId,
) -> Result<LabelApplyReport> {
    label_batch(
        layers,
        |layer| layer.locked(ctx),
        |layer| layer.set_label(ctx, label),
    )
}

/// Runs the label batch over `layers` with injectable probes so the
/// accounting is unit-testable without AE.
///
/// Phase 1 reads every layer's lock state before the first write: a
/// read failure refuses the whole batch with zero writes, so an
/// unreadable layer can never leave a partially labeled selection.
/// Phase 2 writes in order and stops at the first failure; that layer
/// is reported as unconfirmed and the remainder as unprocessed — never
/// as applied, and never silently dropped.
fn label_batch<L>(
    layers: &[L],
    mut locked: impl FnMut(&L) -> Result<bool>,
    mut write: impl FnMut(&L) -> Result<()>,
) -> Result<LabelApplyReport> {
    if layers.is_empty() {
        return Err(AeError::local("no layers selected"));
    }
    let mut report = LabelApplyReport::default();
    let mut eligible = Vec::with_capacity(layers.len());
    for layer in layers {
        match locked(layer) {
            Ok(true) => report.skipped_locked += 1,
            Ok(false) => eligible.push(layer),
            Err(e) => return Err(e),
        }
    }
    let total = eligible.len();
    for (index, layer) in eligible.iter().enumerate() {
        match write(layer) {
            Ok(()) => report.applied += 1,
            Err(e) => {
                report.unconfirmed = 1;
                report.unprocessed = total - index - 1;
                report.stopped = Some(e.to_string());
                break;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Layers are plain indices; `locked`/`write_fails_at` script the
    /// AE-side outcomes the batch must survive.
    #[derive(Clone, Copy)]
    enum LockState {
        Free,
        Locked,
        Fail,
    }

    struct Script {
        locked: Vec<LockState>,
        write_fails_at: Option<usize>,
        writes: RefCell<Vec<usize>>,
    }

    impl Script {
        fn new(locked: Vec<LockState>, write_fails_at: Option<usize>) -> Self {
            Self {
                locked,
                write_fails_at,
                writes: RefCell::new(Vec::new()),
            }
        }

        fn run(&self, layers: &[usize]) -> Result<LabelApplyReport> {
            let mut reads = self.locked.iter();
            label_batch(
                layers,
                |_| match reads.next().copied().unwrap_or(LockState::Free) {
                    LockState::Free => Ok(false),
                    LockState::Locked => Ok(true),
                    LockState::Fail => Err(AeError::local("lock read failed")),
                },
                |layer| {
                    self.writes.borrow_mut().push(*layer);
                    if self.write_fails_at == Some(self.writes.borrow().len() - 1) {
                        Err(AeError::local("injected write failure"))
                    } else {
                        Ok(())
                    }
                },
            )
        }
    }

    #[test]
    fn empty_selection_is_refused() {
        let script = Script::new(vec![], None);
        assert_eq!(
            script.run(&[]).unwrap_err().to_string(),
            "no layers selected"
        );
        assert!(script.writes.borrow().is_empty());
    }

    #[test]
    fn all_eligible_layers_are_written_once() {
        let script = Script::new(
            vec![LockState::Free, LockState::Free, LockState::Free],
            None,
        );
        let report = script.run(&[0, 1, 2]).unwrap();
        assert_eq!(report.applied, 3);
        assert_eq!(report.skipped_locked, 0);
        assert_eq!(report.unconfirmed, 0);
        assert_eq!(report.unprocessed, 0);
        assert_eq!(report.stopped, None);
        assert_eq!(*script.writes.borrow(), vec![0, 1, 2]);
    }

    #[test]
    fn locked_layers_are_skipped_without_writes() {
        let script = Script::new(
            vec![LockState::Free, LockState::Locked, LockState::Free],
            None,
        );
        let report = script.run(&[0, 1, 2]).unwrap();
        assert_eq!(report.applied, 2);
        assert_eq!(report.skipped_locked, 1);
        assert_eq!(*script.writes.borrow(), vec![0, 2]);
    }

    #[test]
    fn all_locked_selection_writes_nothing() {
        let script = Script::new(vec![LockState::Locked, LockState::Locked], None);
        let report = script.run(&[0, 1]).unwrap();
        assert_eq!(report.applied, 0);
        assert_eq!(report.skipped_locked, 2);
        assert!(script.writes.borrow().is_empty());
    }

    /// Counterexample fixed by the two-phase batch: before, the lock
    /// read and the write were interleaved per layer, so a read failure
    /// on a later layer left earlier layers already relabeled. Now every
    /// lock read completes before the first write — a preflight failure
    /// refuses with zero writes.
    #[test]
    fn lock_read_failure_refuses_before_any_write() {
        let script = Script::new(
            vec![LockState::Free, LockState::Fail, LockState::Free],
            None,
        );
        assert!(script.run(&[0, 1, 2]).is_err());
        assert!(
            script.writes.borrow().is_empty(),
            "preflight failure must not write"
        );
    }

    /// A mid-batch write failure stops the remaining writes and is
    /// accounted as unconfirmed + unprocessed, not as applied or as a
    /// bare failure that hides the partial outcome.
    #[test]
    fn write_failure_stops_batch_and_accounts_for_remainder() {
        let script = Script::new(
            vec![
                LockState::Free,
                LockState::Free,
                LockState::Free,
                LockState::Free,
            ],
            Some(1),
        );
        let report = script.run(&[0, 1, 2, 3]).unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(report.unconfirmed, 1);
        assert_eq!(report.unprocessed, 2);
        assert_eq!(report.stopped.as_deref(), Some("injected write failure"));
        // Layers after the failure were never attempted.
        assert_eq!(*script.writes.borrow(), vec![0, 1]);
    }

    #[test]
    fn failure_on_first_write_leaves_everything_unprocessed() {
        let script = Script::new(vec![LockState::Free, LockState::Free], Some(0));
        let report = script.run(&[0, 1]).unwrap();
        assert_eq!(report.applied, 0);
        assert_eq!(report.unconfirmed, 1);
        assert_eq!(report.unprocessed, 1);
        assert_eq!(*script.writes.borrow(), vec![0]);
    }
}
