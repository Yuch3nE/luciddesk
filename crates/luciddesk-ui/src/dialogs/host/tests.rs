use super::*;
use windows_sys::Win32::Graphics::Dwm::*;

// Twice the center error in physical pixels, including half-pixel differences.
fn ink_center_error(dib: &mut material::Dib, rect: RECT, ink: impl Fn(u32) -> bool) -> i32 {
    unsafe {
        GdiFlush();
    }
    let (width, height) = (rect.right, rect.bottom);
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (i, &pixel) in dib.pixels().iter().enumerate() {
        if !ink(pixel) {
            continue;
        }
        let i = i32::try_from(i).unwrap();
        let (x, y) = (i % width, i / width);
        left = left.min(x);
        right = right.max(x + 1);
        top = top.min(y);
        bottom = bottom.max(y + 1);
    }
    assert!(left < right && top < bottom);
    (left + right - width)
        .abs()
        .max((top + bottom - height).abs())
}

#[test]
fn clipboard_failure_is_visible_and_a_later_retry_can_succeed() {
    let denied = windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
    let failed = CopyStatus::from_result(Err(denied));
    assert_eq!(failed, CopyStatus::Failed);
    assert!(luciddesk_diagnostics::recent_report().contains("ui.dialog.copy"));
    assert_eq!(CopyStatus::from_result(Ok(())), CopyStatus::Copied);
}

#[test]
fn caption_close_and_copy_feedback_center_in_their_buttons() {
    let palette = Palette::for_theme(true);
    let renderer = render::Renderer::new(wide("Segoe UI")).unwrap();
    for quarters in 4_u8..=8 {
        let scale = f32::from(quarters) / 4.0;
        for (glyph, font, w, h) in [
            (style::CLOSE_ICON, style::ICON_SIZE, 46, 40),
            (style::CHECK_MARK, style::ICON_SIZE + 2.0, 96, 32),
        ] {
            let width = (w * i32::from(quarters) + 2) / 4;
            let height = (h * i32::from(quarters) + 2) / 4;
            let rect = RECT {
                right: width,
                bottom: height,
                ..RECT::default()
            };
            assert!(material::with_dib(null_mut(), width, height, |dib| {
                renderer
                    .draw(
                        dib.dc(),
                        rect,
                        scale,
                        &palette,
                        [0.0; 4],
                        &|canvas, local| {
                            canvas.icon(local, font, glyph, 0xff_ff_ff);
                        },
                    )
                    .unwrap();
                let error = ink_center_error(dib, rect, |p| p & 255 > 16);
                assert!(error <= 1, "{glyph:?} at {scale}: {error}/2 px");
                true
            }));
        }
    }
}

#[test]
fn heading_badges_center_real_glyphs_at_common_dpi_scales() {
    let palette = Palette::for_theme(true);
    let renderer = render::Renderer::new(wide("Segoe UI")).unwrap();
    for quarters in 4_u8..=8 {
        let scale = f32::from(quarters) / 4.0;
        let size = HEADING_ICON_SIZE * i32::from(quarters) / 4;
        let rect = RECT {
            right: size,
            bottom: size,
            ..RECT::default()
        };
        for glyph in [
            style::HISTORY_ICON,
            style::DOWNLOAD_ICON,
            style::CHECK_MARK,
            style::WARNING,
            style::ERROR_BADGE,
            style::INFO,
        ] {
            assert!(material::with_dib(null_mut(), size, size, |dib| {
                renderer
                    .draw(
                        dib.dc(),
                        rect,
                        scale,
                        &palette,
                        [0.0; 4],
                        &|canvas, local| {
                            canvas.badge(local, glyph, 0xff_ff_ff, true);
                        },
                    )
                    .unwrap();
                // The translucent fill and ring are below the ink threshold.
                let error = ink_center_error(dib, rect, |p| p >> 24 > 110);
                assert!(error <= 3, "{glyph:?} at {scale}: {error}/2 px");
                true
            }));
        }
    }
}

