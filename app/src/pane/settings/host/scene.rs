//! Rebuild only when a visual dependency changes. Keep painting and placement
//! separate so a reentrant paint can use the last complete settings snapshot.
use super::*;

#[derive(PartialEq)]
pub(super) struct SceneKey {
    size: (u32, u32),
    page: usize,
    selected: PanelId,
    appearance: (PanelTheme, Backdrop),
    dark: bool,
    panel_theme: Option<PanelTheme>,
    resolved_panel_theme: Option<PanelTheme>,
    editing_theme: bool,
    options: luciddesk_core::PaneOptions,
    peek: peek::Settings,
    recording: Option<ShortcutTarget>,
    show_panels: (bool, show_hotkey::Shortcut, String),
    maximized: bool,
    search_enabled: bool,
    desktop: runtime::DesktopStatus,
    display: interface_flags::DisplayPreferences,
    snap_gap: u32,
    log_level: luciddesk_diagnostics::Level,
    update_available: bool,
    update_status: Option<(String, &'static str, &'static str, Option<String>)>,
    startup: crate::startup::State,
    startup_busy: bool,
    navigation_offset: u32,
    maintenance: Option<bool>,
    classification: (bool, bool, usize, bool, Option<usize>, bool),
}

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub(super) bounds: RECT,
    pub(super) dark: bool,
    pub(super) scale: f32,
    pub(super) scroll_playing: bool,
    pub(super) scene_changed: bool,
    pub(super) anim_enabled: bool,
}

impl SettingsWindow {
    fn scene_key(&self, w: f32, h: f32, maximized: bool, dark: bool) -> SceneKey {
        let snapshot = &self.snapshot;
        let updates = self.updates.borrow();
        SceneKey {
            size: (w.to_bits(), h.to_bits()),
            page: self.nav.page,
            selected: self.nav.selected,
            appearance: snapshot.appearance,
            dark,
            panel_theme: snapshot.panel_theme,
            resolved_panel_theme: snapshot.panel_theme.map(theme::resolved),
            editing_theme: self.nav.editing_theme,
            options: snapshot.options,
            peek: peek::settings(),
            recording: self.input.recording,
            show_panels: (snapshot.show_panels_enabled, snapshot.show_panels_shortcut, show_hotkey::status()),
            maximized,
            search_enabled: snapshot.search_enabled,
            desktop: snapshot.desktop,
            display: interface_flags::display_preferences(),
            snap_gap: self.input.pending_styles.snap_gap.unwrap_or_else(snap::gap),
            log_level: luciddesk_diagnostics::level(),
            update_available: updates.has_update(),
            update_status: (self.nav.page == ABOUT_PAGE).then(|| {
                (
                    updates.status(),
                    updates.route_key(),
                    updates.release_page(),
                    updates.last_checked().map(str::to_owned),
                )
            }),
            startup: self.startup.state(),
            startup_busy: self.startup.busy(),
            navigation_offset: self.nav.offset.to_bits(),
            maintenance: self.maintenance.as_ref().map(|feedback| feedback.get()),
            classification: self.classification_page.scene_token(),
        }
    }

    pub(super) fn layout(&mut self, hwnd: HWND, msg: u32, scale: f32, snapshot_changed: bool) -> Option<Frame> {
        let dark = self.resolve_theme();
        let bounds = common::client(hwnd);
        let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let maximized = unsafe { IsZoomed(hwnd) } != 0;
        let key = self.scene_key(w, h, maximized, dark);
        if self.nav.scroll_page != self.nav.page {
            self.scroll.jump(0.0);
            self.nav.scroll_page = self.nav.page;
            self.nav.reveal_selected = true;
        }
        if msg == WM_SIZE {
            self.nav.reveal_selected = true;
        }
        let previous_offset = self.scroll.offset;
        let frame_now = std::time::Instant::now();
        let anim_enabled = animations_enabled();
        let scroll_playing = self.scroll.frame(frame_now, anim_enabled);
        if (previous_offset - self.scroll.offset).abs() > 0.001 {
            self.scene_key = None;
        }
        let scene_changed = snapshot_changed
            || self.scene_key.as_ref() != Some(&key)
            || (msg == WM_PAINT
                && (self.animation.reveal_motions.is_playing() || self.classification_page.needs_animation()));
        if scene_changed {
            self.input.hover_tip.hide();
            let body = self.body(w, h, &key, frame_now, anim_enabled);
            self.place(body, w, h, maximized);
            self.scene_key = (!self.animation.reveal_motions.is_playing()
                && !self.classification_page.needs_animation())
            .then_some(key);
        }
        self.update_editors();
        let scene = self.cached_scene.as_ref().unwrap();
        self.fonts.font_editor.sync(hwnd, self.nav.page, scene, scale, dark).then_some(Frame {
            bounds,
            dark,
            scale,
            scroll_playing,
            scene_changed,
            anim_enabled,
        })
    }

