//! Typed domain model for the safe AEGP API.
//!
//! Handles ([`Item`], [`Project`], [`Comp`], [`Layer`]) wrap raw AEGP
//! pointers behind `Send + Sync` tokens; every operation takes an
//! [`AeContext`](crate::AeContext) and is marshalled onto the AE main
//! thread. Each handle carries a `HandleState` validity node (see the
//! `lifetime` module) so framework-observable deletions invalidate the
//! handle and its descendants. [`time`] holds the `A_Time`/`A_Ratio` helpers.

pub mod layer;
pub(crate) mod lifetime;
pub mod project;
pub mod property;
pub(crate) mod time;

pub use layer::Layer;
pub use project::{Comp, Item, ItemKind, Project};
pub use property::{Interpolation, Keyframe, Property, StreamValue};
