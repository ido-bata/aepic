use super::*;

fn state() -> KeyState {
    KeyState {
        stream_id: 10,
        index: 2,
        time_secs: 0.25,
        stamp: Stamp { value: 1, scale: 4 },
        stored_value: 60.,
        incoming: Timing {
            interpolation: Interpolation::Bezier,
            ease: Ease {
                speed: 1.5,
                influence: 0.25,
            },
        },
        outgoing: Timing {
            interpolation: Interpolation::Bezier,
            ease: Ease {
                speed: -4.,
                influence: 0.75,
            },
        },
        continuous: false,
        auto_bezier: false,
        expression: false,
    }
}

#[test]
fn exact_key_only_and_preserve_opposite_side() {
    let before = state();
    let wanted = Ease {
        speed: 0.,
        influence: 0.65,
    };
    let after = before.replacing(&before, Side::Outgoing, wanted).unwrap();
    assert_eq!(after.incoming, before.incoming);
    assert_eq!(after.outgoing.ease, wanted);
    assert_eq!(after.time_secs, before.time_secs);
    assert_eq!(after.stored_value, before.stored_value);
    for changed in [
        KeyState {
            stream_id: 11,
            ..before
        },
        KeyState { index: 1, ..before },
        KeyState {
            time_secs: 0.250001,
            ..before
        },
        KeyState {
            stored_value: 40.,
            ..before
        },
        after,
    ] {
        assert!(before.replacing(&changed, Side::Incoming, wanted).is_err());
    }
}

#[test]
fn deleting_the_last_key_makes_its_previous_index_invalid() {
    let index = state().index;
    assert!(check_index(index, 3).is_ok());
    for count in [2, 0, -1] {
        assert!(check_index(index, count).is_err());
    }
    assert!(check_index(-1, 3).is_err());
}

#[test]
fn linked_or_unsupported_states_cannot_write() {
    let before = state();
    for current in [
        KeyState {
            continuous: true,
            ..before
        },
        KeyState {
            auto_bezier: true,
            ..before
        },
        KeyState {
            expression: true,
            ..before
        },
        KeyState {
            incoming: Timing {
                interpolation: Interpolation::Linear,
                ..before.incoming
            },
            ..before
        },
    ] {
        assert!(current
            .replacing(&current, Side::Incoming, before.outgoing.ease)
            .is_err());
    }
    assert!(interpolation(999).is_err());
    assert!(scalar(AEGP_StreamType_TwoD_SPATIAL as _, 1).is_err());
    assert!(scalar(AEGP_StreamType_OneD as _, 2).is_err());
}

fn raw(layer: AEGP_LayerH, property: Property, index: Option<i32>) -> AEGP_CollectionItemV2 {
    // SAFETY: the ABI structs are plain integers and pointers. Populate only
    // the union field matching each discriminant. No test dereferences a handle.
    let mut item: AEGP_CollectionItemV2 = unsafe { std::mem::zeroed() };
    let mut stream: AEGP_StreamCollectionItem = unsafe { std::mem::zeroed() };
    stream.type_ = AEGP_StreamCollectionItemType_LAYER as _;
    stream.u.layer_stream = AEGP_LayerStreamCollectionItem {
        layerH: layer,
        layer_stream: property.stream(),
    };
    if let Some(index) = index {
        item.type_ = AEGP_CollectionItemType_KEYFRAME as _;
        item.u.keyframe = AEGP_KeyframeCollectionItem {
            stream_coll: stream,
            index,
        };
    } else {
        item.type_ = AEGP_CollectionItemType_STREAM as _;
        item.u.stream = stream;
    }
    item
}

#[test]
fn empty_selection_is_distinct_from_unknown_and_unsupported() {
    assert_eq!(collect(0, |_| unreachable!(), Ok).unwrap(), vec![]);
    assert!(decode(raw(std::ptr::null_mut(), Property::Opacity, Some(0))).is_err());
    let layer = std::ptr::dangling_mut();
    assert!(decode(raw(layer, Property::Opacity, Some(-1))).is_err());
    assert_eq!(
        decode(raw(layer, Property::Position, Some(3))).unwrap(),
        Entry::Unsupported(UnsupportedItem::Keyframe { index: 3 })
    );
}

fn stream_entry(item: &mut AEGP_CollectionItemV2) -> &mut AEGP_StreamCollectionItem {
    // SAFETY: raw initialized the field matching the discriminant.
    unsafe {
        if item.type_ == AEGP_CollectionItemType_KEYFRAME as i8 {
            &mut item.u.keyframe.stream_coll
        } else {
            assert_eq!(item.type_, AEGP_CollectionItemType_STREAM as i8);
            &mut item.u.stream
        }
    }
}

