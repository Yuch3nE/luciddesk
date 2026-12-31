use super::panel::sort_entries;
use super::popup::{FIRST_FRAME_TIMER, POPUP_OPACITY, dismiss_popup};
use super::*;
use crate::pane::{
    composition::Surface,
    render::{FlyoutFrame, FlyoutRenderer, FlyoutShadow},
};
use crate::pane::{dropdown, fonts, layout, tabs, test_support::apartment, tests::test_model};
use crate::window_visibility::HiddenWindow;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::IsWindowEnabled,
    Input::KeyboardAndMouse::{GetFocus, VK_NEXT, VK_RETURN},
    WindowsAndMessaging::{
        DispatchMessageW, EnumThreadWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GetClientRect,
        GetCursor, GetCursorPos, GetLastActivePopup, GetWindow, GetWindowLongW, GetWindowTextW,
        IDC_APPSTARTING, IDC_ARROW, IDC_IBEAM, IDC_SIZEWE, IDC_WAIT, IsWindow, IsWindowVisible,
        KillTimer, LoadCursorW, PM_REMOVE, PeekMessageW, PostMessageW, SetCursor, SetCursorPos,
        SetTimer, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER,
        WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_POPUP,
    },
};

pub(in crate::pane) fn row_top(rows: &[Entry], index: usize) -> f32 {
    row_top_with_bar(rows, index, None)
}

pub(in crate::pane) fn row_top_with_bar(
    rows: &[Entry],
    index: usize,
    bar: Option<&ActionBar>,
) -> f32 {
    row_top_styled(rows, index, bar, RowMetrics::new(rows, bar, false, 1.0))
}

pub(in crate::pane) fn flyout_height(rows: &[Entry], bar: Option<&ActionBar>) -> f32 {
    RowMetrics::new(rows, bar, false, 1.0).menu_height
}

fn pointer_hit(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    width: f32,
    x: f32,
    y: f32,
) -> Option<MenuTarget> {
    pointer_hit_styled(
        rows,
        bar,
        RowMetrics::new(rows, bar, false, 1.0),
        width,
        x,
        y,
    )
}

#[test]
fn icon_menu_matches_active_panel_and_preserves_list_mode() {
    let mut model = test_model("Icons");
    model.tabs = vec![
        (model.active_tab, "First".into()),
        (luciddesk_core::PanelId::new(1), "Second".into()),
    ];
    model.icon_display = luciddesk_core::IconDisplay {
        icon_only: true,
        size: luciddesk_core::IconSize::Medium,
    };
    for list in [false, true] {
        model.list_view = list;
        let rows = pane_entries(&model, false, Some(model.active_tab));
        assert!(!rows.iter().any(|r| r.id == 74));
        let view = rows.iter().find(|r| r.id == 22).unwrap();
        let only = view.children.iter().find(|r| r.id == 70).unwrap();
        assert!(only.enabled);
        assert_eq!(!only.icon.is_empty(), !list);
        assert_eq!(
            view.children
                .iter()
                .filter(|r| matches!(r.id, 25 | 26 | 70) && !r.icon.is_empty())
                .count(),
            1
        );
        let sizes: Vec<i32> = view
            .children
            .iter()
            .filter(|r| matches!(r.id, 71..=73))
            .map(|r| r.id)
            .collect();
        if list {
            assert!(sizes.is_empty());
            continue;
        }
        assert_eq!(sizes, vec![71, 72, 73]);
        assert_eq!(
            view.children
                .iter()
                .filter(|r| matches!(r.id, 71..=73) && !r.icon.is_empty())
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            vec![72]
        );
    }
}

fn panel_material(material: Backdrop, mode: TextShadow) -> FlyoutMaterial {
    FlyoutMaterial::Panel { material, mode, style: TextShadowStyle::Windows }
}

#[test]
fn only_immersive_popups_use_the_panel_theme() {
    let mut model = test_model("Panel");
    let standard = panel_material(Backdrop::LiquidGlass, TextShadow::Auto);
    for (app, panel) in [
        (PanelTheme::Light, PanelTheme::Wallpaper),
        (PanelTheme::Dark, PanelTheme::Light),
        (PanelTheme::System, PanelTheme::Dark),
        (PanelTheme::Wallpaper, PanelTheme::System),
    ] {
        model.app_theme = app;
        model.theme = panel;
        let immersive = FlyoutMaterial::immersive(&model, MenuInk::default());
        assert_eq!(standard.popup_theme(model.app_theme), app);
        assert_eq!(immersive.popup_theme(model.app_theme), panel);
    }
}

#[test]
fn immersive_material_preserves_panel_values_and_respects_text_overrides() {
    use luciddesk_core::{AdaptiveText, PanelText};
    let mut model = test_model("Immersive");
    model.dark = false;
    model.options.text = PanelText::Auto;
    model.options.text_shadow = TextShadow::Auto;
    model.options.adaptive_text = AdaptiveText::Panel;
    model.options.text_protection = false;
    let source = MenuInk { adaptive: Some((true, 0.35)), protection: 0.55 };
    for material in [
        Backdrop::Acrylic.with_strength(0), Backdrop::Mica.with_strength(5),
        Backdrop::LiquidGlass.with_strength(0), Backdrop::MicaAlt,
        Backdrop::Solid { color: 0x0012_3456, opacity: 0.23 },
    ] {
        model.backdrop = material;
        let policy = FlyoutMaterial::immersive(&model, source);
        assert_eq!(policy.resolve(true), material);
        assert_eq!(policy.resolve(false), material);
        assert_eq!(policy.floating_glass(), crate::pane::acrylic::FloatingGlass::Immersive);
        let ink = policy.immersive_ink().unwrap();
        assert!(ink.light_text);
        assert_eq!(ink.scrim, 0.);
        assert_eq!(policy.shadow_opacity(), 0.35);
    }
    assert!(FlyoutMaterial::immersive(&model, MenuInk::default()).immersive_ink().unwrap().light_text);
    model.backdrop = Backdrop::LiquidGlass.with_strength(0);
    for text in [PanelText::Dark, PanelText::Light, PanelText::Auto] {
        model.options.text = text;
        for protect in [false, true] {
            model.options.text_protection = protect;
            let policy = FlyoutMaterial::immersive(&model, source);
            let ink = policy.immersive_ink().unwrap();
            let base = crate::pane::theme::panel_contrast(model.backdrop, false, text, true);
            let sampled = !protect && text == PanelText::Auto;
            assert_eq!(ink.light_text, sampled || base.light_text);
            assert_eq!(ink.scrim, if protect { base.scrim.max(0.55) } else { 0. });
            let expected = crate::pane::theme::panel_shadow_opacity(
                TextShadow::Auto, model.backdrop, ink.light_text, protect, ink.scrim,
            );
            assert_eq!(policy.shadow_opacity(), if sampled { 0.35 } else { expected });
        }
    }
}

#[test]
fn immersive_win11_uses_panel_ink_for_actions_rows_and_svg_and_draws_protection() {
    use luciddesk_core::PanelText;
    let _sta = apartment();
    let mut model = test_model("Immersive");
    model.backdrop = Backdrop::LiquidGlass;
    model.dark = false;
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [entry(1, "Open", "", "Enter")];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![ActionButton {
            id: 2, enabled: true, icon: "\u{e8c8}", svg_icon: Some("windows.copy.svg"),
            label: "Copy".into(), shortcut: "",
        }],
    };
    let metrics = RowMetrics::new(&rows, Some(&bar), true, 1.);
    let layout = renderer.measure(&rows, Some(&bar), true);
    let (width, height) = (240, metrics.menu_height.ceil() as u32);
    let device = crate::pane::native_graphics::gpu_device().unwrap();
    let bitmap = crate::pane::canvas::Offscreen::new(&device, width, height).unwrap();
    let render = |text, protection, shadow| {
        let mut options = model.options;
        options.text = text;
        options.text_protection = protection;
        options.text_shadow = shadow;
        let mut panel = test_model("Menu");
        panel.backdrop = model.backdrop;
        panel.dark = model.dark;
        panel.options = options;
        let policy = FlyoutMaterial::immersive(&panel, MenuInk::default());
        let frame = FlyoutFrame {
            layout: &layout, size: (width, height), rows: &rows, highlights: &[],
            action_bar: Some(&bar), action_highlights: &[], metrics, native: true,
            dark: false, glass: true, immersive: policy.immersive_ink().map(|ink| (ink, model.backdrop)), composition_clip: false,
        };
        renderer.paint(&bitmap.target, &frame, &mut policy.text_shadow()).unwrap();
        bitmap.pixels().unwrap()
    };
    let dark = render(PanelText::Dark, false, TextShadow::Off);
    let light = render(PanelText::Light, false, TextShadow::Off);
    let protected = render(PanelText::Light, true, TextShadow::Off);
    let shadowed = render(PanelText::Light, false, TextShadow::On);
    let row_top = metrics.row_top(0, 0, Some(&bar)) as usize;
    let at = |x, y| (y * width as usize + x) * 4;
    let peak = |pixels: &[u8], y: std::ops::Range<usize>| {
        pixels[at(12, y.start)..at(12, y.end)].as_chunks::<4>().0.iter()
            .max_by_key(|p| p[3]).copied().unwrap()
    };
    for y in [30..row_top - 4, row_top..row_top + metrics.height as usize] {
        assert!(peak(&light, y.clone())[1] > 160);
        assert!(peak(&dark, y.clone())[1] < 80);
        let range = at(0, y.start)..at(0, y.end);
        assert_ne!(&light[range.clone()], &shadowed[range]);
    }
    let icon = at(0, 10)..at(0, 29);
    assert_ne!(&light[icon.clone()], &dark[icon]);
    let blank = at(15, 25);
    assert_eq!(light[blank + 3], 0);
    assert!(protected[blank + 3] > 0 && protected[blank + 1] == 0);
}

