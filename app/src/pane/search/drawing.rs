//! Search input, results, and status drawing.
use super::*;
use crate::pane::theme::Sample;
use crate::pane::{canvas, fonts, shortcut::Arrow};
use luciddesk_ui::controls::motion::{self, ActivityMotion, Highlights};
use windows::canvas::TextFormat;

mod content;
mod style;
use style::{Appearance, Style};

pub(super) struct Drawing {
    frame_cache: std::cell::RefCell<canvas::FrameCache>,
    brushes: canvas::Brushes<13>,
    content: Content,
    pub(super) surface: crate::pane::composition::Surface,
    activity: ActivityMotion,
    protection: crate::pane::theme::ProtectionScrim,
    pub(super) controls_playing: bool,
    wallpaper: WallpaperInk,
}

struct Content {
    file_icons: icons::Icons,
    arrow: Arrow,
    text: TextFormats,
    search_icon: TextFormat,
    clear_icon: TextFormat,
    action_icon: TextFormat,
    fallback_icon: TextFormat,
    rows: Highlights<std::path::PathBuf>,
    buttons: Highlights<Action>,
    row_buttons: [Highlights<std::path::PathBuf>; 2],
}

// Borrow all GPU resources for one frame. The rounded clip, palette and
// animation timestamp stay valid until the last visible label is painted.
struct Frame<'a, 'b> {
    target: &'a canvas::DrawPass<'b>,
    content: &'a mut Content,
    style: Style<'a>,
    wallpaper: &'a mut WallpaperInk,
    state: &'a Search,
    hwnd: HWND,
    width: f32,
    height: f32,
    scale: f32,
    pixel: f32,
    icon_size: i32,
    shortcut_arrows: bool,
    input_focused: bool,
    list_focused: bool,
    pointer_down: bool,
    now: Instant,
    activity: Option<f32>,
    animate: bool,
    playing: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct LabelProbe {
    bounds: [f32; 4],
    base: f32,
    alpha: f32,
    shadow: Option<f32>,
}

#[derive(Default)]
struct WallpaperInk {
    sample: Option<Sample>,
    panel: [f32; 4],
    light: Option<bool>,
    shadow_scale: f32,
    labels: Vec<LabelProbe>,
}

impl WallpaperInk {
    fn begin(&mut self, sample: Option<Sample>, panel: [f32; 4]) {
        self.panel = panel;
        self.light = sample.as_ref().map(|s| s.evaluate_panel(panel, self.light));
        self.sample = sample;
        self.labels.clear();
    }

    fn opacity(&self, sample: &Sample, bounds: [f32; 4], light: bool) -> f32 {
        let raw = sample.evaluate_shadow_for_ink(bounds, light);
        (raw * self.shadow_scale * 20.0).round() / 20.0
    }

    fn probe(&self, sample: &Sample, light: bool, bounds: [f32; 4], base: f32, auto: bool) -> LabelProbe {
        let ink = sample.label(bounds, None, auto, Some(light), base < 1.);
        LabelProbe {
            bounds,
            base,
            alpha: base.max(ink.min_alpha),
            shadow: auto.then(|| (ink.shadow * self.shadow_scale * 20.).round() / 20.),
        }
    }

    // One polarity for the whole search pane. Only the visible paths, footer
    // and placeholder need a local opacity floor. An off-row stripe can't
    // force every other row to full opacity or trigger a repaint.
    fn style(&mut self, bounds: [f32; 4], base: f32, auto: bool) -> (Option<f32>, f32) {
        let (Some(light), Some(sample)) = (self.light, &self.sample) else {
            return (None, base);
        };
        if base >= 1. && !auto {
            return (None, base);
        }
        if let Some(last) = self.labels.last()
            && last.bounds.map(f32::to_bits) == bounds.map(f32::to_bits)
            && last.base.to_bits() == base.to_bits() && last.shadow.is_some() == auto
        {
            return (last.shadow, last.alpha);
        }
        let p = self.probe(sample, light, bounds, base, auto);
        self.labels.push(p);
        (p.shadow, p.alpha)
    }

