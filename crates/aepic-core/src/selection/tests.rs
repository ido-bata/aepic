use super::*;
use crate::model::project::test_comp;
use crate::AeError;

fn snapshot(comp: &Comp, ids: &[i32], mixed: bool) -> LayerSelection {
    let layers = ids
        .iter()
        .map(|id| Layer {
            comp: comp.clone(),
            layer_id: *id,
        })
        .collect();
    LayerSelection::new(comp.clone(), layers, mixed)
}

#[test]
fn a_replaced_item_with_the_same_project_path_and_ids_cannot_receive_an_edit() {
    use crate::model::project::test_comp_with_item;

    for path in ["scene.aep", ""] {
        let shown = snapshot(&test_comp_with_item(path, 1, 7, 100), &[42], false);
        let other = snapshot(&test_comp_with_item(path, 1, 7, 101), &[42], false);
        let called = shown
            .run_if_matching(EditingTarget::Active(other), |_| Ok(()))
            .unwrap();
        assert_eq!(called, None);
    }
}

#[test]
fn only_agreeing_active_item_and_recent_comp_read_the_selection() {
    let comp = test_comp("scene.aep", 1, 7);
    let other = test_comp("scene.aep", 1, 8);
    let read = |active: Option<Comp>, recent: Option<Comp>| {
        Focus::classify(active.as_ref(), recent)
            .selection(|_| panic!("unexpected selection read"))
            .unwrap()
    };
    assert!(matches!(read(None, None), EditingTarget::None));
    assert!(matches!(read(None, Some(comp.clone())), EditingTarget::Recent(c) if c == comp));
    assert!(matches!(
        read(Some(comp.clone()), None),
        EditingTarget::Unknown
    ));
    assert!(matches!(
        read(Some(other), Some(comp.clone())),
        EditingTarget::Unknown
    ));
    let active = Focus::classify(Some(&comp), Some(comp.clone()))
        .selection(|c| Ok(Some(snapshot(&c, &[], false))))
        .unwrap();
    assert!(
        matches!(active, EditingTarget::Active(s) if s.comp() == &comp && s.layers().is_empty())
    );
    let unavailable = Focus::classify(Some(&comp), Some(comp.clone()))
        .selection(|_| Ok(None))
        .unwrap();
    assert!(matches!(unavailable, EditingTarget::Unknown));
}

#[test]
fn the_comp_guard_requires_both_signals_and_a_newly_resolved_handle() {
    let comp = test_comp("scene.aep", 1, 7);
    let reopened = test_comp("scene.aep", 2, 7);
    for focus in [
        Focus::None,
        Focus::Unknown,
        Focus::Recent(comp.clone()),
        Focus::Active(reopened),
        Focus::Active(test_comp("scene.aep", 1, 8)),
    ] {
        assert!(!focus
            .matches(&comp, || panic!("resolved a stale item"))
            .unwrap());
    }
    let active = Focus::Active(comp.clone());
    assert!(active.matches(&comp, || Ok(true)).unwrap());
    assert!(!active.matches(&comp, || Ok(false)).unwrap());
    assert!(active
        .matches(&comp, || Err(AeError::local("lookup failed")))
        .is_err());
}

#[test]
fn same_layer_ids_survive_reordering_and_undo_but_never_match_a_replacement() {
    let comp = test_comp("scene.aep", 1, 7);
    let initial = snapshot(&comp, &[4, 1], false);
    assert_eq!(initial.layers()[0].id().raw(), 1);
    assert!(initial == snapshot(&comp, &[1, 4, 4], false));
    assert!(initial != snapshot(&comp, &[4], false));
    assert!(initial != snapshot(&comp, &[4, 2], false));
    assert!(initial != snapshot(&comp, &[4, 1], true));
    let restored = snapshot(&comp, &[1, 4], false);
    assert!(initial.matching(&EditingTarget::Active(restored)).is_some());
    assert!(initial
        .matching(&EditingTarget::Recent(comp.clone()))
        .is_none());
    assert!(initial.matching(&EditingTarget::Unknown).is_none());
    assert!(initial.matching(&EditingTarget::None).is_none());
}

#[test]
fn recycled_ids_are_scoped_to_project_lifetime_and_comp() {
    for path in ["", "scene.aep"] {
        let comp = test_comp(path, 1, 7);
        let initial = snapshot(&comp, &[42], false);
        let reopened = test_comp(path, 2, 7);
        assert!(comp.project() != reopened.project());
        for other in [
            reopened,
            test_comp(path, 1, 8),
            test_comp("another.aep", 1, 7),
        ] {
            let changed = snapshot(&other, &[42], false);
            assert!(initial.layers()[0].id() == changed.layers()[0].id());
            assert!(initial.layers()[0] != changed.layers()[0]);
            assert!(initial.matching(&EditingTarget::Active(changed)).is_none());
        }
    }
}