#[test]
fn compact_body_wraps_unbroken_paths() {
    let path = wide(r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\luciddesk.exe");
    let width = 140;
    let renderer = render::Renderer::new(wide("Segoe UI")).unwrap();
    let layout = renderer
        .layout(&path, Text::Body, 1.0, width, 10000)
        .unwrap();
    let mut metrics = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
    unsafe {
        layout.GetMetrics(&raw mut metrics).unwrap();
    }
    assert!(metrics.lineCount > 1);
    assert!(metrics.width <= width as f32);
}

#[test]
fn details_layout_wraps_paths_inside_card_with_clean_hierarchy() {
    let details = Details {
        intro: wide("Update login startup to launch this copy of LucidDesk instead."),
        rows: vec![
            DetailRow {
                label: wide("Current path"),
                value: wide(
                    r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\OldVersion\luciddesk.exe",
                ),
            },
            DetailRow {
                label: wide("New path"),
                value: wide(r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\luciddesk.exe"),
            },
        ],
        note: wide("Your Windows Startup apps setting will stay unchanged."),
        layout: RefCell::new(DetailsLayout::default()),
    };
    let dialog = Dialog {
        title: wide("Switch startup version"),
        body: wide(""),
        copy_text: wide(""),
        labels: [
            "Switch".into(),
            "Cancel".into(),
            "Copy".into(),
            "Retry copy".into(),
        ],
        renderer: render::Renderer::new(wide("Segoe UI")).unwrap(),
        confirmation: true,
        compact: false,
        dark: false,
        kind: MessageKind::Information,
        backdrop: Backdrop::Mica,
        progress: None,
        details: Some(details),
        scrollbar: BodyScrollbar::default(),
        window_motion: motion::DialogMotion::default(),
        backdrop_surface: RefCell::default(),
        live_backdrop: Cell::new(false),
        corners: RefCell::default(),
        close_fill: Cell::default(),
        brushes: DialogBrushes::default(),
        edit_font: RefCell::default(),
        caption_icon: RefCell::default(),
        heading_row_height: Cell::new(0),
        card_rect: Cell::new(RECT::default()),
        footer_top: Cell::new(0),
        body_rect: Cell::new(RECT::default()),
        body_scrolls: Cell::new(false),
        copy_status: Cell::new(CopyStatus::Idle),
        copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
        scale: Cell::new(1.0),
        button_hovered: [const { Cell::new(false) }; 4],
        button_motion: RefCell::default(),
        button_press: RefCell::default(),
    };
    assert!(dialog.uses_card());
    assert!(!dialog.has_copy());
    {
        let (card, content_bottom) = layout_details(
            &dialog,
            dialog.details.as_ref().unwrap(),
            520,
            24,
            54,
            442,
            84,
        );

        let plan = dialog.details.as_ref().unwrap().layout.borrow();
        assert!(plan.intro.bottom > plan.intro.top);
        assert!(card.top > plan.intro.bottom);
        assert_eq!(card.left, 24);
        assert_eq!(card.right, 496);
        assert_eq!(plan.rows.len(), 2);
        assert!(plan.rows[0].divider_y.is_none());
        let divider_y = plan.rows[1].divider_y.unwrap();
        assert!(divider_y > plan.rows[0].value.bottom);
        assert!(plan.rows[1].label.top > divider_y);
        assert!(card.bottom > plan.rows[1].value.bottom);
        assert!(plan.note.top > card.bottom);
        assert_eq!(content_bottom, plan.note.bottom);
    }
}

#[test]
fn fluent_dialog_surfaces_separate_content_footer_and_translucent_details_card() {
    for dark in [false, true] {
        let mut dialog = Dialog {
            title: wide("Confirm"),
            body: wide("Body"),
            copy_text: wide("Body"),
            labels: [
                "OK".into(),
                "Cancel".into(),
                "Copy".into(),
                "Retry copy".into(),
            ],
            renderer: render::Renderer::new(wide("Segoe UI")).unwrap(),
            confirmation: true,
            compact: true,
            dark,
            kind: MessageKind::Warning,
            backdrop: Backdrop::LiquidGlass,
            progress: None,
            details: Some(Details {
                intro: wide(""),
                rows: Vec::new(),
                note: wide(""),
                layout: RefCell::new(DetailsLayout::default()),
            }),
            scrollbar: BodyScrollbar::default(),
            window_motion: motion::DialogMotion::default(),
            backdrop_surface: RefCell::default(),
            live_backdrop: Cell::new(true),
            corners: RefCell::default(),
            close_fill: Cell::default(),
            brushes: DialogBrushes::default(),
            edit_font: RefCell::default(),
            caption_icon: RefCell::default(),
            heading_row_height: Cell::new(26),
            card_rect: Cell::new(RECT::default()),
            footer_top: Cell::new(0),
            body_rect: Cell::new(RECT::default()),
            body_scrolls: Cell::new(false),
            copy_status: Cell::new(CopyStatus::Idle),
            copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
            scale: Cell::new(1.0),
            button_hovered: [const { Cell::new(false) }; 4],
            button_motion: RefCell::default(),
            button_press: RefCell::default(),
        };
        // Live material: content stays transparent, footer gets recessed veil, details card is translucent.
        assert_eq!(dialog.material_surface(), [0.0; 4]);
        let footer = dialog.footer_surface();
        assert!(footer[3] > 0.0 && footer[3] < 0.25);
        let card_fill = dialog.details_card_fill();
        assert!(card_fill[3] > 0.0 && card_fill[3] < 1.0);
        // Custom solid color drives content, footer, and card surfaces distinctly.
        let custom = if dark { 0x162438 } else { 0xf4efe6 };
        dialog.backdrop = Backdrop::Solid {
            color: custom,
            opacity: 1.0,
        };
        dialog.live_backdrop.set(false);
        assert_eq!(dialog.content_rgb(), custom);
        assert_ne!(dialog.footer_rgb(), custom);
        assert_ne!(dialog.card_rgb(), custom);
        assert_eq!(dialog.details_card_fill()[3], 1.0);
    }
    // Extreme solid surfaces (including cross-polarity colors) still separate footer and card cleanly.
    for (dark, color) in [
        (true, 0x000000),
        (false, 0xffffff),
        (true, 0xffffff),
        (false, 0x000000),
    ] {
        let dialog = Dialog {
            title: wide(""),
            body: wide(""),
            copy_text: wide(""),
            labels: [
                "OK".into(),
                "Cancel".into(),
                "Copy".into(),
                "Retry copy".into(),
            ],
            renderer: render::Renderer::new(wide("Segoe UI")).unwrap(),
            confirmation: true,
            compact: true,
            dark,
            kind: MessageKind::Information,
            backdrop: Backdrop::Solid {
                color,
                opacity: 1.0,
            },
            progress: None,
            details: None,
            scrollbar: BodyScrollbar::default(),
            window_motion: motion::DialogMotion::default(),
            backdrop_surface: RefCell::default(),
            live_backdrop: Cell::new(false),
            corners: RefCell::default(),
            close_fill: Cell::default(),
            brushes: DialogBrushes::default(),
            edit_font: RefCell::default(),
            caption_icon: RefCell::default(),
            heading_row_height: Cell::new(26),
            card_rect: Cell::new(RECT::default()),
            footer_top: Cell::new(0),
            body_rect: Cell::new(RECT::default()),
            body_scrolls: Cell::new(false),
            copy_status: Cell::new(CopyStatus::Idle),
            copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
            scale: Cell::new(1.0),
            button_hovered: [const { Cell::new(false) }; 4],
            button_motion: RefCell::default(),
            button_press: RefCell::default(),
        };
        assert_ne!(dialog.footer_rgb(), color);
        assert_ne!(dialog.card_rgb(), color);
    }
}

#[test]
fn dialog_background_depends_only_on_material_kind_and_theme() {
    for dark in [false, true] {
        for base in [
            Backdrop::LiquidGlass,
            Backdrop::Acrylic,
            Backdrop::Mica,
            Backdrop::MicaAlt,
        ] {
            for strength in [0, 50, 100] {
                assert_eq!(
                    base.with_strength(strength).kind().window_backdrop(dark),
                    base
                );
            }
        }
        let solid = Backdrop::Solid {
            color: if dark { 0xffffff } else { 0 },
            opacity: 0.2,
        };
        assert_eq!(
            solid.kind().window_backdrop(dark),
            Backdrop::Solid {
                color: if dark { 0x202020 } else { 0xf3f3f3 },
                opacity: 1.0
            },
        );
    }
}

#[test]
fn custom_solid_surfaces_keep_content_card_and_footer_text_legible() {
    for color in [
        0x777777, 0x676767, 0x666666, 0x767676, 0x888888, 0x000000, 0xffffff, 0x2e8b57, 0xf4efe6,
    ] {
        for dark in [false, true] {
            let dialog = Dialog {
                title: wide("Update"),
                body: wide("Body"),
                copy_text: wide("Body"),
                labels: [
                    "OK".into(),
                    "Cancel".into(),
                    "Copy".into(),
                    "Retry copy".into(),
                ],
                renderer: render::Renderer::new(wide("Segoe UI")).unwrap(),
                confirmation: true,
                compact: false,
                dark,
                kind: MessageKind::Warning,
                backdrop: Backdrop::Solid {
                    color,
                    opacity: 1.0,
                },
                progress: None,
                details: Some(Details {
                    intro: wide(""),
                    rows: Vec::new(),
                    note: wide(""),
                    layout: RefCell::new(DetailsLayout::default()),
                }),
                scrollbar: BodyScrollbar::default(),
                window_motion: motion::DialogMotion::default(),
                backdrop_surface: RefCell::default(),
                live_backdrop: Cell::new(false),
                corners: RefCell::default(),
                close_fill: Cell::default(),
                brushes: DialogBrushes::default(),
                edit_font: RefCell::default(),
                caption_icon: RefCell::default(),
                heading_row_height: Cell::new(26),
                card_rect: Cell::new(RECT::default()),
                footer_top: Cell::new(0),
                body_rect: Cell::new(RECT::default()),
                body_scrolls: Cell::new(false),
                copy_status: Cell::new(CopyStatus::Idle),
                copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
                scale: Cell::new(1.0),
                button_hovered: [const { Cell::new(false) }; 4],
                button_motion: RefCell::default(),
                button_press: RefCell::default(),
            };
            let content_bg = dialog.content_rgb();
            let content_pal = dialog.content_palette();
            assert!(style::contrast_ratio(content_pal.ink, content_bg) >= 4.5);
            assert!(style::contrast_ratio(content_pal.muted, content_bg) >= 4.5);
            assert!(style::contrast_ratio(dialog.body_ink_rgb_for(content_bg), content_bg) >= 4.5);
            assert!(style::contrast_ratio(dialog.heading_icon().1, content_bg) >= 4.5);

            let card_bg = dialog.card_rgb();
            let card_pal = dialog.card_palette();
            assert!(style::contrast_ratio(card_pal.ink, card_bg) >= 4.5);
            assert!(style::contrast_ratio(card_pal.muted, card_bg) >= 4.5);
            assert!(style::contrast_ratio(card_pal.scroll_thumb, card_bg) >= 3.0);
            for (hover, dragging, min_ratio) in [
                (0.0f32, false, 3.0f32),
                (0.5, false, 3.0),
                (1.0, false, 4.5),
                (0.0, true, 4.5),
            ] {
                let rgba =
                    scrollbar::thumb_rgba(card_bg, card_pal.scroll_thumb, dark, hover, dragging);
                let painted = mix_rgb(card_bg, Dialog::pack_rgba(rgba), rgba[3]);
                assert!(
                    style::contrast_ratio(painted, card_bg) >= min_ratio,
                    "composited scrollbar thumb contrast too low on #{color:06X} (dark={dark}, card=#{card_bg:06X}, hover={hover}, dragging={dragging}, painted=#{painted:06X})"
                );
            }
            assert!(style::contrast_ratio(dialog.body_ink_rgb_for(card_bg), card_bg) >= 4.5);

            let footer_bg = dialog.footer_rgb();
            let footer_pal = dialog.footer_palette();
            assert!(style::contrast_ratio(footer_pal.ink, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.muted, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.success, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.danger, footer_bg) >= 4.5);

            for (hover, press) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0)] {
                let sec_fill = ButtonKind::material_fill(dark, true, hover, press);
                let sec_fill_rgb = (((sec_fill[0] * 255.0).round() as u32) << 16)
                    | (((sec_fill[1] * 255.0).round() as u32) << 8)
                    | ((sec_fill[2] * 255.0).round() as u32);
                let secondary_bg = mix_rgb(footer_bg, sec_fill_rgb, sec_fill[3]);
                let secondary_pal =
                    dialog.button_palette(ButtonKind::Secondary, true, hover, press);
                assert!(
                    style::contrast_ratio(secondary_pal.ink, secondary_bg) >= 4.5,
                    "secondary button contrast too low on #{color:06X} (hover={hover}, press={press}, bg=#{secondary_bg:06X})"
                );
            }

            // Disabled Primary and Secondary buttons compute contrast against their actual disabled fill.
            let disabled_fill = ButtonKind::material_fill(dark, false, 0.0, 0.0);
            let disabled_fill_rgb = (((disabled_fill[0] * 255.0).round() as u32) << 16)
                | (((disabled_fill[1] * 255.0).round() as u32) << 8)
                | ((disabled_fill[2] * 255.0).round() as u32);
            let disabled_bg = mix_rgb(footer_bg, disabled_fill_rgb, disabled_fill[3]);
            for kind in [ButtonKind::Primary, ButtonKind::Secondary] {
                let disabled_pal = dialog.button_palette(kind, false, 0.0, 0.0);
                assert!(
                    style::contrast_ratio(disabled_pal.disabled, disabled_bg) >= 3.0,
                    "disabled button contrast too low on #{color:06X} (bg=#{disabled_bg:06X})"
                );
            }
        }
    }
}

