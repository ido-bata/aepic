//! Built-in layer properties (transform streams) and keyframes.
//!
//! AEGP addresses layer properties through `AEGP_LayerStream` (the
//! transform set: position, scale, rotation, opacity, anchor point, ...)
//! and `AEGP_StreamRefH` handles. Effect parameters are reachable through
//! `AEGP_GetNewEffectStreamByIndex` but are not wrapped yet — use
//! [`AeContext::call`](crate::context::AeContext::call) for those.
//!
//! Stream handles are opened and disposed inside a single
//! [`AeContext::call`], so no `Stream` token ever escapes the main
//! thread.

use aepic_sys::*;

use super::time;
use crate::ae::Ae;
use crate::context::{check, AeContext};
use crate::error::{AeError, Result};
use crate::model::layer::Layer;

/// A built-in layer property stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    AnchorPoint,
    Position,
    Scale,
    Rotation,
    Opacity,
    Audio,
    Marker,
}

impl Property {
    pub(super) fn stream(self) -> AEGP_LayerStream {
        match self {
            Property::AnchorPoint => AEGP_LayerStream_ANCHORPOINT as _,
            Property::Position => AEGP_LayerStream_POSITION as _,
            Property::Scale => AEGP_LayerStream_SCALE as _,
            Property::Rotation => AEGP_LayerStream_ROTATION as _,
            Property::Opacity => AEGP_LayerStream_OPACITY as _,
            Property::Audio => AEGP_LayerStream_AUDIO as _,
            Property::Marker => AEGP_LayerStream_MARKER as _,
        }
    }
}

/// A decoded stream value. Variant follows the stream's `AEGP_StreamType`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StreamValue {
    /// One-dimensional value (rotation degrees, opacity percent, ...).
    Scalar(f64),
    /// Two-dimensional value (x, y).
    Vec2([f64; 2]),
    /// Three-dimensional value (x, y, z).
    Vec3([f64; 3]),
    /// RGBA color, components in 0..=1.
    Color { r: f64, g: f64, b: f64, a: f64 },
}

impl StreamValue {
    fn from_raw(val: &AEGP_StreamVal2, ty: AEGP_StreamType) -> Self {
        let ty = ty as i64;
        unsafe {
            if ty == AEGP_StreamType_COLOR as i64 {
                StreamValue::Color {
                    r: val.color.redF,
                    g: val.color.greenF,
                    b: val.color.blueF,
                    a: val.color.alphaF,
                }
            } else if ty == AEGP_StreamType_ThreeD_SPATIAL as i64
                || ty == AEGP_StreamType_ThreeD as i64
            {
                StreamValue::Vec3([val.three_d.x, val.three_d.y, val.three_d.z])
            } else if ty == AEGP_StreamType_TwoD_SPATIAL as i64 || ty == AEGP_StreamType_TwoD as i64
            {
                StreamValue::Vec2([val.two_d.x, val.two_d.y])
            } else {
                StreamValue::Scalar(val.one_d)
            }
        }
    }

    fn write_raw(&self, val: &mut AEGP_StreamVal2, ty: AEGP_StreamType) -> Result<()> {
        let ty = ty as i64;
        match self {
            StreamValue::Vec3(v)
                if ty == AEGP_StreamType_ThreeD_SPATIAL as i64
                    || ty == AEGP_StreamType_ThreeD as i64 =>
            {
                val.three_d = AEGP_ThreeDVal {
                    x: v[0],
                    y: v[1],
                    z: v[2],
                };
            }
            StreamValue::Vec2(v)
                if ty == AEGP_StreamType_TwoD_SPATIAL as i64
                    || ty == AEGP_StreamType_TwoD as i64 =>
            {
                val.two_d = AEGP_TwoDVal { x: v[0], y: v[1] };
            }
            StreamValue::Color { r, g, b, a } if ty == AEGP_StreamType_COLOR as i64 => {
                val.color = AEGP_ColorVal {
                    alphaF: *a,
                    redF: *r,
                    greenF: *g,
                    blueF: *b,
                };
            }
            StreamValue::Scalar(v) if ty == AEGP_StreamType_OneD as i64 => {
                val.one_d = *v;
            }
            _ => {
                return Err(AeError::local(format!(
                    "value variant does not match stream type {ty}"
                )))
            }
        }
        Ok(())
    }
}

/// Keyframe interpolation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Linear,
    Bezier,
    Hold,
}

