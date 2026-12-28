//! Timeline selection and exact scalar keyframe edits.
//!
//! Selection is separate from enumeration. A selected key is read in the
//! same main-thread call as its collection item, not looked up later by time.
//! Mutating a token re-resolves its original layer and checks both sides.
//! An identical replacement at the same index and tick has no distinct SDK ID.
//!
//! Apply one explicitly selected key within a caller-owned undo group.
//! This example accepts only a selection containing one standalone key entry.
//!
//! ```no_run
//! use aepic_core::{AeContext, Comp, Result};
//! use aepic_core::model::temporal::{Side, TimelineItem};
//!
//! fn stop_outgoing(ctx: &AeContext, comp: &Comp) -> Result<()> {
//!     let selected = comp.timeline_selection(ctx)?;
//!     let [TimelineItem::Keyframe(key)] = selected.as_slice() else { return Ok(()) };
//!     let key = key.clone();
//!     let mut ease = key.state().outgoing.ease;
//!     ease.speed = 0.0;
//!     ctx.with_undo_group("Stop outgoing speed", move |main| {
//!         key.set_ease(main, Side::Outgoing, ease)?;
//!         Ok(())
//!     })
//! }
//! ```

mod target;

use super::property::{with_stream, OnDrop};
use super::{time, Comp, Interpolation, Layer, Property};
use crate::context::{check, project_count};
use crate::mem::MemHandle;
use crate::{Ae, AeContext, AeError, Result};
use aepic_sys::*;
use target::{edit_comp, SelectedLayers};