#[test]
fn liquid_glass_dialog_maintains_contrast_across_content_card_footer_and_buttons() {
    for dark in [false, true] {
        let dialog = Dialog {
            title: wide("Switch startup"),
            body: wide(""),
            copy_text: wide(""),
            labels: [
                "OK".into(),
                "Cancel".into(),
                "Copy".into(),
                "Retry copy".into(),
            ],
            renderer: render::Renderer::new(wide("Segoe UI")).unwrap(),
            confirmation: true,
            compact: false,
            dark,
            kind: MessageKind::Information,
            backdrop: BackdropKind::LiquidGlass.window_backdrop(dark),
            progress: None,
            details: Some(Details {
                intro: wide(""),
                rows: Vec::new(),
                note: wide(""),
                layout: RefCell::new(DetailsLayout::default()),
            }),
            scrollbar: BodyScrollbar::default(),
            window_motion: motion::DialogMotion::default(),
            backdrop_surface: RefCell::default(),
            live_backdrop: Cell::new(true),
            corners: RefCell::default(),
            close_fill: Cell::default(),
            brushes: DialogBrushes::default(),
            edit_font: RefCell::default(),
            caption_icon: RefCell::default(),
            heading_row_height: Cell::new(26),
            card_rect: Cell::new(RECT::default()),
            footer_top: Cell::new(0),
            body_rect: Cell::new(RECT::default()),
            body_scrolls: Cell::new(false),
            copy_status: Cell::new(CopyStatus::Idle),
            copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
            scale: Cell::new(1.0),
            button_hovered: [const { Cell::new(false) }; 4],
            button_motion: RefCell::default(),
            button_press: RefCell::default(),
        };
        let veil = luciddesk_window::materials::glass::window_glass_veil(dark);
        let glass_rgba = [
            f32::from(veil.R) / 255.0,
            f32::from(veil.G) / 255.0,
            f32::from(veil.B) / 255.0,
            f32::from(veil.A) / 255.0,
        ];
        let content_pal = dialog.content_palette();
        let card_pal = dialog.card_palette();
        let footer_pal = dialog.footer_palette();
        let body_rgb = dialog.content_body_ink_rgb();
        for behind in [[0.0, 0.0, 0.0, 1.0], [1.0; 4]] {
            let after_veil = material::source_over(glass_rgba, behind);
            let content_rgb = Dialog::pack_rgba(after_veil);
            assert!(
                style::contrast_ratio(content_pal.ink, content_rgb) >= 4.5,
                "heading contrast too low (dark={dark}, content=#{content_rgb:06X})"
            );
            assert!(
                style::contrast_ratio(body_rgb, content_rgb) >= 4.5,
                "body contrast too low (dark={dark}, content=#{content_rgb:06X})"
            );
            assert!(
                style::contrast_ratio(content_pal.muted, content_rgb) >= 4.5,
                "note/subtitle contrast too low (dark={dark}, content=#{content_rgb:06X})"
            );

            let card_rgb = Dialog::pack_rgba(material::source_over(
                dialog.details_card_fill(),
                after_veil,
            ));
            assert!(
                style::contrast_ratio(card_pal.ink, card_rgb) >= 4.5,
                "path contrast too low (dark={dark}, card=#{card_rgb:06X})"
            );
            assert!(
                style::contrast_ratio(card_pal.muted, card_rgb) >= 4.5,
                "label contrast too low (dark={dark}, card=#{card_rgb:06X})"
            );

            let after_footer = material::source_over(dialog.footer_veil(), after_veil);
            let footer_rgb = Dialog::pack_rgba(after_footer);
            assert!(
                style::contrast_ratio(footer_pal.muted, footer_rgb) >= 4.5,
                "footer status contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
            );
            assert!(
                style::contrast_ratio(footer_pal.success, footer_rgb) >= 4.5,
                "footer success contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
            );
            assert!(
                style::contrast_ratio(footer_pal.danger, footer_rgb) >= 4.5,
                "footer danger contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
            );

            let cancel_fill = ButtonKind::material_fill(dark, true, 0.0, 0.0);
            let cancel_rgb = Dialog::pack_rgba(material::source_over(cancel_fill, after_footer));
            let cancel_pal = dialog.button_palette(ButtonKind::Secondary, true, 0.0, 0.0);
            assert!(
                style::contrast_ratio(cancel_pal.ink, cancel_rgb) >= 4.5,
                "cancel button contrast too low (dark={dark}, btn=#{cancel_rgb:06X})"
            );

            let disabled_fill = ButtonKind::material_fill(dark, false, 0.0, 0.0);
            let disabled_rgb =
                Dialog::pack_rgba(material::source_over(disabled_fill, after_footer));
            for kind in [ButtonKind::Primary, ButtonKind::Secondary] {
                let disabled_pal = dialog.button_palette(kind, false, 0.0, 0.0);
                assert!(
                    style::contrast_ratio(disabled_pal.disabled, disabled_rgb) >= 3.0,
                    "disabled button contrast too low (dark={dark}, btn=#{disabled_rgb:06X})"
                );
            }
        }
    }
}

fn child_is_shown(hwnd: HWND) -> bool {
    // Startup show state can hide the modal's parent in a test process.
    // The child style still records the layout's visibility decision.
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
}

fn capture_window_dib(target: HWND, draw: impl FnOnce(HDC, RECT)) -> (i32, i32, Vec<u8>) {
    unsafe {
        let mut bounds = RECT::default();
        GetClientRect(target, &raw mut bounds);
        let (width, height) = (bounds.right, bounds.bottom);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen_dc = GetDC(target);
        let dc = CreateCompatibleDC(screen_dc);
        let mut bits = null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
        if dib.is_null() {
            DeleteDC(dc);
            ReleaseDC(target, screen_dc);
            return (0, 0, Vec::new());
        }
        let old = SelectObject(dc, dib);
        let len = (width * height * 4) as usize;
        std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
        draw(dc, bounds);
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old);
        DeleteObject(dib);
        ReleaseDC(target, screen_dc);
        DeleteDC(dc);
        (width, height, pixels)
    }
}

