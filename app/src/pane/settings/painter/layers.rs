//! Preserve the paint order and keep fixed window controls outside page transitions.
use super::*;

impl PaintPass<'_, '_> {
    pub(super) fn background(&self) {
        let t = self.canvas.pass;
        let s = self.scene;
        let px = 1.0 / self.canvas.scale;
        let height = self.height;
        let width = self.width;
        let page_left = self.page_left;
        let page_top = self.page_top;
        let page_background = self.page_background;
        let divider = self.divider;
        let page_border = self.page_border;
        let right_margin = if s.navigation_viewport.is_some() { Tokens::MARGIN } else { s.content_left };
        if s.navigation_viewport.is_some() {
            let sheet_rect = Rect::from_xywh(
                page_left,
                page_top,
                width - page_left + Tokens::CARD_RADIUS,
                height - page_top + Tokens::CARD_RADIUS,
            );
            let sheet = RoundedRect::uniform(sheet_rect, Tokens::CARD_RADIUS);
            t.fill_rounded_rect(&sheet, page_background);
            t.draw_rounded_rect(&self.inset_rr(sheet_rect, Tokens::CARD_RADIUS, px), page_border, px);
        } else {
            t.fill_rect(&Rect::from_xywh(0.0, page_top, width, (height - page_top).max(0.0)), page_background);
            t.fill_rect(&Rect::from_xywh(0.0, self.snap(page_top), width, px), page_border);
        }
        if s.footer_height > 0.0 {
            t.fill_rect(
                &Rect::from_xywh(
                    s.content_left,
                    self.snap(height - s.footer_height),
                    (width - s.content_left - right_margin).min(Tokens::MAX_WIDTH),
                    px,
                ),
                divider,
            );
        }
        if let Some((bounds, label)) = &s.footer_status {
            widgets::InfoBanner::paint(&mut WidgetCanvas { ..self.canvas }, widgets::Bounds::from(*bounds), label);
        }
    }

