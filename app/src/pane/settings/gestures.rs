//! Pointer and keyboard sliders use the same values and persistence boundary.
use super::*;
use windows_sys::Win32::Foundation::HWND;

impl Action {
    pub(super) fn slider_at(&self, bounds: Rect, x: f32) -> Option<Self> {
        let fraction = || controls::slider_fraction(bounds, x);
        let channel = || (fraction() * 255.0).round() as u8;
        let percent = || (fraction() * 100.0).round() as u8;
        Some(match *self {
            Self::Channel(c, _) => Self::Channel(c, channel()),
            Self::AccentChannel(c, _) => Self::AccentChannel(c, channel()),
            Self::Strength(_) => Self::Strength(percent()),
            Self::Opacity(_) => Self::Opacity(percent()),
            Self::GridSize(_) => Self::GridSize(grid_slider_value(fraction())),
            Self::SnapGap(_) => Self::SnapGap((fraction() * snap::MAX_GAP as f32).round() as u32),
            Self::Radius(_) => Self::Radius(radius_from_pointer(bounds, x)),
            _ => return None,
        })
    }

    fn material(&self, current: Backdrop) -> Option<Backdrop> {
        match (self, current) {
            (Self::Channel(c, value), Backdrop::Solid { color, opacity }) => {
                Some(Backdrop::Solid { color: color_channel(color, *c, *value), opacity })
            }
            (Self::Strength(value), _) => Some(current.with_strength(*value)),
            (Self::Opacity(value), Backdrop::Solid { color, .. }) => {
                Some(Backdrop::Solid { color, opacity: f32::from(*value) / 100.0 })
            }
            _ => None,
        }
    }
}

impl PendingStyles {
    pub(super) fn apply(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        selected: PanelId,
        action: &Action,
        keyboard: bool,
    ) {
        if keyboard {
            // Discrete steps keep the command path (including grid rounding).
            let command = match *action {
                Action::GridSize(value) => Some(Event::SetIconGrid(value)),
                Action::Radius(value) if !interface_flags::effective_panel_shadow() => {
                    Some(Event::SetCornerRadius(value))
                }
                Action::AccentChannel(channel, value) => {
                    let color = color_channel(interface_flags::last_custom_accent(), channel, value);
                    Some(Event::SetAccentColor(luciddesk_core::AccentColor::Custom(color)))
                }
                _ => None,
            };
            if let Some(command) = command {
                if let Err(error) = handle(state, selected, command) {
                    crate::error_report::error_in(hwnd as isize, "settings.apply", &error);
                }
                return;
            }
        }
        {
            let mut app = state.borrow_mut();
            match *action {
                Action::GridSize(value) => {
                    self.grid.get_or_insert(app.workspace.pane_options().grid_scale);
                    events::preview_grid(&mut app, value);
                }
                Action::Radius(value) if !interface_flags::effective_panel_shadow() => {
                    self.radius.get_or_insert(app.workspace.pane_options().corner_radius);
                    events::preview_radius(&mut app, value);
                }
                Action::SnapGap(value) => self.snap_gap = Some(value),
                Action::AccentChannel(channel, value) => {
                    self.accent.get_or_insert(accent_color());
                    let color = color_channel(interface_flags::last_custom_accent(), channel, value);
                    events::preview_accent_color(&mut app, luciddesk_core::AccentColor::Custom(color));
                }
                _ => {
                    let Some(backdrop) = action.material(app.visible_appearance().1) else { return };
                    self.material.get_or_insert(app.workspace.appearance_or_default().1);
                    events::preview_material(&mut app, backdrop);
                }
            }
        }
        // A key step is a complete gesture. A pointer can send hundreds of moves.
        if keyboard {
            self.finish(state, hwnd);
        }
    }
}