#[test]
fn copying_diagnostics_excludes_localized_window_text() {
    assert_eq!(
        copy_text("Title", "Visible message", None),
        "Title\r\n\r\nVisible message"
    );
    assert_eq!(
        copy_text(
            "操作未完成",
            "请稍后重试",
            Some("Diagnostic ID: 100-9\nfirst\0second")
        ),
        "Diagnostic ID: 100-9\r\nfirst␀second",
    );
}
use std::cell::Cell;
thread_local! {
    static OBSERVED: Cell<bool> = const { Cell::new(false) };
    static PROGRESS_BACKDROP: Cell<Option<Backdrop>> = const { Cell::new(None) };
    static ACTION: Cell<u32> = const { Cell::new(0) };
    static DEFAULT_CANCEL: Cell<bool> = const { Cell::new(false) };
    static BODY_PRESENT: Cell<bool> = const { Cell::new(false) };
    static BUTTON_LAYOUT: Cell<bool> = const { Cell::new(false) };
    static SCROLLBAR_WORKS: Cell<bool> = const { Cell::new(false) };
    static CARD_SURFACE_UNIFIED: Cell<bool> = const { Cell::new(false) };
    static FIT: Cell<Option<(bool, bool, bool, i32, i32)>> = const { Cell::new(None) };
    static COMPACT_ALIGNMENT: Cell<bool> = const { Cell::new(false) };
    static CLIENT_FRAME: Cell<bool> = const { Cell::new(false) };
    pub(super) static PREVIEW_BODY_LIMIT: Cell<Option<i32>> = const { Cell::new(None) };
}
unsafe extern "system" fn inspect(_: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        let hwnd = GetActiveWindow();
        if GetDlgItem(hwnd, BODY).is_null() {
            return;
        }
        KillTimer(null_mut(), timer);
        DEFAULT_CANCEL.with(|value| value.set(GetFocus() == GetDlgItem(hwnd, IDCANCEL)));
        let bounds = |id| {
            let mut rect = RECT::default();
            GetWindowRect(GetDlgItem(hwnd, id), &raw mut rect);
            rect
        };
        let (copy, cancel, confirm) = (bounds(COPY), bounds(IDCANCEL), bounds(IDOK));
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        BUTTON_LAYOUT.with(|value| {
            value.set(
                copy.right <= cancel.left
                    && cancel.right <= confirm.left
                    && GetNextDlgTabItem(hwnd, GetDlgItem(hwnd, IDCANCEL), 0)
                        == GetDlgItem(hwnd, IDOK)
                    && [copy, cancel, confirm].iter().all(|rect| {
                        rect.top == copy.top
                            && rect.bottom - rect.top == (style::HEIGHT * scale).round() as i32
                    }),
            )
        });
        BODY_PRESENT.with(|value| value.set(GetWindowTextLengthW(GetDlgItem(hwnd, BODY)) > 1000));
        let edit = GetDlgItem(hwnd, BODY);
        let scrollbar = GetDlgItem(hwnd, BODY_SCROLLBAR);
        let mut bar_bounds = RECT::default();
        GetClientRect(scrollbar, &raw mut bar_bounds);
        let palette = Palette::for_theme(message_is_dark());
        let card_bgra = {
            let [b, g, r, _] = palette.card.to_le_bytes();
            [b, g, r, 255]
        };
        let (bw, bh, bar_pixels) = capture_window_dib(scrollbar, |dc, _| {
            SendMessageW(scrollbar, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        });
        let bar_sample = ((bh / 2) * bw * 4) as usize;
        let unified_gutter = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL == 0
            && bar_bounds.right == (Scrollbar::GUTTER * scale).round() as i32
            && !bar_pixels.is_empty()
            && bar_pixels[bar_sample..bar_sample + 4] == card_bgra
            && bar_pixels.chunks_exact(4).all(|px| px[3] == 255);
        CARD_SURFACE_UNIFIED.set(unified_gutter);
        let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
        SendMessageW(edit, WM_VSCROLL, SB_LINEDOWN as usize, 0);
        let down_one = first_line() == 1;
        SendMessageW(edit, WM_VSCROLL, SB_LINEUP as usize, 0);
        let up_one = first_line() == 0;
        SendMessageW(edit, WM_MOUSEWHEEL, usize::from(-120i16 as u16) << 16, 0);
        let after_wheel = first_line();
        let at = |y: i32| ((y as isize) << 16) | (bar_bounds.right / 2) as isize;
        SendMessageW(
            scrollbar,
            WM_LBUTTONDOWN,
            1,
            at((10.0 * scale).round() as i32),
        );
        SendMessageW(scrollbar, WM_MOUSEMOVE, 1, at(bar_bounds.bottom));
        SendMessageW(scrollbar, WM_LBUTTONUP, 0, at(bar_bounds.bottom));
        let after_drag = first_line();
        SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
        let before = first_line();
        SendMessageW(edit, WM_VSCROLL, SB_PAGEDOWN as usize, 0);
        let moved = first_line() > before;
        SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
        SCROLLBAR_WORKS.with(|value| {
            let visible = bar_bounds.right > bar_bounds.left && child_is_shown(scrollbar);
            let at_top = first_line() == 0;
            let works = visible && down_one && up_one && after_wheel > 0 && after_drag > after_wheel && moved && at_top;
            if !works {
                eprintln!("scrollbar visible={visible} down={down_one} up={up_one} wheel={after_wheel} drag={after_drag} page={moved} top={at_top}");
            }
            value.set(works);
        });
        OBSERVED.with(|value| value.set(true));
        match ACTION.with(Cell::get) {
            1 => {
                PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            }
            2 => {
                PostMessageW(GetFocus(), WM_KEYDOWN, VK_RETURN as usize, 0);
            }
            3 => {
                SetFocus(GetDlgItem(hwnd, BODY));
                PostMessageW(GetFocus(), WM_KEYDOWN, VK_RETURN as usize, 0);
            }
            _ => {
                PostMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            }
        }
    }
}
#[test]
#[ignore = "Interactive modal keyboard test; run alone on a Windows desktop"]
fn confirmation_defaults_to_cancel_and_preserves_long_text() {
    let prior_theme = THEME.load(Ordering::Relaxed);
    for action in 0..4 {
        set_message_theme(Some(action % 2 != 0));
        ACTION.with(|value| value.set(action));
        OBSERVED.with(|value| value.set(false));
        unsafe {
            assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect)), 0);
        }
        let text = "Long message C:\\文件\\workspace.db\r\n".repeat(100);
        assert_eq!(
            super::super::confirm_message(0, "Dialog regression", &text, MessageKind::Warning),
            action == 1
        );
        assert!(OBSERVED.with(Cell::get));
        assert!(DEFAULT_CANCEL.with(Cell::get));
        assert!(BODY_PRESENT.with(Cell::get));
        assert!(BUTTON_LAYOUT.with(Cell::get));
        assert!(SCROLLBAR_WORKS.with(Cell::get));
        assert!(CARD_SURFACE_UNIFIED.with(Cell::get));
    }
    THEME.store(prior_theme, Ordering::Relaxed);
}