#[test]
fn standard_menus_ignore_panel_strength_and_remain_readable_over_extreme_backgrounds() {
    use crate::pane::acrylic::{glass_menu_veil, material_colors};
    use luciddesk_window::control_style::{Palette, relative_luminance, relative_luminance_f32};

    for dark in [false, true] {
        let palette = Palette::defaults(dark);
        // Shortcuts have less contrast than commands. Test each side of a
        // black/white boundary separately, even under the hover highlight.
        let check = |rgb: [u8; 3], coverage: f32| {
            let ink = relative_luminance(palette.muted);
            for behind in [0., 1.] {
                for hover in [0., palette.flyout_hover(1.)[3]] {
                    let bg = rgb.map(|c| {
                        let value = f32::from(c) / 255. * coverage + behind * (1. - coverage);
                        value * (1. - hover) + if dark { hover } else { 0. }
                    });
                    let luma = relative_luminance_f32(bg);
                    let ratio = (ink.max(luma) + 0.05) / (ink.min(luma) + 0.05);
                    assert!(ratio >= 4.5, "dark={dark} bg={bg:?} contrast={ratio}");
                }
            }
        };
        for base in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::LiquidGlass] {
            for strength in 0..=100 {
                let requested = base.with_strength(strength);
                let menu = panel_material(requested, TextShadow::Auto);
                assert_eq!(menu.resolve(dark), base);
                assert_eq!(menu.shadow_opacity(), panel_material(base, TextShadow::Auto).shadow_opacity());
            }
            if base == Backdrop::LiquidGlass {
                let veil = glass_menu_veil(dark);
                assert_eq!(veil.A, if dark { 222 } else { 204 });
                check([veil.R, veil.G, veil.B], f32::from(veil.A) / 255.);
            } else {
                let (luminosity, tint) = material_colors(base, dark);
                let transmitted = (1. - f32::from(luminosity.A) / 255.) * (1. - f32::from(tint.A) / 255.);
                check([tint.R, tint.G, tint.B], 1. - transmitted);
            }
        }
        let solid = Backdrop::Solid { color: 0x0012_3456, opacity: 0. };
        let Backdrop::Solid { color, opacity } = panel_material(solid, TextShadow::Auto).resolve(dark) else {
            panic!("expected a solid menu");
        };
        assert_eq!(color, palette.flyout);
        assert_eq!(opacity, 0.96);
        check([(color >> 16) as u8, (color >> 8) as u8, color as u8], opacity);
    }
}

#[test]
fn menus_keep_manual_shadows_and_window_defaults() {
    use crate::pane::acrylic::FloatingGlass;
    for base in [Backdrop::Mica, Backdrop::MicaAlt, Backdrop::Acrylic, Backdrop::LiquidGlass] {
        let tuned = base.with_strength(0);
        for policy in [FlyoutMaterial::Standard(tuned), FlyoutMaterial::Picker(tuned)] {
            assert_eq!(policy.floating_glass(), FloatingGlass::Window);
            assert_eq!(policy.resolve(false), base);
            assert_eq!(policy.shadow_opacity(), 0.);
        }
        assert_eq!(panel_material(tuned, TextShadow::Off).shadow_opacity(), 0.);
        assert_eq!(panel_material(tuned, TextShadow::On).shadow_opacity(), 0.6);
        if base != Backdrop::LiquidGlass {
            assert_eq!(panel_material(tuned, TextShadow::Auto).shadow_opacity(), 0.);
        }
    }
    let translucent = Backdrop::Translucent { opacity: 0. };
    assert_eq!(panel_material(translucent, TextShadow::Auto).resolve(false),
        Backdrop::Translucent { opacity: 1. });
}

#[test]
fn both_menu_styles_use_the_configured_theme_for_labels_and_shortcuts() {
    let _sta = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [entry(1, "打开", "", "Enter")];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![ActionButton {
            id: 2, enabled: true, icon: "", svg_icon: None, label: "复制".into(), shortcut: "",
        }],
    };
    for action_bar in [None, Some(&bar)] {
        let metrics = RowMetrics::new(&rows, action_bar, action_bar.is_some(), 1.);
        let (width, height) = (240, metrics.menu_height.ceil() as u32);
        let device = crate::pane::native_graphics::gpu_device().unwrap();
        let bitmap = crate::pane::canvas::Offscreen::new(&device, width, height).unwrap();
        for dark in [false, true] {
            let frame = FlyoutFrame {
                layout: &renderer.measure(&rows, action_bar, metrics.win11),
                size: (width, height), rows: &rows, highlights: &[],
                action_bar, action_highlights: &[], metrics,
                native: true, dark, immersive: None, glass: true, composition_clip: false,
            };
            renderer.paint(&bitmap.target, &frame, &mut FlyoutShadow::default()).unwrap();
            let pixels = bitmap.pixels().unwrap();
            let check = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
                let peak = pixels.chunks_exact(width as usize * 4)
                    .skip(y.start).take(y.len())
                    .flat_map(|line| line[x.start * 4..x.end * 4].as_chunks::<4>().0)
                    .max_by_key(|pixel| pixel[3]).unwrap();
                assert!(peak[3] > 100 && (peak[1] > peak[3] / 2) == dark, "dark={dark} peak={peak:?}");
            };
            let top = metrics.row_top(0, 0, action_bar) as usize;
            check(10..115, top..top + metrics.height as usize);
            check(125..231, top..top + metrics.height as usize);
            if action_bar.is_some() {
                check(20..220, 25..top - 4);
            }
        }
    }
}

#[test]
fn glass_menu_auto_shadows_follow_ink_and_keep_shortcuts_and_disabled_labels_distinct() {
    let _sta = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let mut disabled = entry(3, "向右移动", "", "");
    disabled.enabled = false;
    let rows = [
        entry(1, "新建标签页", "", ""),
        entry(2, "向左移动", "", ""),
        disabled,
        entry(4, "分离为独立面板", "", ""),
        entry(5, "关闭标签页", "", "Ctrl+W"),
        entry(6, "刷新", "", "F5"),
    ];
    let scale = 1.5;
    let metrics = RowMetrics::new(&rows, None, false, scale);
    let (width, height) = (324, (metrics.menu_height * scale).ceil() as u32);
    let device = crate::pane::native_graphics::gpu_device().unwrap();
    let bitmap = crate::pane::canvas::Offscreen::new(&device, width, height).unwrap();
    let layout = renderer.measure(&rows, None, false);
    let render = |dark, glass, shadow: &mut FlyoutShadow| {
        let frame = FlyoutFrame {
            layout: &layout, size: (width, height), rows: &rows, highlights: &[],
            action_bar: None, action_highlights: &[], metrics, native: true,
            dark, immersive: None, glass, composition_clip: false,
        };
        renderer.paint(&bitmap.target, &frame, shadow).unwrap();
        bitmap.pixels().unwrap()
    };
    let policy = |mode| panel_material(Backdrop::LiquidGlass, mode);
    let mut auto = policy(TextShadow::Auto).text_shadow();
    // Reuse one popup across a theme flip, including its cached dark-theme mask.
    assert!(render(true, true, &mut auto) != render(true, true, &mut FlyoutShadow::default()));
    let after = render(false, true, &mut auto);
    assert!(after == render(false, true, &mut FlyoutShadow::default()));
    assert!(after != render(false, true, &mut policy(TextShadow::On).text_shadow()));
    assert!(after != render(false, false, &mut auto));
    let peak = |row: usize, start: usize, end: usize| {
        let y = (metrics.row_top(row, 0, None) * scale) as usize;
        after.chunks_exact(width as usize * 4)
            .skip(y).take((metrics.height * scale) as usize)
            .flat_map(|line| line[start * 4..end * 4].chunks_exact(4))
            .map(|pixel| pixel[3]).max().unwrap()
    };
    let primary = peak(1, 12, 200);
    let disabled = peak(2, 12, 200);
    let shortcut = peak(4, 210, 312);
    assert!(primary > shortcut && shortcut > disabled && disabled > 90);
}

#[test]
fn solid_panel_menu_uses_theme_colors_even_when_the_panel_is_the_opposite_color() {
    let _sta = apartment();
    let window = windows_window::Window::new("Solid menu contrast")
        .size(240, 48)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [entry(1, "Settings", "", "")];
    for dark in [false, true] {
        for color in [0x000000, 0xffffff] {
            let solid = Backdrop::Solid {
                color,
                opacity: 1.0,
            };
            let policy = panel_material(solid, TextShadow::Auto);
            let fill = policy.resolve(dark);
            assert_eq!(fill, Backdrop::Solid {
                color: luciddesk_window::control_style::Palette::for_theme(dark).flyout,
                opacity: 0.96,
            });
            surface.theme(hwnd, dark);
            surface.material(hwnd, fill).unwrap();
            let target = surface.begin_frame(240, 48).unwrap();
            renderer
                .paint(
                    &target,
                    &FlyoutFrame {
                        layout: &renderer.measure(&rows, None, false),
                        size: (240, 48),
                        rows: &rows,
                        highlights: &[0.0],
                        action_bar: None,
                        action_highlights: &[],
                        metrics: RowMetrics::new(&rows, None, false, 1.0),
                        native: surface.native,
                        dark,
                        immersive: None,
                        glass: false,
                        composition_clip: surface.has_composition_clip(),
                    },
                    &mut policy.text_shadow(),
                )
                .unwrap();
            // Present rotates the swap chain. Inspect the frame we just drew.
            let pixels = surface.readback().unwrap();
            surface.end_frame().unwrap();
            let interior = pixels.chunks_exact(240 * 4).skip(8).take(32);
            let peak = interior
                .clone()
                .flat_map(|row| row[12 * 4..120 * 4].chunks_exact(4))
                .max_by_key(|p| p[3])
                .unwrap();
            assert!(interior.clone().all(|row| row[150 * 4 + 3] == 0));
            assert!(
                peak[3] > 200
                    && if dark {
                        peak[1] > 170
                    } else {
                        peak[1] < 80
                    },
                "unreadable solid menu, dark={dark}, background={color:#x}, peak={peak:?}"
            );
        }
    }
}

