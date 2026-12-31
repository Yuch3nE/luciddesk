//! Common control layout and painting, with event handling owned by the host.
use crate::control_style::{self as style, Palette};
pub mod motion;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Bounds {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn inset(self, x: f32, y: f32) -> Self {
        Self::new(
            self.x + x,
            self.y + y,
            (self.width - 2.0 * x).max(0.0),
            (self.height - 2.0 * y).max(0.0),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Tone {
    Surface,
    Hover,
    Border,
    Ink,
    Disabled,
    Accent,
    OnAccent,
    AccentHover,
    ScrollThumb,
    Muted,
    DisabledSurface,
    DisabledBorder,
    HoverBorder,
    AccentInk,
    Selection,
    Success,
    Danger,
    Info,
}

impl Tone {
    pub const ALL: [Self; 18] = [
        Self::Surface,
        Self::Hover,
        Self::Border,
        Self::Ink,
        Self::Disabled,
        Self::Accent,
        Self::OnAccent,
        Self::AccentHover,
        Self::ScrollThumb,
        Self::Muted,
        Self::DisabledSurface,
        Self::DisabledBorder,
        Self::HoverBorder,
        Self::AccentInk,
        Self::Selection,
        Self::Success,
        Self::Danger,
        Self::Info,
    ];

    pub const fn rgb(self, palette: &Palette) -> u32 {
        match self {
            Self::Surface => palette.button,
            Self::Hover => palette.button_hover,
            Self::Border => palette.border,
            Self::Ink => palette.ink,
            Self::Disabled => palette.disabled,
            Self::Accent => palette.accent,
            Self::OnAccent => palette.on_accent,
            Self::AccentHover => palette.primary_hover,
            Self::ScrollThumb => palette.scroll_thumb,
            Self::Muted => palette.muted,
            Self::DisabledSurface => palette.disabled_surface,
            Self::DisabledBorder => palette.disabled_border,
            Self::HoverBorder => palette.hover_border,
            Self::AccentInk => palette.accent_ink,
            Self::Selection => palette.selection,
            Self::Success => palette.success,
            Self::Danger => palette.danger,
            Self::Info => palette.info,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Alignment {
    Center,
    SelectedCenter,
    Leading,
    Icon,
    ActionIcon,
    Supporting,
    Pill,
}

pub trait Canvas {
    type Error;

    fn fill(&mut self, bounds: Bounds, radius: f32, tone: Tone);
    fn fill_rgb(&mut self, bounds: Bounds, radius: f32, rgb: [f32; 3]) -> Result<(), Self::Error>;
    fn fill_rgba(&mut self, bounds: Bounds, radius: f32, rgba: [f32; 4]) {
        if rgba[3] >= 0.99 {
            let _ = self.fill_rgb(bounds, radius, [rgba[0], rgba[1], rgba[2]]);
        }
    }
    fn stroke(&mut self, bounds: Bounds, radius: f32, thickness: f32, tone: Tone);
    fn stroke_rgb(
        &mut self,
        bounds: Bounds,
        radius: f32,
        thickness: f32,
        _rgb: [f32; 3],
    ) -> Result<(), Self::Error> {
        self.stroke(bounds, radius, thickness, Tone::Border);
        Ok(())
    }
    fn stroke_rgba(&mut self, bounds: Bounds, radius: f32, thickness: f32, rgba: [f32; 4]) {
        if rgba[3] >= 0.99 {
            let _ = self.stroke_rgb(bounds, radius, thickness, [rgba[0], rgba[1], rgba[2]]);
        } else {
            self.stroke(bounds, radius, thickness, Tone::Border);
        }
    }
    fn elevation_border(
        &mut self,
        bounds: Bounds,
        radius: f32,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        match kind {
            style::ElevationKind::Accent => {}
            style::ElevationKind::Control | style::ElevationKind::TextField => {
                self.stroke_between(
                    bounds,
                    radius,
                    1.0,
                    Tone::Border,
                    Tone::HoverBorder,
                    hover.max(press),
                );
            }
        }
    }
    fn fill_circle(&mut self, _cx: f32, _cy: f32, _radius: f32, _rgba: [f32; 4]) {}
    fn stroke_circle(
        &mut self,
        _cx: f32,
        _cy: f32,
        _radius: f32,
        _thickness: f32,
        _rgba: [f32; 4],
    ) {}
    fn icon_transformed(
        &mut self,
        bounds: Bounds,
        glyph: &str,
        tone: Tone,
        dx: f32,
        dy: f32,
        _radians: f32,
    ) {
        self.text(
            Bounds::new(bounds.x + dx, bounds.y + dy, bounds.width, bounds.height),
            glyph,
            Alignment::Icon,
            tone,
        );
    }
    fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone);
    fn palette(&self) -> &Palette;
    fn translucent_fills(&self) -> bool { false }

    fn stroke_between(
        &mut self,
        bounds: Bounds,
        radius: f32,
        thickness: f32,
        from: Tone,
        to: Tone,
        progress: f32,
    ) {
        if progress <= 0.0 || progress >= 1.0 {
            self.stroke(bounds, radius, thickness, if progress <= 0.0 { from } else { to });
            return;
        }
        let rgb = mix_tones(from, to, self.palette(), progress);
        if self.stroke_rgb(bounds, radius, thickness, rgb).is_err() {
            self.stroke(bounds, radius, thickness, if progress < 0.5 { from } else { to });
        }
    }

    fn fill_between(&mut self, bounds: Bounds, radius: f32, from: Tone, to: Tone, progress: f32) {
        if progress <= 0.0 || progress >= 1.0 {
            self.fill(bounds, radius, if progress <= 0.0 { from } else { to });
            return;
        }
        let rgb = mix_tones(from, to, self.palette(), progress);
        if self.fill_rgb(bounds, radius, rgb).is_err() {
            self.fill(bounds, radius, if progress < 0.5 { from } else { to });
        }
    }
}

pub fn mix_tones(from: Tone, to: Tone, palette: &Palette, progress: f32) -> [f32; 3] {
    let from = from.rgb(palette);
    let to = to.rgb(palette);
    [16, 8, 0].map(|shift| {
        let a = ((from >> shift) & 255) as f32;
        let b = ((to >> shift) & 255) as f32;
        (a + (b - a) * progress) / 255.0
    })
}

#[derive(Clone, Copy)]
pub struct State {
    pub enabled: bool,
    pub active: bool,
    pub focused: bool,
}

impl State {
    fn text(self) -> Tone {
        if self.enabled {
            Tone::Ink
        } else {
            Tone::Disabled
        }
    }

    fn surface(self) -> Tone {
        if !self.enabled {
            Tone::DisabledSurface
        } else if self.active {
            Tone::Hover
        } else {
            Tone::Surface
        }
    }

    fn focus(self, canvas: &mut impl Canvas, bounds: Bounds) {
        if self.enabled && self.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
    }
}

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Selected,
}

impl ButtonKind {
    pub fn paint(self, canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State) {
        self.paint_with_hover(canvas, bounds, label, state, f32::from(u8::from(state.active)));
    }

    pub fn paint_with_hover(self, canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State, hover: f32) {
        self.paint_animated(canvas, bounds, label, state, hover, 0.0);
    }

    pub fn paint_animated(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        self.paint_surface(canvas, bounds, label, state, hover, press, 1.0);
    }

    pub(crate) fn material_fill(dark: bool, enabled: bool, hover: f32, press: f32) -> [f32; 4] {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if !enabled {
            if dark { [1.0, 1.0, 1.0, 0.0419] } else { [0.976, 0.976, 0.976, 0.30] }
        } else if dark {
            let base = 0.0605 + (0.0837 - 0.0605) * hover;
            let alpha = base + (0.0326 - base) * press;
            [1.0, 1.0, 1.0, alpha]
        } else {
            let base = 0.70 + (0.52 - 0.70) * hover;
            let alpha = base + (0.32 - base) * press;
            [1.0, 1.0, 1.0, alpha]
        }
    }

    pub(crate) fn paint_on_material(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let dark = canvas.palette().dark;
        let primary = matches!(self, Self::Primary);
        if primary && state.enabled {
            // WinUI 3 AccentFillColorDefault: crisp opaque fill on material surfaces.
            self.paint_surface(canvas, bounds, label, state, hover, press, 1.0);
            return;
        }
        // WinUI 3 ControlFillColorDefault / Secondary / Tertiary / Disabled on Mica/Acrylic/Glass.
        let fill = Self::material_fill(dark, state.enabled, hover, press);
        canvas.fill_rgba(bounds, style::RADIUS, fill);
        if !state.enabled {
            canvas.stroke_rgba(
                bounds,
                style::RADIUS,
                1.0,
                canvas.palette().neutral(if dark { 0.0698 } else { 0.0578 }),
            );
        } else if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        } else {
            canvas.elevation_border(
                bounds,
                style::RADIUS,
                style::ElevationKind::Control,
                hover,
                press,
            );
        }
        let text = if state.enabled { Tone::Ink } else { Tone::Disabled };
        let text_bounds = Bounds { y: bounds.y + 0.5 * press, ..bounds };
        canvas.text(text_bounds, label, Alignment::Center, text);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_surface<C: Canvas>(
        self,
        canvas: &mut C,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
        opacity: f32,
    ) {
        let fill = |canvas: &mut C, [r, g, b]: [f32; 3], fallback| {
            if opacity < 1.0 {
                canvas.fill_rgba(bounds, style::RADIUS, [r, g, b, opacity]);
            } else if canvas.fill_rgb(bounds, style::RADIUS, [r, g, b]).is_err() {
                canvas.fill(bounds, style::RADIUS, fallback);
            }
        };
        let fill_between = |canvas: &mut C, from, to, progress| {
            if opacity < 1.0 {
                let rgb = mix_tones(from, to, canvas.palette(), progress);
                fill(canvas, rgb, from);
            } else {
                canvas.fill_between(bounds, style::RADIUS, from, to, progress);
            }
        };
        let primary = matches!(self, Self::Primary);
        let selected = state.enabled && matches!(self, Self::Selected);
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let text = match (self, state.enabled) {
            (Self::Primary, true) => {
                let effective = (hover * (1.0 - 0.65 * press)).clamp(0.0, 1.0);
                if press > 0.0 {
                    let base = mix_tones(Tone::Accent, Tone::AccentHover, canvas.palette(), effective);
                    let darkened = base.map(|channel| (channel * (1.0 - 0.12 * press)).clamp(0.0, 1.0));
                    fill(canvas, darkened, Tone::Accent);
                } else {
                    fill_between(canvas, Tone::Accent, Tone::AccentHover, effective);
                }
                Tone::OnAccent
            }
            (Self::Secondary, true) => {
                if press > 0.0 {
                    let hovered = mix_tones(Tone::Surface, Tone::Hover, canvas.palette(), hover.max(0.5));
                    let edge = mix_tones(Tone::Hover, Tone::Border, canvas.palette(), 0.28);
                    let pressed = std::array::from_fn(|i| hovered[i] + (edge[i] - hovered[i]) * press);
                    fill(canvas, pressed, Tone::Hover);
                } else {
                    fill_between(canvas, Tone::Surface, Tone::Hover, hover);
                }
                Tone::Ink
            }
            (Self::Selected, true) => {
                if press > 0.0 {
                    fill_between(canvas, Tone::Selection, Tone::Accent, 0.10 * press);
                } else {
                    fill_between(canvas, Tone::Selection, Tone::Selection, 0.0);
                }
                Tone::AccentInk
            }
            (_, false) => {
                fill_between(canvas, Tone::DisabledSurface, Tone::DisabledSurface, 0.0);
                Tone::Disabled
            }
        };
        if primary && state.enabled {
            if state.focused {
                let inset = style::PRIMARY_FOCUS_INSET;
                canvas.stroke(
                    bounds.inset(inset, inset),
                    style::RADIUS - inset,
                    style::FOCUS_STROKE,
                    Tone::OnAccent,
                );
            } else {
                canvas.elevation_border(
                    bounds,
                    style::RADIUS,
                    style::ElevationKind::Accent,
                    hover,
                    press,
                );
            }
        } else if !state.enabled {
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        } else if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        } else if selected {
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::Accent);
        } else {
            canvas.elevation_border(
                bounds,
                style::RADIUS,
                style::ElevationKind::Control,
                hover,
                press,
            );
        }
        canvas.text(
            bounds.inset(style::BUTTON_PADDING / 2.0, 0.0),
            label,
            Alignment::Center,
            text,
        );
    }
}

pub struct TextField;

impl TextField {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, state: State) {
        canvas.fill(
            bounds,
            style::RADIUS,
            if state.enabled {
                Tone::Surface
            } else {
                Tone::DisabledSurface
            },
        );
        if !state.enabled {
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        } else if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        } else {
            canvas.elevation_border(
                bounds,
                style::RADIUS,
                style::ElevationKind::TextField,
                f32::from(u8::from(state.active)),
                0.0,
            );
        }
    }
}

