//! Window composition, display enumeration, native surfaces and clipping.
pub mod composition;
pub mod interop;
mod monitors;
pub use monitors::{MonitorDescriptor, PixelRect, PlacementScreen, centered_origin, enumerate_monitors};