#[test]
fn dark_win11_submenu_border_preserves_fractional_pixel_coverage() {
    let _sta = apartment();
    let window = windows_window::Window::new("Submenu border regression")
        .size(246, 56)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [entry(1, "Move", "", "")];
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for clipped in [false, true] {
            let target = surface.begin_frame(246, 56).unwrap();
            renderer
                .paint(
                    &target,
                    &FlyoutFrame {
                        layout: &renderer.measure(&rows, None, true),
                        size: (246, 56),
                        rows: &rows,
                        highlights: &[0.0],
                        action_bar: None,
                        action_highlights: &[],
                        metrics: RowMetrics::new(&rows, None, true, scale),
                        native: true,
                        dark: true,
                        immersive: None,
                        glass: false,
                        composition_clip: clipped,
                    },
                    &mut FlyoutShadow::default(),
                )
                .unwrap();
            let pixels = surface.readback().unwrap();
            surface.end_frame().unwrap();
            let alpha = |x: usize, y: usize| pixels[(246 * y + x) * 4 + 3] as f32;
            for i in 0..3 {
                let expected = 255.0 * 0.20 * (scale - i as f32).clamp(0.0, 1.0);
                for actual in [
                    alpha(150, i),
                    alpha(150, 55 - i),
                    alpha(i, 28),
                    alpha(245 - i, 28),
                ] {
                    assert!(
                        (actual - expected).abs() <= 5.0,
                        "scale={scale} clipped={clipped} inset={i} alpha={actual} expected={expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn panel_menu_content_leaves_the_composited_material_uncovered() {
    let _sta = apartment();
    let window = windows_window::Window::new("Panel menu material regression")
        .size(240, 48)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [entry(1, "Settings", "", "")];
    for dark in [true, false] {
        surface.theme(hwnd, dark);
        for base in [Backdrop::Mica, Backdrop::Acrylic] {
            for strength in [0, 10, 49, 50, 100] {
                let policy = panel_material(base.with_strength(strength), TextShadow::Auto);
                let material = policy.resolve(dark);
                surface.material(hwnd, material).unwrap();
                let target = surface.begin_frame(240, 48).unwrap();
                assert!(surface.native);
                renderer
                    .paint(
                        &target,
                        &FlyoutFrame {
                            layout: &renderer.measure(&rows, None, false),
                            size: (240, 48),
                            rows: &rows,
                            highlights: &[0.0],
                            action_bar: None,
                            action_highlights: &[],
                            metrics: RowMetrics::new(&rows, None, false, 1.0),
                            native: surface.native,
                            dark,
                            immersive: None,
                            glass: false,
                            composition_clip: surface.has_composition_clip(),
                        },
                        &mut policy.text_shadow(),
                    )
                    .unwrap();
                // Only glyphs, their shadows and borders sit above the material.
                let pixels = surface.readback().unwrap();
                let mut interior = pixels.chunks_exact(240 * 4).skip(8).take(32);
                assert!(
                    interior.clone().all(|row| row[12 * 4 + 3] == 0),
                    "extra fill for {material:?}, dark={dark}",
                );
                assert!(
                    interior.any(|row| row[40 * 4..180 * 4].chunks_exact(4).any(|px| px[3] > 0)),
                    "missing label",
                );
                surface.end_frame().unwrap();
            }
        }
    }
}

#[test]
fn sort_menu_is_available_when_locked() {
    let mut model = test_model("Sort");
    for folder in [None, Some(std::path::PathBuf::from(r"C:\Data"))] {
        model.folder = folder;
        model.locked = true;
        let rows = pane_entries(&model, false, None);
        let sort = rows.iter().find(|row| row.id == 51).unwrap();
        assert_eq!(
            sort.children.iter().map(|row| row.id).collect::<Vec<_>>(),
            [60, 61, 62, 63]
        );
    }
}

fn begin_test_dismissal(samples: Rc<Cell<u32>>) -> HWND {
    let window = HiddenWindow::create(
        "Picker dismissal test",
        (100, 100),
        WS_POPUP,
        WS_EX_NOACTIVATE,
        std::ptr::null_mut(),
        move |_, message, opacity, _| match message {
            POPUP_OPACITY if opacity == 0 => Some(1.0f32.to_bits() as isize),
            POPUP_OPACITY => {
                assert!(f32::from_bits(opacity as u32) <= 1.0);
                samples.set(samples.get() + 1);
                Some(1)
            }
            WM_DESTROY => Some(0),
            _ => None,
        },
    )
    .unwrap();
    let hwnd = window.hwnd().cast();
    dismiss_popup(window);
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(unsafe { IsWindowEnabled(hwnd) }, 0);
    hwnd
}

#[test]
fn shutdown_releases_dismissing_popups_without_another_timer_tick() {
    let sta = apartment();
    let updates = Rc::new(Cell::new(0));
    let pending = begin_test_dismissal(Rc::clone(&updates));
    let destroyed = begin_test_dismissal(Rc::clone(&updates));
    // An owner can destroy its popup first. The timer still owns the
    // handler and all its captured composition resources.
    assert_ne!(unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(destroyed) }, 0);
    assert_eq!(Rc::strong_count(&updates), 3);
    drop(sta);
    assert_eq!(unsafe { IsWindow(pending) }, 0);
    assert_eq!(Rc::strong_count(&updates), 1);
}

#[test]
fn dismissed_popup_releases_input_and_drops_after_its_fade() {
    let _sta = apartment();
    let updates = Rc::new(Cell::new(0));
    let hwnd = begin_test_dismissal(Rc::clone(&updates));
    let deadline = Instant::now() + Duration::from_secs(2);
    while unsafe { IsWindow(hwnd) } != 0 && Instant::now() < deadline {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(
                &raw mut message,
                std::ptr::null_mut(),
                WM_TIMER,
                WM_TIMER,
                PM_REMOVE,
            ) != 0
            {
                DispatchMessageW(&raw const message);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_eq!(Rc::strong_count(&updates), 1);
}

fn tab_commands(rows: &[Entry]) -> Vec<(i32, bool)> {
    let mut commands = Vec::new();
    for row in rows {
        if matches!(row.id, 40 | 42 | 44..=47 | 49) {
            commands.push((row.id, row.enabled));
        }
        commands.extend(tab_commands(&row.children));
    }
    commands.sort();
    commands
}

fn assert_clean_separators(rows: &[Entry]) {
    assert!(rows.first().is_none_or(|row| row.id != 0));
    assert!(rows.last().is_none_or(|row| row.id != 0));
    assert!(
        !rows
            .windows(2)
            .any(|pair| pair[0].id == 0 && pair[1].id == 0)
    );
    for row in rows {
        assert_clean_separators(&row.children);
    }
}

#[test]
fn tab_menus_follow_count_target_position_and_lock_state() {
    use luciddesk_core::PanelId;
    for count in [0, 1, 2, 3] {
        for index in 0..count.max(1) {
            for locked in [false, true] {
                let mut model = test_model("Tabs");
                model.tabs = (0..count)
                    .map(|i| (PanelId::new(i + 1), format!("Tab {i}")))
                    .collect();
                model.active_tab = PanelId::new(1);
                model.locked = locked;
                let target = PanelId::new(index + 1);
                let context = pane_entries(&model, false, Some(target));
                let active_tab = model.active_tab;
                model.active_tab = target;
                let pane = pane_entries(&model, false, None);
                model.active_tab = active_tab;
                assert_eq!(tab_commands(&pane), tab_commands(&context));
                for rows in [&pane, &context] {
                    assert_clean_separators(rows);
                    let commands = tab_commands(rows);
                    if count <= 1 {
                        assert_eq!(commands, vec![(40, true)]);
                        assert!(!rows.iter().any(|row| row.id == 39));
                        assert!(rows.iter().any(|row| row.id == 40));
                    } else {
                        assert_eq!(
                            commands,
                            vec![
                                (40, true),
                                (42, true),
                                (44, index > 0),
                                (45, index + 1 < count),
                                (46, true),
                                (47, true),
                                (49, !locked),
                            ]
                        );
                        assert!(rows.iter().any(|row| row.id == 39));
                    }
                }
                if count > 1 {
                    let top_group: Vec<i32> = context
                        .iter()
                        .take_while(|row| row.id != 0)
                        .map(|row| row.id)
                        .collect();
                    let expected_top = if locked {
                        vec![40, 44, 45, 49, 42]
                    } else {
                        vec![40, 43, 44, 45, 49, 42]
                    };
                    assert_eq!(top_group, expected_top);
                    let close_row = context.iter().find(|row| row.id == 42).unwrap();
                    let tabs_sub = context.iter().find(|row| row.id == 39).unwrap();
                    let active = target == model.active_tab;
                    assert_eq!(!close_row.trailing.is_empty(), active);
                    for id in [46, 47] {
                        assert_eq!(
                            !tabs_sub
                                .children
                                .iter()
                                .find(|row| row.id == id)
                                .unwrap()
                                .trailing
                                .is_empty(),
                            active
                        );
                    }
                    assert_eq!(
                        tabs::adjacent_from(&model, target, 1),
                        Some(PanelId::new((index + 1) % count + 1))
                    );
                    assert_eq!(
                        tabs::adjacent_from(&model, target, -1),
                        Some(PanelId::new((index + count - 1) % count + 1))
                    );
                }
            }
        }
    }
}

#[test]
fn monitor_menu_orders_controls_settings_and_isolated_close() {
    let mut model = test_model("Monitor");
    model.collapsed = false;
    model.auto_hide = false;
    model.locked = false;
    let unchecked = panel::monitor_entries(&model, false);
    assert!(crate::pane::menu::has_leading_column(&unchecked));
    assert_eq!(
        unchecked.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![48, 7, 10, 12, 0, 18, 0, 11],
    );
    assert_eq!(unchecked[0].label, crate::i18n::text("ui-collapse-panel"));

    model.collapsed = true;
    model.auto_hide = true;
    model.locked = true;
    let checked = panel::monitor_entries(&model, true);
    assert_eq!(checked[0].label, crate::i18n::text("ui-expand-panel"));
    for id in [7, 10, 12] {
        assert!(
            !checked
                .iter()
                .find(|row| row.id == id)
                .unwrap()
                .icon
                .is_empty()
        );
    }
}

#[test]
fn pane_actions_follow_state_and_keep_exit_in_tray() {
    let mut model = test_model("Pane actions");
    let open = pane_entries(&model, false, None);
    model.auto_hide = true;
    model.locked = true;
    model.collapsed = true;
    let locked = pane_entries(&model, true, None);
    assert!(open.iter().any(|row| row.id == 9));
    assert!(open.iter().any(|row| row.id == 43));
    assert!(!locked.iter().any(|row| row.id == 43));
    assert_eq!(
        open.iter().find(|row| row.id == 48).unwrap().label,
        crate::i18n::text("ui-collapse-panel")
    );
    assert_eq!(
        locked.iter().find(|row| row.id == 48).unwrap().label,
        crate::i18n::text("ui-expand-panel")
    );
    for (rows, enabled) in [(&open, false), (&locked, true)] {
        assert!(!rows.iter().any(|row| row.id == 4));
        assert_eq!(rows.last().unwrap().id, 11);
        assert_eq!(rows[rows.len() - 2].id, 0);
        let collapse = rows.iter().position(|row| row.id == 48).unwrap();
        assert_eq!(
            rows[collapse + 1..collapse + 4]
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [7, 10, 12]
        );
        for id in [7, 10, 12] {
            assert_eq!(
                !rows
                    .iter()
                    .find(|row| row.id == id)
                    .unwrap()
                    .icon
                    .is_empty(),
                enabled
            );
        }
        assert_clean_separators(rows);
    }
}

#[test]
fn folder_menus_exclude_tabs_and_ordinary_tabs_exclude_folders() {
    let mut model = test_model("Pane kinds");
    assert!(
        pane_entries(&model, false, None)
            .iter()
            .any(|row| row.id == 40)
    );
    model.tabs = vec![
        (model.active_tab, "First".into()),
        (luciddesk_core::PanelId::new(2), "Second".into()),
    ];
    let ordinary = pane_entries(&model, false, Some(model.active_tab));
    assert!(ordinary.iter().any(|row| row.id == 39));
    assert!(!ordinary.iter().any(|row| matches!(row.id, 20 | 21 | 24)));
    model.tabs.clear();
    model.folder = Some(std::path::PathBuf::from(r"C:\Data"));
    let folder = pane_entries(&model, false, None);
    assert!(folder.iter().any(|row| row.id == 20));
    assert!(!folder.iter().any(|row| matches!(row.id, 39 | 40)));
}

unsafe fn owned_popup(owner: HWND) -> HWND {
    unsafe extern "system" fn visit(hwnd: HWND, data: isize) -> i32 {
        unsafe {
            let pair = &mut *(data as *mut (HWND, HWND));
            let mut title = [0u16; 64];
            let length = GetWindowTextW(hwnd, title.as_mut_ptr(), 64);
            if GetWindow(hwnd, GW_OWNER) == pair.0
                && String::from_utf16_lossy(&title[..length as usize])
                    == crate::i18n::text("ui-group-menu")
            {
                pair.1 = hwnd;
            }
        }
        1
    }
    let mut pair = (owner, std::ptr::null_mut());
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(visit), (&raw mut pair) as isize);
    }
    pair.1
}

#[test]
fn file_menu_only_resets_wait_and_app_starting_cursors() {
    unsafe {
        let previous = GetCursor();
        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        for kind in [IDC_WAIT, IDC_APPSTARTING, IDC_IBEAM, IDC_SIZEWE] {
            let cursor = LoadCursorW(std::ptr::null_mut(), kind);
            SetCursor(cursor);
            luciddesk_shell::clear_file_menu_busy_cursor();
            let actual = GetCursor();
            SetCursor(previous);
            let expected = if kind == IDC_WAIT || kind == IDC_APPSTARTING {
                arrow
            } else {
                cursor
            };
            assert!(!expected.is_null());
            assert_eq!(actual, expected);
        }
    }
}

#[test]
#[ignore = "Opens nested menus on the interactive desktop"]
fn columns_submenu_opens_on_hover_and_keyboard() {
    struct CursorRestore(POINT);
    impl Drop for CursorRestore {
        fn drop(&mut self) {
            unsafe {
                SetCursorPos(self.0.x, self.0.y);
            }
        }
    }
    fn move_pointer(hwnd: HWND, x: i32, y: i32) {
        let mut screen = POINT { x, y };
        unsafe {
            ClientToScreen(hwnd, &raw mut screen);
            SetCursorPos(screen.x, screen.y);
            // Setting the same point twice need not produce another mouse message.
            PostMessageW(
                hwnd,
                WM_MOUSEMOVE,
                0,
                ((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize,
            );
        }
    }
    let _sta = apartment();
    let mut cursor = POINT::default();
    assert_ne!(unsafe { GetCursorPos(&raw mut cursor) }, 0);
    let _restore_cursor = CursorRestore(cursor);
    for (keyboard, switch_on_hover) in [(false, false), (true, false), (false, true)] {
        let stage = Rc::new(Cell::new(0));
        let observed = Rc::clone(&stage);
        let root_window: Cell<HWND> = Cell::new(std::ptr::null_mut());
        let mut first_submenu = std::ptr::null_mut();
        let mut ticks = 0;
        let owner = windows_window::Window::new("Submenu fixture")
            .style(WS_POPUP)
            .size(100, 100)
            .on_message(move |raw, msg, _, _| {
                if msg == WM_DESTROY {
                    return Some(0);
                }
                if msg != WM_TIMER {
                    return None;
                }
                unsafe {
                    ticks += 1;
                    if root_window.get().is_null() {
                        root_window.set(owned_popup(raw.cast()));
                    }
                    let root = root_window.get();
                    let child = owned_popup(root);
                    let popup = if child.is_null() { root } else { child };
                    let step = observed.get();
                    if ticks > 20 {
                        PostMessageW(popup, WM_CLOSE, 0, 0);
                        PostMessageW(root, WM_CLOSE, 0, 0);
                        return Some(0);
                    }
                    if step == 0 && !root.is_null() {
                        if keyboard {
                            PostMessageW(root, WM_KEYDOWN, VK_DOWN as usize, 0);
                            PostMessageW(root, WM_KEYDOWN, VK_RIGHT as usize, 0);
                        } else {
                            let scale = common::scale(root);
                            let p = (16.0 * scale) as i32;
                            move_pointer(root, p, p);
                        }
                        observed.set(1);
                    } else if step == 1 && popup != root {
                        assert!(IsWindowVisible(root) != 0);
                        assert_eq!(
                            GetFocus(),
                            root,
                            "opening a submenu must preserve root focus"
                        );
                        first_submenu = popup;
                        if switch_on_hover {
                            let scale = common::scale(root);
                            let x = (16.0 * scale) as i32;
                            let y = ((16.0 + ROW_HEIGHT) * scale) as i32;
                            move_pointer(root, x, y);
                        } else {
                            PostMessageW(root, WM_KEYDOWN, VK_LEFT as usize, 0);
                        }
                        observed.set(2);
                    } else if step == 2
                        && switch_on_hover
                        && popup != root
                        && popup != first_submenu
                    {
                        assert_eq!(
                            GetFocus(),
                            root,
                            "switching submenus must preserve root focus"
                        );
                        assert_eq!(
                            IsWindow(first_submenu),
                            0,
                            "the old submenu must be destroyed before switching"
                        );
                        PostMessageW(root, WM_KEYDOWN, VK_DOWN as usize, 0);
                        PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                        observed.set(4);
                    } else if step == 2 && !switch_on_hover && popup == root {
                        PostMessageW(root, WM_KEYDOWN, VK_RIGHT as usize, 0);
                        observed.set(3);
                    } else if step == 3 && popup != root {
                        // Keyboard opening already selects the first enabled column.
                        PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                        observed.set(4);
                    }
                }
                Some(0)
            })
            .create()
            .unwrap();
        let hwnd = owner.hwnd().cast();
        let mut model = test_model("Folder columns");
        model.folder = Some(std::env::temp_dir());
        model.list_view = true;
        let parent = pane_entries(&model, false, None)
            .into_iter()
            .find(|entry| entry.id == 24)
            .unwrap();
        let mut other = entry(90, "Other submenu", "", "");
        other.children.push(entry(91, "Choose this", "", ""));
        unsafe {
            SetTimer(hwnd, 99, 250, None);
        }
        let result = show_entries(
            hwnd,
            Anchor::Point(POINT { x: 100, y: 100 }),
            luciddesk_core::PanelTheme::Dark,
            panel_material(Backdrop::Acrylic, TextShadow::Auto),
            vec![parent, other],
        );
        unsafe {
            KillTimer(hwnd, 99);
        }
        assert_eq!(stage.get(), 4);
        assert_eq!(result, if switch_on_hover { 91 } else { 31 });
    }
}

#[test]
#[ignore = "Opens a long menu and a nested cascade on the interactive desktop"]
fn long_menu_keyboard_scroll_opens_the_last_submenu() {
    let _sta = apartment();
    let mut sent = false;
    let owner = windows_window::Window::new("Long menu fixture")
        .style(WS_POPUP)
        .size(120, 120)
        .on_message(move |raw, msg, _, _| {
            if msg == WM_DESTROY {
                return Some(0);
            }
            if msg != WM_TIMER {
                return None;
            }
            unsafe {
                let root = GetFocus();
                if !root.is_null() && GetWindow(root, GW_OWNER) == raw.cast() {
                    if sent {
                        PostMessageW(root, WM_CLOSE, 0, 0);
                    } else {
                        sent = true;
                        for key in [VK_NEXT, VK_END, VK_RIGHT, VK_NEXT, VK_END, VK_RETURN] {
                            PostMessageW(root, WM_KEYDOWN, key as usize, 0);
                        }
                    }
                }
            }
            Some(0)
        })
        .create()
        .unwrap();
    let mut rows: Vec<_> = (1..=150).map(|id| entry(id, "Command", "", "")).collect();
    rows[149].children = (151..=300).map(|id| entry(id, "Nested", "", "")).collect();
    let hwnd = owner.hwnd().cast();
    unsafe {
        SetTimer(hwnd, 99, 650, None);
    }
    let selected = FileMenu {
        actions: None,
        rows,
        more: None,
    }
    .show(
        hwnd,
        Anchor::Point(POINT { x: 160, y: 180 }),
        luciddesk_core::PanelTheme::Dark,
        FlyoutMaterial::Standard(Backdrop::Acrylic),
    );
    unsafe {
        KillTimer(hwnd, 99);
    }
    assert_eq!(selected, 300);
}

#[test]
#[ignore = "Opens a real menu; run in an interactive desktop session"]
fn owner_menu_button_dismisses_without_rearming() {
    let _sta = apartment();
    let clicks = Rc::new(Cell::new(0));
    let pulses = Rc::new(Cell::new(0));
    let topmost = Rc::new(Cell::new(false));
    let observed_topmost = Rc::clone(&topmost);
    let observed_clicks = Rc::clone(&clicks);
    let observed_pulses = Rc::clone(&pulses);
    let owner = windows_window::Window::new("Menu toggle fixture")
        .style(WS_POPUP)
        .size(320, 240)
        .on_message(move |raw, msg, _, _| {
            let hwnd = raw.cast();
            match msg {
                WM_DESTROY => Some(0),
                WM_LBUTTONDOWN => {
                    observed_clicks.set(observed_clicks.get() + 1);
                    Some(0)
                }
                WM_TIMER => {
                    observed_pulses.set(observed_pulses.get() + 1);
                    unsafe {
                        if observed_pulses.get() == 1 {
                            let popup = FindWindowW(std::ptr::null(), windows_sys::w!("面板菜单"));
                            observed_topmost.set(
                                !popup.is_null()
                                    && GetWindow(popup, GW_OWNER) == hwnd
                                    && GetWindowLongW(popup, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST
                                        != 0,
                            );
                            let mut bounds = RECT::default();
                            GetClientRect(hwnd, &raw mut bounds);
                            let scale = common::scale(hwnd);
                            let x = ((layout::header_button_x(bounds.right as f32 / scale, 1)
                                + 14.0)
                                * scale) as isize;
                            let point = (((19.0 * scale) as isize) << 16) | x;
                            PostMessageW(hwnd, WM_LBUTTONDOWN, 0, point);
                        } else {
                            let popup = GetLastActivePopup(hwnd);
                            if popup != hwnd {
                                PostMessageW(popup, WM_CLOSE, 0, 0);
                            }
                        }
                    }
                    Some(0)
                }
                _ => None,
            }
        })
        .create()
        .unwrap();
    let hwnd = owner.hwnd().cast();
    let scale = common::scale(hwnd);
    let mut client = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut client);
    }
    use layout::{HEADER_BUTTON_SIZE, HEADER_INSET, header_button_x};
    let bounds = luciddesk_core::RectDip::from_bounds(
        header_button_x(client.right as f32 / scale, 1),
        HEADER_INSET,
        HEADER_BUTTON_SIZE,
        HEADER_BUTTON_SIZE,
    );
    unsafe {
        SetTimer(hwnd, 99, 160, None);
    }
    let model = test_model("Menu button");
    assert_eq!(
        show_entries(
            hwnd,
            screen_button(hwnd, bounds, scale),
            luciddesk_core::PanelTheme::Dark,
            panel_material(Backdrop::Acrylic, TextShadow::Auto),
            pane_entries(&model, false, None),
        ),
        0
    );
    unsafe {
        KillTimer(hwnd, 99);
    }
    assert_eq!(
        pulses.get(),
        1,
        "toggle click must close without the watchdog"
    );
    assert_eq!(clicks.get(), 0, "owner must not arm another menu open");
    assert!(topmost.get(), "menu must be above topmost panes");
}

#[test]
fn sort_fields_show_only_the_current_direction() {
    for column in 0..4 {
        for descending in [false, true] {
            let rows = sort_entries(Some((column, descending)));
            assert_eq!(rows.iter().filter(|e| e.icon == "\u{e73e}").count(), 1);
            let selected = rows
                .iter()
                .find(|e| e.id == 60 + i32::from(column))
                .unwrap();
            assert_eq!(
                selected.trailing,
                if descending { "\u{e70d}" } else { "\u{e70e}" }
            );
        }
    }
    assert!(
        sort_entries(None)
            .iter()
            .all(|e| e.icon.is_empty() && e.trailing.is_empty())
    );
}

#[test]
fn keyboard_navigation_skips_disabled_rows_and_wraps() {
    let mut disabled = entry(2, "disabled", "", "");
    disabled.enabled = false;
    let rows = [
        entry(0, "", "", ""),
        entry(1, "first", "", ""),
        disabled,
        entry(3, "last", "", ""),
        entry(0, "", "", ""),
    ];
    for selected in [None, Some(0), Some(2), Some(usize::MAX)] {
        assert_eq!(keyboard_selection(&rows, selected, VK_HOME), Some(1));
        assert_eq!(keyboard_selection(&rows, selected, VK_END), Some(3));
    }
    assert_eq!(keyboard_selection(&rows, Some(1), VK_DOWN), Some(3));
    assert_eq!(keyboard_selection(&rows, Some(3), VK_DOWN), Some(1));
    assert_eq!(keyboard_selection(&rows, Some(1), VK_UP), Some(3));
    assert_eq!(keyboard_selection(&rows, Some(3), VK_UP), Some(1));
    for key in [VK_UP, VK_DOWN, VK_HOME, VK_END] {
        assert_eq!(keyboard_selection(&[], Some(0), key), None);
        assert_eq!(keyboard_selection(&rows[2..3], None, key), None);
    }
}

#[test]
fn left_only_dismisses_submenus_and_escape_dismisses_either_level() {
    assert!(!closes_menu(VK_LEFT, false));
    assert!(closes_menu(VK_LEFT, true));
    assert!(closes_menu(VK_ESCAPE, false));
    assert!(closes_menu(VK_ESCAPE, true));
}

#[test]
fn keyboard_opened_submenu_focuses_first_enabled_row() {
    let mut disabled = entry(1, "disabled", "", "");
    disabled.enabled = false;
    let rows = [
        entry(0, "", "", ""),
        disabled,
        entry(2, "first", "", ""),
        entry(3, "second", "", ""),
    ];
    assert_eq!(initial_menu_selection(&rows, true), Some(2));
    assert_eq!(initial_menu_selection(&rows, false), None);
    assert_eq!(initial_menu_selection(&rows[..2], true), None);
}

#[test]
fn toggle_press_uses_the_supplied_button_bounds_and_owner() {
    let window = HiddenWindow::create(
        "Toggle hit test",
        (320, 240),
        WS_POPUP,
        0,
        std::ptr::null_mut(),
        |_, _, _, _| None,
    )
    .unwrap();
    let owner = window.hwnd().cast();
    let Anchor::Button(button) = screen_button(
        owner,
        luciddesk_core::RectDip::from_bounds(220.0, 150.0, 50.0, 30.0),
        1.0,
    ) else {
        unreachable!()
    };
    let mut message = MSG {
        hwnd: owner,
        message: WM_LBUTTONDOWN,
        lParam: (165 << 16) | 240,
        ..Default::default()
    };
    assert!(is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONDBLCLK;
    assert!(is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONUP;
    assert!(!is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONDOWN;
    message.lParam = (165 << 16) | 270;
    assert!(!is_toggle_press(&message, owner, button));
    message.hwnd = std::ptr::null_mut();
    assert!(!is_toggle_press(&message, owner, button));
}

#[test]
fn submenu_hover_cannot_execute_a_leaf_or_open_after_the_pointer_leaves() {
    let mut parent = entry(1, "Parent", "", "");
    parent.children.push(entry(2, "Child", "", ""));
    let rows = [parent, entry(3, "Command", "", "")];
    let hover = SubmenuHover {
        row: 0,
        timer: FIRST_FRAME_TIMER + 1,
    };
    assert_eq!(hover.target(&rows, Some(0), Some(0)), Some(0));
    assert_eq!(hover.target(&rows, Some(0), None), None);
    assert_eq!(hover.target(&rows, Some(1), Some(1)), None);
    let leaf = SubmenuHover { row: 1, ..hover };
    assert_eq!(leaf.target(&rows, Some(1), Some(1)), None);
}

#[test]
fn check_column_and_sort_arrow_space_are_reserved_before_any_selection() {
    let _apartment = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let label = "A long checkbox command that will affect measured menu width";
    let unchecked = [check_entry(1, label, false)];
    let checked = [check_entry(1, label, true)];
    assert!(has_leading_column(&unchecked));
    assert_eq!(
        renderer.measure(&unchecked, None, false).width,
        renderer.measure(&checked, None, false).width
    );
    assert!(!has_leading_column(&[entry(1, label, "", "")]));

    let unsorted = sort_entries(None);
    let sorted = sort_entries(Some((0, true)));
    assert_eq!(unsorted[0].trailing_width(), sorted[0].trailing_width());
    assert_eq!(
        renderer.measure(&unsorted, None, false).width,
        renderer.measure(&sorted, None, false).width
    );
}

#[test]
fn button_picker_and_submenu_share_the_control_screen_at_display_edges() {
    for monitor in luciddesk_window::enumerate_monitors() {
        let b = monitor.bounds;
        let bottom = b.y + b.height;
        let anchor = RECT {
            left: b.x,
            top: bottom - 32,
            right: b.x + 180,
            bottom,
        };
        let picker = Placement::Picker(dropdown::Options {
            anchor,
            current: Some(1),
        });
        let button = Placement::Menu(Anchor::Button(anchor));
        let screen = picker.screen().unwrap();
        let done = Cell::new(false);
        let submenu = Placement::Submenu(Submenu {
            parent_row: anchor,
            screen,
            keyboard_window: std::ptr::null_mut(),
            root_done: &done,
            root_button: None,
            initial_focus: false,
        });
        let area = monitor.work_area;
        for placement in [picker, button, submenu] {
            let screen = placement.screen().unwrap();
            let work = screen.work;
            assert_eq!(screen.dpi, monitor.dpi);
            assert_eq!(
                (
                    work.left,
                    work.top,
                    work.right - work.left,
                    work.bottom - work.top
                ),
                (area.x, area.y, area.width, area.height)
            );
        }
    }
}

#[test]
fn paging_empty_or_shortened_menus_ignores_stale_indices() {
    let rows: Vec<_> = (1..=16).map(|id| entry(id, "Item", "", "")).collect();
    let mut metrics = RowMetrics::new(&rows, None, true, 1.5);
    metrics.constrain(&rows, None, 180.0);
    metrics.scroll(&rows, isize::MAX);
    for down in [false, true] {
        assert_eq!(metrics.page(&[], None, down), None);
        assert_eq!(metrics.page(&rows[..1], Some(usize::MAX), down), Some(0));
    }
    metrics.reveal(&rows[..1], usize::MAX);
    assert_eq!(metrics.positioned_rows(&rows[..1], None).count(), 1);
    metrics.reveal(&[], 0);
    assert!(metrics.visible(&[]).is_empty());
}

#[test]
fn scrolling_keeps_actions_fixed_and_hit_tests_the_visible_commands() {
    let mut rows: Vec<_> = (1..=48).map(|id| entry(id, "Item", "", "")).collect();
    rows[5] = entry(0, "", "", "");
    rows[6].enabled = false;
    rows[12].children.push(entry(100, "Nested", "", ""));
    for bottom in [None, Some(false), Some(true)] {
        let bar = bottom.map(|bottom| ActionBar {
            bottom,
            buttons: vec![ActionButton {
                id: 50,
                enabled: true,
                icon: "",
                svg_icon: None,
                label: "Copy".into(),
                shortcut: "",
            }],
        });
        let bar = bar.as_ref();
        let mut metrics = RowMetrics::new(&rows, bar, true, 1.5);
        assert!(metrics.scroll_buttons(rows.len()).is_none());
        metrics.constrain(&rows, bar, 300.0);
        assert_eq!(metrics.visible(&rows).start, 0);
        let buttons = metrics.scroll_buttons(rows.len()).unwrap();
        assert_eq!(metrics.button_at(rows.len(), buttons[0].0 + 5.0), None);
        assert_eq!(metrics.button_at(rows.len(), buttons[1].0 + 5.0), Some(1));
        let page = metrics.page(&rows, None, true).unwrap();
        assert!(rows[page].enabled && rows[page].id != 0);
        metrics.scroll(&rows, 3);
        assert_eq!(metrics.visible(&rows).start, 3);
        for index in [12, 47, 0] {
            metrics.reveal(&rows, index);
            assert!(metrics.visible(&rows).contains(&index));
            let top = row_top_styled(&rows, index, bar, metrics);
            assert!(
                top >= buttons[0].0 + SCROLL_HEIGHT && top + metrics.height <= buttons[1].0 + 0.01
            );
            let hit = |y| pointer_hit_styled(&rows, bar, metrics, 260.0, 40.0, y);
            assert_eq!(hit(top + 12.0), Some(MenuTarget::Row(index)));
            if let Some(bar) = bar {
                assert_eq!(
                    hit(if bar.bottom { 275.0 } else { 25.0 }),
                    Some(MenuTarget::Action(0))
                );
            }
        }
        metrics.scroll(&rows, isize::MAX);
        let last = metrics.visible(&rows);
        assert_eq!(last.end, rows.len());
        metrics.scroll(&rows, 1);
        assert_eq!(last, metrics.visible(&rows));
    }
}

#[test]
fn menu_placement_is_independent_of_the_monitor_origin() {
    let positions = |base: i32, offset: i32| {
        let work = RECT { left: base, top: base, right: base + 1000, bottom: base + 1000 };
        let point = POINT { x: base + offset, y: base + offset };
        let row = RECT {
            left: point.x.max(base + 240) - 240,
            right: point.x,
            top: point.y.max(base + 32) - 32,
            bottom: point.y,
        };
        let size = (320, 400);
        let (x, y, _) = file_menu_origin(point, size, work, 1.5, true);
        [
            (x, y),
            standard_menu_origin(Anchor::Point(point), size, work, 1.5),
            standard_menu_origin(Anchor::Button(row), size, work, 1.5),
            tray_menu_origin(point, size, work, 1.5),
            submenu_origin(row, size, work, 1.5, false),
        ].map(|(x, y)| (x - base, y - base))
    };
    for offset in [1, 350, 999] {
        for base in [i32::MIN, -1920, i32::MAX - 1000] {
            assert_eq!(positions(base, offset), positions(0, offset));
        }
    }
}

#[test]
fn submenu_motion_handles_distant_pointer_and_window_coordinates() {
    let child = RECT { left: i32::MAX - 300, right: i32::MAX, top: i32::MAX - 500, bottom: i32::MAX };
    let origin = POINT { x: i32::MIN, y: i32::MIN };
    let near = POINT { x: child.left, y: child.top + 100 };
    assert!(approaching_child(origin, near, child, 8));
    assert!(!approaching_child(origin, POINT { x: near.x, y: near.y - 200 }, child, 8));
    assert_eq!(submenu_slide_offset(Some(child), i32::MIN, 100, true, true), Some(-50));
}

#[test]
fn file_menu_click_anchors_and_monitor_edges() {
    let work = RECT {
        left: 0,
        top: 0,
        right: 3840,
        bottom: 2088,
    };
    let pos = |x, y| file_menu_origin(POINT { x, y }, (496, 1090), work, 1.5, true);
    assert_eq!(pos(1110, 623), (1110, 623, false));
    assert_eq!(pos(1110, 1440), (1110, 441, true));
    assert_eq!(pos(3800, 2087), (3304, 986, true));
    assert_eq!(pos(3830, 2087), (3332, 986, true));
    let secondary = RECT {
        left: -1920,
        top: -1080,
        right: 0,
        bottom: -40,
    };
    let (x, y, bottom) =
        file_menu_origin(POINT { x: -15, y: -200 }, (496, 1016), secondary, 1.5, true);
    assert_eq!((x, y, bottom), (-511, -1068, true));
}

#[test]
fn diagonal_movement_toward_either_cascade_edge_has_a_grace_period() {
    let origin = POINT { x: 200, y: 420 };
    for sign in [1, -1] {
        let left = if sign == 1 { 360 } else { -160 };
        let child = RECT {
            left,
            top: 320,
            right: left + 200,
            bottom: 820,
        };
        let aims = |dx, y| {
            approaching_child(
                origin,
                POINT {
                    x: 200 + sign * dx,
                    y,
                },
                child,
                8,
            )
        };
        assert!(aims(80, 575));
        assert!(aims(80, 370));
        assert!(!aims(-80, 575));
        assert!(!aims(0, 450));
        assert!(!aims(20, 550));
    }
}

#[test]
fn standard_menus_flip_above_the_pointer_or_button_with_work_area_margins() {
    let work = RECT {
        left: -1200,
        top: 20,
        right: 0,
        bottom: 780,
    };
    let size = (260, 300);
    let scale = 1.5;
    let gap = (SUBMENU_GAP * scale).round() as i32;
    let point = POINT { x: -20, y: 730 };
    assert_eq!(
        standard_menu_origin(Anchor::Point(point), size, work, scale),
        (-272, point.y - size.1 - gap)
    );
    let button = RECT {
        left: -500,
        top: 712,
        right: -458,
        bottom: 754,
    };
    assert_eq!(
        standard_menu_origin(Anchor::Button(button), size, work, scale),
        (button.right - size.0, button.top - size.1 - gap)
    );
    let top_point = POINT { x: -1198, y: 32 };
    assert_eq!(
        standard_menu_origin(Anchor::Point(top_point), size, work, scale),
        (-1188, top_point.y + gap)
    );
}

#[test]
fn submenu_placement_leaves_a_scaled_gap_on_both_sides() {
    let work = RECT {
        left: 0,
        top: 0,
        right: 1000,
        bottom: 800,
    };
    let submenu_left =
        |row, width, work, scale| submenu_origin(row, (width, 120), work, scale, false).0;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let gap = (SUBMENU_GAP * scale).round() as i32;
        let child_width = (240.0 * scale).round() as i32;
        let left_row = RECT {
            left: 100,
            top: 100,
            right: 320,
            bottom: 132,
        };
        assert_eq!(
            submenu_left(left_row, child_width, work, scale),
            left_row.right + gap
        );
        let right_row = RECT {
            left: 760,
            top: 100,
            right: 980,
            bottom: 132,
        };
        assert_eq!(
            submenu_left(right_row, child_width, work, scale),
            right_row.left - gap - child_width
        );
        let centered_row = RECT {
            left: 390,
            top: 100,
            right: 610,
            bottom: 132,
        };
        if scale == 2.0 {
            assert_eq!(submenu_left(centered_row, child_width, work, scale), 16);
            // When neither side fits completely, keep the submenu on the roomier side.
            let left_leaning = RECT {
                left: 200,
                top: 100,
                right: 420,
                bottom: 132,
            };
            assert_eq!(
                submenu_left(left_leaning, 600, work, scale),
                1000 - 600 - 16
            );
        }
    }
}

#[test]
fn win11_submenu_slides_from_the_nearer_edge_only_when_animated() {
    let row = Some(RECT {
        left: 120,
        right: 616,
        top: 654,
        bottom: 702,
    });
    assert_eq!(submenu_slide_offset(row, 654, 525, true, true), Some(-263));
    assert_eq!(submenu_slide_offset(row, 600, 525, true, true), Some(-263));
    assert_eq!(submenu_slide_offset(row, 177, 525, true, true), Some(263));
    assert_eq!(submenu_slide_offset(row, 654, 196, true, true), Some(-98));
    assert_eq!(submenu_slide_offset(row, 654, 525, true, false), None);
    assert_eq!(submenu_slide_offset(row, 654, 525, false, true), None);
    assert_eq!(submenu_slide_offset(None, 654, 525, true, true), None);
}

#[test]
fn win11_submenu_columns_follow_only_the_current_level() {
    let _sta = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let width = |rows: &[Entry]| renderer.measure(rows, None, true).width;
    let mut rows = [
        entry(1, "添加到压缩文件并邮寄", "", ""),
        entry(2, "更多选项", "", ""),
    ];
    let plain = width(&rows);
    assert!(plain > width(&rows[1..]));
    rows[1].icon = "\u{e73e}";
    assert_eq!(width(&rows), plain + 28.0);
    rows[1].icon = "";
    rows[0].children = vec![entry(3, "共享对象", "\u{e72d}", "")];
    // Only the chevron belongs to this level. The child's icon stays in the child.
    assert_eq!(width(&rows), plain + 18.0);
    rows[0].children.clear();
    rows[0].trailing = "\u{e70d}".into();
    assert_eq!(width(&rows), plain + 18.0);
    rows[0].trailing = "Ctrl+Shift+C".into();
    assert_eq!(
        width(&rows),
        plain + 36.0 + renderer.shared_shortcut_width(&rows)
    );
}

#[test]
fn win11_submenu_uses_compact_width_row_height_and_overlap_gap() {
    let _apartment = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let sub_rows = [
        entry(1, "Zip 文件", "", ""),
        entry(2, "7z 文件", "", ""),
        entry(3, "TAR 文件", "", ""),
        entry(4, "其他选项", "", ""),
    ];
    let width = renderer.measure(&sub_rows, None, true).width;
    assert!(
        (94.0..96.0).contains(&width),
        "Win11 submenu should tightly fit its labels, got {width}"
    );
    let metrics = RowMetrics::new(&sub_rows, None, true, 1.5);
    assert_eq!((metrics.height * 1.5).round(), 47.0);
    let boundary = row_top_styled(&sub_rows, 1, None, metrics);
    for (x, hit) in [(5.9, None), (6.0, Some(1)), (width - 6.0, None)] {
        assert_eq!(
            pointer_row_styled(&sub_rows, None, metrics, width, x, boundary),
            hit
        );
    }
    assert_eq!(
        pointer_row_styled(&sub_rows, None, metrics, width, 20.0, boundary - 0.1),
        Some(0)
    );
    assert_eq!(
        pointer_row_styled(&sub_rows, None, metrics, width, 20.0, boundary),
        Some(1)
    );
    let cascade = vec![entry(1, "CRC-32", "", ""); 11];
    assert_eq!(
        (RowMetrics::new(&cascade, None, true, 1.5).menu_height * 1.5).round(),
        525.0
    );
    let work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let parent_row = RECT {
            left: 100,
            top: 200,
            right: 420,
            bottom: 234,
        };
        let child_w = (width * scale).round() as i32;
        let overlap = (WIN11_SUBMENU_GAP * scale).round() as i32;
        assert_eq!(
            submenu_origin(parent_row, (child_w, 200), work, scale, true),
            (parent_row.right + overlap, parent_row.top)
        );
        let lower_right = RECT {
            left: 1500,
            right: 1900,
            top: 960,
            bottom: 1008,
        };
        assert_eq!(
            submenu_origin(lower_right, (child_w, 525), work, scale, true),
            (
                lower_right.left - overlap - child_w,
                work.bottom - 525 - (8.0 * scale).round() as i32
            )
        );
    }
}

#[test]
fn tray_menu_opens_above_bottom_taskbar_and_overflow_with_margin() {
    let bottom_taskbar_work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let margin = (8.0 * scale).round() as i32;
        let gap = (4.0 * scale).round() as i32;
        let size = (
            (240.0 * scale).round() as i32,
            (320.0 * scale).round() as i32,
        );

        // Right-clicking on the bottom taskbar opens upward with breathing margin from both edges.
        let (left, top) =
            tray_menu_origin(POINT { x: 1840, y: 1056 }, size, bottom_taskbar_work, scale);
        assert_eq!(left, bottom_taskbar_work.right - size.0 - margin);
        assert_eq!(top, bottom_taskbar_work.bottom - size.1 - margin);

        // Clicking an icon inside the overflow tray popup opens upward above the clicked point.
        let overflow_anchor = POINT { x: 1780, y: 900 };
        let (_, overflow_top) = tray_menu_origin(overflow_anchor, size, bottom_taskbar_work, scale);
        assert_eq!(overflow_top, overflow_anchor.y - gap - size.1);

        // Keyboard trigger on the taskbar icon opens upward with bottom margin.
        let (_, key_top) =
            tray_menu_origin(POINT { x: 1840, y: 1036 }, size, bottom_taskbar_work, scale);
        assert_eq!(key_top, bottom_taskbar_work.bottom - size.1 - margin);

        // Top taskbar has no room above, so it falls back below the anchor with top margin.
        let top_taskbar_work = RECT {
            left: 0,
            top: 48,
            right: 1920,
            bottom: 1080,
        };
        let (_, top_bar_y) =
            tray_menu_origin(POINT { x: 1840, y: 24 }, size, top_taskbar_work, scale);
        assert_eq!(top_bar_y, top_taskbar_work.top + margin);
    }
}

#[test]
fn view_contains_grid_alignment_and_auto_arrangement() {
    for (fixed, free) in [(false, false), (true, false), (true, true)] {
        let mut model = test_model("Grid");
        model.fixed_grid = fixed;
        model.free_layout = free;
        let rows = pane_entries(&model, false, None);
        for (id, checked) in [(54, !fixed), (55, !free)] {
            let entry = rows
                .iter()
                .find(|r| r.id == 22)
                .unwrap()
                .children
                .iter()
                .find(|r| r.id == id)
                .unwrap();
            assert!(entry.enabled);
            assert_eq!(!entry.icon.is_empty(), checked);
        }
        let sort = rows.iter().find(|r| r.id == 51).unwrap();
        assert_eq!(
            sort.children.iter().map(|r| r.id).collect::<Vec<_>>(),
            [60, 61, 62, 63]
        );
    }
}

#[test]
fn action_bar_layout_and_hit_testing_work_at_top_and_bottom() {
    let rows = [
        entry(10, "Open", "\u{e8e5}", ""),
        entry(0, "", "", ""),
        entry(11, "Properties", "\u{e946}", "Alt+Enter"),
    ];
    let make_bar = |bottom| ActionBar {
        bottom,
        buttons: vec![
            ActionButton {
                id: 1,
                enabled: true,
                icon: "\u{e8c6}",
                svg_icon: None,
                label: "Cut".into(),
                shortcut: "Ctrl+X",
            },
            ActionButton {
                id: 2,
                enabled: false,
                icon: "\u{e8c8}",
                svg_icon: None,
                label: "Copy".into(),
                shortcut: "Ctrl+C",
            },
            ActionButton {
                id: 3,
                enabled: true,
                icon: "\u{e74d}",
                svg_icon: None,
                label: "Delete".into(),
                shortcut: "Del",
            },
        ],
    };
    let width = 260.0;
    for bottom in [false, true] {
        let bar = make_bar(bottom);
        assert!(flyout_height(&rows, Some(&bar)) > flyout_height(&rows, None));
        let height = flyout_height(&rows, Some(&bar));
        let b0 = action_button_rect(&bar, 0, width, height);
        let b1 = action_button_rect(&bar, 1, width, height);
        let b2 = action_button_rect(&bar, 2, width, height);
        assert!(b0.x < b1.x && b1.x < b2.x);
        assert_eq!(
            pointer_hit(&rows, Some(&bar), width, b0.x + 5.0, b0.y + 5.0),
            Some(MenuTarget::Action(0))
        );
        // Disabled button must not hit-test.
        assert_eq!(
            pointer_hit(&rows, Some(&bar), width, b1.x + 5.0, b1.y + 5.0),
            None
        );
        assert_eq!(
            pointer_hit(&rows, Some(&bar), width, b2.x + 5.0, b2.y + 5.0),
            Some(MenuTarget::Action(2))
        );
        let r0_y = row_top_with_bar(&rows, 0, Some(&bar));
        let r2_y = row_top_with_bar(&rows, 2, Some(&bar));
        if bottom {
            assert!(r2_y < b0.y);
        } else {
            assert!(b0.y < r0_y);
        }
        assert_eq!(
            pointer_hit(&rows, Some(&bar), width, 40.0, r0_y + 10.0),
            Some(MenuTarget::Row(0))
        );
        assert_eq!(
            pointer_hit(&rows, Some(&bar), width, 40.0, r2_y + 10.0),
            Some(MenuTarget::Row(2))
        );
    }
}

#[test]
fn keyboard_focus_navigates_seamlessly_between_action_bar_and_rows() {
    let mut disabled = entry(12, "Disabled", "", "");
    disabled.enabled = false;
    let rows = [
        entry(10, "Open", "", ""),
        disabled,
        entry(0, "", "", ""),
        entry(13, "Show more options", "", "Shift+F10"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton {
                id: 1,
                enabled: true,
                icon: "\u{e8c6}",
                svg_icon: None,
                label: "Cut".into(),
                shortcut: "Ctrl+X",
            },
            ActionButton {
                id: 2,
                enabled: false,
                icon: "\u{e8c8}",
                svg_icon: None,
                label: "Copy".into(),
                shortcut: "Ctrl+C",
            },
            ActionButton {
                id: 3,
                enabled: true,
                icon: "\u{e74d}",
                svg_icon: None,
                label: "Delete".into(),
                shortcut: "Del",
            },
        ],
    };

    // Starting at None: Down enters top ActionBar, Right skips disabled button 1 -> button 2, Left wraps back.
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), None, VK_DOWN),
        Some(MenuTarget::Action(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_RIGHT),
        Some(MenuTarget::Action(2))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(2)), VK_RIGHT),
        Some(MenuTarget::Action(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_LEFT),
        Some(MenuTarget::Action(2))
    );

    // Down from ActionBar enters first enabled row, Down again skips disabled + separator -> row 3, Down wraps to ActionBar.
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(2)), VK_DOWN),
        Some(MenuTarget::Row(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(0)), VK_DOWN),
        Some(MenuTarget::Row(3))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(3)), VK_DOWN),
        Some(MenuTarget::Action(0))
    );

    // Up from first enabled row returns to ActionBar; Up from ActionBar wraps to last enabled row.
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(0)), VK_UP),
        Some(MenuTarget::Action(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_UP),
        Some(MenuTarget::Row(3))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), None, VK_HOME),
        Some(MenuTarget::Action(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bar), None, VK_END),
        Some(MenuTarget::Row(3))
    );

    // Bottom bar flips Home/End order cleanly.
    let bottom_bar = ActionBar {
        bottom: true,
        ..bar
    };
    assert_eq!(
        keyboard_focus(&rows, Some(&bottom_bar), None, VK_DOWN),
        Some(MenuTarget::Row(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bottom_bar), None, VK_HOME),
        Some(MenuTarget::Row(0))
    );
    assert_eq!(
        keyboard_focus(&rows, Some(&bottom_bar), None, VK_END),
        Some(MenuTarget::Action(2))
    );
}