pub struct ComboBox;

impl ComboBox {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State, open: bool) {
        Self::paint_animated(
            canvas,
            bounds,
            label,
            state,
            open,
            f32::from(u8::from(state.active)),
            0.0,
        );
    }

    pub fn paint_animated(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        open: bool,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if !state.enabled {
            canvas.fill(bounds, style::RADIUS, Tone::DisabledSurface);
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        } else {
            // The open popup keeps the resting fill; only hover and press lighten it.
            canvas.fill_between(bounds, style::RADIUS, Tone::Surface, Tone::Hover, hover.max(press));
            canvas.elevation_border(bounds, style::RADIUS, style::ElevationKind::Control, hover, press);
            // Keyboard focus only: WinUI's PointerFocused state has no highlight ring.
            if state.focused {
                let ring = style::COMBO_FOCUS_INSET;
                canvas.stroke(
                    Bounds::new(bounds.x - ring, bounds.y - ring, bounds.width + 2.0 * ring, bounds.height + 2.0 * ring),
                    style::COMBO_FOCUS_RADIUS,
                    style::FOCUS_STROKE,
                    Tone::Ink,
                );
                let accent = style::Palette::rgba(canvas.palette().accent, 1.0);
                canvas.fill_rgba(
                    Bounds::new(
                        bounds.x + 1.0,
                        bounds.y + (bounds.height - style::PILL_HEIGHT) / 2.0,
                        style::PILL_WIDTH,
                        style::PILL_HEIGHT,
                    ),
                    style::PILL_RADIUS,
                    accent,
                );
            }
        }
        let inset = if bounds.width < 112.0 { 8.0 } else { style::COMBO_TEXT_INSET };
        let icon_width = style::ICON_SIZE;
        let label_width =
            (bounds.width - inset - style::COMBO_CHEVRON_INSET - icon_width - style::ICON_GAP)
                .max(1.0);
        canvas.text(
            Bounds::new(bounds.x + inset, bounds.y, label_width, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
        let nudge = if state.enabled && !open { 1.0 * hover + 0.75 * press } else { 0.0 };
        canvas.text(
            Bounds::new(
                bounds.x + bounds.width - style::COMBO_CHEVRON_INSET - icon_width,
                bounds.y + nudge,
                icon_width,
                bounds.height,
            ),
            if open {
                style::CHEVRON_UP
            } else {
                style::CHEVRON_DOWN
            },
            Alignment::Icon,
            if !state.enabled {
                Tone::Disabled
            } else if state.focused {
                Tone::Ink
            } else {
                Tone::Muted
            },
        );
    }
}

/// A destination in a sidebar or a horizontal navigation row.
pub struct NavigationItem<'a> {
    pub icon: &'a str,
    pub selected: bool,
}

impl NavigationItem<'_> {
    pub const HEIGHT: f32 = 36.0;
    pub const LABEL_INSET: f32 = 48.0;
    pub const END_INSET: f32 = 12.0;
    pub const SIDEBAR_ICON_INSET: f32 = 12.0;
    pub const SIDEBAR_LABEL_INSET: f32 = 40.0;

    pub fn paint(self, canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State) {
        self.paint_insets(canvas, bounds, label, state, [18.0, Self::LABEL_INSET], true);
    }

    pub fn paint_sidebar_with_indicator(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        draw_indicator: bool,
    ) {
        self.paint_insets(
            canvas,
            bounds,
            label,
            state,
            [Self::SIDEBAR_ICON_INSET, Self::SIDEBAR_LABEL_INSET],
            draw_indicator,
        );
    }

    fn paint_insets(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        [icon_inset, label_inset]: [f32; 2],
        draw_indicator: bool,
    ) {
        let selected = state.enabled && self.selected;
        if selected || (state.enabled && state.active) {
            canvas.fill(bounds, style::RADIUS, if selected { Tone::Selection } else { Tone::Hover });
        }
        if selected && draw_indicator {
            canvas.fill(
                Bounds::new(bounds.x + 3.0, bounds.y + (bounds.height - 16.0) / 2.0, 3.0, 16.0),
                1.5,
                Tone::Accent,
            );
        }
        state.focus(canvas, bounds);
        let tone = if selected { Tone::AccentInk } else { state.text() };
        canvas.text(
            Bounds::new(bounds.x + icon_inset, bounds.y, 20.0, bounds.height),
            self.icon,
            Alignment::ActionIcon,
            tone,
        );
        canvas.text(
            Bounds::new(
                bounds.x + label_inset,
                bounds.y,
                (bounds.width - label_inset - Self::END_INSET).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            tone,
        );
    }
}

