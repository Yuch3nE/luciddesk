//! Single titles, header buttons and disclosure controls.
use super::{Frame, Glyphs, HEADER, Rect, Result, Run, canvas, formats::Formats, tabview};
use crate::pane::{control_style, interface_flags, layout};
use luciddesk_window::controls::motion::Highlights;

#[derive(Default)]
pub(super) struct Header {
    title_layout: Option<TitleLayout>,
    buttons: Highlights<usize>,
    pub tabs: Highlights<luciddesk_core::PanelId>,
    pub lift: Option<crate::pane::tabs::drag::Lift>,
    pub reorder: tabview::Reorder,
    pub slide: tabview::IndicatorSlide,
}

struct TitleLayout {
    text: String,
    bold: bool,
    natural_width: f32,
    width_pixels: f32,
    scale: f32,
    layout: windows::canvas::TextLayout,
    prepared: Option<(std::rc::Rc<canvas::ColorLayout>, f32)>,
}

impl Header {
    pub fn clear_title(&mut self) {
        self.title_layout = None;
    }

    pub fn layout_title(
        &mut self,
        formats: &Formats,
        text: &str,
        available: f32,
        scale: f32,
        bold: bool,
    ) -> Result<&windows::canvas::TextLayout> {
        if self
            .title_layout
            .as_ref()
            .is_none_or(|cached| cached.text != text || cached.bold != bold)
        {
            let layout = windows::canvas::TextLayout::new(
                text,
                if bold {
                    &formats.title
                } else {
                    &formats.regular_label
                },
                1_000_000.0,
                HEADER,
            )?;
            self.title_layout = Some(TitleLayout {
                text: text.into(),
                bold,
                natural_width: layout.metrics().width_including_trailing_whitespace,
                width_pixels: 0.0,
                scale,
                layout,
                prepared: None,
            });
        }
        let cached = self.title_layout.as_mut().unwrap();
        // Draw this same layout instead of reshaping with DrawText and a
        // fractional rectangle; leave one physical pixel around a full title.
        let available_pixels = (available * scale).floor().max(1.0);
        let pixels = available_pixels.min((cached.natural_width * scale).ceil() + 1.0);
        // Shrink immediately, but require four spare physical pixels before
        // growing again so size jitter cannot toggle a final glyph and ellipsis.
        // Use uncapped space here so even a fully visible title can recover.
        let scale_changed = cached.scale.to_bits() != scale.to_bits();
        if cached.width_pixels == 0.0
            || scale_changed
            || pixels < cached.width_pixels
            || available_pixels >= cached.width_pixels + 4.0
        {
            if cached.width_pixels.to_bits() != pixels.to_bits() || scale_changed {
                cached.layout.set_max_size(pixels / scale, HEADER);
                cached.prepared = None;
            }
            cached.width_pixels = pixels;
            cached.scale = scale;
        }
        Ok(&cached.layout)
    }
}

impl Frame<'_, '_> {
    pub(super) fn animate_header(&mut self, playing: bool) {
        if playing {
            self.next.include_header(self.model, self.width, self.scale);
        }
    }

    pub(super) fn header(
        &mut self,
        header: &mut Header,
        mask: Option<super::RoundedRect>,
    ) -> Result<()> {
        let model = self.model;
        if self.clip.is_some_and(|r| r.top >= HEADER) {
            // A body-only repaint must not reset an in-flight tab indicator.
            return Ok(());
        }
        if model.merge_preview.is_empty() {
            let _clip = mask.and_then(|shape| self.target.rounded_clip_layer(&shape));
            if model.tabs.len() < 2 {
                self.title(header)?;
            }
            self.header_buttons(header)?;
        }
        self.tabs(header)?;
        if model.header_divider() && !model.collapsed && self.height > HEADER + 1.0 {
            self.divider(HEADER);
        }
        header.buttons.finish_frame();
        header.tabs.finish_frame();
        Ok(())
    }

