//! Search input, results, and status drawing.
use super::*;
use crate::pane::acrylic::refraction::Sample;
use crate::pane::{canvas, fonts, shortcut::Arrow};
use luciddesk_window::controls::motion::{self, ActivityMotion, Highlights};
use windows::canvas::TextFormat;

pub(super) struct Drawing {
    frame_cache: std::cell::RefCell<canvas::FrameCache>,
    brushes: canvas::Brushes<13>,
    file_icons: icons::Icons,
    arrow: Arrow,
    text: TextFormats,
    pub(super) surface: crate::pane::composition::Surface,
    search_icon: TextFormat,
    clear_icon: TextFormat,
    action_icon: TextFormat,
    fallback_icon: TextFormat,
    rows: Highlights<std::path::PathBuf>,
    buttons: Highlights<Action>,
    row_buttons: [Highlights<std::path::PathBuf>; 2],
    activity: ActivityMotion,
    protection: crate::pane::theme::ProtectionScrim,
    pub(super) controls_playing: bool,
    wallpaper: WallpaperInk,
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
        let finish = crate::pane::acrylic::refraction::delayed_wallpaper(hwnd);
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
        drop(self.file_icons);
        drop(self.arrow);
        drop(self.brushes);
        drop(self.frame_cache);
        self.surface.retire();
    }

    pub(super) fn clear_icons(&mut self) {
        self.file_icons.clear();
        self.arrow = Arrow::default();
        self.frame_cache.borrow_mut().clear_text();
    }
    #[cfg(test)]
    pub(super) fn new(hwnd: HWND) -> Result<Self, String> {
        Self::create(hwnd, &mut crate::pane::gpu_lifecycle::PaneGpu::default())
    }

    pub(super) fn create(hwnd: HWND, gpu: &mut crate::pane::gpu_lifecycle::PaneGpu) -> Result<Self, String> {
        let icon = |size| fonts::icon_format(size).map_err(|e| e.to_string());
        Ok(Self {
            rows: Highlights::default(),
            buttons: Highlights::default(),
            row_buttons: Default::default(),
            activity: ActivityMotion::default(),
            protection: Default::default(),
            controls_playing: false,
            wallpaper: WallpaperInk::default(),
            frame_cache: Default::default(),
            brushes: Default::default(),
            file_icons: icons::Icons::new(hwnd),
            arrow: Arrow::default(),
            text: TextFormats::new().map_err(|e| e.to_string())?,
            surface: gpu.new_surface(hwnd).map_err(|e| e.to_string())?,
            search_icon: icon(16.0)?,
            clear_icon: icon(12.0)?,
            action_icon: icon(14.0)?,
            fallback_icon: icon(20.0)?,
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
        use crate::pane::canvas::{inside_edge, snap_rect};
        use windows::canvas::{ColorF, Rect, RoundedRect};

        self.controls_playing = false;
        if self.text.font_revision != fonts::revision() || self.text.language != crate::i18n::language() {
            self.text = TextFormats::new().map_err(|e| e.to_string())?;
            self.frame_cache.borrow_mut().clear_text();
        }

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
            let is_glass = native && material.base() == luciddesk_core::Backdrop::LiquidGlass;
            let ink = contrast.ink();
            let base = contrast.base();
            let auto_shadow = model.options.text_shadow == luciddesk_core::TextShadow::Auto;
            let backing_active = scrim > 0.001;
            let default_shadow = crate::pane::theme::panel_shadow_opacity(
                model.options.text_shadow,
                material,
                contrast.light_text,
                backing_active,
                scrim,
            );
            self.wallpaper.shadow_scale = crate::pane::theme::adaptive_shadow_scale(backing_active, scrim);
            target.set_text_shadow(
                contrast.light_text,
                default_shadow,
                model.options.text_shadow_style,
            );
            let mut select = |bounds: [f32; 4], alpha: f32, secondary: bool| -> windows::core::Result<f32> {
                let base = if secondary { alpha } else { 1. };
                let (shadow, adjusted) = self.wallpaper.style(bounds, base, auto_shadow && contrast.light_text);
                let alpha = if secondary { adjusted } else { alpha };
                let local = shadow.or_else(|| (auto_shadow && is_glass).then_some(default_shadow));
                target.select_text_shadow_scaled(ink, local, alpha);
                Ok(alpha)
            };
            let label_brush = |alpha| target.cached_solid_brush(ColorF::new(ink, ink, ink, alpha));
            let surface = (native && model.show_background).then_some(material);
            let palette = contrast.control_palette(surface);
            let [ar, ag, ab] = luciddesk_window::control_style::Palette::unpack_rgb(palette.accent);
            let [air, aig, aib] = luciddesk_window::control_style::Palette::unpack_rgb(palette.accent_ink);
            let (dim_alpha, subtle_alpha) = search_text_alphas(is_glass, contrast.light_text);
            let dim_alpha = dim_alpha.max(min_alpha);
            let subtle_alpha = subtle_alpha.max(min_alpha);
            let sel = crate::pane::theme::search_selection(
                material,
                model.dark,
                contrast.light_text,
                native && model.show_background,
            );
            let outer_radius =
                crate::pane::interface_flags::effective_panel_radius(model.options.corner_radius);
            let row_radius = crate::pane::theme::selection_radius(outer_radius, false);
            let action_radius = crate::pane::theme::selection_radius(outer_radius, true);
            let [
                background,
                text,
                dim,
                line,
                selected,
                hovered,
                hot_selected,
                accent,
                accent_ink,
                folder_icon,
                warning,
                action_hover,
                scrollbar,
            ] = self.brushes.get(context, target, [
                ColorF::new(base, base, base, if !native { 1.0 } else { scrim }),
                ColorF::new(ink, ink, ink, 1.0),
                ColorF::new(ink, ink, ink, dim_alpha),
                crate::pane::theme::panel_divider(contrast.light_text, material),
                sel.selected,
                sel.hover,
                sel.hot_selected,
                ColorF::new(ar, ag, ab, 1.0),
                ColorF::new(air, aig, aib, 1.0),
                ColorF::new(0.95, 0.70, 0.20, 1.0),
                search_warning_color(contrast.light_text),
                sel.action_hover,
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.28 } else { 0.22 }),
            ])?;
            let corner_radius =
                crate::pane::interface_flags::pane_corner_radius(model.options.corner_radius)
                    .min(w * 0.5)
                    .min(h * 0.5);
            let shape = RoundedRect::uniform(Rect::from_xywh(0.0, 0.0, w, h), corner_radius);
            let clipped = composition_clip && corner_radius > 0.0;
            if clipped {
                target.fill_rect(&shape.rect, background);
            } else {
                target.fill_rounded_rect(&shape, background);
            }
            if model.options.border && !crate::pane::interface_flags::effective_panel_shadow() {
                let grad = crate::pane::theme::panel_border_gradient(
                    contrast.light_text,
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
            let search_icon_rect = Rect::from_xywh(14.0, 0.0, 24.0, TOP);
            let search_icon_alpha = if input_focused {
                if is_glass { 0.94 } else { 0.84 }
            } else if is_glass {
                if contrast.light_text { 0.82 } else { 0.76 }
            } else if contrast.light_text {
                0.62
            } else {
                subtle_alpha
            };
            let search_icon_brush = target.cached_solid_brush(ColorF::new(
                ink,
                ink,
                ink,
                search_icon_alpha,
            ))?;
            // Keep placeholder and icon shadows proportional to their glyph alpha
            // and sampled locally over the search input bar.
            select([14., 0., 24., TOP], search_icon_alpha, false)?;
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
            let paint_action = |r: RectDip, pressed: bool, hover: f32, alpha: f32,
                                icon: &str, format: &windows::canvas::TextFormat| -> windows::core::Result<()> {
                target.fill_highlight(
                    &RoundedRect::uniform(
                        Rect::from_xywh(r.x, r.y, r.width, r.height),
                        action_radius.min(r.height * 0.5),
                    ),
                    action_hover,
                    hover,
                );
                let glyph = target.cached_solid_brush(ColorF::new(ink, ink, ink, alpha))?;
                let icon_rect = Rect::from_xywh(r.x, r.y + if pressed { 0.5 } else { 0.0 }, r.width, r.height);
                target.clipped_icon(icon, format, &icon_rect, &glyph);
                Ok(())
            };
            let input_len = unsafe { GetWindowTextLengthW(edit(hwnd)) };
            if input_len == 0 {
                let area = [44., 0., (w - 90.).max(1.), TOP];
                let placeholder = label_brush(select(area, subtle_alpha, true)?)?;
                target.clipped_text(
                    crate::i18n::text("ui-search-local-files"),
                    &self.text.placeholder,
                    &Rect::from_xywh(44.0, 0.0, (w - 90.0).max(0.0), TOP),
                    &placeholder,
                );
            } else if let Some(r) = action_rect(Action::Clear, w) {
                let hot = state.hovered_action == Some(Action::Clear);
                let pressed = hot && pointer_down;
                let feedback = self.buttons.sample(&Action::Clear, hot, pressed, false, now, animate);
                playing |= feedback.playing;
                let alpha = (0.56 + 0.40 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.4, 1.0);
                select([r.x, r.y, r.width, r.height], alpha, false)?;
                paint_action(r, pressed, feedback.hover, alpha, crate::pane::control_style::CLEAR_ICON, &self.clear_icon)?;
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
                        let status_area = [18.0, TOP + 12.0, (w - 36.0).max(1.0), 42.0];
                        select(status_area, 1., false)?;
                        target.clipped_icon(
                            crate::pane::control_style::WARNING,
                            &self.search_icon,
                            &Rect::from_xywh(18.0, TOP + 12.0, 18.0, 22.0),
                            warning,
                        );
                        target.clipped_text(
                            title,
                            &self.text.status_title,
                            &Rect::from_xywh(42.0, TOP + 12.0, (w - 60.0).max(0.0), 22.0),
                            text,
                        );
                        let detail_brush = label_brush(select(status_area, dim_alpha, true)?)?;
                        target.clipped_text(
                            detail,
                            &self.text.path,
                            &Rect::from_xywh(18.0, TOP + 35.0, (w - 36.0).max(0.0), 19.0),
                            &detail_brush,
                        );
                        let action = Action::Retry;
                        if let Some(r) = action_rect(action, w) {
                            let rect = Rect::from_xywh(r.x, r.y, r.width, r.height);
                            let hot = state.hovered_action == Some(action);
                            let feedback = self.buttons.sample(&action, hot, hot && pointer_down, false, now, animate);
                            playing |= feedback.playing;
                            let shape = RoundedRect::uniform(
                                rect,
                                action_radius.min(rect.height() * 0.5),
                            );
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
                            select([r.x, r.y, r.width, r.height], 1., false)?;
                            target.clipped_text(
                                crate::i18n::text("ui-retry-f5"),
                                &self.text.button,
                                &Rect::from_xywh(r.x + 6.0, r.y, (r.width - 12.0).max(0.0), r.height),
                                text,
                            );
                        }
                    } else {
                        let empty_area = [18.0, TOP + 27.0, (w - 36.0).max(1.0), 42.0];
                        let badge = Rect::from_xywh(18.0, TOP + 31.0, 34.0, 34.0);
                        target.fill_rounded_rect(
                            &RoundedRect::uniform(badge, 17.0),
                            hovered,
                        );
                        select([badge.left, badge.top, badge.width(), badge.height()], dim_alpha * 0.75, false)?;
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
                        select(empty_area, 1., false)?;
                        target.clipped_text(
                            title,
                            &self.text.status_title,
                            &Rect::from_xywh(62.0, TOP + 27.0, (w - 80.0).max(0.0), 21.0),
                            text,
                        );
                        let detail_brush = label_brush(select(empty_area, dim_alpha, true)?)?;
                        target.clipped_text(
                            detail,
                            &self.text.path,
                            &Rect::from_xywh(62.0, TOP + 49.0, (w - 80.0).max(0.0), 19.0),
                            &detail_brush,
                        );
                    }
                }
                let item_menu = crate::pane::shell_menu::owns_item_menu(hwnd);
                let animate_rows = animate && crate::pane::shell_menu::animate_item_highlights();
                let has_scrollbar = state.entries.len() > state.visible_rows;
                let row_width = (w - if has_scrollbar { 16.0 } else { 12.0 }).max(0.0);
                for (row, entry) in state
                    .entries
                    .iter()
                    .enumerate()
                    .skip(state.scroll)
                    .take(state.visible_rows)
                {
                    let y = row_top(row, state.scroll);
                    let is_selected = state.selection.contains(&row);
                    let is_focused = state.focused == Some(row);
                    let feedback = self.rows.sample(
                        &entry.path,
                        state.hovered == Some(row) && !(is_selected && item_menu),
                        false,
                        is_selected,
                        now,
                        animate_rows,
                    );
                    playing |= feedback.playing;
                    let card_rect = snap_rect(Rect::from_xywh(6.0, y + 1.0, row_width, ROW - 2.0), s);
                    let row_r = row_radius.min(card_rect.height() * 0.5);
                    let shape = RoundedRect::uniform(card_rect, row_r);
                    let hot = if is_selected && !item_menu { feedback.hover } else { 0.0 };
                    target.fill_highlight(&shape, hovered, feedback.hover * (1.0 - feedback.selected));
                    target.fill_highlight(&shape, selected, feedback.selected * (1.0 - hot));
                    target.fill_highlight(&shape, hot_selected, feedback.selected * hot);
                    let border_color = if is_focused && is_selected && list_focused {
                        Some(ColorF::new(
                            ink,
                            ink,
                            ink,
                            if contrast.light_text { 0.18 } else { 0.15 },
                        ))
                    } else if feedback.selected > 0.01 {
                        sel.border.map(|c| ColorF::new(c.r, c.g, c.b, c.a * feedback.selected))
                    } else {
                        None
                    };
                    if let Some(color) = border_color {
                        let rim_brush = target.cached_solid_brush(color)?;
                        let inset = px * 0.5;
                        target.draw_rounded_rect(
                            &RoundedRect::uniform(
                                Rect::from_xywh(
                                    card_rect.left + inset,
                                    card_rect.top + inset,
                                    (row_width - px).max(0.0),
                                    (ROW - 2.0 - px).max(0.0),
                                ),
                                (row_r - inset).max(0.0),
                            ),
                            &*rim_brush,
                            px,
                        );
                    }
                    if is_focused && is_selected {
                        if feedback.selected > 0.0 {
                            target.fill_highlight(
                                &RoundedRect::uniform(Rect::from_xywh(8.0, y + 14.0, 3.0, 20.0), 1.5),
                                accent,
                                feedback.selected,
                            );
                        }
                    } else if is_focused && !is_selected && list_focused {
                        // Ctrl+navigation moves focus without changing selection.
                        // Keep that keyboard target clearly visible on unselected rows.
                        target.draw_rounded_rect(&inside_edge(card_rect, row_r, px), accent, px);
                    }
                    let show_actions = !state.replacing && (state.hovered == Some(row) || is_focused);
                    if show_actions {
                        for (index, button) in [RowAction::Location, RowAction::More].into_iter().enumerate() {
                            let Some(r) = row_action_rect(button, w, y) else { continue; };
                            let hot = state.hovered_row_action == Some((row, button));
                            let pressed = hot && pointer_down;
                            let feedback = self.row_buttons[index].sample(&entry.path, hot, pressed, false, now, animate_rows);
                            playing |= feedback.playing;
                            let alpha = (0.54 + 0.42 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.38, 1.0);
                            let icon = if button == RowAction::More { crate::pane::control_style::MORE_ICON } else { crate::pane::control_style::FOLDER };
                            select([r.x, r.y, r.width, r.height], alpha, false)?;
                            paint_action(r, pressed, feedback.hover, alpha, icon, &self.action_icon)?;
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
                        target.create_bitmap(&pixels.data, pixels.width, pixels.height))? {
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
                    if model.shortcut_arrows()
                        && !entry.folder && crate::pane::shortcut::has_extension(&entry.path)
                    {
                        self.arrow.draw(target, slot, s, false)?;
                    }
                    let right_pad = if show_actions {
                        if w >= 400.0 { 84.0 } else { 50.0 }
                    } else if has_scrollbar {
                        20.0
                    } else {
                        16.0
                    };
                    let text_width = (w - 50.0 - right_pad).max(0.0);
                    let title_alpha = if state.replacing { dim_alpha } else { 1.0 };
                    let title = label_brush(select([50., y + 5., text_width.max(1.), 20.], title_alpha, true)?)?;
                    target.clipped_cached_text(
                        &name,
                        &self.text.name,
                        &Rect::from_xywh(50.0, y + 5.0, text_width, 20.0),
                        &title,
                    );
                    let path_brush = label_brush(select([50., y + 25., text_width.max(1.), 17.], dim_alpha, true)?)?;
                    target.clipped_cached_text(
                        &path,
                        &self.text.path,
                        &Rect::from_xywh(50.0, y + 25.0, text_width, 17.0),
                        &path_brush,
                    );
                }
                if !state.entries.is_empty() {
                    let y = h - FOOTER;
                    let footer_area = [14.0, y + 1.0, (w - 28.0).max(1.0), FOOTER - 2.0];
                    target.fill_rect(&Rect::from_xywh(6.0, snap(y), (w - 12.0).max(0.0), px), line);
                    let hint = if w >= 420.0 && !state.replacing && state.selection.len() == 1 {
                        let preview = crate::pane::peek::settings();
                        if preview.enabled {
                            crate::i18n::format("search-footer-open-preview", &[("open_key", "Enter".to_owned()), ("preview_key", crate::pane::peek::shortcut_label(&preview))])
                        } else {
                            crate::i18n::format("search-footer-open", &[("open_key", "Enter".to_owned())])
                        }
                    } else {
                        String::new()
                    };
                    let estimated = hint.chars().map(|c| if u32::from(c) >= 0x2E80 { 16.0 } else { 8.5 }).sum::<f32>() + 16.0;
                    let hint_width = if hint.is_empty() { 0.0 } else { estimated.clamp(200.0, (w * 0.5).min(360.0)) };
                    if hint_width > 0.0 {
                        let area = [w - hint_width - 14., y + 1., hint_width, FOOTER - 2.];
                        let hint_brush = label_brush(select(area, subtle_alpha, true)?)?;
                        target.clipped_text(
                            &hint,
                            &self.text.footer_hint,
                            &Rect::from_xywh(w - hint_width - 14.0, y + 1.0, hint_width, FOOTER - 2.0),
                            &hint_brush,
                        );
                    }
                    let footer = label_brush(select(footer_area, if state.failed { 1. } else { dim_alpha }, true)?)?;
                    target.clipped_tabular_text(
                        &state.footer(),
                        &self.text.footer,
                        &Rect::from_xywh(
                            14.0,
                            y + 1.0,
                            (w - 28.0 - if hint_width > 0.0 { hint_width + 8.0 } else { 0.0 }).max(0.0),
                            FOOTER - 2.0,
                        ),
                        if state.failed { accent_ink } else { &footer },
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
                        &RoundedRect::uniform(Rect::from_xywh(w - 6.5, y, 3.0, thumb), 1.5),
                        scrollbar,
                    );
                }
            }
            #[cfg(test)]
            crate::pane::test_support::draw_visibility_marker(target, &model)?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        self.rows.finish_frame();
        self.buttons.finish_frame();
        for buttons in &mut self.row_buttons { buttons.finish_frame(); }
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
    use luciddesk_window::control_style::relative_luminance_f32;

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