impl Interpolation {
    fn to_ffi(self) -> AEGP_KeyframeInterpolationType {
        match self {
            Interpolation::Linear => AEGP_KeyInterp_LINEAR as _,
            Interpolation::Bezier => AEGP_KeyInterp_BEZIER as _,
            Interpolation::Hold => AEGP_KeyInterp_HOLD as _,
        }
    }
    fn from_ffi(v: AEGP_KeyframeInterpolationType) -> Self {
        let v = v as i64;
        if v == AEGP_KeyInterp_BEZIER as i64 {
            Interpolation::Bezier
        } else if v == AEGP_KeyInterp_HOLD as i64 {
            Interpolation::Hold
        } else {
            Interpolation::Linear
        }
    }
}

/// A single keyframe on a property stream.
#[derive(Clone, Copy, Debug)]
pub struct Keyframe {
    /// 0-based index within the stream.
    pub index: i32,
    /// Time in seconds (comp time).
    pub time_secs: f64,
    /// Interpolation mode.
    pub interpolation: Interpolation,
}

/// Keep a suite-owned resource inside its dispatch, including early returns.
pub(super) struct OnDrop<F: FnMut()>(pub(super) F);

impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)()
    }
}

/// Open `which` stream on `layer`'s resolved handle, run `f` with the
/// raw ref, dispose.
pub(super) fn with_stream<R>(
    ae: &Ae,
    layer: &Layer,
    which: AEGP_LayerStream,
    f: impl FnOnce(&Ae, AEGP_StreamRefH) -> Result<R>,
) -> Result<R> {
    let layer_h = layer.resolve(ae)?;
    let dispose = ae
        .stream()
        .AEGP_DisposeStream
        .ok_or_else(|| AeError::local("AEGP_DisposeStream missing"))?;
    let mut stream_h: AEGP_StreamRefH = std::ptr::null_mut();
    let get = ae
        .stream()
        .AEGP_GetNewLayerStream
        .ok_or_else(|| AeError::local("AEGP_GetNewLayerStream missing"))?;
    unsafe {
        check(
            ae,
            "AEGP_GetNewLayerStream",
            get(ae.plugin_id(), layer_h, which, &mut stream_h),
        )?
    };
    if stream_h.is_null() {
        return Err(AeError::local("AEGP_GetNewLayerStream returned null"));
    }
    let _owned = OnDrop(|| {
        // SAFETY: this stream was opened above and never escapes this call.
        unsafe {
            let _ = dispose(stream_h);
        }
    });
    f(ae, stream_h)
}

impl Layer {
    /// Read a built-in property at `time_secs` (comp time).
    pub fn property_value(
        &self,
        ctx: &AeContext,
        property: Property,
        time_secs: f64,
    ) -> Result<StreamValue> {
        let this = self.clone();
        ctx.call(move |ae| {
            let layer_h = this.resolve(ae)?;
            let t = time::seconds_to_time(time_secs);
            let mut val: AEGP_StreamVal2 = unsafe { std::mem::zeroed() };
            let mut ty: AEGP_StreamType = 0;
            let f = ae
                .stream()
                .AEGP_GetLayerStreamValue
                .ok_or_else(|| AeError::local("AEGP_GetLayerStreamValue missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_GetLayerStreamValue",
                    f(
                        layer_h,
                        property.stream(),
                        AEGP_LTimeMode_CompTime as AEGP_LTimeMode,
                        &t,
                        0,
                        &mut val,
                        &mut ty,
                    ),
                )?
            };
            Ok(StreamValue::from_raw(&val, ty))
        })
    }