    fn title(&mut self, header: &mut Header) -> Result<()> {
        let (model, scale, w) = (self.model, self.scale, self.width);
        if let Some(editing) = model.title_editing {
            return self.input_chrome(
                model.title_edit_bounds(w, editing.target),
                5.0,
                editing.invalid,
            );
        }
        let target = self.target;
        let (white, dim) = (self.colors.text, self.colors.dim);
        let (mut left, mut space) = layout::title_area(w);
        if model.folder.is_some() {
            let reserve = layout::HEADER_BUTTONS_WIDTH + 4.0;
            space = (space - (reserve - left).max(0.0)).max(1.0);
            left = left.max(reserve);
        }
        let icon_width = if model.folder.is_some() && space >= 42.0 {
            22.0
        } else {
            0.0
        };
        let bold = model.monitor.is_some()
            || interface_flags::title_bold(model.folder.is_some()).resolve(model.display.title_bold);

        let title = header.layout_title(
            self.formats,
            &model.title,
            (space - icon_width).max(1.0),
            scale,
            bold,
        )?;
        let title_width = title.max_size().0;
        let group_left =
            ((left + (space - title_width - icon_width).max(0.0) * 0.5) * scale).floor() / scale;
        let cached = header.title_layout.as_mut().unwrap();
        if cached.prepared.is_none() {
            cached.prepared = Some((
                std::rc::Rc::new(canvas::ColorLayout::new(
                    &cached.text,
                    &cached.layout,
                    scale,
                )?),
                canvas::ink_center_offset(cached.layout.raw())?.y,
            ));
        }

        let (layout, offset) = cached.prepared.as_ref().unwrap();
        let offset = *offset;
        if icon_width > 0.0 {
            let bounds = Rect::from_xywh(group_left, 0.0, 16.0, HEADER);
            let colored = interface_flags::FOLDER_TITLE_ICON_COLOR.resolve(model.display.folder_title_icon_color)
                && self
                    .formats
                    .folder_title_emoji
                    .get_or_init(|| {
                        std::panic::catch_unwind(|| {
                            canvas::windows_text_glyph_format(
                                "Segoe UI Emoji",
                                14.0,
                                windows::canvas::TextAlignment::Center,
                            )
                        })
                        .ok()
                    })
                    .as_ref()
                    .is_some_and(|format| {
                        target
                            .clipped_emoji_icon("📁", format, &bounds, white)
                            .is_ok()
                    });
            if !colored && self.needs_text() {
                self.run(
                    Run {
                        probe: [group_left, 0.0, 16.0, HEADER],
                        rect: bounds,
                        alpha: 0.85,
                        glyphs: Glyphs::Button {
                            glyph: control_style::FOLDER,
                            format: self.formats.icons.clone(),
                            hover: 0.0,
                            pressed: 0.0,
                        },
                    },
                    Some(dim),
                )?;
            }
        }
        let x = group_left + icon_width;
        if self.intersects(Rect::from_xywh(x, 0.0, title_width, HEADER)) && self.needs_text() {
            self.run(
                Run {
                    probe: [x, 0.0, title_width, HEADER],
                    rect: Rect::from_xywh(x, offset, title_width, HEADER),
                    alpha: 1.0,
                    glyphs: Glyphs::Color { layout: layout.clone(), fade: None },
                },
                Some(white),
            )?;
        }
        self.ink.restore(target);

        Ok(())
    }

    fn header_buttons(&mut self, header: &mut Header) -> Result<()> {
        let (model, w, target) = (self.model, self.width, self.target);
        let (now, animate) = (self.now, self.animate);
        let count = if model.folder.is_some() { 4 } else { 2 };
        let start = if model.show_header_actions() { 0 } else { 2 };
        for button in start..count {
            let top = layout::HEADER_INSET;
            let button_height = HEADER - top * 2.0;
            let x = model.header_button_x(w, button);
            let enabled = model.header_button_enabled(button);
            let feedback = header.buttons.sample(
                &button,
                enabled && model.hovered_button == Some(button),
                false,
                enabled && model.pressed_button == Some(button),
                now,
                animate && enabled,
            );
            self.animate_header(feedback.playing);
            if !self.intersects(Rect::from_xywh(
                x,
                top,
                layout::HEADER_BUTTON_SIZE,
                button_height + 1.0,
            )) {
                continue;
            }
            // Keep the probe fixed while the pressed glyph moves.
            let glyph_char = match button {
                0 if model.reveal < 0.5 => control_style::CHEVRON_RIGHT,
                0 => control_style::CHEVRON_DOWN,
                1 => control_style::MORE_ICON,
                2 => control_style::BACK_ARROW,
                _ => control_style::HOME_ICON,
            };
            let rect = Rect::from_xywh(x, top, layout::HEADER_BUTTON_SIZE, button_height);
            let disabled_alpha = if self.material.base() == luciddesk_core::Backdrop::LiquidGlass {
                0.48
            } else {
                0.36
            };
            let run = Run {
                probe: [x, top, rect.width(), rect.height()],
                rect,
                alpha: if enabled {
                    1.0 - 0.18 * feedback.selected
                } else {
                    disabled_alpha
                },
                glyphs: Glyphs::Button {
                    glyph: glyph_char,
                    format: self.formats.icons.clone(),
                    hover: feedback.hover,
                    pressed: feedback.selected,
                },
            };

            self.run(run, None)?;
        }
        self.ink.restore(target);
        Ok(())
    }
}