    fn body(
        &mut self,
        w: f32,
        h: f32,
        key: &SceneKey,
        frame_now: std::time::Instant,
        anim_enabled: bool,
    ) -> Scene {
        let SceneKey { startup: startup_state, startup_busy, update_available, snap_gap, .. } = *key;
        self.animation.reveal_motions.scope(self.nav.page, frame_now, anim_enabled, || {
            let mut body = if let Some(id) = &self.nav.selected_plugin {
                layout::plugin_scene(w, h - TITLE_HEIGHT, id, self.snapshot.appearance, self.snapshot.options)
            } else {
                layout::scene_with_mica(
                    w,
                    h - TITLE_HEIGHT,
                    self.nav.page,
                    self.snapshot.search_enabled,
                    self.snapshot.appearance,
                    self.snapshot.options,
                    layout::SceneOptions {
                        panel_theme: self.snapshot.panel_theme,
                        editing_theme: self.nav.editing_theme,
                        arrangement: self.snapshot.layout_defaults,
                        snap_gap,
                        ..Default::default()
                    },
                )
            };
            if let Some(id) = &self.nav.selected_plugin {
                if let Some((loaded, document)) = &self.nav.plugin_document
                    && loaded == id
                {
                    plugin_content::draw(&mut body, w, id, document.clone());
                }
            } else if self.nav.page == PLUGINS_PAGE {
                plugin_page::draw(&mut body, w);
            }
            if self.nav.page == GENERAL_PAGE {
                layout::general(
                    &mut body,
                    w,
                    layout::GeneralSettings {
                        startup: startup_state,
                        startup_busy,
                        desktop_double_click: self.snapshot.desktop_double_click,
                        show_panels_enabled: self.snapshot.show_panels_enabled,
                        show_panels_shortcut: self.snapshot.show_panels_shortcut,
                        cli_enabled: self.snapshot.cli_enabled,
                        skill_prompt_copied: self.skill_prompt_copied,
                        language: &self.snapshot.chosen_language,
                        graphics: graphics::View::capture(
                            &self.snapshot.graphics_preferences,
                            &mut self.snapshot.graphics_adapters,
                        ),
                    },
                );
            }
            if self.nav.page == CLASSIFICATION_PAGE {
                self.classification_page.draw(
                    &mut body,
                    w,
                    &self.snapshot.panels,
                    self.snapshot.classification_config.as_deref().map_err(ToString::to_string),
                );
            }
            if self.nav.page == FONTS_PAGE {
                layout::fonts_status(
                    &mut body,
                    w,
                    &self.fonts.font_choices,
                    if !self.fonts.fonts_loaded {
                        Some("font-loading")
                    } else if self.fonts.font_load_failed {
                        Some("font-load-failed")
                    } else {
                        None
                    },
                );
            }
            if self.nav.page == FOLDER_PANELS_PAGE {
                layout::folder_defaults(
                    &mut body,
                    w,
                    self.snapshot.folder_defaults,
                    self.snapshot.folder_entry_mode,
                );
            }
            if matches!(self.nav.page, BACKUP_PAGE | BACKUP_HISTORY_PAGE) {
                if self.nav.page == BACKUP_HISTORY_PAGE {
                    layout::backup_history(&mut body, w, &self.snapshot.backup_view, self.nav.backup_offset);
                } else {
                    layout::backup_page(
                        &mut body,
                        w,
                        &self.snapshot.backup_view,
                        self.snapshot.backup_policy,
                        self.maintenance.is_some(),
                        self.maintenance.as_ref().is_some_and(|feedback| feedback.get()),
                    );
                }
            }
            if self.nav.page == ABOUT_PAGE {
                layout::about_updates(
                    &mut body,
                    w,
                    self.snapshot.desktop,
                    self.diagnostics_copied,
                    &self.updates.borrow(),
                    self.snapshot.auto_check_updates,
                );
            } else {
                body.update_available = update_available;
            }
            body
        })
    }