    fn paint_app_icon(&self, bounds: &Rect) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let context = self.context;
        let mut cached = self.canvas.painter.icon_bitmap.borrow_mut();
        if cached.as_ref().is_none_or(|(old, _)| old != context) {
            *cached = None;
            // Share the caption, About and material preview texture; the GPU owns
            // its copy after upload, so no CPU buffer is retained.
            let icon = crate::app_icon::load(256, 256)
                .map_err(|message| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, message))?;
            let pixels = luciddesk_shell::icons::icon_pixels(*icon)?;
            *cached = Some((context.clone(), t.create_bitmap(&pixels.data, pixels.width, pixels.height)?));
            #[cfg(test)]
            self.canvas.painter.icon_uploads.set(self.canvas.painter.icon_uploads.get() + 1);
        }
        t.draw_bitmap(&cached.as_ref().unwrap().1, bounds, 1.0);
        Ok(())
    }

    fn paint_text(&self, index: usize, (r, text, size): &(Rect, String, usize)) {
        let t = self.canvas.pass;
        let s = self.scene;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let red = self.brush(Tone::Danger);
        let green = self.brush(Tone::Success);
        let _navigation_clip = self.navigation_clip(s.navigation_text.contains(&index));
        let _disclosure = s.disclosure_text_clip(index).map(|clip| t.clip(clip));
        let transition = s.rule_transition(index, |row| &row.text);
        let _row = transition.map(|entry| self.layers(entry.row.visual_bounds(), entry.opacity));
        let reveal = s.reveal_region(index, |region| &region.text);
        let _reveal = reveal.map(|region| self.layers(region.bounds, region.opacity));
        if *size == Tokens::NEUTRAL_BADGE {
            let mut pill = widgets::Bounds::from(*r);
            pill.y = self.snap(pill.y);
            pill.height = self.snap(pill.height);
            widgets::NeutralPill::paint(&mut WidgetCanvas { ..self.canvas }, pill, text, true);
            return;
        }
        if matches!(*size, 4 | 5) {
            let icon_brush = match text.as_str() {
                style::CHECK_MARK => green,
                style::INFO => self.brush(Tone::Info),
                style::WARNING | style::ERROR_BADGE => red,
                _ => ink,
            };
            t.clipped_icon(text, &self.canvas.painter.formats[*size], r, icon_brush);
            return;
        }
        let text_brush = match *size {
            Tokens::STATUS_GOOD | Tokens::STATUS_GOOD_SMALL | Tokens::STATUS_PILL_GOOD => green,
            Tokens::STATUS_ERROR | Tokens::STATUS_ERROR_SMALL | Tokens::STATUS_PILL_ERROR => red,
            Tokens::STATUS_ACCENT_SMALL | Tokens::STATUS_PILL_ACCENT | Tokens::MONO_BADGE => {
                self.brush(Tone::AccentInk)
            }
            0 | 6 | 8 | Tokens::SECONDARY_VALUE | Tokens::STATUS_PILL_NEUTRAL => muted,
            _ => ink,
        };
        if let Some(scroll) = s.scroll_labels.iter().find(|l| l.text == Some(index) && l.offset > 0.0) {
            scroll.draw(t, *r, text, &self.canvas.painter.formats[*size], text_brush);
        } else if matches!(*size, Tokens::SECONDARY_VALUE | Tokens::MONO_BADGE) {
            t.clipped_tabular_text(text, &self.canvas.painter.formats[*size], r, text_brush);
        } else {
            t.clipped_cached_text(text, &self.canvas.painter.formats[*size], r, text_brush);
        }
    }

    fn paint_grip(&self, index: Option<usize>, row: &RuleRow) {
        let s = self.scene;
        let motion = self.motion;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let mut grip_canvas = WidgetCanvas { ..self.canvas };
        let transition = s.rule_transition(row.controls.start, |row| &row.controls);
        let _row = transition.map(|entry| self.layers(entry.row.visual_bounds(), entry.opacity));
        grip_canvas.motion.hover = motion.grip.filter(|(row, _)| Some(*row) == index).map(|(_, value)| value);
        let active = index.is_some()
            && (s.rule_grip_hover == index || grip_canvas.motion.hover.is_some_and(|value| value > 0.0));
        grip_canvas.brushes[Tone::Ink as usize] = if active { ink } else { muted };
        InlineControl::Icon {
            glyph: style::DRAG_HANDLE_ICON,
            selected: index.is_some() && (s.rule_grip_pressed == index || s.floating_rule == index),
        }
        .paint(
            &mut grip_canvas,
            widgets::Bounds::from(row.grip()),
            "",
            widgets::State { enabled: true, active, focused: false },
        );
    }

    pub(super) fn navigation(&self) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let px = 1.0 / self.canvas.scale;
        let motion = self.motion;
        let divider = self.divider;
        let accent = self.brush(Tone::Accent);
        // Paint titlebar chrome, sidebar navigation, and top tabs outside the content entrance layer.
        if let Some(bounds) = &s.caption_icon {
            self.paint_app_icon(bounds)?;
        }
        if let Some(r) = s.navigation_divider {
            t.fill_rect(&Rect::from_xywh(r.left, self.snap(r.top), r.right - r.left, px), divider);
        }
        for (index, control) in s.controls.iter().enumerate() {
            if matches!(control.kind, ControlKind::Navigation(_) | ControlKind::Tab(_) | ControlKind::Caption) {
                let _clip = self.content_clip(self.clip_control(control));
                self.paint_control(index, control, false)?;
            }
        }
        if let Some(pill) = motion.nav_indicator {
            let _navigation_clip = self.navigation_clip(true);
            let shape = |rect| RoundedRect::uniform(rect, 1.5);
            if let Some((tail, opacity)) = motion.nav_tail {
                t.fill_highlight(&shape(tail), accent, opacity);
            }
            t.fill_rounded_rect(&shape(pill), accent);
        }
        for (index, text) in s.text.iter().enumerate() {
            if s.navigation_text.contains(&index) || text.2 == Tokens::CAPTION_TEXT {
                let _clip = self.content_clip(self.clip_text(&text.0, text.2));
                self.paint_text(index, text);
            }
        }

        Ok(())
    }

    pub(super) fn content(&self) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let motion = self.motion;
        let height = self.height;
        let width = self.width;
        let page_left = self.page_left;
        let page_top = self.page_top;
        let enter = motion.page_enter;
        let sheet_bounds = Rect::from_xywh(
            page_left,
            page_top,
            (width - page_left).max(1.0),
            (height - s.footer_height - page_top).max(1.0),
        );
        let _enter_clip = enter.map(|_| t.clip(&sheet_bounds));
        let _enter_fade = enter.and_then(|(_, opacity)| t.opacity_layer(&sheet_bounds, opacity));
        let _enter_shift = enter.and_then(|(dy, _)| t.translated(0.0, dy));
        let viewport = PaintViewport { pass: t, bounds: s.viewport, clip: RefCell::default() };
        self.decorations(&viewport)?;
        self.previews(&viewport)?;
        self.content_controls(&viewport)
    }

    fn decorations(&self, viewport: &PaintViewport<'_, '_>) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let scale = self.canvas.scale;
        let px = 1.0 / self.canvas.scale;
        let hover = self.hover;
        let motion = self.motion;
        let dark = self.dark;
        let fixed_list = self.fixed_list;
        let card = self.card;
        let card_border = self.card_border;
        let divider = self.divider;
        let specimen_fill = self.specimen_fill;
        let ink = self.brush(Tone::Ink);
        let muted = self.brush(Tone::Muted);
        let show_item = |bounds: &Rect| viewport.show(bounds, self.clip_item(bounds), 2.0);

        for (index, r) in s.cards.iter().enumerate() {
            if !show_item(r) {
                continue;
            }
            let reveal = s.reveal_region(index, |region| &region.cards);
            let _reveal = reveal.map(|region| self.layers(region.bounds, region.opacity));
            let rr = RoundedRect::uniform(*r, Tokens::CARD_RADIUS);
            t.fill_rounded_rect(&rr, card);
            t.draw_rounded_rect(&self.inset_rr(*r, Tokens::CARD_RADIUS, px), card_border, px);
        }
        if let Some(hero) = &s.hero_banner
            && show_item(hero)
        {
            paint_brand(t, *hero, s.brand_art_width, dark, px, motion.brand)?;
        }
        if fixed_list && let Some(r) = s.viewport {
            viewport.clear();
            t.fill_rounded_rect(&RoundedRect::uniform(r, Tokens::CARD_RADIUS), card);
        }
        for r in &s.specimen_boxes {
            if !show_item(r) {
                continue;
            }
            let rr = RoundedRect::uniform(*r, Style::RADIUS);
            t.fill_rounded_rect(&rr, specimen_fill);
            t.draw_rounded_rect(&self.inset_rr(*r, Style::RADIUS, px), divider, px);
        }
        for (r, glyph, tone) in &s.icon_badges {
            if !show_item(r) {
                continue;
            }
            widgets::IconBadge::paint(
                &mut WidgetCanvas { ..self.canvas },
                widgets::Bounds::from(*r),
                glyph,
                *tone,
            );
        }
        for (r, accented) in &s.meta_pills {
            if !show_item(r) {
                continue;
            }
            widgets::MetaPill::paint(&mut WidgetCanvas { ..self.canvas }, widgets::Bounds::from(*r), *accented);
        }
        for (r, tone) in &s.status_pills {
            if !show_item(r) {
                continue;
            }
            widgets::StatusPill::paint(&mut WidgetCanvas { ..self.canvas }, widgets::Bounds::from(*r), *tone);
        }
        for (track_index, track) in s.segment_tracks.iter().enumerate() {
            let r = &track.bounds;
            if !show_item(r) {
                continue;
            }
            let reveal = s.reveal_region(track_index, |region| &region.segment_tracks);
            let _reveal = reveal.map(|region| self.layers(region.bounds, region.opacity));
            let mut canvas = WidgetCanvas { ..self.canvas };
            let items = track.members.clone().map(|idx| {
                let control = &s.controls[idx];
                widgets::Segment {
                    bounds: control.bounds,
                    state: widgets::State { enabled: control.enabled, active: hover == Some(idx), focused: false },
                    selected: control.selected,
                    motion: motion.controls.get(&idx).copied().unwrap_or_default(),
                }
            });
            widgets::SegmentedTrack::paint(
                &mut canvas,
                *r,
                scale,
                items,
                motion.segment_pills.get(&track_index).copied(),
            );
        }
        for (index, r) in s.separators.iter().enumerate() {
            if !show_item(r) {
                continue;
            }
            let _disclosure = s.disclosure_separator_clip(index).map(|clip| t.clip(clip));
            let transition = s.rule_transition(index, |row| &row.separators);
            let _row = transition.map(|entry| self.layers(entry.row.visual_bounds(), entry.opacity));
            let reveal = s.reveal_region(index, |region| &region.separators);
            let _reveal = reveal.map(|region| self.layers(region.bounds, region.opacity));
            t.fill_rect(&Rect::from_xywh(r.left, self.snap(r.top), (r.right - r.left).max(0.0), px), divider);
        }
        for header in &s.section_headers {
            if !viewport.show(&header.bounds, true, 0.0) {
                continue;
            }
            let [icon, title, summary] = header.cells();
            let accent_ink = self.brush(Tone::AccentInk);
            t.clipped_icon(header.icon, &self.canvas.painter.formats[4], &icon, accent_ink);
            t.clipped_cached_text(
                &header.title,
                &self.canvas.painter.formats[Tokens::GROUP_TITLE],
                &title,
                accent_ink,
            );
            t.clipped_cached_text(
                &header.summary,
                &self.canvas.painter.formats[Tokens::SECONDARY_VALUE],
                &summary,
                muted,
            );
        }
        for change in &s.destination_changes {
            if !viewport.show(&change.bounds, true, 0.0) {
                continue;
            }
            let [_, arrow, _] = change.cells();
            for ((bounds, destination), (format, color)) in change.destinations().into_iter().zip([
                (&self.canvas.painter.formats[Tokens::CONTROL_TEXT], ink),
                (&self.canvas.painter.new_group_format, self.brush(Tone::AccentInk)),
            ]) {
                let [group, rule] = destination.cells(bounds);
                t.clipped_cached_text(&destination.group, format, &group, color);
                t.clipped_cached_text(&destination.rule, &self.canvas.painter.formats[0], &rule, muted);
            }
            t.clipped_icon(style::CHEVRON_RIGHT, &self.canvas.painter.formats[4], &arrow, muted);
        }
        if let Some(bounds) = &s.app_icon
            && viewport.show(bounds, true, 0.0)
        {
            self.paint_app_icon(bounds)?;
        }
        Ok(())
    }

    fn previews(&self, viewport: &PaintViewport<'_, '_>) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let scale = self.canvas.scale;
        let px = 1.0 / self.canvas.scale;
        let dark = self.dark;
        let context = self.context;
        let card_border = self.card_border;
        let show_item = |bounds: &Rect| viewport.show(bounds, self.clip_item(bounds), 2.0);
        for (r, material) in &s.previews {
            if !show_item(r) {
                continue;
            }
            let dark = s.preview_dark.unwrap_or(dark);
            // Keep only the current image. Theme, strength, custom color or
            // device/context changes invalidate it; hover and scroll do not.
            let mut cached = self.canvas.painter.preview.borrow_mut();
            if cached.as_ref().is_some_and(|c| c.context == *context) {
                let entry = cached.as_mut().unwrap();
                if entry.material != *material || entry.dark != dark {
                    let dirty = preview::fill_pixels_with(&entry.wallpaper, *material, dark, &mut entry.pixels);
                    entry.brush.update_rect(&entry.pixels, dirty)?;
                    entry.material = *material;
                    entry.dark = dark;
                }
            } else {
                let wallpaper = cached.as_ref().map(|c| c.wallpaper.clone()).unwrap_or_else(preview::wallpaper);
                let mut pixels = cached.as_mut().map(|c| std::mem::take(&mut c.pixels)).unwrap_or_default();
                preview::fill_pixels_with(&wallpaper, *material, dark, &mut pixels);
                let brush = t.bitmap_brush(&pixels, preview::BITMAP_WIDTH, preview::BITMAP_HEIGHT)?;
                *cached = Some(CachedPreview {
                    context: context.clone(),
                    material: *material,
                    dark,
                    brush,
                    wallpaper,
                    pixels,
                });
            }
            let preview_frame = RoundedRect::uniform(*r, Style::RADIUS);
            t.fill_bitmap_rounded_rect(&preview_frame, &cached.as_ref().unwrap().brush);
            drop(cached);
            let stroke = px;
            t.draw_rounded_rect(&self.inset_rr(*r, Style::RADIUS, px), card_border, px);
            let k = r.width() / preview::WIDTH;
            let panel = Rect::from_xywh(
                r.left + preview::PANEL_X * k,
                r.top + preview::PANEL_Y * k,
                preview::PANEL_WIDTH * k,
                preview::PANEL_HEIGHT * k,
            );
            let local = |x: f32, y: f32, w: f32, h: f32| {
                Rect::from_xywh(panel.left + x * k, panel.top + y * k, w * k, h * k)
            };
            let contrast =
                crate::pane::theme::panel_contrast(*material, dark, luciddesk_core::PanelText::Auto, true);
            let preview_divider =
                t.cached_solid_brush(crate::pane::theme::panel_divider(contrast.light_text, *material))?;
            let preview_ink =
                t.cached_solid_brush(color(if contrast.light_text { 0xf4f5f7 } else { 0x1b222c }))?;
            let preview_muted = t.cached_solid_brush(ColorF {
                a: if contrast.light_text { 0.45 } else { 0.35 },
                ..color(if contrast.light_text { 0xffffff } else { 0x1b222c })
            })?;
            t.draw_elevation_border(
                &RoundedRect::uniform(panel, preview::RADIUS * k),
                crate::pane::theme::panel_border_gradient(contrast.light_text, *material),
                true,
                stroke,
            );
            let div_y = ((panel.top + 30.0 * k) * scale).round() / scale;
            t.fill_rect(
                &Rect::from_xywh(panel.left + 8.0 * k, div_y, panel.width() - 16.0 * k, stroke),
                preview_divider.as_ref(),
            );
            t.clipped_cached_text(
                crate::i18n::text("ui-desktop-panel"),
                &self.canvas.painter.formats[0],
                &local(12.0, 0.0, preview::PANEL_WIDTH - 64.0, 30.0),
                preview_ink.as_ref(),
            );
            for (glyph, offset) in [(style::CHEVRON_DOWN, 48.0), (style::MORE_ICON, 26.0)] {
                t.clipped_icon(
                    glyph,
                    &self.canvas.painter.formats[4],
                    &local(preview::PANEL_WIDTH - offset, 0.0, 20.0, 30.0),
                    preview_ink.as_ref(),
                );
            }

            // Folder, app and document share the panel's three-column grid.
            let cell = (preview::PANEL_WIDTH - 16.0) / 3.0;
            let center = |index: f32| 8.0 + (index + 0.5) * cell;
            let tile = |x, y, w, h, radius: f32, rgb| -> windows::core::Result<()> {
                let brush = t.cached_solid_brush(color(rgb))?;
                t.fill_rounded_rect(&RoundedRect::uniform(local(x, y, w, h), radius * k), brush.as_ref());
                Ok(())
            };
            let folder = center(0.0) - 13.0;
            tile(folder, 47.0, 12.0, 8.0, 2.5, 0xe89a24)?;
            tile(folder, 49.5, 26.0, 17.0, 2.5, 0xe89a24)?;
            tile(folder + 2.0, 51.5, 22.0, 8.0, 1.5, 0xfff1ca)?;
            tile(folder, 54.0, 26.0, 13.5, 2.5, 0xffcf53)?;
            self.paint_app_icon(&local(center(1.0) - 12.0, 45.0, 24.0, 24.0))?;
            let doc = center(2.0) - 9.5;
            tile(doc, 45.0, 19.0, 24.0, 2.5, 0x3883d8)?;
            tile(doc + 2.0, 47.0, 15.0, 20.0, 1.0, 0xf1f8ff)?;
            for (y, width) in [(52.0, 10.0), (56.0, 10.0), (60.0, 6.0)] {
                tile(doc + 4.5, y, width, 1.5, 0.75, 0x539bea)?;
            }
            for (i, width) in [26.0, 32.0, 22.0].into_iter().enumerate() {
                t.fill_rounded_rect(
                    &RoundedRect::uniform(local(center(i as f32) - width * 0.5, 81.0, width, 2.5), 1.25 * k),
                    preview_muted.as_ref(),
                );
            }
        }
        Ok(())
    }

    fn content_controls(&self, viewport: &PaintViewport<'_, '_>) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let px = 1.0 / self.canvas.scale;
        let motion = self.motion;
        let fixed_list = self.fixed_list;
        let card_border = self.card_border;
        let accent = self.brush(Tone::Accent);
        let floating = s.floating_rule.map(|index| &s.rule_rows[index]);
        for (index, control) in s.controls.iter().enumerate() {
            if !s.fixed_control(control)
                && floating.is_none_or(|row| !row.controls.contains(&index))
                && viewport.show(&control.bounds, self.clip_control(control), if fixed_list { 0.0 } else { 2.0 })
            {
                self.paint_control(index, control, false)?;
            }
        }
        for (index, text) in s.text.iter().enumerate() {
            if !s.navigation_text.contains(&index)
                && text.2 != Tokens::CAPTION_TEXT
                && floating.is_none_or(|row| !row.text.contains(&index))
                && viewport.show(&text.0, self.clip_text(&text.0, text.2), 2.0)
            {
                self.paint_text(index, text);
            }
        }
        let leaving_grip = s.rule_transitions.iter().find(|row| row.leaving && row.grip);
        if s.rule_rows.len() > 1 || leaving_grip.is_some() {
            for (index, row) in s.rule_rows.iter().enumerate() {
                if s.floating_rule != Some(index) && viewport.show(&row.grip(), true, 2.0) {
                    self.paint_grip(Some(index), row);
                }
            }
        }
        if let Some(row) = leaving_grip
            && viewport.show(&row.row.grip(), true, 2.0)
        {
            self.paint_grip(None, &row.row);
        }
        if let (Some(index), Some(row)) = (s.floating_rule, floating)
            && viewport.show(&row.visual_bounds(), true, 2.0)
        {
            let visual = row.visual_bounds();
            let surface = RoundedRect::uniform(visual, Style::RADIUS);
            t.fill_rounded_rect(&surface, self.brush(Tone::Selection));
            t.draw_rounded_rect(&self.inset_rr(visual, Style::RADIUS, px), accent, px);
            for index in row.controls.clone() {
                self.paint_control(index, &s.controls[index], true)?;
            }
            for index in row.text.clone() {
                self.paint_text(index, &s.text[index]);
            }
            self.paint_grip(Some(index), row);
        }
        if let Some(bounds) = &s.activity
            && viewport.show(bounds, true, 2.0)
        {
            let angle = motion.activity.unwrap_or(0.0);
            t.rotated_icon(
                widgets::motion::ACTIVITY_GLYPH,
                &self.canvas.painter.formats[5],
                bounds,
                accent,
                angle,
            );
        }
        if fixed_list && let Some(r) = s.viewport {
            viewport.clear();
            t.draw_rounded_rect(&self.inset_rr(r, Tokens::CARD_RADIUS, px), card_border, px);
        }
        Ok(())
    }

    pub(super) fn overlay(&self, base: Backdrop, composition_clip: bool) -> windows::core::Result<()> {
        let t = self.canvas.pass;
        let s = self.scene;
        let px = 1.0 / self.canvas.scale;
        let motion = self.motion;
        let dark = self.dark;
        let height = self.height;
        let width = self.width;
        for (index, control) in s.controls.iter().enumerate() {
            if !matches!(control.kind, ControlKind::Navigation(_) | ControlKind::Tab(_) | ControlKind::Caption)
                && s.fixed_control(control)
            {
                self.paint_control(index, control, false)?;
            }
        }
        let paint_scrollbar = |bar: widgets::Scrollbar, index: usize| {
            let mut thumb = bar.thumb;
            let hover = motion.scrollbars[index];
            let growth = widgets::Scrollbar::thumb_growth(hover);
            thumb.x -= growth;
            thumb.width += growth;
            canvas::with_brush_opacity(self.brush(Tone::ScrollThumb), 0.28 + 0.32 * hover, || {
                widgets::Scrollbar::paint_thumb(&mut WidgetCanvas { ..self.canvas }, thumb);
            });
        };
        if let Some(bar) = s.scrollbar() {
            paint_scrollbar(bar, 0);
        }
        if let Some(bar) = s.navigation_scrollbar() {
            paint_scrollbar(bar, 1);
        }
        if let Some(radius) = s.window_border_radius {
            let outline = RoundedRect::uniform(Rect::from_xywh(0.0, 0.0, width, height), radius);
            let gradient = crate::pane::theme::settings_border_gradient(dark, base);
            if composition_clip && radius > 0.0 {
                t.draw_clipped_elevation_border(&outline, gradient, px);
            } else {
                t.draw_elevation_border(&outline, gradient, true, px);
            }
        }
        Ok(())
    }
}