#[test]
fn shift_f10_shortcut_triggers_show_more_options() {
    assert_eq!(shift_f10_matches(VK_F10, true, Some(99)), Some(99));
    assert_eq!(shift_f10_matches(VK_F10, false, Some(99)), None);
    assert_eq!(shift_f10_matches(VK_F10, true, None), None);
    assert_eq!(shift_f10_matches(VK_ESCAPE, true, Some(99)), None);
}

#[test]
fn flyout_with_action_bar_and_bitmap_icons_renders_colored_icons_and_bar() {
    let _sta = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    // Solid bright green 16x16 premultiplied BGRA32 icon (B=0, G=255, R=0, A=255)
    let mut green = Vec::with_capacity(16 * 16 * 4);
    for _ in 0..(16 * 16) {
        green.extend_from_slice(&[0, 255, 0, 255]);
    }
    let mut open_row = entry(10, "Open", "\u{e8e5}", "");
    open_row.bold = true;
    let mut ext_row = entry(11, "NanaZip", "", "");
    ext_row.bitmap = Some(luciddesk_shell::MenuBitmap {
        width: 16,
        height: 16,
        bgra: green,
    });
    let rows = [
        open_row,
        entry(0, "", "", ""),
        ext_row,
        entry(12, "Show more options", "\u{e712}", "Shift+F10"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton {
                id: 1,
                enabled: true,
                icon: "\u{e8c6}",
                svg_icon: Some("windows.cut.svg"),
                label: "Cut".into(),
                shortcut: "Ctrl+X",
            },
            ActionButton {
                id: 2,
                enabled: true,
                icon: "\u{e8c8}",
                svg_icon: Some("windows.copy.svg"),
                label: "Copy".into(),
                shortcut: "Ctrl+C",
            },
            ActionButton {
                id: 3,
                enabled: true,
                icon: "\u{e8ac}",
                svg_icon: Some("windows.rename.svg"),
                label: "Rename".into(),
                shortcut: "F2",
            },
            ActionButton {
                id: 4,
                enabled: false,
                icon: "\u{e72d}",
                svg_icon: Some("Windows.ModernShare.svg"),
                label: "Share".into(),
                shortcut: "",
            },
            ActionButton {
                id: 5,
                enabled: true,
                icon: "\u{e74d}",
                svg_icon: Some("windows.recycle.svg"),
                label: "Delete".into(),
                shortcut: "Del",
            },
        ],
    };

    assert!(has_leading_column(&rows));
    let width_dip = renderer.measure(&rows, Some(&bar), true).width;
    let height_dip = flyout_height(&rows, Some(&bar));
    assert_eq!(action_bar_min_width(&bar), 330.0);
    assert_eq!(flyout_pixel_size(330.0, 726.0, 1.5, true), (496, 1090));
    assert_eq!(action_bar_divider_y(height_dip, &bar), 60.0);
    assert_eq!(row_top_with_bar(&rows, 0, Some(&bar)), 64.0);
    assert_eq!(row_top_with_bar(&rows, 2, Some(&bar)), 105.0);
    let width = width_dip.round() as u32;
    let height = height_dip.round() as u32;

    for dark in [true, false] {
        let pixels = renderer
            .flyout_with_bar(
                width,
                height,
                1.0,
                &rows,
                Some(0),
                Some(&bar),
                Some(1),
                false,
                dark,
            )
            .unwrap();
        assert_eq!(pixels.len(), (width * height * 4) as usize);

        let rim = (width / 2 * 4) as usize;
        let expected = if dark { 51 } else { 36 };
        assert!(
            pixels[rim + 3].abs_diff(expected) <= 2,
            "outer rim should expose the scene"
        );
        assert_eq!(
            pixels[rim + width as usize * 4 + 3],
            255,
            "opaque fallback fill"
        );
        // Verify the bright green bitmap icon was rendered inside row 2's leading 16x16 icon slot.
        let ext_top = row_top_with_bar(&rows, 2, Some(&bar)).round() as u32;
        let icon_y = ext_top + ((WIN11_ROW_HEIGHT - 16.0) * 0.5).round() as u32 + 8;
        let icon_x = 14 + 8;
        let offset = ((icon_y * width + icon_x) * 4) as usize;
        let px = &pixels[offset..offset + 4];
        assert!(
            px[1] > 200 && px[0] < 40 && px[2] < 40 && px[3] > 200,
            "expected crisp green bitmap icon at ({icon_x},{icon_y}), got BGRA={px:?} (dark={dark})"
        );
        // Verify labeled action bar renders text pixels in the bottom half of the first button.
        let b0 = action_button_rect(&bar, 0, width_dip, height_dip);
        let label_y0 = (b0.y + 27.0).round() as usize;
        let label_y1 = (b0.y + 45.0).round() as usize;
        let label_x0 = (b0.x + 2.0).round() as usize;
        let label_x1 = (b0.x + b0.width - 2.0).round() as usize;
        let bg_sample = &pixels[(((b0.y + 1.0) as usize * width as usize + (b0.x + 1.0) as usize)
            * 4)
            ..(((b0.y + 1.0) as usize * width as usize + (b0.x + 1.0) as usize) * 4 + 4)];
        let has_label_ink = (label_y0..label_y1).any(|y| {
            (label_x0..label_x1).any(|x| {
                let o = (y * width as usize + x) * 4;
                pixels[o].abs_diff(bg_sample[0]) > 25
                    || pixels[o + 1].abs_diff(bg_sample[1]) > 25
                    || pixels[o + 2].abs_diff(bg_sample[2]) > 25
            })
        });
        assert!(
            has_label_ink,
            "expected labeled action bar text ink in button 0 (dark={dark})"
        );
    }
}

