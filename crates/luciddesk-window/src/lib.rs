//! Window lifetime, geometry, frame scheduling, composition, materials and native surfaces.
pub mod composition;
pub mod frame_clock;
pub mod geometry;
pub mod interop;
pub mod materials;
mod monitors;
pub mod visibility;
pub use monitors::{MonitorDescriptor, PixelRect, PlacementScreen, centered_origin, enumerate_monitors};