    /// Set a built-in property at `time_secs`.
    ///
    /// When `keyframe` is true a keyframe is inserted at that time and
    /// its value written; `AEGP_InsertKeyframe` is a no-op when a
    /// keyframe already exists there, so repeated calls update in place.
    /// Otherwise the static stream value is written (only legal on
    /// unkeyed streams — AE rejects it otherwise).
    pub fn set_property(
        &self,
        ctx: &AeContext,
        property: Property,
        value: StreamValue,
        time_secs: f64,
        keyframe: bool,
    ) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            let t = time::seconds_to_time(time_secs);
            with_stream(ae, &this, property.stream(), |ae, stream_h| {
                let mut ty: AEGP_StreamType = 0;
                let get_ty = ae
                    .stream()
                    .AEGP_GetStreamType
                    .ok_or_else(|| AeError::local("AEGP_GetStreamType missing"))?;
                unsafe { check(ae, "AEGP_GetStreamType", get_ty(stream_h, &mut ty))? };
                let mut sv = AEGP_StreamValue2 {
                    streamH: stream_h,
                    val: unsafe { std::mem::zeroed() },
                };
                value.write_raw(&mut sv.val, ty)?;
                if keyframe {
                    let mut idx: AEGP_KeyframeIndex = 0;
                    let ins = ae
                        .keyframe()
                        .AEGP_InsertKeyframe
                        .ok_or_else(|| AeError::local("AEGP_InsertKeyframe missing"))?;
                    unsafe {
                        check(
                            ae,
                            "AEGP_InsertKeyframe",
                            ins(
                                stream_h,
                                AEGP_LTimeMode_CompTime as AEGP_LTimeMode,
                                &t,
                                &mut idx,
                            ),
                        )?
                    };
                    let set_kf = ae
                        .keyframe()
                        .AEGP_SetKeyframeValue
                        .ok_or_else(|| AeError::local("AEGP_SetKeyframeValue missing"))?;
                    unsafe { check(ae, "AEGP_SetKeyframeValue", set_kf(stream_h, idx, &sv)) }
                } else {
                    let set = ae
                        .stream()
                        .AEGP_SetStreamValue
                        .ok_or_else(|| AeError::local("AEGP_SetStreamValue missing"))?;
                    unsafe {
                        check(
                            ae,
                            "AEGP_SetStreamValue",
                            set(ae.plugin_id(), stream_h, &mut sv),
                        )
                    }
                }
            })
        })
    }

    /// Insert or update the keyframe at `time_secs`.
    pub fn set_keyframe(
        &self,
        ctx: &AeContext,
        property: Property,
        value: StreamValue,
        time_secs: f64,
    ) -> Result<()> {
        self.set_property(ctx, property, value, time_secs, true)
    }

    /// Delete the keyframe at `time_secs`, if one exists there.
    pub fn delete_keyframe(
        &self,
        ctx: &AeContext,
        property: Property,
        time_secs: f64,
    ) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            with_stream(ae, &this, property.stream(), |ae, stream_h| {
                let kfs = this.property_keyframes_inner(ae, stream_h)?;
                let Some(kf) = kfs.iter().find(|k| (k.time_secs - time_secs).abs() < 1e-6) else {
                    return Ok(());
                };
                let del = ae
                    .keyframe()
                    .AEGP_DeleteKeyframe
                    .ok_or_else(|| AeError::local("AEGP_DeleteKeyframe missing"))?;
                unsafe { check(ae, "AEGP_DeleteKeyframe", del(stream_h, kf.index)) }
            })
        })
    }

    /// Set interpolation for the keyframe nearest `time_secs`.
    pub fn set_keyframe_interpolation(
        &self,
        ctx: &AeContext,
        property: Property,
        time_secs: f64,
        interpolation: Interpolation,
    ) -> Result<()> {
        let this = self.clone();
        ctx.call(move |ae| {
            with_stream(ae, &this, property.stream(), |ae, stream_h| {
                let kfs = this.property_keyframes_inner(ae, stream_h)?;
                let Some(kf) = kfs.iter().min_by(|a, b| {
                    (a.time_secs - time_secs)
                        .abs()
                        .partial_cmp(&(b.time_secs - time_secs).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                }) else {
                    return Err(AeError::local("no keyframe near that time"));
                };
                let set_i = ae
                    .keyframe()
                    .AEGP_SetKeyframeInterpolation
                    .ok_or_else(|| AeError::local("AEGP_SetKeyframeInterpolation missing"))?;
                let v = interpolation.to_ffi();
                unsafe {
                    check(
                        ae,
                        "AEGP_SetKeyframeInterpolation",
                        set_i(stream_h, kf.index, v, v),
                    )
                }
            })
        })
    }

    /// Keyframe listing shared by the public methods (runs inside
    /// `with_stream` on the main thread).
    fn property_keyframes_inner(
        &self,
        ae: &Ae,
        stream_h: AEGP_StreamRefH,
    ) -> Result<Vec<Keyframe>> {
        let num_kfs = ae
            .keyframe()
            .AEGP_GetStreamNumKFs
            .ok_or_else(|| AeError::local("AEGP_GetStreamNumKFs missing"))?;
        let get_time = ae
            .keyframe()
            .AEGP_GetKeyframeTime
            .ok_or_else(|| AeError::local("AEGP_GetKeyframeTime missing"))?;
        let get_interp = ae
            .keyframe()
            .AEGP_GetKeyframeInterpolation
            .ok_or_else(|| AeError::local("AEGP_GetKeyframeInterpolation missing"))?;
        let mut count: A_long = 0;
        unsafe { check(ae, "AEGP_GetStreamNumKFs", num_kfs(stream_h, &mut count))? };
        let mut out = Vec::with_capacity(count.max(0) as usize);
        for i in 0..count {
            let mut kt = A_Time { value: 0, scale: 0 };
            unsafe {
                check(
                    ae,
                    "AEGP_GetKeyframeTime",
                    get_time(
                        stream_h,
                        i,
                        AEGP_LTimeMode_CompTime as AEGP_LTimeMode,
                        &mut kt,
                    ),
                )?
            };
            let (mut inner, mut outer) = (0, 0);
            let _ = unsafe { get_interp(stream_h, i, &mut inner, &mut outer) };
            out.push(Keyframe {
                index: i,
                time_secs: time::time_to_seconds(&kt),
                interpolation: Interpolation::from_ffi(outer),
            });
        }
        Ok(out)
    }

    /// Keyframes of a property stream, in time order.
    pub fn property_keyframes(&self, ctx: &AeContext, property: Property) -> Result<Vec<Keyframe>> {
        let this = self.clone();
        ctx.call(move |ae| {
            with_stream(ae, &this, property.stream(), |ae, stream_h| {
                this.property_keyframes_inner(ae, stream_h)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_of(v: StreamValue) -> (AEGP_StreamVal2, AEGP_StreamType) {
        let ty = match v {
            StreamValue::Scalar(_) => AEGP_StreamType_OneD as _,
            StreamValue::Vec2(_) => AEGP_StreamType_TwoD as _,
            StreamValue::Vec3(_) => AEGP_StreamType_ThreeD as _,
            StreamValue::Color { .. } => AEGP_StreamType_COLOR as _,
        };
        let mut val = AEGP_StreamVal2 { one_d: 0.0 };
        // SAFETY: test-only union initialization; every byte is written
        // by `write_raw` before `from_raw` reads the matching variant.
        unsafe {
            std::ptr::write_bytes(
                &mut val as *mut _ as *mut u8,
                0,
                std::mem::size_of_val(&val),
            )
        };
        v.write_raw(&mut val, ty).unwrap();
        (val, ty)
    }

    #[test]
    fn stream_value_roundtrip() {
        for v in [
            StreamValue::Scalar(45.0),
            StreamValue::Vec2([10.0, -20.0]),
            StreamValue::Vec3([1.0, 2.0, 3.0]),
            StreamValue::Color {
                r: 1.0,
                g: 0.5,
                b: 0.25,
                a: 1.0,
            },
        ] {
            let (val, ty) = raw_of(v);
            assert_eq!(StreamValue::from_raw(&val, ty), v);
        }
    }

    #[test]
    fn mismatched_variant_is_rejected() {
        let mut val = AEGP_StreamVal2 { one_d: 0.0 };
        // SAFETY: zero-initialized before the typed write below.
        unsafe {
            std::ptr::write_bytes(
                &mut val as *mut _ as *mut u8,
                0,
                std::mem::size_of_val(&val),
            )
        };
        let err = StreamValue::Scalar(1.0)
            .write_raw(&mut val, AEGP_StreamType_COLOR as _)
            .unwrap_err();
        assert!(err.message.contains("does not match"));
    }

    #[test]
    fn interpolation_mapping() {
        assert_eq!(
            Interpolation::Linear.to_ffi() as i64,
            AEGP_KeyInterp_LINEAR as i64
        );
        assert_eq!(
            Interpolation::Bezier.to_ffi() as i64,
            AEGP_KeyInterp_BEZIER as i64
        );
        assert_eq!(
            Interpolation::Hold.to_ffi() as i64,
            AEGP_KeyInterp_HOLD as i64
        );
        assert_eq!(
            Interpolation::from_ffi(AEGP_KeyInterp_BEZIER as _),
            Interpolation::Bezier
        );
        assert_eq!(
            Interpolation::from_ffi(AEGP_KeyInterp_HOLD as _),
            Interpolation::Hold
        );
        assert_eq!(Interpolation::from_ffi(0), Interpolation::Linear);
    }
}