/// Low-emphasis actions share the same frame and icon grid.
#[derive(Clone, Copy)]
pub enum InlineControl<'a> {
    Quiet(&'a str),
    Icon { glyph: &'a str, selected: bool },
    Disclosure { expanded: bool, tinted: bool },
    SectionDisclosure { expanded: bool },
    Link(&'a str),
}

impl InlineControl<'_> {
    const COMPACT_INSET: f32 = 4.0;
    pub const DISCLOSURE_LABEL_INSET: f32 =
        Self::COMPACT_INSET + style::ICON_SLOT + style::ICON_GAP;
    pub const SECTION_DISCLOSURE_PADDING: f32 = style::BUTTON_GAP;

    pub fn paint<C: Canvas>(self, canvas: &mut C, bounds: Bounds, label: &str, state: State) {
        let selected = state.enabled
            && matches!(
                self,
                Self::Icon { selected: true, .. }
                    | Self::Disclosure { expanded: true, tinted: true }
            );
        let plain_disclosure = matches!(self, Self::Disclosure { tinted: false, .. });
        if selected || state.enabled && state.active && !plain_disclosure {
            canvas.fill(
                bounds,
                style::RADIUS,
                if selected {
                    Tone::Selection
                } else {
                    Tone::Hover
                },
            );
        }
        if matches!(self, Self::SectionDisclosure { .. }) {
            if state.enabled && state.focused {
                canvas.stroke(bounds, style::RADIUS, 1.0, Tone::Accent);
            }
        } else {
            state.focus(canvas, bounds);
        }
        let accent = if state.enabled {
            Tone::AccentInk
        } else {
            Tone::Disabled
        };
        let icon_slot = |x| Bounds::new(x, bounds.y, style::ICON_SLOT, bounds.height);
        let leading = |canvas: &mut C, icon: &str, inset: f32, text: Tone| {
            let label_inset = inset + style::ICON_SLOT + style::ICON_GAP;
            canvas.text(icon_slot(bounds.x + inset), icon, Alignment::Icon, text);
            canvas.text(
                Bounds::new(
                    bounds.x + label_inset,
                    bounds.y,
                    (bounds.width - label_inset - style::ICON_GAP).max(1.0),
                    bounds.height,
                ),
                label,
                Alignment::Leading,
                text,
            );
        };
        match self {
            Self::Quiet(icon) => leading(canvas, icon, 12.0, accent),
            Self::Icon { glyph, .. } => canvas.text(
                bounds,
                glyph,
                Alignment::ActionIcon,
                if selected { accent } else { state.text() },
            ),
            Self::Disclosure { expanded, tinted } => leading(
                canvas,
                if expanded {
                    style::CHEVRON_DOWN
                } else {
                    style::CHEVRON_RIGHT
                },
                Self::COMPACT_INSET,
                if !tinted && state.active { accent } else { state.text() },
            ),
            Self::SectionDisclosure { expanded } => leading(
                canvas,
                if expanded { style::CHEVRON_DOWN } else { style::CHEVRON_RIGHT },
                Self::COMPACT_INSET + Self::SECTION_DISCLOSURE_PADDING,
                state.text(),
            ),
            Self::Link(glyph) => {
                canvas.text(
                    Bounds::new(
                        bounds.x + 8.0,
                        bounds.y,
                        (bounds.width - 40.0).max(1.0),
                        bounds.height,
                    ),
                    label,
                    Alignment::Supporting,
                    accent,
                );
                canvas.text(
                    icon_slot(bounds.x + bounds.width - 24.0),
                    glyph,
                    Alignment::Icon,
                    accent,
                );
            }
        }
    }
}

pub struct CheckBox;

impl CheckBox {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        checked: bool,
    ) {
        Self::paint_animated(
            canvas,
            bounds,
            label,
            state,
            checked,
            f32::from(u8::from(state.active)),
            0.0,
        );
    }

    pub fn paint_animated(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        checked: bool,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if state.enabled && state.active {
            canvas.fill(bounds, style::RADIUS, Tone::Hover);
        }
        state.focus(canvas, bounds);
        let shrink = if state.enabled { 0.8 * press } else { 0.0 };
        let mark = Bounds::new(
            bounds.x + 4.0 + shrink,
            bounds.y + (bounds.height - 18.0) / 2.0 + shrink,
            18.0 - 2.0 * shrink,
            18.0 - 2.0 * shrink,
        );
        if checked {
            if state.enabled {
                canvas.fill_between(mark, 4.0, Tone::Accent, Tone::AccentHover, hover * (1.0 - 0.6 * press));
            } else {
                canvas.fill(mark, 4.0, Tone::Disabled);
            }
            canvas.text(mark, style::CHECK_MARK, Alignment::Icon, Tone::OnAccent);
        } else {
            canvas.fill(mark, 4.0, state.surface());
            if state.enabled {
                let mix = mix_tones(
                    Tone::Border,
                    Tone::Muted,
                    canvas.palette(),
                    (0.55 + 0.35 * hover.max(press)).clamp(0.0, 1.0),
                );
                if canvas.stroke_rgb(mark, 4.0, 1.0, mix).is_err() {
                    canvas.stroke_between(
                        mark,
                        4.0,
                        1.0,
                        Tone::Border,
                        Tone::HoverBorder,
                        hover.max(press),
                    );
                }
            } else {
                canvas.stroke(mark, 4.0, 1.0, Tone::DisabledBorder);
            }
        }
        canvas.text(
            Bounds::new(
                bounds.x + 30.0,
                bounds.y,
                (bounds.width - 34.0).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}

pub struct Toggle {
    pub selected: bool,
    pub progress: f32,
}

impl Toggle {
    // Keep the host's hit target intact, with room for an outer focus ring.
    fn track(hit: Bounds) -> Bounds {
        hit.inset(
            (hit.width - 40.0).max(0.0) * 0.5,
            (hit.height - 20.0).max(0.0) * 0.5,
        )
    }

    pub fn thumb(track: Bounds, progress: f32) -> Bounds {
        Self::thumb_with_feedback(track, progress, 0.0, 0.0)
    }

    pub fn thumb_with_feedback(track: Bounds, progress: f32, hover: f32, press: f32) -> Bounds {
        let progress = progress.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let inset = 4.0 - hover.clamp(0.0, 1.0).max(press);
        let diameter = (track.height - 2.0 * inset).max(0.0);
        // Stretch toward the other end on press, keeping the outer edge anchored.
        let width = (diameter + 4.0 * press).min((track.width - 2.0 * inset).max(0.0));
        let travel = (track.width - 2.0 * inset - width).max(0.0);
        Bounds::new(
            track.x + inset + travel * progress,
            track.y + (track.height - diameter) * 0.5,
            width,
            diameter,
        )
    }

    pub fn paint_animated<C: Canvas>(
        self,
        canvas: &mut C,
        bounds: Bounds,
        state: State,
        palette: &Palette,
        hover: f32,
        press: f32,
    ) -> Result<(), C::Error> {
        let track = Self::track(bounds);
        let radius = track.height * 0.5;
        let rgb = Palette::unpack_rgb;
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
        };

        if !state.enabled {
            let thumb = Self::thumb(track, if self.selected { 1.0 } else { 0.0 });
            if self.selected {
                canvas.fill_rgba(track, radius, Palette::rgba(palette.accent, 0.38));
                canvas.fill_rgb(thumb, thumb.height * 0.5, rgb(palette.on_accent))?;
            } else {
                canvas.stroke(track, radius, 1.0, Tone::DisabledBorder);
                canvas.fill(thumb, thumb.height * 0.5, Tone::Disabled);
            }
            return Ok(());
        }

        let progress = self.progress.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let feedback = hover.clamp(0.0, 1.0).max(press);
        let accent = mix(rgb(palette.accent), rgb(palette.primary_hover), feedback * (1.0 - press));
        // The host has already painted its material. Leave it untouched when
        // off and fade in only the accent tint, including on solid cards.
        if progress > 0.0 {
            canvas.fill_rgba(track, radius, [accent[0], accent[1], accent[2], 0.84 * progress]);
        }
        if progress < 1.0 {
            let edge = if canvas.translucent_fills() {
                let opacity = if palette.dark { 0.48 } else { 0.46 };
                palette.neutral((opacity + 0.16 * feedback) * (1.0 - progress))
            } else {
                let [r, g, b] = mix(rgb(palette.toggle_off_border), rgb(palette.toggle_off_border_hover), feedback);
                [r, g, b, 1.0 - progress]
            };
            canvas.stroke_rgba(track, radius, 1.0, edge);
        }

        let thumb = Self::thumb_with_feedback(track, progress, feedback, press);
        let color = mix(rgb(palette.toggle_off_thumb), rgb(palette.on_accent), progress);
        canvas.fill_rgb(thumb, thumb.height * 0.5, color)?;
        if state.focused {
            canvas.stroke(track.inset(-2.0, -2.0), radius + 2.0, 1.0, Tone::Accent);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub thumb: Bounds,
    top: f32,
    travel: f32,
    maximum: f32,
}

impl Scrollbar {
    pub const GUTTER: f32 = 16.0;
    pub const THUMB_WIDTH: f32 = 4.0;

    pub fn new(viewport: Bounds, maximum: f32, offset: f32) -> Option<Self> {
        let track = viewport.height - Self::GUTTER;
        if viewport.width < Self::GUTTER || maximum <= 0.0 || track <= 0.0
            || ![viewport.x + viewport.width, viewport.y + viewport.height, maximum, offset]
                .into_iter().all(f32::is_finite)
        {
            return None;
        }
        let height = (track / (1.0 + maximum / track)).clamp(28.0_f32.min(track), track);
        let travel = track - height;
        let top = viewport.y + Self::GUTTER / 2.0;
        let thumb = Bounds::new(
            viewport.x + viewport.width - 10.0,
            top + travel * (offset / maximum).clamp(0.0, 1.0),
            Self::THUMB_WIDTH,
            height,
        );
        Some(Self {
            thumb,
            top,
            travel,
            maximum,
        })
    }

    pub fn grab(self, y: f32) -> f32 {
        let delta = y - self.thumb.y;
        if (0.0..=self.thumb.height).contains(&delta) {
            delta
        } else {
            self.thumb.height / 2.0
        }
    }

    pub fn drag_to(self, y: f32, grab: f32) -> f32 {
        ((y - grab - self.top) / self.travel.max(1.0) * self.maximum).clamp(0.0, self.maximum)
    }

    pub fn paint_thumb(canvas: &mut impl Canvas, bounds: Bounds) {
        canvas.fill(bounds, bounds.width / 2.0, Tone::ScrollThumb);
    }

    pub fn thumb_growth(hover: f32) -> f32 {
        3.0 * hover
    }
}

/// A determinate bar using the same surface and accent colors as the other controls.
pub struct ProgressBar;

impl ProgressBar {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, percent: u8) {
        Self::paint_with_tone(canvas, bounds, percent, Tone::Accent);
    }

    pub fn paint_with_tone(canvas: &mut impl Canvas, bounds: Bounds, percent: u8, tone: Tone) {
        Self::paint_fraction_with_tone(canvas, bounds, f32::from(percent.min(100)) / 100.0, tone);
    }

    pub fn paint_fraction_with_tone(canvas: &mut impl Canvas, bounds: Bounds, fraction: f32, tone: Tone) {
        let fraction = fraction.clamp(0.0, 1.0);
        let radius = bounds.height / 2.0;
        let dark = canvas.palette().dark;
        let track = canvas.palette().neutral(if dark { 0.14 } else { 0.10 });
        canvas.fill_rgba(bounds, radius, track);
        let width = bounds.width * fraction;
        if width > 0.0 {
            let min_pill = bounds.height.min(bounds.width);
            let fill_w = width.max(min_pill).min(bounds.width);
            canvas.fill(Bounds { width: fill_w, ..bounds }, radius.min(fill_w / 2.0), tone);
        }
    }
}

/// Segmented choices share the card's material beneath the sliding selection.
pub struct SegmentedTrack;

impl SegmentedTrack {
    pub fn paint_track(canvas: &mut impl Canvas, bounds: Bounds) {
        // Recess the track without replacing the material beneath it.
        let dark = canvas.palette().dark;
        let radius = style::RADIUS + 3.0;
        let shade = Palette::rgba(0x000000, if dark { 0.28 } else { 0.052 });
        let border = canvas.palette().divider();
        canvas.fill_rgba(bounds, radius, shade);
        canvas.stroke_rgba(bounds, radius, 1.0, border);
    }

    pub fn paint_divider(canvas: &mut impl Canvas, x: f32, center_y: f32) {
        let color = canvas.palette().neutral(0.12);
        canvas.fill_rgba(Bounds::new(x, center_y - 6.0, 1.0, 12.0), 0.5, color);
    }

    pub fn paint_pill(canvas: &mut impl Canvas, bounds: Bounds, hover: f32, press: f32) {
        let hover = hover.clamp(0.0, 1.0);
        if canvas.translucent_fills() {
            let fill = if canvas.palette().dark {
                [1.0, 1.0, 1.0, 0.115 + 0.025 * hover]
            } else {
                [1.0, 1.0, 1.0, 0.88 + 0.08 * hover]
            };
            canvas.fill_rgba(bounds, style::RADIUS, fill);
        } else {
            let fill = Palette::unpack_rgb(canvas.palette().segment_active);
            let _ = canvas.fill_rgb(bounds, style::RADIUS, fill);
        }
        canvas.elevation_border(
            bounds,
            style::RADIUS,
            style::ElevationKind::Control,
            hover,
            press,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_item(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        selected: bool,
        selection: f32,
        hover: f32,
        press: f32,
        paint_active_pill: bool,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let selection = selection.clamp(0.0, 1.0);
        let dark = canvas.palette().dark;
        let wash_alpha = (if dark { 0.055 } else { 0.036 }) * hover * (1.0 - selection)
            + (if dark { 0.04 } else { 0.03 }) * if selected { 0.0 } else { press };
        if state.enabled && wash_alpha > 0.002 {
            let wash = canvas.palette().neutral(wash_alpha);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if paint_active_pill && selection > 0.0 {
            Self::paint_pill(canvas, bounds, hover, press);
        }
        if state.enabled && state.focused {
            canvas.stroke(bounds.inset(-1.0, -1.0), style::RADIUS + 1.0, 1.0, Tone::Accent);
        }
        let alignment = if selected && state.enabled {
            Alignment::SelectedCenter
        } else {
            Alignment::Center
        };
        canvas.text(
            Bounds::new(
                bounds.x + 6.0,
                bounds.y,
                (bounds.width - 12.0).max(1.0),
                bounds.height,
            ),
            label,
            alignment,
            state.text(),
        );
    }
}

/// Fluent 2 slider with optional RGB channel rail tint and radial hover/press halo.
#[derive(Clone, Copy)]
pub struct SliderControl {
    pub value: f32,
    pub max: f32,
    pub centered: bool,
    pub channel: Option<u8>,
    pub inset: f32,
}

impl SliderControl {
    pub fn paint(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        state: State,
        thumb: motion::SliderThumb,
        hover: f32,
        press: f32,
    ) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let track_color = palette.neutral(if dark { 0.22 } else { 0.16 });
        let thumb_border = palette.neutral(if dark { 0.16 } else { 0.15 });
        let thumb_fill = Palette::rgba(palette.slider_thumb, if dark { 0.94 } else { 0.96 });
        let edge = palette.neutral(if dark { 0.08 } else { 0.05 });
        let ink_rgb = match self.channel {
            Some(0) => palette.danger,
            Some(1) => palette.success,
            Some(_) => palette.info,
            None => palette.accent,
        };
        let muted = palette.muted;
        let ink = Palette::rgba(ink_rgb, 1.0);
        let cy = bounds.y + bounds.height * 0.5;
        let left = bounds.x + self.inset;
        let right = bounds.x + bounds.width - self.inset;
        let fraction = if self.max > 0.0 {
            (self.value / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = left + (right - left) * fraction;
        // Leave a half-DIP overlap at the rim to hide rounding at the join
        // without showing a stripe through the translucent thumb.
        let gap = thumb.outer - 0.5;
        let before = cx - gap;
        let after = cx + gap;
        let rail = |start: f32, end: f32| {
            (end > start).then(|| Bounds::new(start, cy - 2.0, end - start, 4.0))
        };
        for segment in [rail(left, before), rail(after, right)].into_iter().flatten() {
            canvas.fill_rgba(segment, 2.0, track_color);
            if self.channel.is_some() {
                canvas.fill_rgba(segment, 2.0, Palette::rgba(ink_rgb, if dark { 0.22 } else { 0.16 }));
            }
        }
        let origin = if self.centered { (left + right) * 0.5 } else { left };
        if self.centered {
            let visibility = ((cx - origin).abs() - gap).clamp(0.0, 1.0);
            if visibility > 0.0 {
                canvas.fill_rgba(
                    Bounds::new(origin - 0.5, cy - 5.0, 1.0, 10.0),
                    0.0,
                    Palette::rgba(muted, visibility),
                );
            }
        }
        let active = if cx < origin { rail(after, origin) } else { rail(origin, before) };
        if let Some(active) = active {
            canvas.fill_rgba(active, 2.0, ink);
        }

        // Feather the edge and hover halo over the existing material without
        // copying the background or blurring the solid value indicator.
        let mut feather = |radius: f32, [r, g, b, a]: [f32; 4]| {
            for (offset, weight) in [(1.0, 0.16), (0.0, 0.32), (-1.0, 0.52)] {
                canvas.fill_circle(cx, cy, radius + offset, [r, g, b, a * weight]);
            }
        };
        let halo = 0.12 * hover.clamp(0.0, 1.0) + 0.10 * press.clamp(0.0, 1.0);
        if state.enabled && halo > 0.01 {
            feather(thumb.outer + 3.0, Palette::rgba(ink_rgb, halo));
        }
        feather(thumb.outer + 1.25, edge);
        canvas.fill_circle(cx, cy, thumb.outer, thumb_fill);
        canvas.stroke_circle(cx, cy, thumb.outer, 1.0, thumb_border);
        canvas.fill_circle(cx, cy, thumb.inner, ink);
        state.focus(canvas, bounds);
    }
}

/// Compact capsule with a leading dot in the semantic status color.
pub struct StatusPill;

impl StatusPill {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, tone: BadgeTone) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let (fill_rgb, dot_rgb, alpha) = match tone {
            BadgeTone::Success => (palette.success, palette.success, if dark { 0.14 } else { 0.09 }),
            BadgeTone::Accent => (palette.accent, palette.accent_ink, if dark { 0.14 } else { 0.09 }),
            BadgeTone::Danger => (palette.danger, palette.danger, if dark { 0.15 } else { 0.09 }),
            BadgeTone::Neutral => (palette.muted, palette.muted, if dark { 0.12 } else { 0.08 }),
        };
        let radius = bounds.height * 0.5;
        canvas.fill_rgba(bounds, radius, Palette::rgba(fill_rgb, alpha));
        canvas.fill_circle(
            bounds.x + 10.0,
            bounds.y + bounds.height * 0.5,
            3.0,
            Palette::rgba(dot_rgb, 1.0),
        );
    }
}

/// Semantic tint for icon badges and metadata containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Danger,
}

/// Rounded semantic icon tile for settings headers and status rows.
pub struct IconBadge;

impl IconBadge {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, glyph: &str, tone: BadgeTone) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let (fill, border, icon_tone) = match tone {
            BadgeTone::Neutral => (palette.specimen_fill(), palette.divider(), Tone::Muted),
            BadgeTone::Accent => (
                Palette::rgba(palette.accent, if dark { 0.13 } else { 0.085 }),
                Palette::rgba(palette.accent, if dark { 0.24 } else { 0.18 }),
                Tone::AccentInk,
            ),
            BadgeTone::Success => (
                Palette::rgba(palette.success, if dark { 0.14 } else { 0.09 }),
                Palette::rgba(palette.success, if dark { 0.24 } else { 0.18 }),
                Tone::Success,
            ),
            BadgeTone::Danger => (
                Palette::rgba(palette.danger, if dark { 0.15 } else { 0.09 }),
                Palette::rgba(palette.danger, if dark { 0.26 } else { 0.18 }),
                Tone::Danger,
            ),
        };
        canvas.fill_rgba(bounds, 8.0, fill);
        canvas.stroke_rgba(bounds, 8.0, 1.0, border);
        if !glyph.is_empty() {
            canvas.text(bounds, glyph, Alignment::ActionIcon, icon_tone);
        }
    }
}

/// Compact metadata capsule background (version, license, architecture).
pub struct MetaPill;

impl MetaPill {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, accented: bool) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let radius = bounds.height * 0.5;
        let (fill, border) = if accented {
            (
                Palette::rgba(palette.accent, if dark { 0.13 } else { 0.085 }),
                Palette::rgba(palette.accent, if dark { 0.26 } else { 0.18 }),
            )
        } else {
            (palette.specimen_fill(), palette.divider())
        };
        canvas.fill_rgba(bounds, radius, fill);
        canvas.stroke_rgba(bounds, radius, 1.0, border);
    }
}

