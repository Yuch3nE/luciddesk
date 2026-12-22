//! Search input, results, and status drawing.
use super::*;
use luciddesk_window::controls::motion::{self, ActivityMotion, Highlights};

pub(super) struct Drawing {
    frame_cache: std::cell::RefCell<crate::pane::canvas::FrameCache>,
    brushes: crate::pane::canvas::Brushes<13>,
    file_icons: icons::Icons,
    family: String,
    language: &'static str,
    pub(super) surface: crate::pane::composition::Surface,
    name: windows::canvas::TextFormat,
    status_title: windows::canvas::TextFormat,
    path: windows::canvas::TextFormat,
    footer: windows::canvas::TextFormat,
    footer_hint: windows::canvas::TextFormat,
    button: windows::canvas::TextFormat,
    search_icon: windows::canvas::TextFormat,
    clear_icon: windows::canvas::TextFormat,
    action_icon: windows::canvas::TextFormat,
    fallback_icon: windows::canvas::TextFormat,
    placeholder: windows::canvas::TextFormat,
    rows: Highlights<std::path::PathBuf>,
    buttons: Highlights<Action>,
    row_buttons: [Highlights<std::path::PathBuf>; 2],
    activity: ActivityMotion,
    pub(super) controls_playing: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_trimming_preserves_extension_and_final_path_component() {
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        };

