//! Typed domain model for the safe AEGP API.
//!
//! Handles ([`Item`], [`Project`], [`Comp`], [`Layer`]) wrap raw AEGP
//! pointers behind `Copy` newtypes; every operation takes an
//! [`AeContext`](crate::AeContext) and is marshalled onto the AE main
//! thread. [`time`] holds the `A_Time`/`A_Ratio` conversion helpers.

pub mod layer;
pub mod project;
pub mod property;
pub(crate) mod time;

pub use layer::Layer;
pub use project::{Comp, Item, ItemKind, Project};
pub use property::{Interpolation, Keyframe, Property, StreamValue};