    fn place(&mut self, body: Scene, w: f32, h: f32, maximized: bool) {
        let mut full = with_titlebar(body, w, maximized);
        if self.nav.page == CLASSIFICATION_PAGE {
            let prev_scroll = self.scroll.offset;
            self.classification_page.reveal_control(&full, &mut self.input.focus, &mut self.scroll.offset, h);
            if (self.scroll.offset - prev_scroll).abs() > 0.001 {
                self.scroll.jump(self.scroll.offset);
            }
        }
        full.scroll_to(w, h, &mut self.scroll.offset);
        if self.nav.page == CLASSIFICATION_PAGE {
            self.classification_page.apply_overlays(&mut full);
        }
        self.scroll.constrain(full.scroll_max);
        if std::mem::take(&mut self.nav.reveal_selected) {
            full.reveal_navigation(&mut self.nav.offset);
        }
        full.scroll_navigation(&mut self.nav.offset);
        if matches!(self.nav.page, GENERAL_PAGE | BACKUP_PAGE | BACKUP_HISTORY_PAGE)
            && let Some(old) = &self.cached_scene
        {
            self.input.focus = self.input.focus.and_then(|index| full.general_focus(old, index));
            if self.input.focus.is_none() {
                self.input.keyboard_focus = false;
            }
            self.input.pressed = self.input.pressed.filter(|&index| full.general_pointer_still_valid(old, index));
            self.input.hover = self.input.hover.filter(|&index| full.general_pointer_still_valid(old, index));
        }
        self.cached_scene = Some(full);
    }

    fn update_editors(&mut self) {
        if let Some(target) = self.input.recording {
            for control in &mut self.cached_scene.as_mut().unwrap().controls {
                if ShortcutTarget::from_action(&control.action) == Some(target) {
                    control.label = crate::i18n::text("ui-press-a-shortcut").into();
                }
            }
        }
        if let Some((percentage, text)) = &self.input.style_input {
            show_style_input(self.cached_scene.as_mut().unwrap(), *percentage, text);
        }
        for control in &mut self.cached_scene.as_mut().unwrap().controls {
            if matches!(control.action, Action::FontSearch) {
                let empty = self.fonts.font_editor.hwnd.is_null()
                    || unsafe { GetWindowTextLengthW(self.fonts.font_editor.hwnd) } == 0;
                let focused =
                    !self.fonts.font_editor.hwnd.is_null() && unsafe { GetFocus() } == self.fonts.font_editor.hwnd;
                control.selected = !empty;
                control.label =
                    if empty && !focused { crate::i18n::text("font-search").into() } else { String::new() };
            }
        }
    }

    pub(super) fn paint(&mut self, hwnd: HWND, frame: Frame) {
        let Frame { bounds, scale, dark, scroll_playing, .. } = frame;
        let scene = self.cached_scene.as_ref().unwrap();
        if self.nav.page == APPEARANCE_PAGE {
            self.animation.glass_warmup.get_or_insert_with(crate::pane::wallpaper::warm_for_theme_page);
        } else {
            self.animation.glass_warmup = None;
        }
        let now = std::time::Instant::now();
        let enabled = animations_enabled();
        let toggling = self.animation.toggle_motion.frame(scene, now, enabled);
        let (motion, playing) = self.animation.interface_motion.frame(
            scene,
            motions::MotionInput {
                owner: hwnd,
                hover: self.input.hover,
                pressed: self.input.pressed,
                scrollbar: self.input.scroll_drag.active().or(self.input.scroll_hover),
                now,
                enabled,
            },
        );
        let input_focus =
            self.classification_page.sync_inputs(self.nav.page, scene, scale, dark, motion.page_enter);
        self.animation.timer.sync(
            hwnd,
            scroll_playing
                || toggling
                || playing
                || self.animation.reveal_motions.is_playing()
                || self.classification_page.needs_animation(),
        );
        WindowHost::acknowledge_paint(hwnd);
        self.host.paint(
            hwnd,
            SettingsFrame {
                scene,
                bounds,
                scale,
                dark,
                material: self.snapshot.appearance.1.kind().window_backdrop(dark),
                hover: self.input.hover,
                focus: input_focus.or(self.input.focus.filter(|_| self.input.keyboard_focus)),
                toggles: &self.animation.toggle_motion.positions,
                motion,
            },
        );
    }
}