/// A single entry in the comp selection, including entries we cannot edit.
#[derive(Clone)]
pub enum TimelineItem {
    Layer(Layer),
    Property { layer: Layer, property: Property },
    Keyframe(TemporalKey),
    Unsupported(UnsupportedItem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedItem {
    Property,
    Keyframe { index: i32 },
    Other,
}

/// Speed and influence in the native units of AEGP_KeyframeEase.
/// No conversion to UI percentages or normalized curves is performed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease {
    pub speed: f64,
    pub influence: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub interpolation: Interpolation,
    pub ease: Ease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Incoming,
    Outgoing,
}

/// The seconds displayed to callers can collapse adjacent rational timestamps.
/// Keep the original ticks for both the preflight and the readback comparison.
#[derive(Clone, Copy, Debug)]
struct Stamp {
    value: i32,
    scale: u32,
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Self) -> bool {
        i64::from(self.value) * i64::from(other.scale)
            == i64::from(other.value) * i64::from(self.scale)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyState {
    /// Zero-based stream index.
    pub index: i32,
    /// Comp time, in seconds.
    pub time_secs: f64,
    stamp: Stamp,
    // A newly resolved stream must match even if all the key values coincide.
    stream_id: i32,
    /// Stored key value. Does not evaluate the expression or sample the stream.
    pub stored_value: f64,
    pub incoming: Timing,
    pub outgoing: Timing,
    pub continuous: bool,
    pub auto_bezier: bool,
    /// Enabled expression or retained expression text, even when disabled.
    pub expression: bool,
}

/// A snapshot tied to its original comp, layer and scalar property.
/// Only AE can produce this token. Mutating a copied KeyState cannot retarget it.
#[derive(Clone)]
pub struct TemporalKey {
    layer: Layer,
    property: Property,
    state: KeyState,
    single_project: bool,
    selected: Option<SelectedLayers>,
}

impl KeyState {
    fn replacing(&self, current: &Self, side: Side, ease: Ease) -> Result<Self> {
        if self != current {
            return Err(AeError::local("keyframe changed since it was read"));
        }
        if self.continuous || self.auto_bezier || self.expression {
            return Err(AeError::local(
                "linked interpolation or expression prevents independent editing",
            ));
        }
        if !ease.speed.is_finite() || !ease.influence.is_finite() || ease.influence <= 0. {
            return Err(AeError::local("invalid temporal ease"));
        }
        let mut next = *self;
        let timing = match side {
            Side::Incoming => &mut next.incoming,
            Side::Outgoing => &mut next.outgoing,
        };
        if timing.interpolation != Interpolation::Bezier {
            return Err(AeError::local("only an existing Bezier side can be edited"));
        }
        timing.ease = ease;
        Ok(next)
    }
}

fn require<T>(function: Option<T>, name: &str) -> Result<T> {
    function.ok_or_else(|| AeError::local(format!("{name} missing")))
}

fn interpolation(raw: AEGP_KeyframeInterpolationType) -> Result<Interpolation> {
    if raw == AEGP_KeyInterp_LINEAR as i32 {
        Ok(Interpolation::Linear)
    } else if raw == AEGP_KeyInterp_BEZIER as i32 {
        Ok(Interpolation::Bezier)
    } else if raw == AEGP_KeyInterp_HOLD as i32 {
        Ok(Interpolation::Hold)
    } else {
        Err(AeError::local("unrecognized keyframe interpolation"))
    }
}

fn scalar(ty: AEGP_StreamType, dimensions: A_short) -> Result<()> {
    if ty != AEGP_StreamType_OneD as i32 || dimensions != 1 {
        return Err(AeError::local(
            "expected one non-spatial temporal dimension",
        ));
    }
    Ok(())
}

fn timing(kind: AEGP_KeyframeInterpolationType, raw: AEGP_KeyframeEase) -> Result<Timing> {
    if !raw.speedF.is_finite() || !raw.influenceF.is_finite() {
        return Err(AeError::local("non-finite temporal ease"));
    }
    Ok(Timing {
        interpolation: interpolation(kind)?,
        ease: Ease {
            speed: raw.speedF,
            influence: raw.influenceF,
        },
    })
}

fn expression(ae: &Ae, stream: AEGP_StreamRefH) -> Result<bool> {
    let suite = ae.stream();
    let enabled = require(suite.AEGP_GetExpressionState, "AEGP_GetExpressionState")?;
    let mut active = 0;
    // SAFETY: the stream is live in with_stream; the SDK writes into our local flag.
    unsafe {
        check(
            ae,
            "AEGP_GetExpressionState",
            enabled(ae.plugin_id(), stream, &mut active),
        )?
    }
    if active != 0 {
        return Ok(true);
    }
    let get = require(suite.AEGP_GetExpression, "AEGP_GetExpression")?;
    require(ae.memory().AEGP_FreeMemHandle, "AEGP_FreeMemHandle")?;
    let mut text = std::ptr::null_mut();
    // SAFETY: GetExpression gives the plugin its own UTF-16 handle, freed on drop.
    let owned = unsafe {
        check(
            ae,
            "AEGP_GetExpression",
            get(ae.plugin_id(), stream, &mut text),
        )?;
        MemHandle::new(ae, text)
    };
    Ok(!owned.read_utf16(ae)?.is_empty())
}

fn stored_value(ae: &Ae, stream: AEGP_StreamRefH, index: i32) -> Result<f64> {
    let get = require(
        ae.keyframe().AEGP_GetNewKeyframeValue,
        "AEGP_GetNewKeyframeValue",
    )?;
    let dispose = require(
        ae.stream().AEGP_DisposeStreamValue,
        "AEGP_DisposeStreamValue",
    )?;
    // SAFETY: this call only follows a checked scalar stream type and exact key index.
    // The union contains a scalar. Copy it before releasing the stream value.
    let value = unsafe {
        let mut raw: AEGP_StreamValue2 = std::mem::zeroed();
        check(
            ae,
            "AEGP_GetNewKeyframeValue",
            get(ae.plugin_id(), stream, index, &mut raw),
        )?;
        let value = raw.val.one_d;
        check(ae, "AEGP_DisposeStreamValue", dispose(&mut raw))?;
        value
    };
    if !value.is_finite() {
        return Err(AeError::local("non-finite stored keyframe value"));
    }
    Ok(value)
}

fn check_index(index: i32, count: i32) -> Result<()> {
    if !(0..count).contains(&index) {
        return Err(AeError::local("keyframe no longer exists"));
    }
    Ok(())
}

fn read(ae: &Ae, stream: AEGP_StreamRefH, index: i32) -> Result<KeyState> {
    let unique_id = require(ae.stream().AEGP_GetUniqueStreamID, "AEGP_GetUniqueStreamID")?;
    let mut stream_id = 0;
    let keys = ae.keyframe();
    let ty = require(ae.stream().AEGP_GetStreamType, "AEGP_GetStreamType")?;
    let dimensions = require(
        keys.AEGP_GetStreamTemporalDimensionality,
        "AEGP_GetStreamTemporalDimensionality",
    )?;
    let count = require(keys.AEGP_GetStreamNumKFs, "AEGP_GetStreamNumKFs")?;
    let time = require(keys.AEGP_GetKeyframeTime, "AEGP_GetKeyframeTime")?;
    let flags = require(keys.AEGP_GetKeyframeFlags, "AEGP_GetKeyframeFlags")?;
    let modes = require(
        keys.AEGP_GetKeyframeInterpolation,
        "AEGP_GetKeyframeInterpolation",
    )?;
    let ease = require(
        keys.AEGP_GetKeyframeTemporalEase,
        "AEGP_GetKeyframeTemporalEase",
    )?;
    let mut stamp = A_Time { value: 0, scale: 0 };
    let (mut kind, mut dims, mut length, mut bits) = (0, 0, 0, 0);
    let (mut im, mut om) = (0, 0);
    let mut left = AEGP_KeyframeEase {
        speedF: 0.,
        influenceF: 0.,
    };
    let mut right = left;
    // SAFETY: all calls use the same live stream. Validate dimensionality and
    // bounds before passing the exact index and dimension zero into the SDK.
    unsafe {
        check(ae, "AEGP_GetStreamType", ty(stream, &mut kind))?;
        check(
            ae,
            "AEGP_GetStreamTemporalDimensionality",
            dimensions(stream, &mut dims),
        )?;
        scalar(kind, dims)?;
        check(ae, "AEGP_GetStreamNumKFs", count(stream, &mut length))?;
        check_index(index, length)?;
        check(
            ae,
            "AEGP_GetUniqueStreamID",
            unique_id(stream, &mut stream_id),
        )?;
        check(
            ae,
            "AEGP_GetKeyframeTime",
            time(stream, index, AEGP_LTimeMode_CompTime as _, &mut stamp),
        )?;
        check(ae, "AEGP_GetKeyframeFlags", flags(stream, index, &mut bits))?;
        check(
            ae,
            "AEGP_GetKeyframeInterpolation",
            modes(stream, index, &mut im, &mut om),
        )?;
        check(
            ae,
            "AEGP_GetKeyframeTemporalEase",
            ease(stream, index, 0, &mut left, &mut right),
        )?;
    }
    let continuous = AEGP_KeyframeFlag_TEMPORAL_CONTINUOUS as i32;
    let auto = AEGP_KeyframeFlag_TEMPORAL_AUTOBEZIER as i32;
    if stamp.scale == 0 || bits & !(continuous | auto) != 0 {
        return Err(AeError::local(
            "invalid key time or unsupported keyframe flags",
        ));
    }
    Ok(KeyState {
        stream_id,
        index,
        time_secs: time::time_to_seconds(&stamp),
        stamp: Stamp {
            value: stamp.value,
            scale: stamp.scale,
        },
        stored_value: stored_value(ae, stream, index)?,
        incoming: timing(im, left)?,
        outgoing: timing(om, right)?,
        continuous: bits & continuous != 0,
        auto_bezier: bits & auto != 0,
        expression: expression(ae, stream)?,
    })
}

// Raw references never leave the collection's main-thread scope.
#[derive(Debug, PartialEq)]
enum Entry {
    Layer(AEGP_LayerH),
    Stream(AEGP_LayerH, Property, Option<i32>),
    Unsupported(UnsupportedItem),
}

fn layer_handle(raw: AEGP_LayerH) -> Result<AEGP_LayerH> {
    if raw.is_null() {
        Err(AeError::local("cannot identify the selected layer"))
    } else {
        Ok(raw)
    }
}

fn decode(item: AEGP_CollectionItemV2) -> Result<Entry> {
    // SAFETY: inspect each union only after checking the matching SDK discriminant.
    let (stream, index) = unsafe {
        if item.type_ == AEGP_CollectionItemType_LAYER as i8 {
            return Ok(Entry::Layer(layer_handle(item.u.layer.layerH)?));
        } else if item.type_ == AEGP_CollectionItemType_STREAM as i8 {
            (item.u.stream, None)
        } else if item.type_ == AEGP_CollectionItemType_KEYFRAME as i8 {
            let key = item.u.keyframe;
            if key.index < 0 {
                return Err(AeError::local("invalid selected key index"));
            }
            (key.stream_coll, Some(key.index))
        } else if item.type_ == AEGP_CollectionItemType_STREAMREF as i8 {
            return Ok(Entry::Unsupported(UnsupportedItem::Property));
        } else if item.type_ <= AEGP_CollectionItemType_NONE as i8
            || item.type_ >= AEGP_CollectionItemType_END as i8
        {
            return Err(AeError::local("unknown selection item"));
        } else {
            return Ok(Entry::Unsupported(UnsupportedItem::Other));
        }
    };
    let unsupported = Entry::Unsupported(match index {
        Some(index) => UnsupportedItem::Keyframe { index },
        None => UnsupportedItem::Property,
    });
    if stream.type_ <= AEGP_StreamCollectionItemType_NONE as i8
        || stream.type_ >= AEGP_StreamCollectionItemType_END as i8
    {
        return Err(AeError::local("unknown selection stream"));
    }
    if stream.type_ != AEGP_StreamCollectionItemType_LAYER as i8 {
        return Ok(unsupported);
    }
    // SAFETY: only layer stream entries reach this branch.
    let raw = unsafe { stream.u.layer_stream };
    let layer = layer_handle(raw.layerH)?;
    if !(0..AEGP_LayerStream_NUMTYPES).contains(&raw.layer_stream) {
        return Err(AeError::local("unknown layer property"));
    }
    let property = if raw.layer_stream == Property::Opacity.stream() {
        Property::Opacity
    } else if raw.layer_stream == Property::Rotation.stream() {
        Property::Rotation
    } else {
        return Ok(unsupported);
    };
    Ok(Entry::Stream(layer, property, index))
}

fn collect<T>(
    count: A_u_long,
    mut get: impl FnMut(A_u_long) -> Result<AEGP_CollectionItemV2>,
    mut map: impl FnMut(Entry) -> Result<T>,
) -> Result<Vec<T>> {
    let mut entries = Vec::with_capacity(count.min(4096) as usize);
    for i in 0..count {
        entries.push(map(decode(get(i)?)?)?);
    }
    Ok(entries)
}

fn with_collection<T>(
    collection: AEGP_Collection2H,
    dispose: impl FnMut(),
    read: impl FnOnce() -> Result<T>,
) -> Result<T> {
    if collection.is_null() {
        return Err(AeError::local("selection is unavailable"));
    }
    let _owned = OnDrop(dispose);
    read()
}

fn selection<T>(
    ae: &Ae,
    handle: AEGP_CompH,
    map: impl FnMut(Entry) -> Result<T>,
) -> Result<Vec<T>> {
    let suite = ae.collection();
    let open = require(
        ae.comp().AEGP_GetNewCollectionFromCompSelection,
        "AEGP_GetNewCollectionFromCompSelection",
    )?;
    let dispose = require(suite.AEGP_DisposeCollection, "AEGP_DisposeCollection")?;
    let count = require(
        suite.AEGP_GetCollectionNumItems,
        "AEGP_GetCollectionNumItems",
    )?;
    let get = require(
        suite.AEGP_GetCollectionItemByIndex,
        "AEGP_GetCollectionItemByIndex",
    )?;
    let mut collection = std::ptr::null_mut();
    // SAFETY: the resolved comp is live throughout this call. The collection
    // owns any stream refs and is released even if an item cannot be decoded.
    unsafe {
        check(
            ae,
            "AEGP_GetNewCollectionFromCompSelection",
            open(ae.plugin_id(), handle, &mut collection),
        )?
    }
    with_collection(
        collection,
        || unsafe {
            let _ = dispose(collection);
        },
        || {
            let mut size = 0;
            // SAFETY: the collection guard remains live throughout enumeration.
            unsafe {
                check(
                    ae,
                    "AEGP_GetCollectionNumItems",
                    count(collection, &mut size),
                )?
            }
            collect(
                size,
                |i| {
                    // SAFETY: i is strictly below the size reported above.
                    unsafe {
                        let mut item = std::mem::zeroed();
                        check(
                            ae,
                            "AEGP_GetCollectionItemByIndex",
                            get(collection, i, &mut item),
                        )?;
                        Ok(item)
                    }
                },
                map,
            )
        },
    )
}

impl Comp {
    /// Snapshot all timeline entries. Empty selection returns an empty vector;
    /// unsupported items stay in the list and failed inspection returns Err.
    pub fn timeline_selection(&self, ctx: &AeContext) -> Result<Vec<TimelineItem>> {
        let comp = self.clone();
        ctx.call(move |ae| {
            let single_project = project_count(ae)? == 1;
            let mut items = selection(ae, comp.resolve(ae)?, |entry| {
                Ok(match entry {
                    Entry::Layer(raw) => TimelineItem::Layer(Layer::from_raw(ae, &comp, raw)?),
                    Entry::Stream(raw, property, index) => {
                        let layer = Layer::from_raw(ae, &comp, raw)?;
                        match index {
                            Some(index) => TimelineItem::Keyframe(TemporalKey::read(
                                ae,
                                layer,
                                property,
                                index,
                                single_project,
                            )?),
                            None => TimelineItem::Property { layer, property },
                        }
                    }
                    Entry::Unsupported(kind) => TimelineItem::Unsupported(kind),
                })
            })?;
            SelectedLayers::bind(&mut items);
            Ok(items)
        })
    }
}

impl Layer {
    /// Read one explicit zero-based Opacity or Rotation key, regardless of selection.
    pub fn temporal_key(
        &self,
        ctx: &AeContext,
        property: Property,
        index: i32,
    ) -> Result<TemporalKey> {
        let layer = self.clone();
        ctx.call(move |ae| TemporalKey::read(ae, layer, property, index, project_count(ae)? == 1))
    }
}

impl TemporalKey {
    fn read(
        ae: &Ae,
        layer: Layer,
        property: Property,
        index: i32,
        single_project: bool,
    ) -> Result<Self> {
        if !matches!(property, Property::Opacity | Property::Rotation) {
            return Err(AeError::local("unsupported temporal property"));
        }
        let state = with_stream(ae, &layer, property.stream(), |ae, stream| {
            read(ae, stream, index)
        })?;
        Ok(Self {
            layer,
            property,
            state,
            single_project,
            selected: None,
        })
    }

    pub fn layer(&self) -> &Layer {
        &self.layer
    }
    pub fn property(&self) -> Property {
        self.property
    }
    pub fn state(&self) -> KeyState {
        self.state
    }

    /// Edit only one existing Bezier side. Call within AeContext::with_undo_group
    /// to group multiple edits. On a failed write or readback, inspect AE before retrying.
    pub fn set_ease(&self, ctx: &AeContext, side: Side, ease: Ease) -> Result<Self> {
        let key = self.clone();
        let context = ctx.clone();
        ctx.call(move |ae| {
            let comp = edit_comp(key.single_project, || key.layer.comp.resolve_active(ae))?;
            if key.layer.locked(&context)? {
                return Err(AeError::local("layer is locked"));
            }
            if let Some(selected) = &key.selected {
                selected.confirm(ae, comp, &key.layer, key.property, key.state.index)?;
            }
            let state = with_stream(ae, &key.layer, key.property.stream(), |ae, stream| {
                let before = read(ae, stream, key.state.index)?;
                let expected = key.state.replacing(&before, side, ease)?;
                if before == expected {
                    return Ok(before);
                }
                let set = require(
                    ae.keyframe().AEGP_SetKeyframeTemporalEase,
                    "AEGP_SetKeyframeTemporalEase",
                )?;
                let data = AEGP_KeyframeEase {
                    speedF: ease.speed,
                    influenceF: ease.influence,
                };
                let (left, right) = ease_pointers(side, &data);
                // SAFETY: rechecked scalar key and independent side, in the same dispatch.
                // A null P0 leaves the opposite ease untouched. AE borrows data only here.
                unsafe {
                    check(
                        ae,
                        "AEGP_SetKeyframeTemporalEase",
                        set(stream, before.index, 0, left, right),
                    )?
                }
                let actual = read(ae, stream, before.index).map_err(|_| {
                    AeError::local("cannot confirm temporal edit; inspect the keyframe in AE")
                })?;
                if actual != expected {
                    return Err(AeError::local(
                        "unexpected temporal edit; inspect the keyframe or undo",
                    ));
                }
                Ok(actual)
            })?;
            Ok(Self { state, ..key })
        })
    }
}

fn ease_pointers(
    side: Side,
    data: &AEGP_KeyframeEase,
) -> (*const AEGP_KeyframeEase, *const AEGP_KeyframeEase) {
    match side {
        Side::Incoming => (data, std::ptr::null()),
        Side::Outgoing => (std::ptr::null(), data),
    }
}

#[cfg(test)]
mod tests;
