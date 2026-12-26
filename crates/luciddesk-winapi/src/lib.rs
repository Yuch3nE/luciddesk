//! Project-generated COM, WinRT and Win32 bindings.
mod bindings;
pub mod apartment;
pub mod canvas;
pub mod checked;
pub mod gpu;
mod variant;

pub use bindings::Windows::*;
pub use windows_core as core;
