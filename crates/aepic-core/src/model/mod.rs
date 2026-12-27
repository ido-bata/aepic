//! Typed domain model for the safe AEGP API.
//!
//! Handles ([`Item`], [`Project`], [`Comp`], [`Layer`]) are identity
//! tokens — stable AEGP IDs plus project identity, never cached raw
//! pointers. Every operation takes an [`AeContext`](crate::AeContext)
//! and re-resolves fresh `AEGP_*H` handles on the AE main thread, so
//! objects deleted by any path (safe API, AE UI, undo, ExtendScript)
//! fail with a clean error rather than a stale-pointer dereference.
//! [`time`] holds the `A_Time`/`A_Ratio` helpers.

pub mod layer;
pub mod project;
pub mod property;
pub mod temporal;
pub(crate) mod time;

pub use layer::{LabelId, Layer};
pub use project::{Comp, Item, ItemKind, Project};
pub use property::{Interpolation, Keyframe, Property, StreamValue};
