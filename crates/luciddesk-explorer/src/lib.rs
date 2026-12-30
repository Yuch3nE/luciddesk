//! Explorer member filtering and isolated Shell menu hosting.
mod discovery;
pub mod filter;
pub mod notifications;

pub use discovery::{desktop_component_released, desktop_manager_hint, desktop_view};