unsafe extern "system" fn inspect_fit(_: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        let hwnd = GetActiveWindow();
        let edit = GetDlgItem(hwnd, BODY);
        if edit.is_null() {
            return;
        }
        KillTimer(null_mut(), timer);
        let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &raw mut bounds);
        let region = CreateRectRgn(0, 0, 0, 0);
        let mut corners = DWMWCP_DEFAULT;
        let rounded = !region.is_null()
            && GetWindowRgn(hwnd, region) == COMPLEXREGION
            && PtInRegion(region, 0, 0) == 0
            && PtInRegion(region, bounds.right / 2, 0) != 0
            && PtInRegion(region, bounds.right - 1, bounds.bottom / 2) != 0
            && PtInRegion(region, bounds.right / 2, bounds.bottom - 1) != 0;
        let system_rounding_disabled = DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw mut corners).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        ) < 0
            || corners == DWMWCP_DONOTROUND;
        let mut non_client = 0i32;
        let non_client_disabled = DwmGetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_ENABLED as u32,
            (&raw mut non_client).cast(),
            size_of::<i32>() as u32,
        ) < 0
            || non_client == 0;
        if !region.is_null() {
            DeleteObject(region);
        }
        let mut backdrop = DWMSBT_NONE;
        let supported = DwmGetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&raw mut backdrop).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        ) >= 0;
        let material_matches = !supported || backdrop == DWMSBT_NONE;
        let mut color = 0u32;
        let border_disabled = DwmGetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&raw mut color).cast(),
            size_of::<u32>() as u32,
        ) < 0
            || color == 0xffff_fffe;
        let scrolls = dialog.body_scrolls.get();
        let label = GetDlgItem(hwnd, BODY_LABEL);
        let label_visible = child_is_shown(label);
        let edit_visible = child_is_shown(edit);
        let button = GetDlgItem(hwnd, CLOSE);
        let mut close = RECT::default();
        let close_laid_out = GetWindowRect(button, &raw mut close) != 0;
        MapWindowPoints(null_mut(), hwnd, (&raw mut close).cast(), 2);
        let expected_close = dialog.close_bounds(bounds.right);
        let (close_width, close_height, pixels) = capture_window_dib(button, |dc, rect| {
            let item = DRAWITEMSTRUCT {
                CtlID: CLOSE as u32,
                itemState: ODS_DISABLED,
                hwndItem: button,
                hDC: dc,
                rcItem: rect,
                ..Default::default()
            };
            SendMessageW(
                hwnd,
                WM_DRAWITEM,
                CLOSE as usize,
                (&raw const item) as isize,
            );
        });
        let sample = |x, y| {
            let offset = ((y * close_width + x) * 4) as usize;
            &pixels[offset..offset + 4]
        };
        let close_follows_frame = close_width > 10
            && close_height > 10
            && sample(5, 0) != sample(5, 1)
            && sample(5, 1) == sample(5, 2)
            && sample(close_width - 1, close_height - 5)
                != sample(close_width - 2, close_height - 5)
            && sample(close_width - 2, close_height - 5)
                == sample(close_width - 3, close_height - 5);
        let close_laid_out = close_laid_out
            && close_follows_frame
            && [close.left, close.top, close.right, close.bottom]
                == [
                    expected_close.left,
                    expected_close.top,
                    expected_close.right,
                    expected_close.bottom,
                ];
        let custom_frame =
            GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == 0 && close_laid_out;
        let correct = rounded
            && system_rounding_disabled
            && non_client_disabled
            && material_matches
            && border_disabled
            && custom_frame
            && label_visible != scrolls
            && edit_visible == scrolls;
        if !correct {
            eprintln!(
                "frame rounded={rounded} material={material_matches} border={border_disabled} custom={custom_frame} scrolls={scrolls} label={label_visible} edit={edit_visible}"
            );
            eprintln!(
                "system rounding disabled={system_rounding_disabled}, non-client rendering disabled={non_client_disabled}"
            );
            eprintln!(
                "close bounds={:?} expected={:?} continuous border={close_follows_frame}",
                [close.left, close.top, close.right, close.bottom],
                [
                    expected_close.left,
                    expected_close.top,
                    expected_close.right,
                    expected_close.bottom
                ]
            );
        }
        CLIENT_FRAME.set(correct);
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let copy = !GetDlgItem(hwnd, COPY).is_null();
        let native_bar = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL != 0;
        let themed_bar = child_is_shown(GetDlgItem(hwnd, BODY_SCROLLBAR));
        let height = (bounds.bottom as f32 / scale).round() as i32;
        let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
        FIT.with(|value| value.set(Some((copy, native_bar, themed_bar, height, lines))));
        let client_bounds = |child| {
            let mut rect = RECT::default();
            GetWindowRect(child, &raw mut rect);
            MapWindowPoints(null_mut(), hwnd, (&raw mut rect).cast(), 2);
            rect
        };
        let heading = client_bounds(GetDlgItem(hwnd, HEADING));
        let confirm = client_bounds(GetDlgItem(hwnd, IDOK));
        COMPACT_ALIGNMENT.with(|value| {
            let divider_gap = dialog.px(20);
            let footer_pad = dialog.px(FOOTER_PADDING);
            if scrolls {
                let card = dialog.card_rect.get();
                value.set(
                    card.left == dialog.horizontal_padding()
                        && card.right == confirm.right
                        && card.top - heading.bottom == (16.0 * scale).round() as i32
                        && dialog.footer_top.get() - card.bottom == divider_gap
                        && confirm.top - dialog.footer_top.get() == footer_pad,
                );
            } else {
                let body = client_bounds(label);
                value.set(
                    heading.left == body.left
                        && heading.right == body.right
                        && body.right == confirm.right
                        && body.top - heading.bottom == (8.0 * scale).round() as i32
                        && dialog.footer_top.get() - body.bottom == divider_gap
                        && confirm.top - dialog.footer_top.get() == footer_pad,
                );
            }
        });
        PostMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
    }
}

#[test]
#[ignore = "Interactive native layout test; run alone on a Windows desktop"]
fn actions_fit_short_and_wrapped_text_and_scroll_only_on_overflow() {
    let prior_theme = THEME.load(Ordering::Relaxed);
    let short = "删除第 1 条规则（目标分组「开发」）？";
    let wrapped = format!(
        "Delete the rule for “{}”?",
        "Desktop workspace ".repeat(8).trim()
    );
    let long = "Long message C:\\文件\\workspace.db\r\n".repeat(100);
    let inspect = |body: &str, compact| {
        FIT.with(|value| value.set(None));
        CLIENT_FRAME.set(false);
        unsafe {
            assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect_fit)), 0);
        }
        let result = if compact {
            super::super::confirm_action(0, "删除规则", body, MessageKind::Warning, "删除")
        } else {
            super::super::confirm_message(0, "删除规则", body, MessageKind::Warning)
        };
        assert!(!result);
        assert!(
            CLIENT_FRAME.get(),
            "expected the selected material and client-painted frame"
        );
        if compact {
            assert!(COMPACT_ALIGNMENT.with(Cell::get));
        }
        FIT.with(Cell::get).expect("dialog must open")
    };
    for dark in [false, true] {
        set_message_theme(Some(dark));
        set_message_backdrop(if dark {
            BackdropKind::Acrylic
        } else {
            BackdropKind::Solid
        });
        let (copy, native, themed, standard_height, _) = inspect(short, false);
        assert!(copy && !native && !themed);
        let (copy, native, themed, compact_height, lines) = inspect(short, true);
        assert!(!copy && !native && !themed);
        assert_eq!(lines, 1);
        assert!(compact_height < standard_height);
        let (copy, native, themed, wrapped_height, lines) = inspect(&wrapped, true);
        assert!(!copy && !native && !themed);
        assert!(lines > 1 && wrapped_height > compact_height);
        let (copy, native, themed, height, _) = inspect(&long, true);
        assert!(!copy && !native && themed && height > wrapped_height);
    }
    THEME.store(prior_theme, Ordering::Relaxed);
    set_message_backdrop(BackdropKind::Mica);
}

#[derive(Clone, Copy)]
struct DialogPixels {
    corners: [u32; 4],
    blended_edge: bool,
    controls: [u32; 4],
    redirected_controls: bool,
    live_material: bool,
}

thread_local! {
    static CORNER_PIXELS: Cell<Option<DialogPixels>> = const { Cell::new(None) };
}