#[test]
fn guarded_work_uses_fresh_selection_and_never_runs_on_a_stale_target() {
    let comp = test_comp("scene.aep", 1, 7);
    let shown = snapshot(&comp, &[1, 2], false);
    for stale in [
        EditingTarget::None,
        EditingTarget::Unknown,
        EditingTarget::Recent(comp.clone()),
        EditingTarget::Active(snapshot(&comp, &[1], false)),
        // Same displayed names and positions, but a replacement has a new ID.
        EditingTarget::Active(snapshot(&comp, &[1, 3], false)),
        EditingTarget::Active(snapshot(&comp, &[1, 2], true)),
    ] {
        let result: Option<()> = shown
            .run_if_matching(stale, |_| panic!("retargeted"))
            .unwrap();
        assert!(result.is_none());
    }
    let fresh = EditingTarget::Active(snapshot(&comp, &[2, 1], false));
    let count = shown
        .run_if_matching(fresh.clone(), |active| Ok(active.layers().len()))
        .unwrap();
    assert_eq!(count, Some(2));
    let failed: Result<Option<()>> =
        shown.run_if_matching(fresh, |_| Err(AeError::local("failed edit")));
    assert!(failed.is_err());
}

#[test]
fn identical_observable_ids_cannot_prove_continuous_ownership() {
    let shown = snapshot(&test_comp("scene.aep", 1, 7), &[42], true);
    // A fully recycled project slot and all address hints cannot be
    // distinguished. The identity of a non-layer item is not sampled.
    let recreated = snapshot(&test_comp("scene.aep", 1, 7), &[42], true);
    assert!(shown.contains_other_items());
    assert!(shown == recreated);
}

#[test]
fn subscribers_share_one_read_and_receive_only_the_latest_distinct_observation() {
    let watch = Arc::new(SelectionWatch::new());
    watch.sample(|| panic!("no observers"));
    let a = watch.subscribe().unwrap();
    let b = watch.subscribe().unwrap();
    let mut reads = 0;
    let comp = test_comp("", 1, 1);
    watch.sample(|| {
        reads += 1;
        Ok(EditingTarget::Active(snapshot(&comp, &[2, 3], false)))
    });
    assert_eq!(reads, 1);
    assert!(matches!(
        a.try_recv().unwrap(),
        Some(EditingTarget::Active(_))
    ));
    watch.sample(|| Ok(EditingTarget::Active(snapshot(&comp, &[3, 2], false))));
    assert!(a.try_recv().unwrap().is_none());
    watch.sample(|| Ok(EditingTarget::Recent(comp.clone())));
    watch.sample(|| Ok(EditingTarget::None));
    assert!(matches!(b.try_recv().unwrap(), Some(EditingTarget::None)));
    assert!(b.try_recv().unwrap().is_none());
    watch.sample(|| Err(AeError::local("unavailable")));
    assert!(matches!(
        a.try_recv().unwrap(),
        Some(EditingTarget::Unknown)
    ));
    a.unsubscribe();
    assert!(a.try_recv().is_err());
    drop(b);
    watch.sample(|| panic!("last observer left"));
}

#[test]
fn late_reads_cannot_overwrite_newer_results_or_reach_new_subscribers() {
    let watch = Arc::new(SelectionWatch::new());
    let old = watch.subscribe().unwrap();
    let mut replacement = None;
    watch.sample(|| {
        old.unsubscribe();
        replacement = Some(watch.subscribe().unwrap());
        Ok(EditingTarget::None)
    });
    let next = replacement.unwrap();
    assert!(old.try_recv().is_err());
    assert!(next.try_recv().unwrap().is_none());
    watch.sample(|| {
        watch.sample(|| Ok(EditingTarget::Unknown));
        Ok(EditingTarget::None)
    });
    assert!(matches!(
        next.try_recv().unwrap(),
        Some(EditingTarget::Unknown)
    ));
    watch.sample(|| Ok(EditingTarget::None));
    watch.sample(|| {
        watch.shutdown();
        Ok(EditingTarget::None)
    });
    assert!(next.try_recv().is_err());
    assert!(watch.subscribe().is_err());
    watch.sample(|| panic!("stopped"));
}

#[test]
fn blocking_receivers_are_worker_only_and_release_on_unsubscribe_or_stop() {
    use std::sync::mpsc;
    use std::time::Duration;
    for stop in [false, true] {
        let watch = Arc::new(SelectionWatch::new());
        let subscription = Arc::new(watch.subscribe().unwrap());
        assert!(subscription.recv().is_err());
        let worker = subscription.clone();
        let (tx, rx) = mpsc::channel();
        let join = std::thread::spawn(move || {
            tx.send(matches!(worker.recv(), Ok(EditingTarget::None)))
                .unwrap();
            tx.send(worker.recv().is_err()).unwrap();
        });
        watch.sample(|| Ok(EditingTarget::None));
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        if stop {
            watch.shutdown();
        } else {
            subscription.unsubscribe();
        }
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        join.join().unwrap();
    }
}
