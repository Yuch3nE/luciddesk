//! Windows Composition material recipes shared by desktop surfaces and dialogs.
//! The host supplies the window, backdrop choice and theme. A recipe never
//! mutates the user's preference when a source is unavailable.
mod acrylic;
mod brush;
mod cache;
mod fallback;
pub mod glass;
mod graph;
mod layer;
mod mica;
mod palette;
mod solid;
mod transition;

use acrylic::acrylic_palette;
pub use brush::{Background, MaterialHost};
pub use cache::MaterialResources;
pub use fallback::fallback_color;
pub use fallback::{
    MaterialTarget, acrylic_fallback, effects_enabled, is_live_material,
    transient_backdrop_enabled, try_effect, uses_wallpaper,
};
pub use mica::mica_fallback_channel;
use mica::mica_palette;
pub use palette::material_colors;
pub use solid::{solid_backdrop, solid_color};
pub use transition::{MaterialTransition, ease_out};

#[cfg(test)]
mod tests;