/// Tactile external-resource link tile with leading icon well and gliding arrow.
pub struct ResourceTile;

impl ResourceTile {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        icon: &str,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = if state.enabled { hover.clamp(0.0, 1.0) } else { 0.0 };
        let press = if state.enabled { press.clamp(0.0, 1.0) } else { 0.0 };
        let (wash, well_fill) = {
            let palette = canvas.palette();
            let dark = palette.dark;
            let wash_alpha = hover * (if dark { 0.055 } else { 0.032 })
                + press * (if dark { 0.04 } else { 0.025 });
            let wash = (wash_alpha > 0.001).then(|| palette.neutral(wash_alpha));
            let well_fill = if hover > 0.01 {
                let base = palette.specimen_fill();
                let tint = Palette::rgba(palette.accent, if dark { 0.15 } else { 0.10 });
                std::array::from_fn(|i| base[i] + (tint[i] - base[i]) * hover)
            } else {
                palette.specimen_fill()
            };
            (wash, well_fill)
        };
        let radius = 8.0;
        if let Some(wash) = wash {
            canvas.fill_rgba(bounds, radius, wash);
        }
        if state.focused {
            canvas.stroke(bounds, radius, style::FOCUS_STROKE, Tone::Accent);
        } else if hover > 0.01 || press > 0.01 {
            canvas.elevation_border(bounds, radius, style::ElevationKind::Control, hover, press);
        }
        let well_size = 28.0;
        let well = Bounds::new(
            bounds.x + 10.0,
            bounds.y + (bounds.height - well_size) * 0.5,
            well_size,
            well_size,
        );
        canvas.fill_rgba(well, 6.0, well_fill);
        let icon_tone = if !state.enabled {
            Tone::Disabled
        } else if hover > 0.35 {
            Tone::AccentInk
        } else {
            Tone::Muted
        };
        canvas.text(well, icon, Alignment::ActionIcon, if state.enabled { Tone::AccentInk } else { Tone::Disabled });
        let arrow_slot = Bounds::new(
            bounds.x + bounds.width - 26.0,
            bounds.y,
            style::ICON_SLOT,
            bounds.height,
        );
        canvas.icon_transformed(
            arrow_slot,
            style::EXTERNAL_LINK,
            icon_tone,
            1.5 * hover,
            -1.0 * hover,
            0.0,
        );
        let text_left = well.x + well.width + 10.0;
        let text_right = (arrow_slot.x - 8.0).max(text_left + 1.0);
        canvas.text(
            Bounds::new(text_left, bounds.y, text_right - text_left, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}

/// Borderless soft neutral capsule for quiet inline status hints such as "Use global".
pub struct NeutralPill;

impl NeutralPill {
    pub const TEXT_SIZE: f32 = 11.0;
    pub const TEXT_WEIGHT: i32 = 500;
    pub const HEIGHT: f32 = 20.0;
    pub const PADDING_X: f32 = 6.0;
    pub const HORIZONTAL_SPACE: f32 = 2.0 * Self::PADDING_X;

    #[must_use]
    pub fn width(text_width: f32) -> f32 {
        text_width + Self::HORIZONTAL_SPACE
    }

    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str, enabled: bool) {
        let palette = canvas.palette();
        let radius = bounds.height * 0.5;
        let alpha = match (palette.dark, enabled) {
            (true, true) => 0.072,
            (true, false) => 0.042,
            (false, true) => 0.055,
            (false, false) => 0.032,
        };
        canvas.fill_rgba(bounds, radius, palette.neutral(alpha));
        let inset = (Self::PADDING_X - 2.0).max(0.0);
        let text_bounds = if bounds.width > 2.0 * inset {
            bounds.inset(inset, 0.0)
        } else {
            bounds
        };
        canvas.text(
            text_bounds,
            label,
            Alignment::Pill,
            if enabled { Tone::Muted } else { Tone::Disabled },
        );
    }
}

/// Interactive accent-tinted capsule with a leading reset glyph to restore global inheritance.
pub struct ResetPill;

impl ResetPill {
    pub const HEIGHT: f32 = NeutralPill::HEIGHT;
    pub const ICON_WIDTH: f32 = 12.0;
    pub const ICON_GAP: f32 = 3.0;
    const TEXT_START: f32 = NeutralPill::PADDING_X + Self::ICON_WIDTH + Self::ICON_GAP;
    pub const HORIZONTAL_SPACE: f32 = Self::TEXT_START + NeutralPill::PADDING_X;