unsafe extern "system" fn inspect_corner_pixels(_: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        let hwnd = GetActiveWindow();
        if GetDlgItem(hwnd, CLOSE).is_null() {
            return;
        }
        KillTimer(null_mut(), timer);
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
        let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
        let mut bounds = RECT::default();
        GetWindowRect(hwnd, &raw mut bounds);
        let local = RECT {
            left: 0,
            top: 0,
            right: bounds.right - bounds.left,
            bottom: bounds.bottom - bounds.top,
        };
        let dc = GetDC(null_mut());
        let sample = |x, y| GetPixel(dc, bounds.left + x, bounds.top + y);
        let radius = style::WINDOW_RADIUS * dialog.scale.get();
        let cap = radius.ceil() as i32;
        let edge = (0..cap).any(|y| {
            (0..cap).any(|x| {
                let d = material::rounded_sdf(x as f32 + 0.5, y as f32 + 0.5, local, radius);
                // The mostly uncovered band should blend the dark rim with white.
                (0.0..0.35).contains(&d) && {
                    let [red, green, blue, _] = sample(x, y).to_le_bytes();
                    [blue, green, red]
                        .iter()
                        .all(|value| (110..245).contains(value))
                }
            })
        });
        let children = [HEADING, BODY, IDOK, IDCANCEL].map(|id| GetDlgItem(hwnd, id));
        let controls = children.map(|child| {
            let mut rect = RECT::default();
            if GetWindowRect(child, &raw mut rect) == 0 {
                return u32::MAX;
            }
            GetPixel(dc, rect.right - 8, (rect.top + rect.bottom) / 2)
        });
        CORNER_PIXELS.set(Some(DialogPixels {
            corners: [sample(-2, -2), sample(0, 0), sample(1, 1), sample(cap, cap)],
            blended_edge: edge,
            controls,
            redirected_controls: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
                & WS_EX_NOREDIRECTIONBITMAP
                == 0
                && children
                    .iter()
                    .all(|child| GetWindowLongW(*child, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0),
            live_material: dialog.live_backdrop.get(),
        }));
        ReleaseDC(null_mut(), dc);
        PostMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
    }
}

#[test]
#[ignore = "Samples dialog corners and native controls on the interactive desktop"]
fn dialog_corners_blend_with_the_desktop_without_an_opaque_square() {
    let _apartment = luciddesk_window::composition::ComApartment::enter();
    unsafe {
        let prior_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let work = work_area(null_mut());
        let class = windows_sys::w!("LucidDesk.DialogCornerTestBackground");
        let module = GetModuleHandleW(null());
        let brush = CreateSolidBrush(0xffffff);
        assert!(!brush.is_null());
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: module,
            hbrBackground: brush,
            lpszClassName: class,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&window_class), 0);
        let width = (work.right - work.left).min(1400);
        let height = (work.bottom - work.top).min(1000);
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            null(),
            WS_POPUP,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        assert!(!owner.is_null());
        ShowWindow(owner, SW_SHOW);
        UpdateWindow(owner);
        let prior_theme = THEME.load(Ordering::Relaxed);
        let settings = windows::UI::ViewManagement::UISettings::new().ok();
        let effects_enabled = backdrop::Backdrop::requested(BackdropKind::Acrylic)
            && luciddesk_window::materials::effects_enabled(settings.as_ref());
        let mut acrylic_sample = None;
        for (dark, backdrop) in [
            (false, BackdropKind::Mica),
            (true, BackdropKind::Solid),
            (false, BackdropKind::Solid),
            (true, BackdropKind::Acrylic),
            (true, BackdropKind::Mica),
            (true, BackdropKind::MicaAlt),
            (false, BackdropKind::LiquidGlass),
            (true, BackdropKind::LiquidGlass),
        ] {
            set_message_theme(Some(dark));
            set_message_backdrop(backdrop);
            CORNER_PIXELS.set(None);
            assert_ne!(SetTimer(null_mut(), 0, 350, Some(inspect_corner_pixels)), 0);
            assert!(!super::super::confirm_message(
                owner as isize,
                "Dialog corners",
                "Check the outside of the rounded frame.",
                MessageKind::Information,
            ));
            let pixels = CORNER_PIXELS.take().unwrap();
            let [background, corner, diagonal, interior] = pixels.corners;
            assert_eq!(background, 0xffffff, "white fixture for {backdrop:?}");
            assert_eq!(
                [corner, diagonal],
                [background; 2],
                "transparent corner for {backdrop:?}"
            );
            assert_ne!(interior, background, "dialog interior for {backdrop:?}");
            if backdrop == BackdropKind::Solid {
                assert_eq!(interior, if dark { 0x202020 } else { 0xf3f3f3 });
            }
            if dark {
                assert!(
                    pixels.blended_edge,
                    "intermediate alpha in the corner for {backdrop:?}"
                );
            }
            assert!(
                pixels.redirected_controls,
                "dialog and child HWNDs must use ordinary Win32 painting"
            );
            assert_eq!(
                pixels.live_material,
                effects_enabled && backdrop != BackdropKind::Solid,
                "unexpected live material state for {backdrop:?}, effects enabled={effects_enabled}"
            );
            assert!(
                pixels
                    .controls
                    .iter()
                    .all(|pixel| *pixel != 0 && *pixel != u32::MAX),
                "heading, body and buttons must paint without black boxes for {backdrop:?}: {:?}",
                pixels.controls
            );
            if backdrop == BackdropKind::Acrylic {
                acrylic_sample = Some(interior);
            }
        }
        if effects_enabled {
            const GCLP_HBRBACKGROUND: i32 = -10;
            let blue = CreateSolidBrush(0xff0000);
            assert!(!blue.is_null());
            SetClassLongPtrW(owner, GCLP_HBRBACKGROUND, blue as _);
            InvalidateRect(owner, null(), 1);
            UpdateWindow(owner);
            set_message_backdrop(BackdropKind::Acrylic);
            CORNER_PIXELS.set(None);
            assert_ne!(SetTimer(null_mut(), 0, 350, Some(inspect_corner_pixels)), 0);
            assert!(!super::super::confirm_message(
                owner as isize,
                "Acrylic backdrop",
                "The dialog samples the window behind it.",
                MessageKind::Information
            ));
            let other = CORNER_PIXELS.take().unwrap();
            assert_eq!(other.corners[0], 0xff0000, "blue fixture");
            assert_eq!(other.corners[1], 0xff0000, "transparent rounded corner");
            assert_ne!(
                Some(other.corners[3]),
                acrylic_sample,
                "acrylic must sample its backdrop"
            );
            SetClassLongPtrW(owner, GCLP_HBRBACKGROUND, brush as _);
            DeleteObject(blue);
        }
        THEME.store(prior_theme, Ordering::Relaxed);
        set_message_backdrop(BackdropKind::Mica);
        DestroyWindow(owner);
        UnregisterClassW(class, module);
        DeleteObject(brush);
        SetThreadDpiAwarenessContext(prior_dpi);
    }
}

fn notes_card_matches_theme(dialog: &Dialog<'_>) -> bool {
    let fill = dialog.details_card_fill();
    if (fill[3] < 1.0) != dialog.live_backdrop.get() {
        return false;
    }
    let background = dialog
        .liquid_glass_worst_content()
        .unwrap_or_else(|| material::opaque_surface(dialog.content_rgb()));
    let card = Dialog::pack_rgba(material::source_over(fill, background));
    let palette = dialog.card_palette();
    [dialog.body_ink_rgb(), palette.ink, palette.accent]
        .into_iter()
        .all(|ink| style::contrast_ratio(ink, card) >= 4.5)
}

