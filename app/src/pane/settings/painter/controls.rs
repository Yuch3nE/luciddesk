//! One visibility/animation decision per control, shared by its paint paths.
use super::*;

#[derive(Clone, Copy)]
struct ControlVisual<'a> {
    index: usize,
    control: &'a Control,
    state: widgets::State,
    animation: ControlMotion,
    hover_amount: f32,
}

impl PaintPass<'_, '_> {
    pub(super) fn paint_control(&self, i: usize, c: &Control, raised: bool) -> windows::core::Result<()> {
        let s = self.scene;
        let hover = self.hover;
        let focus = self.focus;
        let motion = self.motion;
        let _navigation_clip = self.navigation_clip(matches!(c.kind, ControlKind::Navigation(_)));
        let transition = s.rule_transition(i, |row| &row.controls);
        let _row = transition.map(|entry| self.layers(entry.row.visual_bounds(), entry.opacity));
        let reveal = s.reveal_region(i, |region| &region.controls);
        let _reveal = reveal.map(|region| self.layers(region.bounds, region.opacity));
        let interactive = !raised && transition.is_none() && reveal.is_none_or(|region| !region.leaving);
        let animation = motion.controls.get(&i).copied().filter(|_| interactive).unwrap_or_default();
        let state = widgets::State {
            enabled: c.enabled || transition.is_some(),
            active: interactive && (hover == Some(i) || animation.hover.is_some_and(|progress| progress > 0.0)),
            focused: interactive && focus == Some(i),
        };
        let bounds = widgets::Bounds::from(c.bounds);
        let hover_amount = animation.hover.unwrap_or(f32::from(u8::from(state.active)));
        let material = matches!(c.action, Action::Change(Event::Material(_))) && bounds.height >= 80.0;
        let visual = ControlVisual { index: i, control: c, state, animation, hover_amount };
        if self.navigation_or_input(visual) || self.widget(visual, material)? || self.inline_or_slider(visual) {
            return Ok(());
        }
        self.custom_control(visual, material)
    }

    fn navigation_or_input(&self, visual: ControlVisual<'_>) -> bool {
        let i = visual.index;
        let c = visual.control;
        let state = visual.state;
        let animation = visual.animation;
        let bounds = widgets::Bounds::from(visual.control.bounds);
        let mut widget_canvas = WidgetCanvas {
            motion: visual.animation,
            combo: matches!(visual.control.kind, ControlKind::Combo),
            ..self.canvas
        };
        let t = self.canvas.pass;
        let s = self.scene;
        let scale = self.canvas.scale;
        let motion = self.motion;
        let nav_selected = self.nav_selected;
        let nav_hovered = self.nav_hovered;
        let nav_selected_hovered = self.nav_selected_hovered;
        let ink = self.brush(Tone::Ink);
        let accent = self.brush(Tone::Accent);
        if let ControlKind::Navigation(icon) | ControlKind::Tab(icon) = c.kind {
            let mut navigation = WidgetCanvas {
                bold_leading: c.selected && c.enabled,
                scroll_label: s
                    .scroll_labels
                    .iter()
                    .copied()
                    .find(|l| l.control == i && l.text.is_none() && l.offset > 0.0),
                ..widget_canvas
            };
            navigation.selection = animation.selection.unwrap_or(1.0);
            navigation.brushes[Tone::Hover as usize] = nav_hovered;
            navigation.brushes[Tone::Selection as usize] =
                if state.active { nav_selected_hovered } else { nav_selected };
            if !c.selected || matches!(c.kind, ControlKind::Navigation(_)) {
                navigation.brushes[Tone::AccentInk as usize] = ink;
            }
            let indicated = c.selected || animation.selection.is_some_and(|opacity| opacity > 0.0);
            let item = NavigationItem { icon, selected: indicated };
            if matches!(c.kind, ControlKind::Navigation(_)) {
                item.paint_sidebar_with_indicator(
                    &mut navigation,
                    bounds,
                    &c.label,
                    state,
                    motion.nav_indicator.is_none(),
                );
                if s.update_available && matches!(c.action, Action::Page(ABOUT_PAGE)) {
                    let center = Vector2::new(c.bounds.right - 16.0, c.bounds.top.midpoint(c.bounds.bottom));
                    t.fill_ellipse(&Ellipse::circle(center, 4.0), accent);
                }
            } else {
                item.paint(&mut navigation, bounds, &c.label, state);
            }
            return true;
        }
        if matches!(c.kind, ControlKind::Segment) {
            let index = s.segment_tracks.partition_point(|track| track.members.end <= i);
            let track = s.segment_tracks.get(index).filter(|track| track.members.contains(&i));
            let segment = widgets::Segment { bounds: c.bounds, state, selected: c.selected, motion: animation };
            segment.paint(&mut widget_canvas, &c.label, track.map(|t| t.bounds), scale);
            return true;
        }
        if matches!(c.action, Action::FontSearch | Action::Classification(classification::Command::Input(_))) {
            let font_search = matches!(c.action, Action::FontSearch);
            let focused = if font_search {
                unsafe {
                    let edit = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
                    let owner = windows_sys::Win32::UI::WindowsAndMessaging::GetWindow(
                        edit,
                        windows_sys::Win32::UI::WindowsAndMessaging::GW_OWNER,
                    );
                    !edit.is_null()
                        && windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(
                            owner,
                            windows_sys::w!("LucidDesk.FontSearch"),
                        ) == edit
                }
            } else {
                state.focused
            };
            let field_state = widgets::State { focused, ..state };
            if font_search {
                widgets::SearchField::paint(&mut widget_canvas, bounds, &c.label, c.selected, field_state);
            } else {
                widgets::TextField::paint(&mut widget_canvas, bounds, field_state);
            }
            return true;
        }
        false
    }