        let _sta = crate::pane::test_support::apartment();
        let (name, _, path, ..) = build_text_formats(&crate::pane::fonts::family()).unwrap();
        for (format, delimiter) in [(name, '.'), (path, '\\')] {
            let mut trimming = DWRITE_TRIMMING::default();
            let mut sign = None;
            unsafe { format.raw().GetTrimming(&mut trimming, &mut sign).unwrap() };
            assert_eq!(trimming.granularity, DWRITE_TRIMMING_GRANULARITY_CHARACTER);
            assert_eq!(trimming.delimiter, delimiter as u32);
            assert_eq!(trimming.delimiterCount, 1);
            assert!(sign.is_some());
        }
    }

    #[test]
    fn icon_repaints_reuse_gpu_bitmap_and_clearing_releases_resources() {
        let _sta=crate::pane::test_support::apartment();
        let window=windows_window::Window::new("Search icon lifetime").size(320,220)
            .style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .on_message(|_,msg,_,_|(msg==WM_DESTROY).then_some(0)).create().unwrap();
        let hwnd=window.hwnd().cast();
        let mut drawing=Drawing::new(hwnd).unwrap();
        let model = RefCell::new(crate::pane::tests::test_model("Search"));
        let mut state=Search::new();
        assert_eq!(drawing.file_icons.resources(),(0,0,false));
        for cycle in 1..=5 {
            state.query="folder".into();
            state.entries=vec![Entry {path:"C:/one.txt".into(),folder:false},Entry {path:"C:/two.txt".into(),folder:false}];
            let deadline=Instant::now()+Duration::from_secs(5);
            while drawing.file_icons.uploads<cycle {
                drawing.paint(hwnd,&model,&state).unwrap();
                assert!(Instant::now()<deadline,"icon worker did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
            for _ in 0..20 {drawing.paint(hwnd,&model,&state).unwrap();}
            assert_eq!(drawing.file_icons.uploads,cycle,"shared type uploaded more than once");
            assert_eq!(drawing.file_icons.resources(),(0,1,true),"CPU pixels should be released after upload");
            state.query.clear();state.entries.clear();
            drawing.clear_icons();
            drawing.paint(hwnd,&model,&state).unwrap();
            assert_eq!(drawing.file_icons.resources(),(0,0,false));
        }
    }

    #[test]
    fn deferred_search_frame_keeps_pending_redraw_until_it_is_painted() {
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Search frame retry").size(320, 200)
            .style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP).create().unwrap();
        let hwnd = window.hwnd().cast();
        let mut drawing = Drawing::new(hwnd).unwrap();
        let model = RefCell::new(crate::pane::tests::test_model("Search"));
        let search = Search::new();
        drawing.surface.defer_frame_for_test(Duration::from_secs(5));
        assert!(!drawing.paint(hwnd, &model, &search).unwrap());
        assert!(drawing.surface.try_begin_frame(320, 200).unwrap().is_none());
        drawing.surface.defer_frame_for_test(Duration::ZERO);
        assert!(drawing.paint(hwnd, &model, &search).unwrap());
    }

    #[test]
    fn footer_hint_aligns_trailing() {
        let clear = action_rect(Action::Clear, 480.0).unwrap();
        assert_eq!(clear.width, 32.0);
        assert_eq!(clear.height, 32.0);
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Search footer alignment")
            .size(480, 200)
            .style(WS_POPUP)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let mut model = crate::pane::tests::test_model("Search");
        model.dark = true;
        model.backdrop = luciddesk_core::Backdrop::Translucent { opacity: 1.0 };
        let mut state = Search::new();
        state.change("demo".into());
        state.entries = vec![
            Entry { path: r"C:\demo\alpha.txt".into(), folder: false },
            Entry { path: r"C:\demo\beta".into(), folder: true },
        ];
        state.replacing = false;
        state.busy = false;
        state.total = 2;
        state.select(0, false, false);
        let _editor = Editor::new(hwnd).unwrap();
        let s = scale(hwnd);
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                (480.0 * s) as i32,
                (TOP * s) as i32,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        resize(hwnd, &mut state);
        let mut drawing = Drawing::new(hwnd).unwrap();
        let model = RefCell::new(model);
        assert!(drawing.draw_frame(hwnd, &model, &state).unwrap());
        let pixels = drawing.surface.readback().unwrap();
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &raw mut r); }
        let width_px = r.right as usize;
        let footer_top = (((r.bottom as f32 / s) - FOOTER + 4.0) * s).floor() as usize;
        let footer_bottom = (r.bottom as usize).saturating_sub((4.0 * s).ceil() as usize);
        let right_start = ((r.right as f32 / s - 72.0) * s).floor() as usize;
        let right_end = ((r.right as f32 / s - 12.0) * s).ceil() as usize;
        let has_trailing_hint = (footer_top..footer_bottom).any(|y| {
            (right_start..right_end).any(|x| {
                let p = &pixels[(y * width_px + x) * 4..][..4];
                p[0] > 40 && p[1] > 40 && p[2] > 40 && p[3] > 80
            })
        });
        assert!(has_trailing_hint, "footer shortcut hint must align flush to the right edge");
    }
}
fn build_text_formats(
    family: &str,
) -> Result<
    (
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
        windows::canvas::TextFormat,
    ),
    String,
> {
    use windows::canvas::{FontWeight, ParagraphAlignment, TextAlignment, TextFormat, WordWrapping};
    let make = |size, weight, alignment| {
        TextFormat::with_weight(family, size, weight)
            .map(|format| {
                format
                    .with_alignment(alignment)
                    .with_paragraph_alignment(ParagraphAlignment::Center)
                    .with_word_wrapping(WordWrapping::NoWrap)
            })
            .map_err(|e| e.to_string())
    };
    let name = make(14.0, FontWeight::NORMAL, TextAlignment::Leading)?;
    let status_title = make(14.0, FontWeight(500), TextAlignment::Leading)?;
    let path = make(11.5, FontWeight::NORMAL, TextAlignment::Leading)?;
    let footer = make(11.5, FontWeight::NORMAL, TextAlignment::Leading)?;
    let footer_hint = make(11.5, FontWeight::NORMAL, TextAlignment::Trailing)?;
    let button = make(12.0, FontWeight::NORMAL, TextAlignment::Center)?;
    let placeholder = make(
        crate::pane::control_style::TEXT,
        FontWeight::NORMAL,
        TextAlignment::Leading,
    )?;
    crate::pane::canvas::ellipsis_delimiter(&name, '.' as u32).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis(&status_title).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis_delimiter(&path, '\\' as u32).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis(&footer).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis(&footer_hint).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis(&button).map_err(|e| e.to_string())?;
    crate::pane::canvas::ellipsis(&placeholder).map_err(|e| e.to_string())?;
    Ok((name, status_title, path, footer, footer_hint, button, placeholder))
}