    #[must_use]
    pub fn width(text_width: f32) -> f32 {
        text_width + Self::HORIZONTAL_SPACE
    }

    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = if state.enabled { hover.clamp(0.0, 1.0) } else { 0.0 };
        let press = if state.enabled { press.clamp(0.0, 1.0) } else { 0.0 };
        let palette = canvas.palette();
        let radius = bounds.height * 0.5;
        let fill = if state.enabled {
            let alpha = if palette.dark {
                0.13 + 0.08 * hover - 0.04 * press
            } else {
                0.09 + 0.06 * hover - 0.03 * press
            };
            Palette::rgba(palette.accent, alpha.clamp(0.0, 1.0))
        } else {
            palette.neutral(if palette.dark { 0.042 } else { 0.032 })
        };
        canvas.fill_rgba(bounds, radius, fill);
        if state.enabled && state.focused {
            canvas.stroke(bounds, radius, style::FOCUS_STROKE, Tone::Accent);
        }
        let tone = if state.enabled { Tone::AccentInk } else { Tone::Disabled };
        canvas.icon_transformed(
            Bounds::new(bounds.x + NeutralPill::PADDING_X, bounds.y, Self::ICON_WIDTH, bounds.height),
            style::RESET_ICON,
            tone,
            0.0,
            0.0,
            -0.48 * hover,
        );
        let text_w = (bounds.width - Self::HORIZONTAL_SPACE + 2.0).max(1.0);
        canvas.text(
            Bounds::new(bounds.x + Self::TEXT_START - 1.0, bounds.y, text_w, bounds.height),
            label,
            Alignment::Pill,
            tone,
        );
    }
}

/// Elevated subpage back button with left-nudging arrow micro-motion.
pub struct BackButton;

impl BackButton {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        icon_left: f32,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if state.enabled {
            canvas.fill_between(bounds, style::RADIUS, Tone::Surface, Tone::Hover, hover);
            if state.focused {
                canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
            } else {
                canvas.elevation_border(
                    bounds,
                    style::RADIUS,
                    style::ElevationKind::Control,
                    hover,
                    press,
                );
            }
        } else {
            canvas.fill(bounds, style::RADIUS, Tone::DisabledSurface);
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        }
        let nudge = if state.enabled {
            -2.0 * hover - 1.0 * press
        } else {
            0.0
        };
        canvas.icon_transformed(
            Bounds::new(icon_left, bounds.y, style::ICON_SLOT, bounds.height),
            style::BACK_ARROW,
            state.text(),
            nudge,
            0.0,
            0.0,
        );
        let text_left = icon_left + style::ICON_SLOT + style::ICON_GAP;
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (bounds.x + bounds.width - text_left).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkIcon {
    Reset,
    Pin,
    Forward,
    External,
}

/// Secondary card-footer link with hover micro-motion tailored to its action icon.
pub struct FooterLink;

impl FooterLink {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        icon: LinkIcon,
        state: State,
        hover: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        if state.enabled && hover > 0.0 {
            let dark = canvas.palette().dark;
            let wash = canvas.palette().neutral((if dark { 0.06 } else { 0.04 }) * hover);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let tone = if state.enabled {
            Tone::AccentInk
        } else {
            Tone::Disabled
        };
        canvas.text(
            Bounds::new(
                bounds.x + 8.0,
                bounds.y,
                (bounds.width - 40.0).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Supporting,
            tone,
        );
        let slot = Bounds::new(
            bounds.x + bounds.width - 24.0,
            bounds.y,
            style::ICON_SLOT,
            bounds.height,
        );
        let motion = if state.enabled { hover } else { 0.0 };
        match icon {
            LinkIcon::Reset => {
                canvas.icon_transformed(slot, style::RESET_ICON, tone, 0.0, 0.0, -0.48 * motion);
            }
            LinkIcon::Pin => {
                canvas.icon_transformed(slot, style::PIN_ICON, tone, 0.0, motion, 0.0);
            }
            LinkIcon::Forward => {
                canvas.icon_transformed(slot, style::CHEVRON_RIGHT, tone, 2.5 * motion, 0.0, 0.0);
            }
            LinkIcon::External => {
                canvas.icon_transformed(
                    slot,
                    style::EXTERNAL_LINK,
                    tone,
                    1.5 * motion,
                    -1.0 * motion,
                    0.0,
                );
            }
        }
    }
}

/// Fluent 2 search input chrome: elevated text field + search icon + optional clear glyph.
pub struct SearchField;

impl SearchField {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        placeholder: &str,
        has_clear: bool,
        state: State,
    ) {
        TextField::paint(canvas, bounds, state);
        if !placeholder.is_empty() {
            canvas.text(
                Bounds::new(
                    bounds.x + 40.0,
                    bounds.y,
                    (bounds.width - 80.0).max(1.0),
                    bounds.height,
                ),
                placeholder,
                Alignment::Leading,
                Tone::Muted,
            );
        }
        canvas.text(
            Bounds::new(bounds.x + 16.0, bounds.y, style::ICON_SLOT, bounds.height),
            style::SEARCH_ICON,
            Alignment::Icon,
            Tone::Muted,
        );
        if has_clear {
            canvas.text(
                Bounds::new(
                    bounds.x + bounds.width - 32.0,
                    bounds.y,
                    style::ICON_SLOT,
                    bounds.height,
                ),
                style::CLEAR_ICON,
                Alignment::Icon,
                Tone::Muted,
            );
        }
    }
}

/// Compact confirmation/status banner pill with leading checkmark.
pub struct InfoBanner;

impl InfoBanner {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str) {
        canvas.fill(bounds, style::RADIUS, Tone::Selection);
        let icon = Bounds::new(bounds.x + 12.0, bounds.y, style::ICON_SLOT, bounds.height);
        canvas.text(icon, style::CHECK_MARK, Alignment::Icon, Tone::AccentInk);
        let text_left = icon.x + icon.width + style::ICON_GAP;
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (bounds.x + bounds.width - text_left - 12.0).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            Tone::Ink,
        );
    }
}

/// Actionable navigation/drill-down row (`Open >`) with subtle hover fill and chevron nudge.
pub struct ForwardRow;