    fn widget(&self, visual: ControlVisual<'_>, material: bool) -> windows::core::Result<bool> {
        let i = visual.index;
        let c = visual.control;
        let state = visual.state;
        let animation = visual.animation;
        let bounds = widgets::Bounds::from(visual.control.bounds);
        let hover_amount = visual.hover_amount;
        let mut widget_canvas = WidgetCanvas {
            motion: visual.animation,
            combo: matches!(visual.control.kind, ControlKind::Combo),
            ..self.canvas
        };
        let motion = self.motion;
        let toggles = self.toggles;
        match c.kind {
            ControlKind::PrimaryButton => {
                widgets::ButtonKind::Primary.paint_animated(
                    &mut widget_canvas,
                    bounds,
                    &c.label,
                    state,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::Button if !c.label.is_empty() && !material => {
                let button =
                    if c.selected { widgets::ButtonKind::Selected } else { widgets::ButtonKind::Secondary };
                button.paint_animated(&mut widget_canvas, bounds, &c.label, state, hover_amount, animation.press);
                return Ok(true);
            }
            ControlKind::Combo => {
                let open = motion.open_dropdown == Some(i);
                widgets::ComboBox::paint_animated(
                    &mut widget_canvas,
                    bounds,
                    &c.label,
                    state,
                    open,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::Checkbox => {
                let checked = animation.check.map_or(c.selected, |progress| progress > 0.0);
                widgets::CheckBox::paint_animated(
                    &mut widget_canvas,
                    bounds,
                    &c.label,
                    state,
                    checked,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::Toggle => {
                let selected = c.selected;
                let progress =
                    toggles.get(&i).copied().filter(|_| state.enabled).unwrap_or(if selected { 1.0 } else { 0.0 });
                widgets::Toggle { selected, progress }.paint_animated(
                    &mut widget_canvas,
                    bounds,
                    state,
                    hover_amount,
                    animation.press,
                )?;
                return Ok(true);
            }
            ControlKind::BackButton => {
                let icon_left =
                    widgets::BackButton::centered_icon_left(c.bounds, self.canvas.painter.label_width(&c.label)?);
                widgets::BackButton::paint(
                    &mut widget_canvas,
                    bounds,
                    &c.label,
                    icon_left,
                    state,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::FooterLink => {
                let icon = match c.action {
                    Action::SolidReset
                    | Action::StrengthReset
                    | Action::Change(Event::PanelOptions(_, PanelOption::GridScale(None))) => {
                        widgets::LinkIcon::Reset
                    }
                    Action::Page(_) => widgets::LinkIcon::Forward,
                    _ => widgets::LinkIcon::External,
                };
                widgets::FooterLink::paint(&mut widget_canvas, bounds, &c.label, icon, state, hover_amount);
                return Ok(true);
            }
            ControlKind::ResetPill => {
                let mut pill = bounds;
                pill.y = self.snap(pill.y);
                pill.height = self.snap(pill.height);
                widgets::ResetPill::paint(
                    &mut widget_canvas,
                    pill,
                    &c.label,
                    state,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::ResourceTile(icon) => {
                widgets::ResourceTile::paint(
                    &mut widget_canvas,
                    bounds,
                    icon,
                    &c.label,
                    state,
                    hover_amount,
                    animation.press,
                );
                return Ok(true);
            }
            ControlKind::Row => self.list_row(visual),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn list_row(&self, visual: ControlVisual<'_>) {
        let i = visual.index;
        let c = visual.control;
        let state = visual.state;
        let animation = visual.animation;
        let bounds = widgets::Bounds::from(visual.control.bounds);
        let hover_amount = visual.hover_amount;
        let mut widget_canvas = WidgetCanvas {
            motion: visual.animation,
            combo: matches!(visual.control.kind, ControlKind::Combo),
            ..self.canvas
        };
        let t = self.canvas.pass;
        let px = 1.0 / self.canvas.scale;
        let hover = self.hover;
        let divider = self.divider;
        let specimen_fill = self.specimen_fill;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let select_amount = animation.selection.unwrap_or(f32::from(u8::from(c.selected)));
        let font_row = matches!(c.action, Action::Font(_));
        let default_tag = match &c.action {
            Action::Font(name) if name == crate::i18n::default_font() => {
                let label = crate::i18n::text("ui-default");
                Some((label, components::text_width(label, 12.0).ceil()))
            }
            _ => None,
        };
        widget_canvas.motion.check = Some(select_amount);
        widgets::ListRow::paint(
            &mut widget_canvas,
            bounds,
            &c.label,
            font_row,
            if font_row { None } else { default_tag },
            state,
            select_amount,
            hover_amount,
        );
        if font_row && let Action::Font(family) = &c.action {
            let trailing_right = bounds.x + bounds.width - 36.0;
            let mut leading_end = bounds.x + style::ROW_INSET + components::text_width(&c.label, 14.0).ceil();
            if let Some((tag_label, tag_text_w)) = default_tag {
                let tag_w = tag_text_w + 14.0;
                let tag_x = leading_end + 8.0;
                if tag_x + tag_w <= trailing_right - 8.0 {
                    let tag_rect = Rect::from_xywh(tag_x, bounds.y + (bounds.height - 20.0) * 0.5, tag_w, 20.0);
                    let pill = RoundedRect::uniform(tag_rect, 10.0);
                    t.fill_rounded_rect(&pill, specimen_fill);
                    t.draw_rounded_rect(&self.inset_rr(tag_rect, 10.0, px), divider, px);
                    t.clipped_cached_text(
                        tag_label,
                        &self.canvas.painter.formats[6],
                        &Rect::from_xywh(tag_rect.left + 7.0, tag_rect.top, tag_text_w + 2.0, 20.0),
                        muted,
                    );
                    leading_end = tag_x + tag_w;
                }
            }
            if let Some(sample) = self.row_font_sample {
                let preview_width = (trailing_right - (leading_end + 16.0)).min(188.0);
                if preview_width >= 88.0
                    && let Some(format) = self.canvas.painter.font_preview_format(family)
                {
                    let preview_rect =
                        Rect::from_xywh(trailing_right - preview_width, bounds.y, preview_width, bounds.height);
                    let sample_brush = if c.selected || hover == Some(i) { ink } else { muted };
                    t.clipped_cached_text(sample, &format, &preview_rect, sample_brush);
                }
            }
        }
    }

    fn inline_or_slider(&self, visual: ControlVisual<'_>) -> bool {
        let i = visual.index;
        let c = visual.control;
        let state = visual.state;
        let animation = visual.animation;
        let bounds = widgets::Bounds::from(visual.control.bounds);
        let hover_amount = visual.hover_amount;
        let mut widget_canvas = WidgetCanvas {
            motion: visual.animation,
            combo: matches!(visual.control.kind, ControlKind::Combo),
            ..self.canvas
        };
        let t = self.canvas.pass;
        let motion = self.motion;
        let dark = self.dark;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let disabled = self.brush(Tone::Disabled);
        let accent = self.brush(Tone::Accent);
        let red = self.brush(Tone::Danger);
        let inline = match c.kind {
            ControlKind::QuietButton(icon) => Some(InlineControl::Quiet(icon)),
            ControlKind::IconButton(glyph) => {
                let open = motion.open_dropdown == Some(i);
                widget_canvas.selection = animation.disclosure.unwrap_or(1.0);
                Some(InlineControl::Icon {
                    glyph,
                    selected: animation.disclosure.map_or(open, |progress| progress > 0.0),
                })
            }
            ControlKind::RuleDisclosure { missing_target, enabled, summary_width } => {
                if state.enabled && hover_amount > 0.0 {
                    let mut hover_canvas = WidgetCanvas { ..widget_canvas };
                    hover_canvas.motion.hover = Some(hover_amount);
                    widgets::Canvas::fill(&mut hover_canvas, bounds, style::RADIUS, Tone::Hover);
                }
                let mut section_canvas =
                    WidgetCanvas { leading_text: Some((Tokens::GROUP_TITLE, summary_width)), ..widget_canvas };
                if missing_target {
                    section_canvas.brushes[Tone::Ink as usize] = red;
                    section_canvas.brushes[Tone::AccentInk as usize] = red;
                } else if !enabled {
                    section_canvas.brushes[Tone::Ink as usize] = muted;
                }
                InlineControl::Disclosure { expanded: c.selected, tinted: false }.paint(
                    &mut section_canvas,
                    bounds,
                    &c.label,
                    state,
                );
                return true;
            }
            ControlKind::SectionDisclosure { summary_width } => {
                let reserved = summary_width + InlineControl::SECTION_DISCLOSURE_PADDING;
                let mut section_canvas =
                    WidgetCanvas { leading_text: Some((Tokens::SECTION_TITLE, reserved)), ..widget_canvas };
                InlineControl::SectionDisclosure { expanded: c.selected }.paint(
                    &mut section_canvas,
                    bounds,
                    &c.label,
                    state,
                );
                return true;
            }
            _ => None,
        };
        if let Some(inline) = inline {
            inline.paint(&mut widget_canvas, bounds, &c.label, state);
            return true;
        }
        if let ControlKind::Slider(slider) = c.kind {
            widgets::SliderControl {
                value: slider.value,
                max: slider.max,
                centered: slider.centered,
                channel: slider.channel,
                inset: Style::SLIDER_INSET,
            }
            .paint(
                &mut widget_canvas,
                bounds,
                state,
                animation.slider.unwrap_or_default(),
                hover_amount,
                animation.press,
            );
            if !c.label.is_empty() {
                let readout = slider.readout_bounds(c.bounds);
                let shape = self.inset_rr(readout, 6.0, 0.0);
                t.fill_highlight(&shape, ink, if dark { 0.065 } else { 0.055 });
                t.fill_highlight(&shape, accent, 0.10 * animation.press);
                let text_brush = if !state.enabled {
                    disabled
                } else if animation.press > 0.01 {
                    self.brush(Tone::AccentInk)
                } else {
                    ink
                };
                t.clipped_tabular_text(
                    &c.label,
                    &self.canvas.painter.formats[Tokens::VALUE_TEXT],
                    &readout,
                    text_brush,
                );
            }
            return true;
        }
        false
    }

    fn custom_control(&self, visual: ControlVisual<'_>, material: bool) -> windows::core::Result<()> {
        let i = visual.index;
        let c = visual.control;
        let state = visual.state;
        let animation = visual.animation;
        let bounds = widgets::Bounds::from(visual.control.bounds);
        let hover_amount = visual.hover_amount;
        let mut widget_canvas = WidgetCanvas {
            motion: visual.animation,
            combo: matches!(visual.control.kind, ControlKind::Combo),
            ..self.canvas
        };
        let t = self.canvas.pass;
        let s = self.scene;
        let scale = self.canvas.scale;
        let px = 1.0 / self.canvas.scale;
        let hover = self.hover;
        let focus = self.focus;
        let dark = self.dark;
        let selected = self.nav_selected;
        let hovered = self.nav_hovered;
        let card = self.card;
        let nav_selected_hovered = self.nav_selected_hovered;
        let ink = self.brush(Tone::Ink);
        let disabled = self.brush(Tone::Disabled);
        let accent = self.brush(Tone::Accent);
        let button = self.brush(Tone::Surface);
        let button_hover = self.brush(Tone::Hover);
        let caption = matches!(c.kind, ControlKind::Caption);
        let standard = matches!(c.kind, ControlKind::Button | ControlKind::Combo);

        if !caption {
            let rr = RoundedRect::uniform(canvas::snap_rect(c.bounds, scale), Style::RADIUS);
            t.fill_rounded_rect(
                &rr,
                if c.selected && c.enabled && hover == Some(i) {
                    nav_selected_hovered
                } else if c.selected {
                    selected
                } else if standard {
                    if c.enabled && hover == Some(i) { button_hover } else { button }
                } else if c.enabled && hover == Some(i) {
                    hovered
                } else if !dark {
                    button
                } else {
                    card
                },
            );
            if focus == Some(i) || c.selected {
                t.draw_rounded_rect(&canvas::inside_edge(rr.rect, Style::RADIUS, px), accent, px);
            } else {
                widgets::Canvas::elevation_border(
                    &mut widget_canvas,
                    bounds,
                    Style::RADIUS,
                    style::ElevationKind::Control,
                    hover_amount,
                    animation.press,
                );
            }
        } else if focus == Some(i) {
            t.draw_rounded_rect(&self.inset_rr(c.bounds, 0.0, px), accent, px);
        }
        let swatch = match c.action {
            Action::ColorPreset(value) | Action::AccentPreset(value) => Some(value),
            // A panel's preview can differ from the settings window's material.
            Action::SolidColor if c.label.is_empty() => s.previews.iter().find_map(|(_, material)| {
                if let Backdrop::Solid { color, .. } = material { Some(*color) } else { None }
            }),
            Action::AccentColorEdit if c.label.is_empty() => {
                Some(crate::pane::interface_flags::last_custom_accent())
            }
            _ => None,
        };
        if let Some(value) = swatch {
            if c.selected {
                t.draw_rounded_rect(&self.inset_rr(c.bounds, Style::RADIUS, px), accent, px);
            }
            let chip = t.cached_solid_brush(color(value))?;
            let inset = if state.enabled {
                (4.0 - 0.8 * hover_amount + 0.8 * animation.press).clamp(2.8, 5.2)
            } else {
                4.0
            };
            let chip_bounds = Rect::from_xywh(
                c.bounds.left + inset,
                c.bounds.top + inset,
                (c.bounds.right - c.bounds.left - inset * 2.0).max(1.0),
                (c.bounds.bottom - c.bounds.top - inset * 2.0).max(1.0),
            );
            let chip_rect = RoundedRect::uniform(chip_bounds, 3.5);
            t.fill_rounded_rect(&chip_rect, chip.as_ref());
            let swatch_edge = t.cached_solid_brush(WidgetCanvas::color(self.canvas.palette.neutral(if dark {
                0.16
            } else {
                0.15
            })))?;
            t.draw_rounded_rect(&self.inset_rr(chip_bounds, 3.5, px), swatch_edge.as_ref(), px);
            if c.selected {
                let mark = t.cached_solid_brush(color(style::swatch_checkmark_color(value)))?;
                t.clipped_icon(style::CHECK_MARK, &self.canvas.painter.formats[4], &chip_rect.rect, mark.as_ref());
            }
        }
        if material {
            self.material_tile(c)?;
        } else if caption {
            self.caption(visual)?;
        } else if !c.label.is_empty() {
            t.clipped_cached_text(
                &c.label,
                &self.canvas.painter.button_format,
                &c.bounds,
                if c.enabled { ink } else { disabled },
            );
        }
        Ok(())
    }

    fn material_tile(&self, c: &Control) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let dark = self.dark;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let accent = self.brush(Tone::Accent);
        let r = c.bounds;
        let inner = Rect::from_xywh(r.left + 14.0, r.top + 12.0, r.right - r.left - 28.0, 56.0);
        let tint = match c.action {
            Action::Change(Event::Material(Backdrop::Acrylic)) => 0x5e819d,
            Action::Change(Event::Material(Backdrop::LiquidGlass)) => 0x518f98,
            Action::Change(Event::Material(Backdrop::Mica)) => 0x646b85,
            Action::Change(Event::Material(Backdrop::Solid { color, .. })) => color,
            _ => 0x7e718d,
        };
        let swatch = t.cached_solid_brush(color(tint))?;
        t.fill_rounded_rect(&RoundedRect::uniform(inner, 5.0), swatch.as_ref());
        let glass = t.cached_solid_brush(ColorF {
            a: if matches!(c.action, Action::Change(Event::Material(Backdrop::Acrylic | Backdrop::LiquidGlass))) {
                0.55
            } else {
                0.88
            },
            ..color(if dark { 0x242832 } else { 0xf1f5fb })
        })?;
        let preview = Rect::from_xywh(inner.left + 8.0, inner.top + 8.0, inner.right - inner.left - 16.0, 40.0);
        t.fill_rounded_rect(&RoundedRect::uniform(preview, 5.0), glass.as_ref());
        let center_x = (preview.left + preview.right) * 0.5;
        t.fill_rounded_rect(
            &RoundedRect::uniform(Rect::from_xywh(center_x - 14.0, preview.top + 8.0, 28.0, 2.0), 1.0),
            muted,
        );
        for (index, glyph) in [style::FOLDER, style::DOCUMENT, style::PHOTO].into_iter().enumerate() {
            t.clipped_icon(
                glyph,
                &self.canvas.painter.formats[4],
                &Rect::from_xywh(preview.left + 8.0 + index as f32 * 18.0, preview.top + 18.0, 14.0, 16.0),
                accent,
            );
        }
        t.clipped_icon(
            if c.selected { style::RADIO_ON } else { style::RADIO_OFF },
            &self.canvas.painter.formats[5],
            &Rect::from_xywh(r.left + 15.0, r.bottom - 33.0, 16.0, 30.0),
            if c.selected { accent } else { muted },
        );
        t.clipped_cached_text(
            &c.label,
            &self.canvas.painter.formats[1],
            &Rect::from_xywh(r.left + 42.0, r.bottom - 35.0, r.right - r.left - 50.0, 30.0),
            ink,
        );
        Ok(())
    }

    fn caption(&self, visual: ControlVisual<'_>) -> windows::core::Result<()> {
        let i = visual.index;
        let c = visual.control;
        let animation = visual.animation;
        let t = self.canvas.pass;
        let hover = self.hover;
        let hovered = self.nav_hovered;
        let ink = self.brush(Tone::Ink);
        let caption_hover = animation.hover.unwrap_or(f32::from(u8::from(hover == Some(i))));
        let is_close = matches!(c.action, Action::Window(SC_CLOSE));
        if caption_hover > 0.0 {
            if is_close {
                let close_red =
                    t.cached_solid_brush(ColorF { a: caption_hover, ..color(style::CAPTION_CLOSE_HOVER) })?;
                t.fill_rect(&c.bounds, close_red.as_ref());
            } else {
                canvas::with_brush_opacity(hovered, caption_hover, || t.fill_rect(&c.bounds, hovered));
            }
        }
        let white =
            (is_close && caption_hover > 0.35).then(|| t.cached_solid_brush(color(0x00ff_ffff))).transpose()?;
        let brush = white.as_deref().unwrap_or(ink);
        if let Action::Window(command) = c.action {
            let glyph = match command {
                SC_MINIMIZE => "\u{e921}",
                SC_MAXIMIZE => "\u{e922}",
                SC_RESTORE => "\u{e923}",
                SC_CLOSE => style::CLOSE_ICON,
                _ => "",
            };
            t.clipped_icon(glyph, &self.canvas.painter.formats[Tokens::CAPTION_ICON], &c.bounds, brush);
        }
        Ok(())
    }
}