#[test]
fn sentinel_values_do_not_describe_a_known_unsupported_selection() {
    let layer = std::ptr::dangling_mut();
    let mut item = raw(layer, Property::Opacity, None);
    for tag in [AEGP_CollectionItemType_NONE, AEGP_CollectionItemType_END] {
        item.type_ = tag as _;
        assert!(decode(item).is_err());
    }
    for index in [None, Some(0)] {
        let mut value = raw(layer, Property::Opacity, index);
        stream_entry(&mut value).u.layer_stream.layer_stream = AEGP_LayerStream_NONE as _;
        assert!(decode(value).is_err());
        let mut value = raw(layer, Property::Opacity, index);
        for tag in [
            AEGP_StreamCollectionItemType_NONE,
            AEGP_StreamCollectionItemType_END,
            AEGP_StreamCollectionItemType_MASK,
        ] {
            stream_entry(&mut value).type_ = tag as _;
            let decoded = decode(value);
            if tag == AEGP_StreamCollectionItemType_MASK {
                assert!(matches!(decoded, Ok(Entry::Unsupported(_))));
            } else {
                assert!(decoded.is_err());
            }
        }
    }
}

#[test]
fn layer_property_and_only_explicit_keys_retain_their_own_identities() {
    let first: AEGP_LayerH = std::ptr::dangling_mut();
    let other = first.wrapping_add(1);
    let mut layer = raw(first, Property::Opacity, None);
    layer.type_ = AEGP_CollectionItemType_LAYER as _;
    layer.u.layer = AEGP_LayerCollectionItem { layerH: first };
    let selection = [
        layer,
        raw(first, Property::Opacity, None),
        raw(first, Property::Opacity, Some(0)),
        raw(first, Property::Opacity, Some(2)),
        raw(first, Property::Rotation, Some(0)),
        raw(other, Property::Opacity, Some(0)),
    ];
    assert_eq!(
        collect(selection.len() as _, |i| Ok(selection[i as usize]), Ok).unwrap(),
        vec![
            Entry::Layer(first),
            Entry::Stream(first, Property::Opacity, None),
            Entry::Stream(first, Property::Opacity, Some(0)),
            Entry::Stream(first, Property::Opacity, Some(2)),
            Entry::Stream(first, Property::Rotation, Some(0)),
            Entry::Stream(other, Property::Opacity, Some(0)),
        ]
    );
}

#[test]
fn null_collection_is_unknown_and_partial_enumeration_releases_once() {
    let mut disposed = 0;
    let unknown = with_collection(std::ptr::null_mut(), || disposed += 1, || Ok(()));
    assert!(unknown.is_err());
    assert_eq!(disposed, 0);
    let failed = with_collection(
        std::ptr::dangling_mut(),
        || disposed += 1,
        || {
            collect(
                2,
                |i| {
                    if i == 1 {
                        return Err(AeError::local("second item failed"));
                    }
                    Ok(raw(std::ptr::dangling_mut(), Property::Opacity, Some(0)))
                },
                Ok,
            )
        },
    );
    assert!(failed.is_err());
    assert_eq!(disposed, 1);
}

#[test]
fn sdk_call_omits_the_opposite_side() {
    let data = AEGP_KeyframeEase {
        speedF: -4.,
        influenceF: 0.75,
    };
    let pointer = &data as *const _;
    assert_eq!(
        ease_pointers(Side::Incoming, &data),
        (pointer, std::ptr::null())
    );
    assert_eq!(
        ease_pointers(Side::Outgoing, &data),
        (std::ptr::null(), pointer)
    );
}

#[test]
fn matching_seconds_do_not_let_a_nearby_key_replace_the_original() {
    let snapshot = |value: i32| KeyState {
        time_secs: f64::from(value) / f64::from(value + 1),
        stamp: Stamp {
            value,
            scale: (value + 1) as u32,
        },
        ..state()
    };
    let before = snapshot(1_000_000_000);
    let nearby = snapshot(1_000_000_001);
    assert_eq!(before.time_secs, nearby.time_secs);
    assert!(before
        .replacing(&nearby, Side::Outgoing, before.incoming.ease)
        .is_err());
    assert_eq!(
        Stamp { value: 1, scale: 4 },
        Stamp {
            value: 25,
            scale: 100
        }
    );
}