fn build_icon_format(size: f32) -> Result<windows::canvas::TextFormat, String> {
    crate::pane::canvas::glyph_format(
        crate::pane::fonts::icon_family(), size, windows::canvas::TextAlignment::Center,
    ).map_err(|e| e.to_string())
}

impl Drawing {
    pub(super) fn retire(self) {
        drop(self.file_icons);
        drop(self.brushes);
        drop(self.frame_cache);
        self.surface.retire();
    }

    pub(super) fn clear_icons(&mut self) {
        self.file_icons.clear();
        self.frame_cache.borrow_mut().clear_text();
    }
    #[cfg(test)]
    pub(super) fn new(hwnd: HWND) -> Result<Self, String> {
        Self::create(hwnd, &mut crate::pane::gpu_lifecycle::PaneGpu::default())
    }

    pub(super) fn create(hwnd: HWND, gpu: &mut crate::pane::gpu_lifecycle::PaneGpu) -> Result<Self, String> {
        let family = crate::pane::fonts::family();
        let (name, status_title, path, footer, footer_hint, button, placeholder) =
            build_text_formats(&family)?;
        Ok(Self {
            rows: Highlights::default(),
            buttons: Highlights::default(),
            row_buttons: Default::default(),
            activity: ActivityMotion::default(),
            controls_playing: false,
            frame_cache: Default::default(),
            brushes: Default::default(),
            file_icons: icons::Icons::new(hwnd),
            family,
            language: crate::i18n::language(),
            surface: gpu.new_surface(hwnd).map_err(|e| e.to_string())?,
            name,
            status_title,
            path,
            footer,
            footer_hint,
            button,
            placeholder,
            search_icon: build_icon_format(16.0)?,
            clear_icon: build_icon_format(12.0)?,
            action_icon: build_icon_format(14.0)?,
            fallback_icon: build_icon_format(20.0)?,
        })
    }
    pub(super) fn paint(
        &mut self,
        hwnd: HWND,
        model: &RefCell<GroupModel>,
        state: &Search,
    ) -> Result<bool, String> {
        if !self.draw_frame(hwnd, model, state)? { return Ok(false); }
        self.surface.end_frame().map_err(|e| e.to_string())
    }