    fn needs_repaint(&mut self, next: Option<Sample>) -> bool {
        let Some(sample) = next else { return self.light.is_some() };
        if self.sample.as_ref().is_some_and(|old| old.same(&sample)) {
            return false;
        }
        let light = sample.evaluate_panel(self.panel, self.light);
        if self.light != Some(light)
            || self.labels.iter().any(|p| {
                self.probe(&sample, light, p.bounds, p.base, p.shadow.is_some()) != *p
            })
        {
            sample.ink_changed();
            return true;
        }
        self.sample = Some(sample);
        false
    }
}

struct TextFormats {
    font_revision: u64,
    language: &'static str,
    name: TextFormat,
    status_title: TextFormat,
    path: TextFormat,
    footer: TextFormat,
    footer_hint: TextFormat,
    button: TextFormat,
    placeholder: TextFormat,
}

impl TextFormats {
    fn new() -> windows::core::Result<Self> {
        use windows::canvas::{TextAlignment::{Center, Leading, Trailing}, WordWrapping};
        let font_revision = fonts::revision();
        let language = crate::i18n::language();
        let family = fonts::family();
        let label = |size, weight, alignment, delimiter| {
            canvas::label_format(&family, size, weight, alignment, WordWrapping::NoWrap, delimiter)
        };
        Ok(Self {
            font_revision,
            language,
            name: label(14.0, 400, Leading, Some('.'))?,
            status_title: label(14.0, 500, Leading, None)?,
            path: label(11.5, 400, Leading, Some('\\'))?,
            footer: label(11.5, 400, Leading, None)?,
            footer_hint: label(11.5, 400, Trailing, None)?,
            button: label(12.0, 400, Center, None)?,
            placeholder: label(crate::pane::control_style::TEXT, 400, Leading, None)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_search_repaints_on_contrast_changes_for_both_text_colors() {
        use crate::pane::theme::{PanelContrast, ProtectionScrim};

        let area = [0., 0., 240., 120.];
        let dark = Sample::live_split_at(300.);
        let bright = Sample::live_split_at(-20.);
        for (light_text, easy, hard) in [(true, &dark, &bright), (false, &bright, &dark)] {
            let contrast = PanelContrast { light_text, scrim: 0.22 };
            let mut protection = ProtectionScrim::default();
            assert_eq!(protection.update(true, &contrast, area, Some(easy)), 0.);
            assert!(!protection.needs_repaint(Some(easy)));
            assert!(protection.needs_repaint(None));
            assert_eq!(protection.update(true, &contrast, area, None), contrast.scrim);
            assert!(protection.needs_repaint(Some(hard)));
            assert!(protection.update(true, &contrast, area, Some(hard)) > contrast.scrim);
            assert!(!protection.needs_repaint(Some(hard)));
            assert!(protection.needs_repaint(Some(easy)));
            assert_eq!(protection.update(false, &contrast, area, Some(hard)), 0.0);
            assert!(!protection.needs_repaint(Some(hard)));
        }
    }

    #[test]
    fn dark_search_text_has_no_white_shadow_and_repaints_on_polarity_flip() {
        let mut ink = WallpaperInk::default();
        let panel = [0., 0., 240., 120.];
        let row = [5., 10., 30., 18.];
        ink.begin(Some(Sample::live_split_at(60.)), panel);
        ink.shadow_scale = 1.0;
        assert_eq!(ink.light, Some(false));
        assert_eq!(ink.style(row, 1., true), (Some(0.0), 1.));
        assert!(!ink.needs_repaint(Some(Sample::live_split_at(0.))));
        assert!(ink.needs_repaint(Some(Sample::live_split_at(220.))));
    }

    #[test]
    fn search_tracks_only_visible_secondary_text_when_shadows_are_off() {
        let mut ink = WallpaperInk::default();
        let panel = [0., 0., 240., 120.];
        let row = [5., 10., 30., 18.];
        ink.begin(Some(Sample::uniform([255; 3])), panel);
        assert_eq!(ink.style(row, 0.68, false), (None, 0.68));
        let gray = Sample::uniform([118; 3]);
        assert!(ink.needs_repaint(Some(gray.clone())));
        ink.begin(Some(gray), panel);
        assert_eq!(ink.style(row, 0.68, false), (None, 1.));
        assert_eq!(ink.light, Some(false));
        assert!(!ink.needs_repaint(Some(Sample::uniform([117; 3]))));
    }

    #[test]
    fn search_repaints_when_only_a_visible_rows_shadow_changes() {
        let mut ink = WallpaperInk::default();
        let panel = [0., 0., 240., 120.];
        let row = [195., 10., 30., 18.];
        let dark = Sample::live_split_at(235.);
        let stripe = Sample::live_split_at(180.);
        ink.begin(Some(dark.clone()), panel);
        ink.shadow_scale = 1.;
        assert_eq!(ink.light, Some(true));
        assert!(stripe.evaluate_panel(panel, ink.light));
        assert_eq!(ink.style(row, 1., true).0, Some(0.));
        assert!(!ink.needs_repaint(Some(dark.clone())));
        assert!(ink.needs_repaint(Some(stripe.clone())));
        ink.begin(Some(stripe.clone()), panel);
        assert!(ink.style(row, 1., true).0.unwrap() > 0.);
        assert!(ink.needs_repaint(Some(dark.clone())));
        // After scrolling, the old row must no longer drive repaints.
        ink.begin(Some(dark), panel);
        ink.style([0., 10., 30., 18.], 1., true);
        assert!(!ink.needs_repaint(Some(stripe)));
        assert!(ink.needs_repaint(None));
        ink.begin(None, panel);
        assert!(!ink.needs_repaint(None));
        assert!(ink.needs_repaint(Some(Sample::split_at(180.))));
    }

    #[test]
    fn search_trimming_preserves_extension_and_final_path_component() {
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        };

        let _sta = crate::pane::test_support::apartment();
        let TextFormats { name, path, .. } = TextFormats::new().unwrap();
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
        assert_eq!(drawing.content.file_icons.resources(),(0,0,false));
        for cycle in 1..=5 {
            state.query="folder".into();
            state.entries=vec![Entry {path:"C:/one.txt".into(),folder:false},Entry {path:"C:/two.txt".into(),folder:false}];
            let deadline=Instant::now()+Duration::from_secs(5);
            while drawing.content.file_icons.uploads<cycle {
                drawing.paint(hwnd,&model,&state).unwrap();
                assert!(Instant::now()<deadline,"icon worker did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
            for _ in 0..20 {drawing.paint(hwnd,&model,&state).unwrap();}
            assert_eq!(drawing.content.file_icons.uploads,cycle,"shared type uploaded more than once");
            assert_eq!(drawing.content.file_icons.resources(),(0,1,true),"CPU pixels should be released after upload");
            state.query.clear();state.entries.clear();
            drawing.clear_icons();
            drawing.paint(hwnd,&model,&state).unwrap();
            assert_eq!(drawing.content.file_icons.resources(),(0,0,false));
        }
    }

    #[test]
    fn search_repaints_deferred_foreground_when_glass_is_ready_without_auto_ink() {
        use luciddesk_core::Backdrop;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Search material switch").size(160, 120)
            .style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP).create().unwrap();
        let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
        let mut drawing = Drawing::new(hwnd.0).unwrap();
        let surface = &mut drawing.surface;
        surface.material(hwnd, Backdrop::Solid { color: 0x202020, opacity: 1.0 }).unwrap();
        assert!(surface.try_begin_frame(160, 120).unwrap().is_some());
        let finish = crate::pane::wallpaper::delayed_wallpaper(hwnd);
        surface.set_animations_for_test(true);
        surface.material(hwnd, Backdrop::LiquidGlass).unwrap();
        assert!(surface.try_begin_frame(160, 120).unwrap().is_none());
        assert!(!surface.auto_ink && surface.awaiting_glass_switch());
        finish();
        assert!(drawing.refresh_wallpaper(true));
        assert!(!drawing.surface.awaiting_glass_switch());
        assert!(!drawing.refresh_wallpaper(true));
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

impl Drawing {
    pub(super) fn resolved_light(&self) -> Option<bool> {
        self.wallpaper.light
    }

    pub(super) fn menu_ink(&self) -> crate::pane::menu::MenuInk {
        let adaptive = self.wallpaper.light.zip(self.wallpaper.sample.as_ref())
            .map(|(light, sample)| (light, self.wallpaper.opacity(sample, self.wallpaper.panel, light)));
        crate::pane::menu::MenuInk { adaptive, protection: self.protection.target() }
    }

    pub(super) fn refresh_wallpaper(&mut self, refract: bool) -> bool {
        let was_switching = self.surface.awaiting_glass_switch();
        self.surface.refresh_refraction(refract).is_err()
            || (was_switching && !self.surface.awaiting_glass_switch())
            || (self.surface.auto_ink && self.wallpaper.needs_repaint(self.surface.ink_sample()))
            || (self.surface.protect_text
                && self.protection.needs_repaint(self.surface.protection_sample().as_ref()))
    }

    pub(super) fn retire(self) {
        drop(self.content.file_icons);
        drop(self.content.arrow);
        drop(self.brushes);
        drop(self.frame_cache);
        self.surface.retire();
    }

    pub(super) fn clear_icons(&mut self) {
        self.content.file_icons.clear();
        self.content.arrow = Arrow::default();
        self.frame_cache.borrow_mut().clear_text();
    }
    #[cfg(test)]
    pub(super) fn new(hwnd: HWND) -> Result<Self, String> {
        Self::create(hwnd, &mut crate::pane::gpu_lifecycle::PaneGpu::default())
    }

    pub(super) fn create(hwnd: HWND, gpu: &mut crate::pane::gpu_lifecycle::PaneGpu) -> Result<Self, String> {
        let icon = |size| fonts::icon_format(size).map_err(|e| e.to_string());
        let text = TextFormats::new().map_err(|e| e.to_string())?;
        let surface = gpu.new_surface(hwnd).map_err(|e| e.to_string())?;
        Ok(Self {
            content: Content {
                rows: Highlights::default(),
                buttons: Highlights::default(),
                row_buttons: Default::default(),
                file_icons: icons::Icons::new(hwnd),
                arrow: Arrow::default(),
                text,
                search_icon: icon(16.0)?,
                clear_icon: icon(12.0)?,
                action_icon: icon(14.0)?,
                fallback_icon: icon(20.0)?,
            },
            surface,
            activity: ActivityMotion::default(),
            protection: Default::default(),
            controls_playing: false,
            wallpaper: WallpaperInk::default(),
            frame_cache: Default::default(),
            brushes: Default::default(),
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
        use windows::canvas::{ColorF, Rect, RoundedRect};

        self.controls_playing = false;
        if self.content.text.font_revision != fonts::revision() || self.content.text.language != crate::i18n::language() {
            self.content.text = TextFormats::new().map_err(|e| e.to_string())?;
            self.frame_cache.borrow_mut().clear_text();
        }

        let s = scale(hwnd);
        let px = 1.0 / s;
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
        self.content.file_icons.refresh(&state.entries[start..end], icon_size);
        let context = &target;
        let now = Instant::now();
        let animate = crate::pane::visibility::drawable(hwnd) && motion::animations_enabled();
        let pointer_down = unsafe { GetKeyState(VK_LBUTTON as i32) } < 0;
        let focused_hwnd = unsafe { GetFocus() };
        let input_focused = !focused_hwnd.is_null() && focused_hwnd == edit(hwnd);
        let list_focused = !focused_hwnd.is_null() && focused_hwnd == hwnd;
        let activity = self.activity.frame(state.busy, now, animate);
        let mut playing = activity.is_some() && animate;
        self.wallpaper.begin(self.surface.ink_sample(), [0., 0., w, h]);
        let material = self.surface.ink_material().unwrap_or(model.backdrop);
        let mut contrast = crate::pane::theme::panel_contrast(
            material,
            model.dark,
            model.options.text,
            native,
        );
        if let Some(light) = self.wallpaper.light {
            contrast.light_text = light;
        }
        let scrim_playing = self.protection.paint(
            native && model.show_background && (model.options.text_protection || self.surface.host_contrast),
            &mut contrast,
            [0., 0., w, h],
            self.surface.protection_sample().as_ref(),
            (animate && native).then_some(now),
        );
        let min_alpha = if native && model.show_background && self.wallpaper.sample.is_none() {
            self.protection.min_alpha(&contrast, material, model.dark)
        } else {
            0.
        };
        let scrim = contrast.scrim;
        playing |= scrim_playing;
        canvas::draw_cached(&target, s, &self.frame_cache, |target| {
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            self.wallpaper.shadow_scale = crate::pane::theme::adaptive_shadow_scale(scrim > 0.001, scrim);
            let style = Style::prepare(
                &mut self.brushes, context, target, &model,
                Appearance { native, material, contrast, min_alpha },
            )?;
            let corner_radius =
                crate::pane::interface_flags::pane_corner_radius(model.options.corner_radius)
                    .min(w * 0.5)
                    .min(h * 0.5);
            let shape = RoundedRect::uniform(Rect::from_xywh(0.0, 0.0, w, h), corner_radius);
            let clipped = composition_clip && corner_radius > 0.0;
            if clipped {
                target.fill_rect(&shape.rect, style.background);
            } else {
                target.fill_rounded_rect(&shape, style.background);
            }
            if model.options.border && !crate::pane::interface_flags::effective_panel_shadow() {
                let grad = crate::pane::theme::panel_border_gradient(
                    style.light_text,
                    material,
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
            let mut frame = Frame {
                target, content: &mut self.content, style, wallpaper: &mut self.wallpaper, state,
                hwnd, width: w, height: h, scale: s, pixel: px, icon_size,
                shortcut_arrows: model.shortcut_arrows(),
                input_focused, list_focused, pointer_down, now, activity, animate, playing,
            };
            frame.paint()?;
            playing = frame.playing;
            #[cfg(test)]
            crate::pane::test_support::draw_visibility_marker(target, &model)?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        self.content.rows.finish_frame();
        self.content.buttons.finish_frame();
        for buttons in &mut self.content.row_buttons { buttons.finish_frame(); }
        self.controls_playing = playing;
        Ok(true)
    }
}

fn search_text_alphas(is_glass: bool, light_text: bool) -> (f32, f32) {
    if is_glass {
        (crate::pane::theme::GLASS_SECONDARY_ALPHA, crate::pane::theme::GLASS_HINT_ALPHA)
    } else if light_text {
        (0.68, 0.58)
    } else {
        (crate::pane::theme::DARK_INK_SECONDARY_ALPHA, crate::pane::theme::DARK_INK_HINT_ALPHA)
    }
}

fn search_warning_color(light_text: bool) -> windows_canvas::ColorF {
    if light_text {
        windows_canvas::ColorF::new(0.95, 0.72, 0.24, 1.0)
    } else {
        windows_canvas::ColorF::new(0.60, 0.35, 0.0, 1.0)
    }
}

#[cfg(test)]
mod wcag_tests {
    use super::*;
    use luciddesk_ui::control_style::relative_luminance_f32;

    fn contrast(fg: [f32; 3], bg: [f32; 3]) -> f32 {
        let l1 = relative_luminance_f32(fg);
        let l2 = relative_luminance_f32(bg);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn search_warning_and_non_glass_subtle_text_meet_wcag_aa() {
        let dark_bg = [0x2c as f32 / 255.0; 3];
        let light_bg = [0xf2 as f32 / 255.0; 3];

        let dark_warn = search_warning_color(true);
        let light_warn = search_warning_color(false);
        assert!(
            contrast([dark_warn.r, dark_warn.g, dark_warn.b], dark_bg) >= 4.5,
            "dark warning must meet WCAG AA"
        );
        assert!(
            contrast([light_warn.r, light_warn.g, light_warn.b], light_bg) >= 4.5,
            "light warning must meet WCAG AA"
        );

        for (light_text, bg) in [(true, dark_bg), (false, light_bg)] {
            let (dim, subtle) = search_text_alphas(false, light_text);
            assert!(dim > subtle, "dim alpha must stay visually above subtle alpha");
            let ink = if light_text { 1.0 } else { 0.0 };
            let blended = [
                bg[0] + (ink - bg[0]) * subtle,
                bg[1] + (ink - bg[1]) * subtle,
                bg[2] + (ink - bg[2]) * subtle,
            ];
            let ratio = contrast(blended, bg);
            assert!(
                ratio >= 4.5,
                "non-glass subtle text (light_text={light_text}) contrast {ratio:.2} < 4.5"
            );
        }
    }
}