#[test]
#[ignore = "Interactive release notes test; run alone on a Windows desktop"]
fn installed_release_notes_have_one_close_button_and_restore_the_owner() {
    unsafe extern "system" fn inspect_notes(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            let hwnd = GetActiveWindow();
            if GetDlgItem(hwnd, BODY).is_null() {
                return;
            }
            KillTimer(null_mut(), timer);
            let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
            OBSERVED.set(
                dialog.heading_icon().0 == style::HISTORY_ICON
                    && notes_card_matches_theme(dialog)
                    && dialog.label(0) == "Close"
                    && GetFocus() == GetDlgItem(hwnd, IDOK)
                    && GetDlgItem(hwnd, IDCANCEL).is_null()
                    && GetDlgItem(hwnd, COPY).is_null()
                    && !child_is_shown(GetDlgItem(hwnd, PROGRESS_STATUS))
                    && child_is_shown(GetDlgItem(hwnd, BODY_SCROLLBAR))
                    && KillTimer(hwnd, PROGRESS_TIMER) == 0
                    && IsWindowEnabled(GetWindow(hwnd, GW_OWNER)) == 0,
            );
            PostMessageW(hwnd, WM_COMMAND, ACTION.get() as usize, 0);
        }
    }

    unsafe {
        let owner = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            400,
            400,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!owner.is_null());
        for (command, backdrop) in [
            (IDOK, BackdropKind::Mica),
            (IDCANCEL, BackdropKind::LiquidGlass),
            (CLOSE, BackdropKind::LiquidGlass),
        ] {
            OBSERVED.set(false);
            ACTION.set(command.cast_unsigned());
            assert_ne!(SetTimer(null_mut(), 0, 150, Some(inspect_notes)), 0);
            assert!(super::super::show_release_notes(
                owner as isize,
                "What’s new",
                "LucidDesk v1.2.3",
                backdrop,
                (0..60)
                    .map(|i| ProgressDialogNote::Bullet(format!("Change {i}")))
                    .collect(),
                "Close",
            ));
            assert!(OBSERVED.get());
            assert_ne!(IsWindowEnabled(owner), 0);
        }
        DestroyWindow(owner);
    }
}

unsafe extern "system" fn inspect_progress(_: HWND, _: u32, timer: usize, _: u32) {
    const EM_LINEINDEX: u32 = 0x00bb;
    const EM_POSFROMCHAR: u32 = 0x00d6;
    const CFE_BOLD: u32 = 1;
    unsafe {
        let hwnd = GetActiveWindow();
        let status = GetDlgItem(hwnd, PROGRESS_STATUS);
        if status.is_null() {
            return;
        }
        KillTimer(null_mut(), timer);
        let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
        let progress = dialog.progress.as_ref().unwrap();
        let mut backdrop = DWMSBT_NONE;
        let backdrop_supported = DwmGetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&raw mut backdrop).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        ) >= 0;
        PROGRESS_BACKDROP.set(Some(dialog.backdrop));
        let material_matches = dialog.has_material()
            == !matches!(
                dialog.backdrop,
                Backdrop::Solid { .. } | Backdrop::Translucent { .. }
            )
            && (!backdrop_supported || backdrop == DWMSBT_NONE);
        let primary = GetDlgItem(hwnd, IDOK);
        let report = |id| {
            let mut text = [0u16; 64];
            let count = GetWindowTextW(id, text.as_mut_ptr(), text.len() as i32) as usize;
            String::from_utf16_lossy(&text[..count])
        };
        let edit = GetDlgItem(hwnd, BODY);
        let bar = GetDlgItem(hwnd, BODY_SCROLLBAR);
        let bullet = SendMessageW(edit, EM_LINEINDEX, 1, 0);
        let wrapped = SendMessageW(edit, EM_LINEINDEX, 2, 0);
        let char_position = |index| {
            let mut point = POINT::default();
            SendMessageW(edit, EM_POSFROMCHAR, (&raw mut point) as usize, index);
            point
        };
        let heading_format = notes::format_at(edit, 0);
        let bullet_format = notes::format_at(edit, (bullet + 2).max(0) as usize);
        SendMessageW(edit, EM_SETSEL, 0, 0);
        let (marker, text, continuation) = (
            char_position(bullet),
            char_position(bullet + 2),
            char_position(wrapped),
        );
        let notes_formatted = progress.rich_edit.get()
            && report(edit).starts_with("Release highlights {更新} \\ 🙂")
            && heading_format.effects & CFE_BOLD != 0
            && bullet_format.effects & CFE_BOLD == 0
            && heading_format.height > bullet_format.height
            && marker.x < text.x
            && continuation.x == text.x
            && continuation.y > text.y;
        let initial =
            report(primary) == "Download update" && child_is_shown(bar) && !child_is_shown(status);
        let child_bounds = |child| {
            let mut rect = RECT::default();
            GetWindowRect(child, &raw mut rect);
            MapWindowPoints(null_mut(), hwnd, (&raw mut rect).cast(), 2);
            (rect.left, rect.top, rect.right, rect.bottom)
        };
        let icon = dialog.heading_icon_bounds();
        let heading = child_bounds(GetDlgItem(hwnd, HEADING));
        let subtitle = child_bounds(GetDlgItem(hwnd, SUBTITLE));
        let shared_header = heading.0
            == dialog.horizontal_padding()
                + dialog.dip(HEADING_ICON_SIZE as f32 + HEADING_ICON_GAP)
            && heading.1 == dialog.heading_top()
            && icon.bottom - icon.top == dialog.px(HEADING_ICON_SIZE)
            && icon.top >= heading.1
            && subtitle.0 == heading.0
            && subtitle.1 > heading.3
            && dialog.heading_icon().0 == style::DOWNLOAD_ICON;
        let client_height = || {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &raw mut rect);
            rect.bottom
        };
        let initial_height = client_height();
        let initial_button_top = child_bounds(primary).1;
        let footer_compact =
            initial_button_top == dialog.footer_top.get() + dialog.px(FOOTER_PADDING);
        let mut bar_bounds = RECT::default();
        GetClientRect(bar, &raw mut bar_bounds);
        let scale = GetDpiForWindow(bar).max(96) as f32 / 96.0;
        let capture_dib = |target: HWND, msg: u32, lp: isize| {
            capture_window_dib(target, |dc, _| {
                SendMessageW(target, msg, dc as usize, lp);
            })
        };
        let palette = dialog.footer_palette();
        let control_matches = |target| {
            let bg = material::encode_bgra(dialog.details_card_surface());
            let (_, _, pixels) = capture_dib(target, WM_PRINTCLIENT, PRF_CLIENT as isize);
            let mut background = 0;
            let mut ink = false;
            let (pixels, _) = pixels.as_chunks::<4>();
            for &px in pixels {
                if px == bg {
                    background += 1;
                } else if px[3] < bg[3] || px[0].max(px[1]).max(px[2]) > px[3] {
                    return false;
                } else if px[3] == 255 {
                    ink = true;
                }
            }
            ink && background > pixels.len() / 2
        };
        let footer_bgra = material::encode_bgra(dialog.footer_surface());
        let gutter_is_themed = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL == 0
            && bar_bounds.right == (Scrollbar::GUTTER * scale).round() as i32
            && control_matches(bar);
        let surfaces_match = if dialog.has_material() {
            let edit_matches = control_matches(edit);
            let live = dialog.live_backdrop.replace(false);
            let fallback_matches =
                notes_card_matches_theme(dialog) && control_matches(edit) && control_matches(bar);
            dialog.live_backdrop.set(live);
            let (dw, dh, frame_pixels) = capture_dib(hwnd, WM_PRINTCLIENT, PRF_CLIENT as isize);
            let footer_y = (dialog.footer_top.get() + 4).min(dh - 1);
            let footer_idx = ((footer_y * dw + 4) * 4) as usize;
            let footer_transparent = frame_pixels[footer_idx..footer_idx + 4] == footer_bgra;
            edit_matches && fallback_matches && footer_transparent
        } else {
            true
        };
        let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
        let start = first_line();
        let cursor = GetCursor();
        SendMessageW(
            edit,
            WM_SETCURSOR,
            edit as usize,
            isize::try_from(HTCLIENT).unwrap(),
        );
        let reading_cursor = GetCursor() == LoadCursorW(null_mut(), IDC_ARROW);
        SetCursor(cursor);
        SendMessageW(edit, WM_LBUTTONDOWN, MK_LBUTTON, 0);
        SendMessageW(edit, WM_LBUTTONUP, 0, 0);
        SendMessageW(edit, WM_KEYDOWN, VK_NEXT as usize, 0);
        let page_scrolled = first_line() > start;
        SendMessageW(edit, WM_KEYDOWN, VK_HOME as usize, 0);
        let reading_works = reading_cursor && page_scrolled && first_line() == start;
        SendMessageW(edit, WM_MOUSEWHEEL, usize::from(-120i16 as u16) << 16, 0);
        let after_wheel = first_line();
        let at = |y: i32| ((y as isize) << 16) | (bar_bounds.right / 2) as isize;
        SendMessageW(bar, WM_LBUTTONDOWN, 1, at((10.0 * scale).round() as i32));
        SendMessageW(bar, WM_MOUSEMOVE, 1, at(bar_bounds.bottom));
        SendMessageW(bar, WM_LBUTTONUP, 0, at(bar_bounds.bottom));
        let scrolling_works = after_wheel > start
            && first_line() > after_wheel
            && (!dialog.has_material() || (control_matches(edit) && control_matches(bar)));
        let notes_layout = || {
            (
                child_bounds(edit),
                child_bounds(bar),
                first_line(),
                SendMessageW(edit, EM_GETLINECOUNT, 0, 0),
                SendMessageW(edit, EM_LINEINDEX, 1, 0),
            )
        };
        let initial_notes = notes_layout();
        RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
        SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        let now = Instant::now();
        progress_frame(hwnd, progress, now + Duration::from_millis(50));
        let partial_width = progress.track_reveal.get();
        let partial_fill = progress.fill_fraction.get();
        let animated = !animations_enabled()
            || (partial_width > 0.0
                && partial_width < 1.0
                && partial_fill > 0.0
                && partial_fill < 0.42);
        progress_frame(hwnd, progress, now + PROGRESS_BAR_DURATION);
        RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
        let downloading = child_is_shown(status)
            && IsWindowEnabled(primary) == 0
            && report(status) == "Downloading… 42%";
        let downloading_height = client_height();
        let downloading_button_top = child_bounds(primary).1;
        let footer_stable = downloading_button_top == initial_button_top
            && downloading_height == initial_height
            && child_bounds(status).2 < child_bounds(GetDlgItem(hwnd, IDCANCEL)).0;
        let notes_stable = initial_notes == notes_layout();
        let (sw, sh, download_pixels) = capture_dib(status, WM_PRINTCLIENT, PRF_CLIENT as isize);
        let track_y = sh - dialog.px(PROGRESS_TRACK_HEIGHT) / 2 - 1;
        let track_index = |percent| ((track_y * sw + sw * percent / 100) * 4) as usize;
        let lead = track_index(25);
        let tail = track_index(75);
        let [b, g, r, _] = palette.accent.to_le_bytes();
        let accent_bgra = [b, g, r, 255];
        let percent_drawn = download_pixels[lead..lead + 4] == accent_bgra
            && download_pixels[tail..tail + 4] != accent_bgra
            && download_pixels[tail..tail + 4] != footer_bgra;
        let label_height = sh - dialog.px(PROGRESS_TRACK_HEIGHT + PROGRESS_TRACK_GAP);
        let label_pixels = &download_pixels[..usize::try_from(sw * label_height * 4).unwrap()];
        let label_drawn = label_pixels
            .chunks_exact(sw as usize * 4)
            .all(|row| row[row.len() - 4..] == footer_bgra)
            && label_pixels.chunks_exact(4).any(|px| px != footer_bgra)
            && (dialog.has_material() || download_pixels.chunks_exact(4).all(|px| px[3] == 255));
        SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        SendMessageW(hwnd, WM_TIMER, PROGRESS_TIMER, 0);
        let ready = IsWindowEnabled(primary) != 0
            && report(primary) == "Install and restart"
            && dialog.heading_icon().0 == style::CHECK_MARK;
        let layout_stable = notes_stable
            && initial_notes == notes_layout()
            && downloading_height == client_height()
            && downloading_button_top == child_bounds(primary).1;
        let progress_matches = initial
            && gutter_is_themed
            && surfaces_match
            && notes_card_matches_theme(dialog)
            && scrolling_works
            && downloading
            && ready
            && percent_drawn
            && material_matches
            && footer_compact
            && footer_stable
            && label_drawn
            && layout_stable
            && notes_formatted
            && shared_header
            && animated
            && reading_works;
        if !progress_matches {
            eprintln!(
                "animated={animated}, reading={reading_works}, partial_width={partial_width}, partial_fill={partial_fill}"
            );
            eprintln!(
                "progress initial={initial} gutter={gutter_is_themed} surfaces={surfaces_match} scroll={scrolling_works} downloading={downloading} ready={ready} track={percent_drawn} material={material_matches} compact={footer_compact} stable_footer={footer_stable} label={label_drawn} stable={layout_stable} formatted={notes_formatted} header={shared_header}"
            );
        }
        OBSERVED.set(progress_matches);
        PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
    }
}