#[test]
fn win11_shortcuts_left_align_in_shared_column_without_truncation() {
    use windows_text::{FontCollection, FontStyle, FontWeight};
    let _sta = apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [
        entry(1, "打开", "", "Enter"),
        entry(2, "复制文件地址", "", "Ctrl+Shift+C"),
        entry(3, "属性", "", "Alt+Enter"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton {
                id: 10,
                enabled: true,
                icon: "\u{e8c6}",
                svg_icon: Some("windows.cut.svg"),
                label: "剪切".into(),
                shortcut: "Ctrl+X",
            },
            ActionButton {
                id: 11,
                enabled: true,
                icon: "\u{e8c8}",
                svg_icon: Some("windows.copy.svg"),
                label: "复制".into(),
                shortcut: "Ctrl+C",
            },
            ActionButton {
                id: 12,
                enabled: true,
                icon: "\u{e8ac}",
                svg_icon: Some("windows.rename.svg"),
                label: "重命名".into(),
                shortcut: "F2",
            },
            ActionButton {
                id: 13,
                enabled: true,
                icon: "\u{e72d}",
                svg_icon: Some("Windows.ModernShare.svg"),
                label: "共享".into(),
                shortcut: "",
            },
            ActionButton {
                id: 14,
                enabled: true,
                icon: "\u{e74d}",
                svg_icon: Some("windows.recycle.svg"),
                label: "删除".into(),
                shortcut: "Del",
            },
        ],
    };

    let shared_col = renderer.shared_shortcut_width(&rows);
    // "Ctrl+Shift+C" at 12 DIP is ~68-76px wide; shared column must exceed 64px so it never clips.
    assert!(
        shared_col >= 64.0,
        "shared shortcut column too narrow: {shared_col}"
    );
    let width_dip = renderer.measure(&rows, Some(&bar), true).width;
    let height_dip = flyout_height(&rows, Some(&bar));
    let width = width_dip.round() as u32;
    let height = height_dip.round() as u32;

    let pixels = renderer
        .flyout_with_bar(
            width,
            height,
            1.0,
            &rows,
            None,
            Some(&bar),
            None,
            false,
            true,
        )
        .unwrap();

    // Find leftmost ink X inside the right-hand shortcut column for each of the 3 rows.
    let col_x0 = (width_dip - shared_col - 16.0).floor().max(0.0) as usize;
    let col_x1 = (width_dip - 12.0).ceil().min(width as f32) as usize;
    let bg_off = ((4 * width + 10) * 4) as usize;
    let bg = &pixels[bg_off..bg_off + 4];
    let mut first_xs = Vec::new();
    for idx in 0..rows.len() {
        let top = row_top_with_bar(&rows, idx, Some(&bar)).round() as usize;
        let bottom = (top + WIN11_ROW_HEIGHT as usize).min(height as usize);
        let first_x = (col_x0..col_x1)
            .find(|&x| {
                (top..bottom).any(|y| {
                    let o = (y * width as usize + x) * 4;
                    pixels[o].abs_diff(bg[0]) > 20
                        || pixels[o + 1].abs_diff(bg[1]) > 20
                        || pixels[o + 2].abs_diff(bg[2]) > 20
                })
            })
            .unwrap_or_else(|| panic!("no shortcut ink rendered in row {idx}"));
        first_xs.push(first_x);
    }
    // Left-aligned shared column: Enter, Ctrl+Shift+C, and Alt+Enter must align at the same X!
    let min_x = *first_xs.iter().min().unwrap();
    let max_x = *first_xs.iter().max().unwrap();
    assert!(
        max_x - min_x <= 3,
        "shortcuts are not left-aligned in a shared column: first_xs={first_xs:?}"
    );
    // A Windows 10 installation may also have the variable family installed.
    let available = FontCollection::system().find("Segoe UI Variable Text", FontWeight::NORMAL, FontStyle::Normal).is_ok();
    assert_eq!(fonts::win11_menu_family(), if available { "Segoe UI Variable Text" } else { "Segoe UI" });
}