impl ForwardRow {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
    ) {
        let hover = if state.enabled { hover.clamp(0.0, 1.0) } else { 0.0 };
        if hover > 0.001 {
            let wash = canvas.palette().subtle_hover(hover);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let icon_x = bounds.x + bounds.width - 22.0;
        let icon_tone = if state.enabled {
            Tone::Muted
        } else {
            Tone::Disabled
        };
        canvas.icon_transformed(
            Bounds::new(icon_x, bounds.y, style::ICON_SLOT, bounds.height),
            style::CHEVRON_RIGHT,
            icon_tone,
            2.5 * hover,
            0.0,
            0.0,
        );
        let text_left = bounds.x + style::ROW_INSET;
        let text_right = (icon_x - 6.0).max(text_left + 1.0);
        canvas.text(
            Bounds::new(text_left, bounds.y, text_right - text_left, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}

/// Selectable Fluent 2 list row (e.g., font/option picker) with optional accent bar, checkmark, and tag pill.
pub struct ListRow;

impl ListRow {
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        show_selection_indicator: bool,
        tag: Option<(&str, f32)>,
        state: State,
        select_amount: f32,
        hover_amount: f32,
    ) {
        let hover = if state.enabled {
            hover_amount.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let select = select_amount.clamp(0.0, 1.0);
        let hover_only = hover * (1.0 - select);
        let select_only = select * (1.0 - hover);
        let both = select * hover;
        let palette = canvas.palette();
        let combined_alpha = hover_only * (if palette.dark { 0.05 } else { 0.032 })
            + select_only * (if palette.dark { 0.07 } else { 0.045 })
            + both * (if palette.dark { 0.09 } else { 0.060 });
        if combined_alpha > 0.001 {
            let wash = palette.neutral(combined_alpha);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let text_left = bounds.x + style::ROW_INSET;
        let mut text_right = bounds.x + bounds.width;
        if show_selection_indicator {
            text_right -= 36.0;
            if select > 0.01 {
                let bar_h = 6.0 + 10.0 * select;
                let bar = Bounds::new(
                    bounds.x + 3.0,
                    bounds.y + (bounds.height - bar_h) * 0.5,
                    3.0,
                    bar_h,
                );
                let accent = Palette::rgba(canvas.palette().accent, select);
                canvas.fill_rgba(bar, 1.5, accent);
                canvas.text(
                    Bounds::new(
                        bounds.x + bounds.width - 28.0,
                        bounds.y,
                        style::ICON_SLOT,
                        bounds.height,
                    ),
                    style::CHECK_MARK,
                    Alignment::Icon,
                    Tone::Accent,
                );
            }
        }
        if let Some((tag_label, tag_text_width)) = tag {
            let tag_w = tag_text_width + 14.0;
            let tag_bounds = Bounds::new(
                text_right - tag_w,
                bounds.y + (bounds.height - 20.0) * 0.5,
                tag_w,
                20.0,
            );
            let fill = canvas.palette().specimen_fill();
            let edge = canvas.palette().divider();
            canvas.fill_rgba(tag_bounds, 10.0, fill);
            canvas.stroke_rgba(tag_bounds, 10.0, 1.0, edge);
            canvas.text(
                Bounds::new(
                    tag_bounds.x + 7.0,
                    tag_bounds.y,
                    tag_text_width.max(1.0),
                    tag_bounds.height,
                ),
                tag_label,
                Alignment::Supporting,
                Tone::Muted,
            );
            text_right = tag_bounds.x - 8.0;
        }
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (text_right - text_left).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingCanvas {
        fills: Vec<(Bounds, Tone)>,
        colors: Vec<(Bounds, [f32; 4])>,
        circles: Vec<(f32, f32, [f32; 4])>,
        glass: bool,
        dark: bool,
        borders: Vec<(f32, Tone)>,
        strokes: Vec<(Bounds, f32)>,
        washes: Vec<Bounds>,
        labels: Vec<(Bounds, Tone)>,
        icons: Vec<String>,
    }

    impl Canvas for RecordingCanvas {
        fn palette(&self) -> &Palette {
            static LIGHT: Palette = Palette::defaults(false);
            static DARK: Palette = Palette::defaults(true);
            if self.dark { &DARK } else { &LIGHT }
        }
        type Error = std::convert::Infallible;

        fn fill(&mut self, bounds: Bounds, _: f32, tone: Tone) {
            self.fills.push((bounds, tone));
        }

        fn translucent_fills(&self) -> bool { self.glass }

        fn fill_circle(&mut self, cx: f32, _: f32, radius: f32, rgba: [f32; 4]) {
            self.circles.push((cx, radius, rgba));
        }

        fn fill_rgb(&mut self, bounds: Bounds, _: f32, [r, g, b]: [f32; 3]) -> Result<(), Self::Error> {
            self.colors.push((bounds, [r, g, b, 1.0]));
            Ok(())
        }

        fn stroke(&mut self, bounds: Bounds, _: f32, thickness: f32, tone: Tone) {
            self.strokes.push((bounds, thickness));
            self.borders.push((thickness, tone));
        }

        fn fill_rgba(&mut self, bounds: Bounds, _: f32, rgba: [f32; 4]) {
            self.colors.push((bounds, rgba));
            if rgba[3] >= 0.99 {
                self.washes.push(bounds);
            }
        }

        fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone) {
            self.labels.push((bounds, tone));
            if matches!(alignment, Alignment::Icon | Alignment::ActionIcon) {
                self.icons.push(label.into());
            }
        }
    }

    #[test]
    fn checkbox_uses_a_font_glyph_for_its_check_mark() {
        let bounds = Bounds::new(0.0, 0.0, 120.0, style::HEIGHT);
        let state = State {
            enabled: true,
            active: false,
            focused: false,
        };
        let mut checked = RecordingCanvas::default();
        CheckBox::paint(&mut checked, bounds, "Enabled", state, true);
        assert_eq!(checked.icons, [style::CHECK_MARK]);
        let mut unchecked = RecordingCanvas::default();
        CheckBox::paint(&mut unchecked, bounds, "Enabled", state, false);
        assert!(unchecked.icons.is_empty());
    }

    #[test]
    fn fields_distinguish_hover_focus_and_disabled_without_moving_content() {
        let bounds = Bounds::new(0.0, 0.0, 160.0, style::HEIGHT);
        let mut field = RecordingCanvas::default();
        let hover = State {
            enabled: true,
            active: true,
            focused: false,
        };
        TextField::paint(&mut field, bounds, hover);
        assert_eq!(field.fills, [(bounds, Tone::Surface)]);
        assert_eq!(field.borders, [(1.0, Tone::HoverBorder)]);

        let mut open = RecordingCanvas::default();
        ComboBox::paint(&mut open, bounds, "Group", hover, true);
        assert_eq!(open.fills, [(bounds, Tone::Hover)]);
        assert_eq!(open.borders[0], (1.0, Tone::HoverBorder));
        assert_eq!(open.icons, [style::CHEVRON_UP]);
        // Pointer-opened dropdowns stay in WinUI's PointerFocused state: no highlight ring.
        assert_eq!(open.strokes.len(), 1);
        assert!(open.washes.is_empty());

        let mut focused = RecordingCanvas::default();
        let keyboard = State { enabled: true, active: false, focused: true };
        ComboBox::paint(&mut focused, bounds, "Group", keyboard, false);
        let ring = style::COMBO_FOCUS_INSET;
        assert_eq!(focused.fills, [(bounds, Tone::Surface)]);
        assert_eq!(
            focused.strokes[1],
            (
                Bounds::new(
                    bounds.x - ring,
                    bounds.y - ring,
                    bounds.width + 2.0 * ring,
                    bounds.height + 2.0 * ring
                ),
                style::FOCUS_STROKE
            )
        );
        assert_eq!(
            focused.washes,
            [Bounds::new(
                bounds.x + 1.0,
                bounds.y + (bounds.height - style::PILL_HEIGHT) / 2.0,
                style::PILL_WIDTH,
                style::PILL_HEIGHT
            )]
        );

        let mut disabled = RecordingCanvas::default();
        let state = State {
            enabled: false,
            active: true,
            focused: true,
        };
        ComboBox::paint(&mut disabled, bounds, "Group", state, true);
        assert_eq!(disabled.fills, [(bounds, Tone::DisabledSurface)]);
        assert_eq!(disabled.borders, [(1.0, Tone::DisabledBorder)]);
        assert_eq!(open.labels[0].0, disabled.labels[0].0);
        assert_eq!(open.labels[1].0, disabled.labels[1].0);
        assert!(
            disabled
                .labels
                .iter()
                .all(|(_, tone)| *tone == Tone::Disabled)
        );
    }

    #[test]
    fn inline_selection_keeps_icon_grid_and_disabled_actions_do_not_highlight() {
        let bounds = Bounds::new(16.0, 24.0, 148.0, style::HEIGHT);
        let active = State {
            enabled: true,
            active: false,
            focused: false,
        };
        let mut expanded = RecordingCanvas::default();
        InlineControl::Disclosure { expanded: true, tinted: true }.paint(&mut expanded, bounds, "Rules", active);
        assert_eq!(expanded.fills, [(bounds, Tone::Selection)]);
        assert_eq!(
            expanded.labels[1].0.x,
            bounds.x + InlineControl::DISCLOSURE_LABEL_INSET
        );

        let grip = Bounds::new(bounds.x, bounds.y, style::HEIGHT, style::HEIGHT);
        for (hover, selected, surface, ink) in [
            (false, false, None, Tone::Ink),
            (true, false, Some(Tone::Hover), Tone::Ink),
            (true, true, Some(Tone::Selection), Tone::AccentInk),
        ] {
            let mut canvas = RecordingCanvas::default();
            InlineControl::Icon { glyph: style::ARROW_UP, selected }.paint(
                &mut canvas,
                grip,
                "",
                State { active: hover, ..active },
            );
            assert_eq!(canvas.icons, [style::ARROW_UP]);
            assert_eq!(canvas.labels, [(grip, ink)]);
            assert_eq!(canvas.fills.first().copied(), surface.map(|tone| (grip, tone)));
            assert!(canvas.borders.is_empty());
        }

        let mut navigation = RecordingCanvas::default();
        NavigationItem { icon: "icon", selected: true }.paint(&mut navigation, bounds, "Rules", active);
        let marker = Bounds::new(bounds.x + 3.0, bounds.y + (bounds.height - 16.0) / 2.0, 3.0, 16.0);
        assert_eq!(navigation.fills, [(bounds, Tone::Selection), (marker, Tone::Accent)]);
        assert_eq!(navigation.icons, ["icon"]);
        assert_eq!(navigation.labels[1].0.x, bounds.x + NavigationItem::LABEL_INSET);
        assert!(navigation.labels.iter().all(|(_, tone)| *tone == Tone::AccentInk));

        let mut sidebar = RecordingCanvas::default();
        NavigationItem { icon: "icon", selected: true }.paint_sidebar_with_indicator(&mut sidebar, bounds, "Rules", active, true);
        assert_eq!(sidebar.fills, navigation.fills);
        assert_eq!(sidebar.labels[0].0.x, bounds.x + NavigationItem::SIDEBAR_ICON_INSET);
        assert_eq!(sidebar.labels[1].0.x, bounds.x + NavigationItem::SIDEBAR_LABEL_INSET);

        let mut disabled = RecordingCanvas::default();
        let state = State {
            enabled: false,
            active: true,
            focused: true,
        };
        NavigationItem {
            icon: "icon",
            selected: true,
        }
        .paint(&mut disabled, bounds, "Rules", state);
        assert!(disabled.fills.is_empty());
        assert!(disabled.borders.is_empty());
        assert!(
            disabled
                .labels
                .iter()
                .all(|(_, tone)| *tone == Tone::Disabled)
        );
    }

    #[test]
    fn plain_disclosure_uses_only_text_and_focus_to_show_pointer_activity() {
        let bounds = Bounds::new(16.0, 24.0, 148.0, style::HEIGHT);
        for (expanded, glyph) in [(false, style::CHEVRON_RIGHT), (true, style::CHEVRON_DOWN)] {
            for active in [false, true] {
                let mut canvas = RecordingCanvas::default();
                let state = State { enabled: true, active, focused: true };
                InlineControl::Disclosure { expanded, tinted: false }
                    .paint(&mut canvas, bounds, "Skipped icons (1)", state);
                assert!(canvas.fills.is_empty());
                assert_eq!(canvas.icons, [glyph]);
                assert_eq!(canvas.borders, [(style::FOCUS_STROKE, Tone::Accent)]);
                assert_eq!(canvas.labels[1].1, if active { Tone::AccentInk } else { Tone::Ink });
            }
        }
    }

    #[test]
    fn section_disclosure_uses_a_hover_surface_and_a_thin_focus_outline() {
        let bounds = Bounds::new(16.0, 24.0, 160.0, style::HEIGHT);
        let idle = State { enabled: true, active: false, focused: false };
        let mut expanded = RecordingCanvas::default();
        InlineControl::SectionDisclosure { expanded: true }.paint(&mut expanded, bounds, "Skipped icons", idle);
        assert!(expanded.fills.is_empty());
        assert!(expanded.borders.is_empty());
        assert_eq!(expanded.icons, [style::CHEVRON_DOWN]);
        assert_eq!(expanded.labels[1].0.x, bounds.x + InlineControl::DISCLOSURE_LABEL_INSET + InlineControl::SECTION_DISCLOSURE_PADDING);

        let mut hover = RecordingCanvas::default();
        InlineControl::SectionDisclosure { expanded: false }
            .paint(&mut hover, bounds, "Skipped icons", State { active: true, ..idle });
        assert_eq!(hover.fills, [(bounds, Tone::Hover)]);
        assert!(hover.borders.is_empty());
        assert_eq!(hover.icons, [style::CHEVRON_RIGHT]);

        let mut keyboard = RecordingCanvas::default();
        InlineControl::SectionDisclosure { expanded: true }
            .paint(&mut keyboard, bounds, "Skipped icons", State { focused: true, ..idle });
        assert!(keyboard.fills.is_empty());
        assert_eq!(keyboard.borders, [(1.0, Tone::Accent)]);
    }

    #[test]
    fn selected_choices_use_the_same_tint_and_keep_the_focus_outline() {
        let bounds = Bounds::new(0.0, 0.0, 104.0, style::HEIGHT);
        let mut canvas = RecordingCanvas::default();
        let state = State {
            enabled: true,
            active: true,
            focused: true,
        };
        ButtonKind::Selected.paint(&mut canvas, bounds, "Choice", state);
        assert_eq!(canvas.fills, [(bounds, Tone::Selection)]);
        assert_eq!(canvas.borders, [(style::FOCUS_STROKE, Tone::Accent)]);
        assert_eq!(canvas.labels[0].1, Tone::AccentInk);
    }

    #[test]
    fn scrollbar_rejects_invalid_tracks_and_handles_large_offsets() {
        let viewport = Bounds::new(10.0, 20.0, 240.0, 360.0);
        for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert!(Scrollbar::new(Bounds { width: bad, ..viewport }, 80.0, 0.0).is_none());
            assert!(Scrollbar::new(Bounds { height: bad, ..viewport }, 80.0, 0.0).is_none());
            assert!(Scrollbar::new(viewport, bad, 0.0).is_none());
        }
        assert!(Scrollbar::new(viewport, 80.0, f32::NAN).is_none());
        let bar = Scrollbar::new(viewport, f32::MAX, f32::MAX).unwrap();
        assert_eq!(bar.thumb.y + bar.thumb.height, viewport.y + viewport.height - Scrollbar::GUTTER / 2.0);
    }

    #[test]
    fn scrollbar_drag_maps_the_full_range_and_hides_when_content_fits() {
        let viewport = Bounds::new(20.0, 30.0, 160.0, 240.0);
        assert!(Scrollbar::new(viewport, 0.0, 0.0).is_none());
        let bar = Scrollbar::new(viewport, 480.0, 120.0).unwrap();
        let grab = bar.grab(bar.thumb.y + 5.0);
        assert_eq!(grab, 5.0);
        assert!((bar.drag_to(bar.thumb.y + grab, grab) - 120.0).abs() < 0.01);
        assert_eq!(bar.drag_to(viewport.y, grab), 0.0);
        assert_eq!(bar.drag_to(viewport.y + viewport.height, grab), 480.0);
    }

    #[test]
    fn inheritance_pills_keep_their_label_clear_of_the_reset_icon() {
        for dark in [true, false] {
            for enabled in [true, false] {
                let mut canvas = RecordingCanvas { dark, ..Default::default() };
                let bounds = Bounds::new(12.0, 8.0, NeutralPill::width(54.0), NeutralPill::HEIGHT);
                NeutralPill::paint(&mut canvas, bounds, "Use global", enabled);
                let [r, g, b, alpha] = canvas.colors[0].1;
                assert!((r - g).abs() < f32::EPSILON && (g - b).abs() < f32::EPSILON);
                assert!(alpha > 0.0 && alpha < 1.0);
                assert_eq!(canvas.labels[0].1, if enabled { Tone::Muted } else { Tone::Disabled });
                assert_eq!(canvas.icons.len(), 0);

                let bounds = Bounds::new(12.0, 8.0, ResetPill::width(54.0), ResetPill::HEIGHT);
                let state = State { enabled, active: true, focused: true };
                ResetPill::paint(&mut canvas, bounds, "Use global", state, 1.0, 0.0);
                assert_eq!(canvas.icons, [style::RESET_ICON]);
                let (icon, icon_tone) = canvas.labels[1];
                let (text, text_tone) = canvas.labels[2];
                let tone = if enabled { Tone::AccentInk } else { Tone::Disabled };
                assert_eq!((icon_tone, text_tone), (tone, tone));
                assert!(icon.x + icon.width < text.x && text.x + text.width <= bounds.x + bounds.width);
                assert_eq!((icon.y, icon.height), (text.y, text.height));
                assert_eq!(!canvas.strokes.is_empty(), enabled);
            }
        }
    }

    #[test]
    fn slider_keeps_rails_and_center_tick_out_of_the_translucent_thumb() {
        let bounds = Bounds::new(0.0, 0.0, 196.0, 32.0);
        let state = State { enabled: true, active: false, focused: false };
        for (centered, channel) in [(true, None), (false, Some(0))] {
            for value in [0.0, 25.0, 45.5, 49.0, 50.0, 51.0, 54.5, 75.0, 100.0] {
                let mut canvas = RecordingCanvas::default();
                let thumb = motion::SliderThumb::default();
                SliderControl { value, max: 100.0, centered, channel, inset: 8.0 }
                    .paint(&mut canvas, bounds, state, thumb, 0.0, 0.0);
                let cx = canvas.circles.last().unwrap().0;
                assert_eq!(cx, 8.0 + 180.0 * (value / 100.0));
                let clear = thumb.outer - 1.0;
                assert!(canvas.colors.iter().all(|(b, _)| {
                    b.width > 0.0 && (b.x + b.width <= cx - clear || b.x >= cx + clear)
                }));
                let tick = canvas.colors.iter().find(|(b, _)| b.height == 10.0);
                if centered && (value - 50.0).abs() == 4.5 {
                    let alpha = tick.unwrap().1[3];
                    assert!(alpha > 0.0 && alpha < 1.0);
                } else {
                    assert_eq!(tick.is_some(), centered && (cx - 98.0).abs() > thumb.outer);
                }
                let active = canvas.colors.iter().find(|(b, c)| b.height == 4.0 && c[3] == 1.0);
                let origin = if centered { 98.0 } else { 8.0 };
                assert_eq!(active.is_some(), (cx - origin).abs() > thumb.outer);
            }
        }
    }

    #[test]
    fn slider_feathers_the_rim_but_keeps_the_value_dot_opaque() {
        let bounds = Bounds::new(0.0, 0.0, 196.0, 32.0);
        let slider = SliderControl { value: 1.0, max: 4.0, centered: false, channel: None, inset: 8.0 };
        for dark in [false, true] {
            for (enabled, hover, press) in [(true, 0.0, 0.0), (true, 1.0, 1.0), (false, 1.0, 1.0)] {
                let mut canvas = RecordingCanvas { dark, ..Default::default() };
                let state = State { enabled, active: false, focused: true };
                let thumb = if enabled && press > 0.0 {
                    motion::SliderThumb { outer: 9.5, inner: 4.0 }
                } else {
                    motion::SliderThumb::default()
                };
                slider.paint(&mut canvas, bounds, state, thumb, hover, press);
                let (_, radius, dot) = canvas.circles.pop().unwrap();
                assert_eq!(radius, thumb.inner);
                assert_eq!(dot, Palette::rgba(canvas.palette().accent, 1.0));
                assert!(canvas.circles.iter().all(|(_, _, c)| c[3] > 0.0 && c[3] < 1.0));
                assert!(canvas.circles.iter().filter(|(_, r, _)| *r > thumb.outer).count() >= 2);
                let halo = canvas.circles.iter().any(|(_, _, c)| c[..3] == dot[..3]);
                assert_eq!(halo, enabled && hover > 0.0);
                assert_eq!(!canvas.strokes.is_empty(), enabled);
            }
        }
    }

    #[test]
    fn toggle_track_leaves_space_for_focus_and_preserves_disabled_state() {
        let hit = Bounds::new(10.0, 20.0, 46.0, 24.0);
        let track = Toggle::track(hit);
        assert_eq!(track, Bounds::new(13.0, 22.0, 40.0, 20.0));
        for dark in [true, false] {
            let palette = Palette::for_theme(dark);
            for glass in [true, false] {
                let draw = |selected, enabled, progress| {
                    let mut canvas = RecordingCanvas { glass, ..Default::default() };
                    let state = State { enabled, active: false, focused: true };
                    Toggle { selected, progress }
                        .paint_animated(&mut canvas, hit, state, &palette, 0.0, 0.0)
                        .unwrap();
                    canvas
                };
                let idle = draw(false, true, 0.0);
                assert!(idle.fills.is_empty());
                assert_eq!(idle.colors.len(), 1);
                assert_eq!(idle.colors[0].0, Toggle::thumb(track, 0.0));
                let on = draw(true, true, 1.0);
                let halfway = draw(true, true, 0.5);
                let alpha = on.colors[0].1[3];
                assert!(alpha > 0.0 && alpha < 1.0);
                assert_eq!(halfway.colors[0].1[3], alpha * 0.5);
                assert_eq!(on.strokes, [(track.inset(-2.0, -2.0), 1.0)]);
                assert_eq!(on.borders, [(1.0, Tone::Accent)]);
                assert_eq!(on.colors[0].0, track);
                assert_eq!(on.colors[1].0, Toggle::thumb(track, 1.0));
                let disabled = draw(true, false, 0.25);
                assert!(disabled.strokes.is_empty());
                assert!(disabled.colors[0].1[3] < on.colors[0].1[3]);
                assert_eq!(disabled.colors[1].0, Toggle::thumb(track, 1.0));
                let off = draw(false, false, 0.75);
                assert_eq!(off.fills, [(Toggle::thumb(track, 0.0), Tone::Disabled)]);
                assert_eq!(off.borders, [(1.0, Tone::DisabledBorder)]);
            }
        }
    }

    #[test]
    fn toggle_thumb_feedback_expands_stretches_and_stays_inside_track() {
        let bounds = Bounds::new(10.0, 20.0, 40.0, 20.0);
        let rest = Toggle::thumb(bounds, 0.0);
        let hovered = Toggle::thumb_with_feedback(bounds, 0.0, 1.0, 0.0);
        let pressed = Toggle::thumb_with_feedback(bounds, 0.0, 1.0, 1.0);
        assert!(hovered.height > rest.height);
        assert!(pressed.width > pressed.height);
        for progress in [0.0, 0.5, 1.0] {
            for hover in [0.0, 0.5, 1.0] {
                for press in [0.0, 0.5, 1.0] {
                    let thumb = Toggle::thumb_with_feedback(bounds, progress, hover, press);
                    assert!(thumb.x >= bounds.x + 3.0 - 0.001);
                    assert!(thumb.x + thumb.width <= bounds.x + bounds.width - 3.0 + 0.001);
                    let center_y = thumb.y + thumb.height * 0.5;
                    assert!((center_y - (bounds.y + bounds.height * 0.5)).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn segmented_track_shades_the_background_and_distinguishes_focus_from_selection() {
        let track = Bounds::new(0.0, 0.0, 200.0, 32.0);
        let item = Bounds::new(3.0, 3.0, 96.0, 26.0);
        for dark in [false, true] {
            for glass in [false, true] {
                let mut canvas = RecordingCanvas { dark, glass, ..Default::default() };
                SegmentedTrack::paint_track(&mut canvas, track);
                assert!(canvas.fills.is_empty());
                assert_eq!(canvas.colors, [(track, Palette::rgba(0, if dark { 0.28 } else { 0.052 }))]);
                canvas.colors.clear();
                SegmentedTrack::paint_pill(&mut canvas, item, 0.0, 0.0);
                if glass {
                    let expected = [1.0, 1.0, 1.0, if dark { 0.115 } else { 0.88 }];
                    assert_eq!(canvas.colors, [(item, expected)]);
                } else {
                    let neutral = if dark { 0x3e3e3e } else { 0xffffff };
                    assert_eq!(canvas.colors, [(item, Palette::rgba(neutral, 1.0))]);
                }
                let before_focus = canvas.borders.len();
                let state = State { enabled: true, active: false, focused: true };
                SegmentedTrack::paint_item(&mut canvas, item, "Auto", state, true, 1.0, 0.0, 0.0, false);
                assert_eq!(canvas.labels[0].1, Tone::Ink);
                assert_eq!(canvas.borders[before_focus..], [(1.0, Tone::Accent)]);
                assert_eq!(canvas.strokes.last(), Some(&(item.inset(-1.0, -1.0), 1.0)));
                assert_eq!(canvas.fills.len() + canvas.colors.len(), 1, "the moving pill is painted only once");
            }
        }
    }

    #[test]
    fn shared_fluent2_controls_render_through_canvas_tokens() {
        let mut canvas = RecordingCanvas::default();
        let active = State {
            enabled: true,
            active: true,
            focused: false,
        };
        SegmentedTrack::paint_track(&mut canvas, Bounds::new(0.0, 0.0, 200.0, 32.0));
        SegmentedTrack::paint_pill(&mut canvas, Bounds::new(3.0, 3.0, 96.0, 26.0), 0.0, 0.0);
        SegmentedTrack::paint_item(
            &mut canvas,
            Bounds::new(3.0, 3.0, 96.0, 26.0),
            "Light",
            active,
            true,
            1.0,
            0.0,
            0.0,
            false,
        );
        NeutralPill::paint(&mut canvas, Bounds::new(0.0, 40.0, 120.0, NeutralPill::HEIGHT), "Use global", true);
        ResetPill::paint(&mut canvas, Bounds::new(130.0, 40.0, 80.0, ResetPill::HEIGHT), "Use global", active, 1.0, 0.0);
        BackButton::paint(&mut canvas, Bounds::new(0.0, 70.0, 96.0, 32.0), "Back", 12.0, active, 1.0, 0.0);
        FooterLink::paint(&mut canvas, Bounds::new(0.0, 110.0, 200.0, 32.0), "Reset", LinkIcon::Reset, active, 1.0);
        SearchField::paint(&mut canvas, Bounds::new(0.0, 150.0, 220.0, 32.0), "Search fonts", true, active);
        InfoBanner::paint(&mut canvas, Bounds::new(0.0, 190.0, 200.0, 32.0), "Saved");
        ForwardRow::paint(&mut canvas, Bounds::new(0.0, 230.0, 96.0, 32.0), "Open", active, 1.0);
        ListRow::paint(&mut canvas, Bounds::new(0.0, 270.0, 220.0, 36.0), "Segoe UI", true, Some(("Default", 44.0)), active, 1.0, 0.5);
        IconBadge::paint(&mut canvas, Bounds::new(0.0, 316.0, 36.0, 36.0), style::SYNC_ICON, BadgeTone::Accent);
        MetaPill::paint(&mut canvas, Bounds::new(44.0, 324.0, 80.0, 22.0), true);
        ResourceTile::paint(
            &mut canvas,
            Bounds::new(0.0, 360.0, 220.0, 42.0),
            style::GLOBE_ICON,
            "Homepage",
            active,
            1.0,
            0.0,
        );
        assert!(canvas.icons.contains(&style::BACK_ARROW.to_owned()));
        assert!(canvas.icons.contains(&style::RESET_ICON.to_owned()));
        assert!(canvas.icons.contains(&style::SEARCH_ICON.to_owned()));
        assert!(canvas.icons.contains(&style::CLEAR_ICON.to_owned()));
        assert!(canvas.icons.contains(&style::CHEVRON_RIGHT.to_owned()));
        assert!(canvas.icons.contains(&style::CHECK_MARK.to_owned()));
        assert!(canvas.icons.contains(&style::SYNC_ICON.to_owned()));
        assert!(canvas.icons.contains(&style::GLOBE_ICON.to_owned()));
        assert!(canvas.icons.contains(&style::EXTERNAL_LINK.to_owned()));

        let light = Palette::for_theme(false).elevation_gradient(style::ElevationKind::Control, 0.0, 0.0);
        let dark = Palette::for_theme(true).elevation_gradient(style::ElevationKind::Control, 0.0, 0.0);
        assert!(light.bottom[3] > light.top[3]);
        assert!(dark.top[3] > dark.bottom[3]);
    }
}