#[test]
#[ignore = "Interactive modal layout and command test; run alone on a Windows desktop"]
fn progress_dialog_updates_the_same_window_and_guards_disabled_actions() {
    let prior_theme = THEME.load(Ordering::Relaxed);
    for (dark, backdrop) in [
        (true, BackdropKind::Acrylic),
        (false, BackdropKind::Acrylic),
        (true, BackdropKind::Mica),
        (false, BackdropKind::Mica),
        (true, BackdropKind::MicaAlt),
        (false, BackdropKind::MicaAlt),
        (true, BackdropKind::LiquidGlass),
        (false, BackdropKind::LiquidGlass),
        (true, BackdropKind::Translucent),
        (false, BackdropKind::Translucent),
        (false, BackdropKind::Solid),
        (true, BackdropKind::Solid),
    ] {
        set_message_font(if dark { "苹方-简" } else { "Segoe UI" });
        set_message_theme(Some(dark));
        OBSERVED.with(|value| value.set(false));
        let mut phase = 0;
        let state = |phase| {
            ProgressDialogState {
            details: std::iter::once(ProgressDialogNote::Heading("Release highlights {更新} \\ 🙂".into()))
                .chain((0..50).map(|_| ProgressDialogNote::Bullet(
                    "Release notes with enough words to wrap in the notes card and verify the original line breaks. ".repeat(2),
                )))
                .collect(),
            status: match phase {
                1 => "Downloading… 42%",
                2 => "Verified and ready",
                _ => "",
            }.into(),
            status_tone: match phase {
                1 => ProgressStatusTone::Accent,
                2 => ProgressStatusTone::Success,
                _ => ProgressStatusTone::Neutral,
            },
            download_percent: match phase { 1 => Some(42), 2 => Some(100), _ => None },
            primary: if phase == 2 { "Install and restart" } else { "Download update" },
            cancel: if phase == 0 { "Later" } else { "Cancel" },
            primary_enabled: phase != 1,
            cancel_enabled: true,
        }
        };
        unsafe {
            assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect_progress)), 0);
        }
        assert!(super::super::show_progress_dialog(
            0,
            "LucidDesk v0.28.1",
            "Current version v0.28.0",
            backdrop,
            state(phase),
            |event| match event {
                ProgressDialogEvent::Primary if phase == 2 => {
                    phase = 3;
                    None
                }
                ProgressDialogEvent::Primary => {
                    assert_eq!(phase, 0);
                    phase = 1;
                    Some(state(phase))
                }
                ProgressDialogEvent::Poll => {
                    if phase == 1 {
                        phase = 2;
                    }
                    Some(state(phase))
                }
                ProgressDialogEvent::Cancel => None,
            },
        ));
        assert_eq!(phase, 3);
        assert_eq!(
            PROGRESS_BACKDROP.take(),
            Some(backdrop.window_backdrop(dark))
        );
        assert!(
            OBSERVED.with(Cell::get),
            "progress dialog for {backdrop:?}, dark={dark}"
        );
    }
    THEME.store(prior_theme, Ordering::Relaxed);
}
