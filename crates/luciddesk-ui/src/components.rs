//! Layout of compound controls in DIPs. Hosts supply measured labels and bind actions.
mod button_group;
mod card;
mod checkbox_group;
mod grid;
mod resource_grid;
mod slider_row;
mod toggle_group;

pub use button_group::ButtonGroup;
pub use card::{CardLayout, SettingsCard};
pub use checkbox_group::CheckboxGroup;
pub use resource_grid::ResourceGrid;
pub use slider_row::SliderRow;
pub use toggle_group::{ToggleGroup, ToggleRow};

pub const GAP: f32 = 8.0;
pub const INSET: f32 = 16.0;

/// Convert group indices and counts to layout units at the geometry boundary.
#[expect(
    clippy::cast_precision_loss,
    reason = "Visible rows and columns fit in the exact integer range of f32"
)]
fn units(count: usize) -> f32 {
    count as f32
}

#[cfg(test)]
mod tests;
