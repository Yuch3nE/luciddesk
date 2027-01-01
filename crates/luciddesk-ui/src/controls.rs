//! Common control layout and painting, with event handling owned by the host.
//! Each control lives in a private module. Hosts import the types from this module.

mod back_button;
mod bounds;
mod button;
mod canvas;
mod check_box;
mod combo_box;
mod dropdown;
mod footer_link;
mod forward_row;
mod icon_badge;
mod info_banner;
mod inline_control;
mod link_icon;
mod list_row;
mod meta_pill;
pub mod motion;
mod navigation_item;
mod neutral_pill;
mod progress_bar;
mod reset_pill;
mod resource_tile;
mod scrollbar;
mod search_field;
mod segmented_track;
mod slider;
mod state;
mod status_pill;
mod text_field;
mod toggle;
mod tone;

pub use back_button::BackButton;
pub use bounds::{Bounds, snap_rect};
pub use button::ButtonKind;
pub use canvas::{Alignment, Canvas};
pub use check_box::CheckBox;
pub use combo_box::ComboBox;
pub use dropdown::{DropdownModel, DropdownScroll};
pub use footer_link::FooterLink;
pub use forward_row::ForwardRow;
pub use icon_badge::{BadgeTone, IconBadge};
pub use info_banner::InfoBanner;
pub use inline_control::InlineControl;
pub use link_icon::LinkIcon;
pub use list_row::ListRow;
pub use meta_pill::MetaPill;
pub use navigation_item::NavigationItem;
pub use neutral_pill::NeutralPill;
pub use progress_bar::ProgressBar;
pub use reset_pill::ResetPill;
pub use resource_tile::ResourceTile;
pub use scrollbar::{ScrollTrack, Scrollbar};
pub use search_field::SearchField;
pub use segmented_track::{Segment, SegmentLayout, SegmentedTrack};
pub use slider::SliderControl;
pub use state::State;
pub use status_pill::StatusPill;
pub use text_field::TextField;
pub use toggle::Toggle;
pub use tone::{Tone, mix_tones};

#[cfg(test)]
mod tests;