    /// Rasterize without presenting so pixel tests can inspect the completed
    /// back buffer before DXGI rotates it to the next frame.
    pub(super) fn draw_frame(
        &mut self,
        hwnd: HWND,
        model: &RefCell<GroupModel>,
        state: &Search,
    ) -> Result<bool, String> {
        use crate::pane::native_graphics::canvas_result;
        self.controls_playing = false;
        let family = crate::pane::fonts::family();
        if family != self.family || self.language != crate::i18n::language() {
            let (name, status_title, path, footer, footer_hint, button, placeholder) =
                build_text_formats(&family)?;
            self.name = name;
            self.status_title = status_title;
            self.path = path;
            self.footer = footer;
            self.footer_hint = footer_hint;
            self.button = button;
            self.placeholder = placeholder;
            self.family = family;
            self.language = crate::i18n::language();
            self.frame_cache.borrow_mut().clear_text();
        }

        use windows::canvas::{ColorF, Rect, RoundedRect};
        let s = scale(hwnd);
        let px = 1.0 / s;
        let snap = |v: f32| (v * s).round() / s;
        let r = common::client(hwnd);
        self.surface.apply_pane(windows::Win32::Foundation::HWND(hwnd), model)
            .map_err(|e| e.to_string())?;
        let model = model.borrow();
        let Some(target) = self
            .surface
            .try_begin_frame(r.right.max(1) as u32, r.bottom.max(1) as u32)
            .map_err(|e| e.to_string())?
        else {
            return Ok(false);
        };
        let native = self.surface.native;
        let composition_clip = self.surface.has_composition_clip();
        let w = r.right as f32 / s;
        let h = r.bottom as f32 / s;
        let icon_size = (24.0*s).round() as i32;
        let start = state.scroll.min(state.entries.len());
        let end = (start+state.visible_rows).min(state.entries.len());
        self.file_icons.refresh(&state.entries[start..end], icon_size);
        let context = &target;
        let now = Instant::now();
        let animate = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 } && motion::animations_enabled();
        let pointer_down = unsafe { GetKeyState(VK_LBUTTON as i32) } < 0;
        let focused_hwnd = unsafe { GetFocus() };
        let input_focused = !focused_hwnd.is_null() && focused_hwnd == edit(hwnd);
        let list_focused = !focused_hwnd.is_null() && focused_hwnd == hwnd;
        let activity = self.activity.frame(state.busy, now, animate);
        let mut playing = activity.is_some() && animate;
        crate::pane::canvas::draw_cached(&target, s, &self.frame_cache, |mut target| {
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let contrast = crate::pane::theme::panel_contrast(
                model.backdrop,
                model.dark,
                model.options.text,
                native,
            );
            target.set_text_shadow(contrast.light_text, model.options.text_shadow.opacity(model.backdrop));
            let palette = luciddesk_window::control_style::Palette::for_theme(contrast.light_text);
            let [ar, ag, ab] = luciddesk_window::control_style::Palette::unpack_rgb(palette.accent);
            let [air, aig, aib] = luciddesk_window::control_style::Palette::unpack_rgb(palette.accent_ink);
            let ink = contrast.ink();
            let base = contrast.base();
            let [
                background,
                text,
                dim,
                subtle,
                line,
                selected,
                hovered,
                accent,
                accent_ink,
                folder_icon,
                warning,
                action_hover,
                scrollbar,
            ] = canvas_result(self.brushes.get(context, &target, [
                ColorF::new(base, base, base, if !native { 1.0 } else if model.options.text_protection { contrast.scrim } else { 0.0 }),
                ColorF::new(ink, ink, ink, 1.0),
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.60 } else { 0.56 }),
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.46 } else { 0.44 }),
                crate::pane::theme::panel_divider(contrast.light_text, model.backdrop),
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.11 } else { 0.08 }),
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.065 } else { 0.05 }),
                ColorF::new(ar, ag, ab, 1.0),
                ColorF::new(air, aig, aib, 1.0),
                ColorF::new(0.95, 0.70, 0.20, 1.0),
                if contrast.light_text {
                    ColorF::new(0.95, 0.72, 0.24, 1.0)
                } else {
                    ColorF::new(0.76, 0.47, 0.04, 1.0)
                },
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.11 } else { 0.075 }),
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.28 } else { 0.22 }),
            ]))?;
            let corner_radius =
                crate::pane::interface_flags::pane_corner_radius(model.options.corner_radius)
                    .min(w * 0.5)
                    .min(h * 0.5);
            let shape = RoundedRect {
                rect: Rect::from_xywh(0.0, 0.0, w, h),
                radius_x: corner_radius,
                radius_y: corner_radius,
            };
            let clipped = composition_clip && corner_radius > 0.0;
            if clipped {
                target.fill_rect(&shape.rect, background);
            } else {
                target.fill_rounded_rect(&shape, background);
            }
            if model.options.border && !crate::pane::interface_flags::effective_panel_shadow() {
                let grad = crate::pane::theme::panel_border_gradient(
                    contrast.light_text,
                    model.backdrop,
                );
                if clipped {
                    target.draw_clipped_elevation_border(&shape, grad, px);
                } else {
                    target.draw_elevation_border(&shape, grad, true, px);
                }
            }
            let _content_clip = (!clipped && corner_radius > 0.0)
                .then(|| target.rounded_clip_layer(&shape))
                .flatten();
            let search_icon_rect = Rect::from_xywh(14.0, 0.0, 24.0, TOP);
            let search_icon_brush = canvas_result(target.cached_solid_brush(ColorF::new(
                ink,
                ink,
                ink,
                if input_focused { 0.84 } else if contrast.light_text { 0.62 } else { 0.58 },
            )))?;
            if let Some(angle) = activity {
                target.rotated_icon(
                    motion::ACTIVITY_GLYPH,
                    &self.search_icon,
                    &search_icon_rect,
                    &search_icon_brush,
                    angle,
                );
            } else {
                target.clipped_icon(
                    crate::pane::control_style::SEARCH_ICON,
                    &self.search_icon,
                    &search_icon_rect,
                    &search_icon_brush,
                );
            }
            if unsafe { GetWindowTextLengthW(edit(hwnd)) } == 0 {
                target.clipped_text(
                    crate::i18n::text("ui-search-local-files"),
                    &self.placeholder,
                    &Rect::from_xywh(44.0, 0.0, (w - 90.0).max(0.0), TOP),
                    subtle,
                );
            }
            if unsafe { GetWindowTextLengthW(edit(hwnd)) } > 0 {
                if let Some(r) = action_rect(Action::Clear, w) {
                    let rect = Rect::from_xywh(r.x, r.y, r.width, r.height);
                    let hot = state.hovered_action == Some(Action::Clear);
                    let pressed = hot && pointer_down;
                    let feedback = self.buttons.sample(&Action::Clear, hot, pressed, false, now, animate);
                    playing |= feedback.playing;
                    target.fill_highlight(
                        &RoundedRect {
                            rect,
                            radius_x: 5.0,
                            radius_y: 5.0,
                        },
                        action_hover,
                        feedback.hover,
                    );
                    let glyph = canvas_result(target.cached_solid_brush(ColorF::new(
                        ink,
                        ink,
                        ink,
                        (0.56 + 0.40 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.4, 1.0),
                    )))?;
                    let icon_rect = Rect::from_xywh(
                        r.x,
                        r.y + if pressed { 0.5 } else { 0.0 },
                        r.width,
                        r.height,
                    );
                    target.clipped_icon(
                        crate::pane::control_style::CLEAR_ICON,
                        &self.clear_icon,
                        &icon_rect,
                        &glyph,
                    );
                }
            }
            if !state.query.is_empty() {
                target.fill_rect(&Rect::from_xywh(6.0, snap(TOP), (w - 12.0).max(0.0), px), line);
                if state.entries.is_empty() {
                    let title = if state.failed {
                        crate::i18n::text("ui-search-unavailable")
                    } else if state.busy {
                        crate::i18n::text("ui-searching")
                    } else {
                        crate::i18n::text("ui-no-matching-files")
                    };
                    let detail = if state.failed {
                        state.status.as_deref().unwrap_or(crate::i18n::text("ui-please-try-again"))
                    } else if state.busy {
                        crate::i18n::text("ui-searching-the-local-file-index")
                    } else {
                        crate::i18n::text("ui-try-shorter-keywords-or-check-your-filters")
                    };
                    if state.failed {
                        target.clipped_icon(
                            crate::pane::control_style::WARNING,
                            &self.search_icon,
                            &Rect::from_xywh(18.0, TOP + 12.0, 18.0, 22.0),
                            warning,
                        );
                        target.clipped_text(
                            title,
                            &self.status_title,
                            &Rect::from_xywh(42.0, TOP + 12.0, (w - 60.0).max(0.0), 22.0),
                            text,
                        );
                        target.clipped_text(
                            detail,
                            &self.path,
                            &Rect::from_xywh(18.0, TOP + 35.0, (w - 36.0).max(0.0), 19.0),
                            dim,
                        );
                        let action = Action::Retry;
                        if let Some(r) = action_rect(action, w) {
                            let rect = Rect::from_xywh(r.x, r.y, r.width, r.height);
                            let hot = state.hovered_action == Some(action);
                            let feedback = self.buttons.sample(&action, hot, hot && pointer_down, false, now, animate);
                            playing |= feedback.playing;
                            let shape = RoundedRect {
                                rect,
                                radius_x: crate::pane::control_style::RADIUS,
                                radius_y: crate::pane::control_style::RADIUS,
                            };
                            target.fill_highlight(&shape, hovered, 1.0 - feedback.hover);
                            target.fill_highlight(&shape, selected, feedback.hover);
                            let grad = palette.elevation_gradient(
                                luciddesk_window::control_style::ElevationKind::Control,
                                feedback.hover,
                                if hot && pointer_down { 1.0 } else { 0.0 },
                            );
                            target.draw_elevation_border(
                                &shape,
                                grad,
                                matches!(feedback.hover, 0.0 | 1.0),
                                px,
                            );
                            target.clipped_text(
                                crate::i18n::text("ui-retry-f5"),
                                &self.button,
                                &Rect::from_xywh(r.x + 6.0, r.y, (r.width - 12.0).max(0.0), r.height),
                                text,
                            );
                        }
                    } else {
                        let badge = Rect::from_xywh(18.0, TOP + 31.0, 34.0, 34.0);
                        target.fill_rounded_rect(
                            &RoundedRect {
                                rect: badge,
                                radius_x: 17.0,
                                radius_y: 17.0,
                            },
                            hovered,
                        );
                        if let Some(angle) = activity {
                            target.rotated_icon(motion::ACTIVITY_GLYPH, &self.search_icon, &badge, dim, angle);
                        } else {
                            target.clipped_icon(
                                crate::pane::control_style::SEARCH_ICON,
                                &self.search_icon,
                                &badge,
                                dim,
                            );
                        }
                        target.clipped_text(
                            title,
                            &self.status_title,
                            &Rect::from_xywh(62.0, TOP + 27.0, (w - 80.0).max(0.0), 21.0),
                            text,
                        );
                        target.clipped_text(
                            detail,
                            &self.path,
                            &Rect::from_xywh(62.0, TOP + 49.0, (w - 80.0).max(0.0), 19.0),
                            dim,
                        );
                    }
                }
                let has_scrollbar = state.entries.len() > state.visible_rows;
                let row_width = (w - if has_scrollbar { 16.0 } else { 12.0 }).max(0.0);
                for (row, entry) in state
                    .entries
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(state.visible_rows)
                {
                    let y = TOP + ROW_INSET + (row - state.scroll) as f32 * ROW;
                    let is_selected = state.selection.contains(&row);
                    let is_focused = state.focused == Some(row);
                    let feedback = self.rows.sample(
                        &entry.path,
                        state.hovered == Some(row),
                        false,
                        is_selected,
                        now,
                        animate,
                    );
                    playing |= feedback.playing;
                    let left = snap(6.0);
                    let top = snap(y + 1.0);
                    let right = snap(6.0 + row_width);
                    let bottom = snap(y + 1.0 + ROW - 2.0);
                    let card_rect = Rect::from_xywh(
                        left,
                        top,
                        (right - left).max(0.0),
                        (bottom - top).max(0.0),
                    );
                    let shape = RoundedRect {
                        rect: card_rect,
                        radius_x: 5.0,
                        radius_y: 5.0,
                    };
                    target.fill_highlight(&shape, hovered, feedback.hover * (1.0 - feedback.selected));
                    target.fill_highlight(&shape, selected, feedback.selected);
                    if is_selected && feedback.hover > 0.0 {
                        target.fill_highlight(&shape, hovered, feedback.hover * 0.5);
                    }
                    if is_focused && is_selected {
                        if feedback.selected > 0.0 {
                            target.fill_highlight(
                                &RoundedRect {
                                    rect: Rect::from_xywh(8.0, y + 14.0, 3.0, 20.0),
                                    radius_x: 1.5,
                                    radius_y: 1.5,
                                },
                                accent,
                                feedback.selected,
                            );
                        }
                        if list_focused {
                            let focus_hairline = canvas_result(target.cached_solid_brush(ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 0.14 } else { 0.12 },
                            )))?;
                            let inset = px * 0.5;
                            target.draw_rounded_rect(
                                &RoundedRect {
                                    rect: Rect::from_xywh(
                                        card_rect.left + inset,
                                        card_rect.top + inset,
                                        (row_width - px).max(0.0),
                                        (ROW - 2.0 - px).max(0.0),
                                    ),
                                    radius_x: (5.0 - inset).max(0.0),
                                    radius_y: (5.0 - inset).max(0.0),
                                },
                                &*focus_hairline,
                                px,
                            );
                        }
                    } else if is_focused && !is_selected && list_focused {
                        // Ctrl+navigation moves focus without changing selection.
                        // Keep that keyboard target clearly visible on unselected rows.
                        let left = snap(card_rect.left);
                            let top = snap(card_rect.top);
                            let right = snap(card_rect.right);
                            let bottom = snap(card_rect.bottom);
                            let inset = px * 0.5;
                            target.draw_rounded_rect(
                                &RoundedRect {
                                    rect: Rect::from_xywh(
                                        left + inset,
                                        top + inset,
                                        ((right - left) - px).max(0.0),
                                        ((bottom - top) - px).max(0.0),
                                    ),
                                    radius_x: (5.0 - inset).max(0.0),
                                    radius_y: (5.0 - inset).max(0.0),
                                },
                                accent,
                                px,
                            );
                    }
                    let show_actions = !state.replacing && (state.hovered == Some(row) || is_focused);
                    if show_actions {
                        for (index, button) in [RowAction::Location, RowAction::More].into_iter().enumerate() {
                            let Some(r) = row_action_rect(button, w, y) else { continue; };
                            let rect = Rect::from_xywh(r.x, r.y, r.width, r.height);
                            let hot = state.hovered_row_action == Some((row, button));
                            let pressed = hot && pointer_down;
                            let feedback = self.row_buttons[index].sample(&entry.path, hot, pressed, false, now, animate);
                            playing |= feedback.playing;
                            target.fill_highlight(
                                &RoundedRect {
                                    rect,
                                    radius_x: 5.0,
                                    radius_y: 5.0,
                                },
                                action_hover,
                                feedback.hover,
                            );
                            let glyph = canvas_result(target.cached_solid_brush(ColorF::new(
                                ink,
                                ink,
                                ink,
                                (0.54 + 0.42 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.38, 1.0),
                            )))?;
                            let icon_rect = Rect::from_xywh(
                                r.x,
                                r.y + if pressed { 0.5 } else { 0.0 },
                                r.width,
                                r.height,
                            );
                            target.clipped_icon(
                                if button == RowAction::More { "\u{e712}" } else { crate::pane::control_style::FOLDER },
                                &self.action_icon,
                                &icon_rect,
                                &glyph,
                            );
                        }
                    }
                    let name = entry
                        .path
                        .file_name()
                        .unwrap_or(entry.path.as_os_str())
                        .to_string_lossy();
                    let parent = entry.path.parent().unwrap_or(&entry.path).to_string_lossy();
                    let path = parent;
                    let slot = Rect::from_xywh(17.0, y + 12.0, 24.0, 24.0);
                    if let Some(bitmap) = self.file_icons.bitmap(entry, icon_size, |pixels|
                        canvas_result(target.create_bitmap(&pixels.data, pixels.width, pixels.height)))? {
                        target.draw_bitmap(bitmap, &slot, 1.0);
                    } else {
                        target.clipped_icon(
                            if entry.folder {
                                crate::pane::control_style::FOLDER
                            } else {
                                crate::pane::control_style::DOCUMENT
                            },
                            &self.fallback_icon,
                            &slot,
                            if entry.folder { folder_icon } else { accent },
                        );
                    }
                    let right_pad = if show_actions {
                        if w >= 400.0 { 84.0 } else { 50.0 }
                    } else if has_scrollbar {
                        20.0
                    } else {
                        16.0
                    };
                    let text_width = (w - 50.0 - right_pad).max(0.0);
                    target.clipped_cached_text(
                        &name,
                        &self.name,
                        &Rect::from_xywh(50.0, y + 5.0, text_width, 20.0),
                        if state.replacing { dim } else { text },
                    );
                    target.clipped_cached_text(
                        &path,
                        &self.path,
                        &Rect::from_xywh(50.0, y + 25.0, text_width, 17.0),
                        dim,
                    );
                }
                if !state.entries.is_empty() {
                    let y = h - FOOTER;
                    target.fill_rect(&Rect::from_xywh(6.0, snap(y), (w - 12.0).max(0.0), px), line);
                    let hint_width = if w >= 420.0 && !state.replacing && state.selection.len() == 1 {
                        200.0
                    } else {
                        0.0
                    };
                    if hint_width > 0.0 {
                        let preview = crate::pane::peek::settings();
                        let hint = if preview.enabled {
                            format!("Enter {} · {} {}", crate::i18n::text("ui-open"), crate::pane::peek::shortcut_label(&preview), crate::i18n::text("ui-preview"))
                        } else {
                            format!("Enter {}", crate::i18n::text("ui-open"))
                        };
                        target.clipped_text(
                            &hint,
                            &self.footer_hint,
                            &Rect::from_xywh(w - hint_width - 14.0, y + 1.0, hint_width, FOOTER - 2.0),
                            subtle,
                        );
                    }
                    target.clipped_tabular_text(
                        &state.footer(),
                        &self.footer,
                        &Rect::from_xywh(
                            14.0,
                            y + 1.0,
                            (w - 28.0 - if hint_width > 0.0 { hint_width + 8.0 } else { 0.0 }).max(0.0),
                            FOOTER - 2.0,
                        ),
                        if state.failed { accent_ink } else { dim },
                    );
                }
                if has_scrollbar {
                    let track = (h - TOP - FOOTER - 12.0).max(0.0);
                    let thumb =
                        (track * state.visible_rows as f32 / state.entries.len() as f32).max(24.0).min(track);
                    let y = TOP
                        + 6.0
                        + (track - thumb) * state.scroll as f32
                            / (state.entries.len() - state.visible_rows) as f32;
                    target.fill_rounded_rect(
                        &RoundedRect {
                            rect: Rect::from_xywh(w - 6.5, y, 3.0, thumb),
                            radius_x: 1.5,
                            radius_y: 1.5,
                        },
                        scrollbar,
                    );
                }
            }
            #[cfg(test)]
            if model.title == "Shell search visibility regression" {
                let marker = canvas_result(target.cached_solid_brush(ColorF::new(1.0, 0.0, 1.0, 1.0)))?;
                target.fill_rect(&Rect::from_xywh(8.0, 8.0, 20.0, 20.0), &*marker);
            }
            drop(_content_clip);
            target.finish()
        })
        .map_err(|e| e.to_string())?;
        self.rows.finish_frame();
        self.buttons.finish_frame();
        for buttons in &mut self.row_buttons { buttons.finish_frame(); }
        self.controls_playing = playing;
        Ok(true)
    }
}
