//! Offscreen adapters and rendering regressions. All frames exercise the
//! live drawing path; only the readback target and upload budget differ.
use luciddesk_core::PanelTabStyle;

impl Renderer {
    pub(in crate::pane) fn pixels(
        &mut self, width: u32, height: u32, scale: f32, model: &GroupModel,
    ) -> Result<Vec<u8>> {
        if self.offscreen.as_ref().is_none_or(|(w, h, _)| (*w, *h) != (width, height)) {
            let device = crate::pane::native_graphics::gpu_device()?;
            self.offscreen = Some((width, height, canvas::Offscreen::new(&device, width, height)?));
        }
        let target = self.offscreen.as_ref().unwrap().2.target.clone();
        self.paint(&target, width, height, scale, model)?;
        self.offscreen.as_ref().unwrap().2.pixels()
    }

    pub(in crate::pane) fn paint_animated(
        &mut self, target: &ID2D1DeviceContext, width: u32, height: u32, scale: f32,
        model: &GroupModel, animate: bool, composition_clip: bool,
    ) -> Result<bool> {
        self.paint_window(target, width, height, scale, model, animate, composition_clip, None)
            .map(|(next, _)| !matches!(next, Redraw::Idle))
    }

    pub(in crate::pane) fn paint_window(
        &mut self, target: &ID2D1DeviceContext, width: u32, height: u32, scale: f32,
        model: &GroupModel, animate: bool, composition_clip: bool, dirty: Option<RECT>,
    ) -> Result<(Redraw, Option<RECT>)> {
        let paint = Paint { target, width, height, scale, model, animate, composition_clip };
        self.paint_to(paint, paint.viewport(), IMAGE_UPLOADS_PER_FRAME, dirty)
    }
}

#[test]
fn changing_the_title_weight_rebuilds_the_cached_layout() {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    };
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    for (bold, expected) in [(true, DWRITE_FONT_WEIGHT_SEMI_BOLD), (false, DWRITE_FONT_WEIGHT_NORMAL), (true, DWRITE_FONT_WEIGHT_SEMI_BOLD)] {
        let layout = renderer.header.layout_title(&renderer.formats, "Workspace", 200.0, 1.25, bold).unwrap();
        let mut weight = Default::default();
        unsafe { layout.raw().GetFontWeight(0, &raw mut weight, None).unwrap(); }
        assert_eq!(weight, expected);
    }
}

#[test]
fn title_ellipsis_stays_stable_when_width_jitters_at_last_character() {
    use crate::pane::test_support::single_line_trimmed;
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for text in ["新建分组", "Project 项目文件夹与资料", "tinyMediaManager"] {
            let mut boundary = None;
            for width in (8..=600).rev() {
                let title = renderer.header
                    .layout_title(&renderer.formats, text, (width as f32 + 0.01) / scale, scale, true)
                    .unwrap();
                if single_line_trimmed(title) {
                    boundary = Some(width);
                    break;
                }
            }
            let boundary = boundary.expect("title must cross its actual trimming boundary");
            for offset in [1, 0, 2, 1, 0, 1, 2, 0] {
                let title = renderer.header
                    .layout_title(&renderer.formats, text, ((boundary + offset) as f32 + 0.01) / scale, scale, true)
                    .unwrap();
                assert!(
                    single_line_trimmed(title),
                    "ellipsis toggled at scale {scale}, offset {offset}"
                );
            }
            let title = renderer.header
                .layout_title(&renderer.formats, text, (boundary as f32 + 4.01) / scale, scale, true)
                .unwrap();
            assert!(
                !single_line_trimmed(title),
                "full title must return when enough space is available"
            );
        }
    }
}

#[test]
fn title_trimming_does_not_reverse_while_shrinking() {
    use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for text in ["新建分组", "Project 项目文件夹与资料", "tinyMediaManager"] {
            let mut was_trimmed = false;
            let mut previous_end = u32::MAX;
            for width in (8..=600).rev() {
                let title = renderer.header
                    .layout_title(&renderer.formats, text, width as f32 / scale, scale, true)
                    .unwrap();
                let trimmed = crate::pane::test_support::single_line_trimmed(title);
                assert!(
                    !was_trimmed || trimmed,
                    "ellipsis reverted at {width}px, scale {scale}"
                );
                let mut hit = DWRITE_HIT_TEST_METRICS::default();
                let mut trailing = windows_core::BOOL::default();
                let mut inside = windows_core::BOOL::default();
                unsafe {
                    title.raw().HitTestPoint(
                        title.max_size().0 - 0.25,
                        HEADER / 2.0,
                        &raw mut trailing,
                        &raw mut inside,
                        &raw mut hit,
                    ).unwrap();
                }
                let end = hit.textPosition;
                assert!(
                    end <= previous_end,
                    "shrinking revealed characters at {width}px"
                );
                was_trimmed = trimmed;
                previous_end = end;
            }
            assert!(was_trimmed);
        }
    }
}
#[test]
fn list_view_columns_render_and_share_scrolled_hit_geometry() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    assert!(!model.header_button_enabled(2));
    assert!(!model.header_button_enabled(3));
    model.folder_navigation = [true, true];
    assert!(model.header_button_enabled(2));
    assert!(model.header_button_enabled(3));
    model.list_view = true;
    model.items[0].label = "项目进度报告.txt".into();
    model.items[0].details = super::super::ItemDetails {
        kind: "文本文档".into(),
        modified: "2026/09/12 16:30".into(),
        size: Some(1536),
        ..Default::default()
    };
    model.items = vec![model.items[0].clone(); 20];
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        model.scroll = 3;
        let grid = model.grid(480.0, 300.0);
        let (x, y) = model.cell(grid, 3);
        assert_eq!(grid.columns, 1);
        assert_eq!(model.hit(grid, x + 4.0, y + 10.0, scale), Some(3));
        assert_eq!(
            model.hit(grid, x + grid.cell_width - 4.0, y + 10.0, scale),
            Some(3)
        );
        assert_eq!(model.hit(grid, x + 20.0, y - 2.0, scale), None);
        assert_eq!(
            model.hit(grid, x + 20.0, y + grid.cell_height + 2.0, scale),
            Some(4)
        );
        let width = (480.0 * scale) as u32;
        let height = (300.0 * scale) as u32;
        let pixels = renderer.pixels(width, height, scale, &model).unwrap();
        let mut blank = model.clone();
        let bar = super::super::scrollbar::Bar::for_model(&model, 480.0, 300.0).unwrap();
        let mut hovered = model.clone();
        hovered.scrollbar.hovered = true;
        hovered.scrollbar.expansion = 1.0;
        let active = renderer.pixels(width, height, scale, &hovered).unwrap();
        assert!(((bar.top * scale) as u32..((bar.top + bar.height) * scale) as u32).any(|row| {
            ((bar.left * scale) as u32..((bar.left + super::super::scrollbar::Bar::WIDTH) * scale) as u32).any(|col| {
                let at = ((row * width + col) * 4) as usize;
                pixels[at..at + 4] != active[at..at + 4]
            })
        }), "scrollbar hover must be visible at scale {scale}");
        for item in &mut blank.items {
            item.label.clear();
            item.details = Default::default();
        }
        let empty = renderer.pixels(width, height, scale, &blank).unwrap();
        let columns = super::super::layout::list_columns(grid.cell_width);
        for column in 0..4 {
            let changed = (((y + 2.0) * scale) as u32
                ..((y + grid.cell_height - 2.0) * scale) as u32)
                .any(|row| {
                    (((x + columns[column]) * scale) as u32
                        ..((x + columns[column + 1] - 8.0) * scale) as u32)
                        .any(|col| {
                            let at = ((row * width + col) * 4) as usize;
                            pixels[at..at + 4] != empty[at..at + 4]
                        })
                });
            assert!(
                changed,
                "column {column} must contain rendered text at scale {scale}"
            );
        }
    }
}
#[test]
fn folder_list_highlight_leaves_space_before_the_icon_without_moving_it() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.folder = Some(r"C:\Documents".into());
    model.list_view = true;
    model.options.text_protection = false;
    let grid = model.grid(480., 240.);
    let (x, y) = model.cell(grid, 0);
    let name_left = model.list_columns(grid.cell_width)[0];
    assert_eq!(name_left - grid.icon_size, 10., "5 DIP on each side of the icon");
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let width = (480. * scale) as u32;
        let row = ((y + grid.cell_height * 0.5) * scale).round() as usize;
        let left = (x * scale).round() as usize;
        let icon = ((x + 5.) * scale).round() as usize;
        for (hover, selected) in [(false, false), (true, false), (false, true)] {
            model.hovered_item = hover.then_some(0);
            model.selection.clear();
            if selected { model.selection.insert(0); }
            let pixels = renderer.pixels(width, (240. * scale) as u32, scale, &model).unwrap();
            let alpha = |col| pixels[(row * width as usize + col) * 4 + 3];
            assert_eq!((left..=icon).find(|&col| alpha(col) == 255), Some(icon));
            assert_eq!(alpha(left + 1) > 0, hover || selected);
        }
    }
}

#[test]
fn portrait_thumbnails_center_in_list_rows_and_drag_previews() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.folder = Some(r"C:\Documents".into());
    model.list_view = true;
    model.options.text_protection = false;
    let icon = Arc::new(Pixels { width: 10, height: 20, data: vec![255; 800] });
    model.items[0].image = Some(icon.clone());
    let grid = model.grid(480., 240.);
    let (x, y) = model.cell(grid, 0);
    let column = model.list_columns(grid.cell_width)[0];
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let check = |pixels: &[u8], width: u32, x: f32, y: f32| {
            let px = |v: f32| (v * scale).round() as u32;
            let (cx, cy) = (x + column * 0.5, y + grid.cell_height * 0.5);
            // Exclude the column divider, neighboring text and their shadows.
            let radius = grid.icon_size * 0.5 + 1.;
            let span = |c: f32| px(c - radius)..px(c + radius);
            let (ix, iy) = crate::pane::test_support::ink_center(pixels, width, span(cx), span(cy));
            assert!((ix - cx * scale).abs() <= 0.5 && (iy - cy * scale).abs() <= 0.5,
                "{scale}x center ({cx}, {cy}) DIP rendered at ({ix}, {iy}) px");
        };
        let width = (480. * scale) as u32;
        let pixels = renderer.pixels(width, (240. * scale) as u32, scale, &model).unwrap();
        check(&pixels, width, x, y);
        let preview = super::super::drag_drop::image::list_item_pixels(
            &icon, "Test", grid, scale, column, model.options.text_shadow_style,
        ).unwrap();
        check(&preview.data, preview.width, 0., 0.);
    }
}

#[test]
fn folder_list_scroll_end_fills_the_viewport_and_clips_the_partial_row_below_the_header() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.folder = Some(r"C:\Documents".into());
    model.list_view = true;
    model.items = vec![model.items[0].clone(); 12];
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let width = (420.0 * scale) as u32;
        let height = (236.0 * scale) as u32;
        let grid = model.grid(420.0, 236.0);
        model.scroll = 0;
        let start = renderer.pixels(width, height, scale, &model).unwrap();
        model.scroll = grid.max_scroll(model.items.len());
        let end = renderer.pixels(width, height, scale, &model).unwrap();
        let header_bytes = ((grid.content_top * scale) as u32 * width * 4) as usize;
        assert_eq!(&start[..header_bytes], &end[..header_bytes]);
        let &(first, _, first_top) = renderer.viewport.visible_items.first().unwrap();
        assert_eq!(first, model.scroll - 1);
        assert!(first_top < grid.content_top && first_top + grid.cell_height > grid.content_top);
        let &(last, _, last_top) = renderer.viewport.visible_items.last().unwrap();
        assert_eq!(last, model.items.len() - 1);
        assert_eq!(last_top + grid.cell_height, 236.0 - super::super::layout::PADDING);
    }
}

#[test]
fn desktop_list_renders_full_width_names_and_row_drag_preview() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.list_view = true;
    model.items[0].label = "普通分组中较长的文件名称 — desktop document.txt".into();
    model.items = vec![model.items[0].clone(); 20];
    model.scroll = 3;
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let grid = model.grid(480.0, 300.0);
        let (x, y) = model.cell(grid, 3);
        assert_eq!(model.hit(grid, x + grid.cell_width - 2.0, y + 10.0, scale), Some(3));
        assert_eq!(model.hit(grid, x + 20.0, y - 2.0, scale), None);
        let pixels = renderer.pixels((480.0 * scale) as u32, (300.0 * scale) as u32, scale, &model).unwrap();
        let mut blank = model.clone();
        for item in &mut blank.items { item.label.clear(); }
        let empty = renderer.pixels((480.0 * scale) as u32, (300.0 * scale) as u32, scale, &blank).unwrap();
        assert_ne!(pixels, empty);
        let icon = assets::Pixels { width: 1, height: 1, data: vec![255; 4] };
        let preview = super::super::drag_drop::image::list_item_pixels(
            &icon,
            &model.items[0].label,
            grid,
            scale,
            model.list_columns(grid.cell_width)[0],
            model.options.text_shadow_style,
        ).unwrap();
        assert_eq!(preview.height, (grid.cell_height * scale).round() as u32);
        assert!(preview.data.chunks_exact(4).any(|p| p[3] > 0));
    }
}

#[test]
fn grid_scale_changes_icon_and_text_size_together() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let mut renderer = Renderer::new().unwrap();
    for dpi_scale in [1.0, 1.25, 1.5, 2.0] {
        let mut previous_text_height = 0.0;
        for percent in [50.0, 100.0, 150.0, 200.0] {
            model.options.grid_scale = percent;
            let grid = model.grid(600.0, 500.0);
            assert_eq!(grid.icon_size, model.icon_size * percent / 100.0);
            let (_, text_height) = super::super::label::layout_scaled(
                "Desktop", (grid.cell_width * dpi_scale).round() as u32,
                (96.0 * dpi_scale).round() as u32, 2, grid.text_scale,
            ).unwrap();
            assert!(text_height > previous_text_height, "glyph height must scale at {percent}%");
            previous_text_height = text_height;
            renderer.pixels((600.0 * dpi_scale) as u32, (500.0 * dpi_scale) as u32, dpi_scale, &model).unwrap();
            let icon = assets::Pixels { width: 1, height: 1, data: vec![255; 4] };
            let preview = super::super::drag_drop::image::item_pixels(
                &icon,
                "Desktop",
                grid,
                dpi_scale,
                model.options.text_shadow_style,
            ).unwrap();
            assert!(preview.height as f32 > grid.icon_size * dpi_scale);
        }
    }
}
use super::*;
use crate::pane::native_graphics::GpuDevice;

#[test]
fn icon_pixels_remain_sharp_at_fractional_dpi_and_invalidate_size_cache() {
    let _apartment = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let mut data = vec![0; 48 * 48 * 4];
    for y in 4..44usize {
        for x in 4..44usize {
            let value = if (x / 3 + y / 3) % 2 == 0 { 255 } else { 0 };
            data[(y * 48 + x) * 4..(y * 48 + x + 1) * 4]
                .copy_from_slice(&[value, value, value, 255]);
        }
    }
    model.items[0].image = Some(Arc::new(assets::Pixels {
        width: 48,
        height: 48,
        data,
    }));
    model.clear_selection();
    model.hovered_item = None;
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 2.0, 1.0] {
        let pixels = renderer.pixels(600, 420, scale, &model).unwrap();
        let grid = model.grid(600.0 / scale, 420.0 / scale);
        let (x, y) = model.cell(grid, 0);
        let size = (grid.icon_size * scale).round() as u32;
        let expected =
            crate::pane::scaled_icons::Scaler::default().resample(model.items[0].image.as_ref().unwrap(), size, size).unwrap();
        let left =
            ((x + (grid.cell_width - size as f32 / scale) / 2.0) * scale).round() as usize;
        let top =
            ((y + 2.0 + (grid.icon_size - size as f32 / scale) / 2.0) * scale).round() as usize;
        for iy in 0..size as usize {
            for ix in 0..size as usize {
                for c in 0..4 {
                    let actual = pixels[((top + iy) * 600 + left + ix) * 4 + c];
                    let expected = expected.data[(iy * size as usize + ix) * 4 + c];
                    assert!(
                        actual.abs_diff(expected) <= 1,
                        "icon was filtered a second time at DPI {scale}"
                    );
                }
            }
        }
    }
}

#[test]
fn canvas_flyout_retains_transparency_and_hover_after_resize() {
    let _apartment = crate::pane::test_support::apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let entries = [super::super::menu::entry(1, "返回上个文件夹", "", "Alt + ←")];
    for (width, height, scale) in [
        (240, 48, 1.0),
        (360, 72, 1.5),
        (480, 96, 2.0),
        (240, 48, 1.0),
    ] {
        let pixels = renderer
            .flyout_with_bar(width, height, scale, &entries, None, None, None, true, true)
            .unwrap();
        let selected = renderer
            .flyout_with_bar(
                width,
                height,
                scale,
                &entries,
                Some(0),
                None,
                None,
                true,
                true,
            )
            .unwrap();
        let at = (((12.0 * scale) as u32 * width + (12.0 * scale) as u32) * 4) as usize;
        assert_eq!(pixels[at + 3], 0);
        assert!(selected[at + 3] > 0 && selected[at + 3] < 255);
        let opaque = renderer
            .flyout_with_bar(
                width, height, scale, &entries, None, None, None, false, false,
            )
            .unwrap();
        assert_eq!(opaque[at + 3], 255);
        for (x, y) in [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)] {
            assert_eq!(opaque[((y * width + x) * 4 + 3) as usize], 0);
        }
    }
}

#[test]
fn flyout_shadow_is_local_to_glyphs_and_fades_on_both_themes() {
    use crate::pane::menu;
    let _sta = crate::pane::test_support::apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let mut parent = menu::entry(2, "视图", "", "");
    parent.children.push(menu::entry(3, "列表", "", ""));
    let rows = [
        menu::entry(1, "刷新", "\u{e72c}", "F5"),
        menu::entry(0, "", "", ""),
        parent,
    ];
    for scale in [1.0_f32, 1.5, 2.0] {
        let width = (240.0 * scale) as u32;
        let height = ((menu::row_top(&rows, rows.len()) + 4.0) * scale).ceil() as u32;
        let device = crate::pane::native_graphics::gpu_device().unwrap();
        let bitmap = canvas::Offscreen::new(&device, width, height).unwrap();
        let render = |dark, shadow: &mut FlyoutShadow| {
            renderer
                .paint(
                    &bitmap.target,
                    &FlyoutFrame {
                        layout: &renderer.measure(&rows, None, false),
                        size: (width, height),
                        rows: &rows,
                        highlights: &[],
                        action_bar: None,
                        action_highlights: &[],
                        metrics: menu::RowMetrics::new(&rows, None, false, scale),
                        native: true,
                        dark,
                        immersive: None,
                        glass: false,
                        composition_clip: false,
                    },
                    shadow,
                )
                .unwrap();
            bitmap.pixels().unwrap()
        };
        for style in [
            luciddesk_core::TextShadowStyle::Windows,
            luciddesk_core::TextShadowStyle::Soft,
        ] {
            let mut strong = FlyoutShadow::new(luciddesk_core::TextShadow::On, 0.6, style);
            for dark in [true, false] {
                let plain = render(dark, &mut FlyoutShadow::default());
                let half = render(dark, &mut FlyoutShadow::new(luciddesk_core::TextShadow::On, 0.3, style));
                let full = render(dark, &mut strong);
                assert!(full == render(dark, &mut strong), "cached shadow changed the frame");
                // Compare only the halo outside the original glyph coverage.
                let mut peaks = [0_u8; 4];
                for (i, pixel) in full.chunks_exact(4).enumerate() {
                    let x = (i % width as usize) as f32 / scale;
                    let y = (i / width as usize) as f32 / scale;
                    let start = i * 4;
                    let before = &plain[start..start + 4];
                    if (100.0..150.0).contains(&x)
                        || (menu::row_top(&rows, 1)..menu::row_top(&rows, 2)).contains(&y)
                    {
                        assert_eq!(pixel, before, "menu background or divider changed");
                    }
                    if before[3] != 0 || pixel[3] == 0 { continue; }
                    let alpha = pixel[3];
                    assert!(alpha <= 154 && (2 * u16::from(half[start + 3])).abs_diff(u16::from(alpha)) <= 2);
                    // Premultiplied black on white or white on black, opposite to the text.
                    let tone = if dark { 0 } else { alpha };
                    assert!(pixel[..3].iter().all(|v| v.abs_diff(tone) <= 1));
                    let region = if x < 33.0 { 0 } else if x < 100.0 { 1 }
                        else if y < menu::row_top(&rows, 1) { 2 } else { 3 };
                    peaks[region] = peaks[region].max(alpha);
                }
                let min_peak = if dark { 20 } else { 10 };
                assert!(peaks.iter().all(|&peak| peak > min_peak), "style={style:?} dark={dark} icon, text, shortcut, arrow: {peaks:?}");
            }
        }
    }
}

#[test]
fn win11_menu_font_fallbacks_center_in_the_image_slots() {
    use crate::pane::menu;
    let _sta = crate::pane::test_support::apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let bar = menu::ActionBar {
        bottom: false,
        buttons: vec![menu::ActionButton {
            id: 1, enabled: true, icon: menu::CLOSE_ICON, svg_icon: None,
            label: "Close".into(), shortcut: "",
        }],
    };
    let rows = [menu::entry(2, "Add", "+", ""), menu::entry(3, "Close", menu::CLOSE_ICON, "")];
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let metrics = menu::RowMetrics::new(&rows, Some(&bar), true, scale);
        let width = (216.0 * scale) as u32;
        let height = (metrics.menu_height * scale).ceil() as u32;
        let pixels = renderer.flyout_with_bar(
            width, height, scale, &rows, None, Some(&bar), None, true, true,
        ).unwrap();
        let check = |cx: f32, cy: f32| {
            let span = |c: f32| ((c - 10.) * scale).floor() as u32..((c + 10.) * scale).ceil() as u32;
            let (x, y) = crate::pane::test_support::ink_center(&pixels, width, span(cx), span(cy));
            assert!((x - cx * scale).abs() <= 0.5 && (y - cy * scale).abs() <= 0.5,
                "{scale}x center ({cx}, {cy}) DIP rendered at ({x}, {y}) px");
        };
        let action = menu::action_button_rect(&bar, 0, 216., metrics.menu_height);
        // The 16 DIP SVG starts 9 DIP below the top of the action button.
        check(action.x + action.width * 0.5, action.y + 17.);
        for (_, top) in metrics.positioned_rows(&rows, Some(&bar)) {
            check(24., top + metrics.height * 0.5);
        }
    }
}

#[test]
fn flyout_close_icon_uses_a_smaller_optical_size() {
    use crate::pane::menu;
    let _apartment = crate::pane::test_support::apartment();
    let renderer = FlyoutRenderer::new().unwrap();
    let rows = [
        menu::entry(201, "设置", "\u{e713}", ""),
        menu::entry(0, "", "", ""),
        menu::entry(202, "关闭搜索面板", menu::CLOSE_ICON, ""),
    ];
    for scale in [1.0_f32, 1.5, 2.0] {
        let width = (216.0 * scale) as u32;
        let height = (menu::row_top(&rows, rows.len()) * scale).ceil() as u32 + 8;
        let pixels = renderer
            .flyout_with_bar(width, height, scale, &rows, None, None, None, true, true)
            .unwrap();
        let icon_height = |row| {
            let top = (menu::row_top(&rows, row) * scale).ceil() as u32;
            let bottom = top + (menu::ROW_HEIGHT * scale).floor() as u32;
            (top..bottom)
                .filter(|y| {
                    ((12.0 * scale).ceil() as u32..(30.0 * scale).floor() as u32)
                        .any(|x| pixels[((y * width + x) * 4 + 3) as usize] > 127)
                })
                .count()
        };
        let (settings, close) = (icon_height(0), icon_height(2));
        assert!(
            close < settings && close * 4 >= settings * 3,
            "DPI {scale}: settings {settings}px, close {close}px",
        );
    }
}

use crate::pane::{Item, assets::Pixels};
use luciddesk_core::ShellIdentity;
use std::sync::Arc;

// Keep the process-wide DWM shadow setting stable across pixel comparisons.
static PANEL_SHADOW_RENDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn button_tabs_do_not_allocate_gradients_on_hover() {
    let _sta = crate::pane::test_support::apartment();
    for backdrop in [luciddesk_core::Backdrop::Acrylic, luciddesk_core::Backdrop::LiquidGlass] {
        check_tab_gradient_cache(backdrop);
    }
}

fn check_tab_gradient_cache(backdrop: luciddesk_core::Backdrop) {
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (520, 260);
    let bitmap = canvas::Offscreen::new(&device, w, h).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    let [one, two] = [1, 2].map(luciddesk_core::PanelId::new);
    model.tabs = vec![(one, "One".into()), (two, "Two".into())];
    model.active_tab = one;
    model.backdrop = backdrop;
    model.tab_style = PanelTabStyle::Button;

    // Hover only changes the translucent fill, including during the animation.
    renderer.paint(&bitmap.target, w, h, 1.0, &model).unwrap();
    let rest = renderer.frame_cache.borrow().gradient_count();
    model.hovered_tab = Some(one);
    renderer.paint(&bitmap.target, w, h, 1.0, &model).unwrap();
    let settled = renderer.frame_cache.borrow().gradient_count();
    assert_eq!(settled, rest);
    let start = Instant::now() - Duration::from_millis(40);
    renderer.header.tabs.sample(&one, false, false, true, start, true);
    model.hovered_tab = None;
    renderer.paint_animated(&bitmap.target, w, h, 1.0, &model, true, false).unwrap();
    assert_eq!(renderer.frame_cache.borrow().gradient_count(), settled);
}

#[test]
fn tab_underline_follows_the_active_caption_across_materials_and_themes() {
    use crate::pane::{acrylic::refraction::Sample, tabs};
    use luciddesk_core::{AdaptiveText, Backdrop, PanelId, PanelText, TextShadow};
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let [a, b] = [1, 2].map(PanelId::new);
    model.tabs = vec![(a, "游戏".into()), (b, "社交娱乐".into())];
    model.active_tab = b;
    model.tab_left_aligned = false;
    model.tab_style = PanelTabStyle::Tab;
    model.options.text = PanelText::Auto;
    model.options.text_protection = false;
    model.options.text_shadow = TextShadow::Off;
    model.items.clear();
    let mut renderer = Renderer::new().unwrap();
    let bounds = tabs::strip(&model, 464.0)[1].1;
    let x = ((bounds.x + bounds.width * 0.5) * 1.5) as usize;
    for material in [
        Backdrop::Acrylic.with_strength(0),
        Backdrop::Mica.with_strength(0),
        Backdrop::Solid { color: 0x0080_8080, opacity: 0.1 },
        Backdrop::LiquidGlass,
    ] {
        model.backdrop = material;
        let y = if material == Backdrop::LiquidGlass { 51 } else { 54 };
        for (mode, dark, edge, light) in [
            (AdaptiveText::Local, false, 500., true),
            (AdaptiveText::Local, true, 0., false),
            (AdaptiveText::Panel, false, 500., true),
            (AdaptiveText::Panel, true, 0., false),
        ] {
            model.dark = dark;
            model.options.adaptive_text = mode;
            renderer.ink.sync(Some(Sample::split_at(edge)));
            let pixels = renderer.pixels(696, 60, 1.5, &model).unwrap();
            let pixel = |x: usize, y: usize| &pixels[(y * 696 + x) * 4..][..4];
            let title = (18..40).flat_map(|j| (x - 30..x + 30).map(move |i| pixel(i, j)))
                .max_by_key(|p| p[3]).unwrap();
            assert!(title[3] > 200);
            assert_eq!(title[0] > 128, light);
            let mark = pixel(x, y);
            assert!(mark[3] > 165);
            assert_eq!(mark[0] > 128, light, "{material:?}, {mode:?}, dark={dark}, {mark:?}");
            assert_eq!(mark[..3], [mark[0]; 3]);
        }
    }
}

#[test]
fn tab_underline_uses_the_panel_accent_without_recoloring_titles_or_buttons() {
    use crate::pane::tabs;
    use luciddesk_core::{AccentColor, Backdrop, PanelId, PanelText, TextShadow};
    use luciddesk_window::control_style::{Palette, accent_color, set_accent_color};

    struct Restore(AccentColor);
    impl Drop for Restore {
        fn drop(&mut self) { set_accent_color(self.0); }
    }
    let _sta = crate::pane::test_support::apartment();
    let _restore = Restore(accent_color());
    let [first, active] = [1, 2].map(PanelId::new);
    let mut model = sample_model();
    model.items.clear();
    model.tabs = vec![(first, "游戏".into()), (active, "社交娱乐".into())];
    model.active_tab = active;
    model.options.text = PanelText::Auto;
    model.options.text_protection = false;
    model.options.text_shadow = TextShadow::Off;
    model.options.border = false;
    let mut renderer = Renderer::new().unwrap();
    for accent in [AccentColor::System, AccentColor::Custom(0xc2_39_b3), AccentColor::Custom(0x00_90_78)] {
        set_accent_color(accent);
        for (dark, backdrop, y) in [(true, Backdrop::LiquidGlass, 51), (false, Backdrop::Acrylic, 54)] {
            model.dark = dark;
            model.backdrop = backdrop;
            let [red, green, blue] = Palette::unpack_rgb(Palette::for_theme(dark).accent);
            for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
                model.tab_style = style;
                model.tab_underline_accent = false;
                let neutral = renderer.pixels(696, 60, 1.5, &model).unwrap();
                model.tab_underline_accent = true;
                let themed = renderer.pixels(696, 60, 1.5, &model).unwrap();
                if style == PanelTabStyle::Button {
                    assert!(neutral == themed, "button tabs must stay neutral");
                    continue;
                }
                let bounds = tabs::strip(&model, 464.0)[1].1;
                let x = ((bounds.x + bounds.width * 0.5) * 1.5) as usize;
                let at = (y * 696 + x) * 4;
                let pixel = &themed[at..at + 4];
                assert!(pixel[3] > 160);
                for (actual, channel) in pixel.iter().zip([blue, green, red]) {
                    let expected = (channel * f32::from(pixel[3])).round() as u8;
                    assert!(actual.abs_diff(expected) <= 1, "{accent:?}, {backdrop:?}, {pixel:?}");
                }
                assert!(neutral[..46 * 696 * 4] == themed[..46 * 696 * 4]);
                assert_eq!(neutral[at + 3], themed[at + 3]);
            }
        }
    }
}

#[test]
fn glass_tab_indicator_tracks_local_ink_and_buttons_keep_a_crystal_rim() {
    use crate::pane::{acrylic::refraction::Sample, tabs};
    use luciddesk_core::{AdaptiveText, Backdrop, PanelId, TextShadow};

    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let [a, b] = [1, 2].map(PanelId::new);
    model.tabs = vec![(a, "游戏".into()), (b, "社交娱乐".into())];
    model.active_tab = a;
    model.tab_left_aligned = false;
    model.backdrop = Backdrop::LiquidGlass;
    model.options.text_protection = false;
    model.options.text_shadow = TextShadow::Auto;
    model.options.adaptive_text = AdaptiveText::Local;
    model.items.clear();
    let mut renderer = Renderer::new().unwrap();
    for dark in [false, true] {
        model.dark = dark;
        model.tab_style = PanelTabStyle::Tab;
        let bounds = tabs::strip(&model, 464.0)[0].1;
        let center = ((bounds.x + bounds.width * 0.5) * 1.5) as usize;
        for (split, light) in [(500.0, true), (0.0, false), (500.0, true)] {
            renderer.ink.sync(Some(Sample::split_at(split)));
            let pixels = renderer.pixels(696, 60, 1.5, &model).unwrap();
            let i = (51 * 696 + center) * 4;
            let p = &pixels[i..i + 4];
            assert!(p[3] > 210);
            assert_eq!(p[0], if light { p[3] } else { 0 });
        }
        model.tab_style = PanelTabStyle::Button;
        let pixels = renderer.pixels(464, 40, 1.0, &model).unwrap();
        let sample = |y: usize| {
            let i = (y * 464 + 32) * 4;
            (pixels[i], pixels[i + 3])
        };
        let top_rim = sample(8);
        let body = sample(20);
        let bottom_rim = sample(31);
        assert!((32..60).contains(&body.1) && body.0 > 0 && body.0 < body.1, "body={body:?}");
        assert!(top_rim.1 > body.1 && top_rim.0 > body.0, "expected luminous top crystal rim: top={top_rim:?} body={body:?}");
        assert!(bottom_rim.1 > body.1, "expected defined lower rim: bottom={bottom_rim:?} body={body:?}");
        for y in 6..34 {
            if !(8..32).contains(&y) {
                assert_eq!(sample(y), (0, 0), "unexpected button bleed at y={y}");
            } else if (10..30).contains(&y) {
                assert_eq!(sample(y), body, "unexpected interior ripple at y={y}");
            }
            assert_eq!(tabs::hit(&model, 464.0, 32.0, y as f32 + 0.5), Some(a));
        }
    }
}

#[test]
fn tab_overlays_stay_neutral_outside_the_rename_field() {
    use crate::pane::{model::TitleEditing, tabs::drag::Lift};
    use luciddesk_core::{Backdrop, PanelId};

    let _sta = crate::pane::test_support::apartment();
    let [a, b, c] = [1, 2, 3].map(PanelId::new);
    let mut model = sample_model();
    model.items.clear();
    model.tabs = vec![(a, "Work".into()), (b, "Notes".into())];
    model.tab_left_aligned = false;
    model.active_tab = a;
    model.hovered_tab = Some(b);
    model.show_background = true;
    let mut renderer = Renderer::new().unwrap();
    for dark in [false, true] {
        model.dark = dark;
        for backdrop in [
            Backdrop::Mica, Backdrop::MicaAlt, Backdrop::Acrylic, Backdrop::LiquidGlass,
            Backdrop::Translucent { opacity: 0.5 },
            Backdrop::solid_default(!dark),
        ] {
            model.backdrop = backdrop;
            for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
                model.tab_style = style;
                // Read the transparent header layer before desktop composition.
                let check = |renderer: &mut Renderer, model: &GroupModel| {
                    let pixels = renderer.pixels(360, HEADER as u32, 1.0, model).unwrap();
                    let (pixels, _) = pixels.as_chunks::<4>();
                    assert!(pixels.iter().any(|p| p[3] > 150));
                    let field = model.title_editing.map(|editing| model.title_edit_bounds(360.0, editing.target));
                    for (index, pixel) in pixels.iter().enumerate() {
                        if let Some(rect) = field {
                            let (col, row) = ((index % 360) as f32, (index / 360) as f32);
                            if (rect.x.round()..(rect.x + rect.width).round()).contains(&col)
                                && (rect.y.round()..(rect.y + rect.height).round()).contains(&row)
                            {
                                continue;
                            }
                        }
                        assert!(
                            pixel[0].abs_diff(pixel[1]) <= 1 && pixel[2].abs_diff(pixel[1]) <= 1,
                            "unexpected color {pixel:?} for {style:?}, {backdrop:?}, dark={dark}"
                        );
                    }
                };
                check(&mut renderer, &model);
                renderer.lift_tab(Some(Lift::new(a, 0, 24.0)));
                check(&mut renderer, &model);
                renderer.lift_tab(None);
                model.title_editing = Some(TitleEditing { target: Some(a), invalid: false });
                check(&mut renderer, &model);
                model.title_editing = None;
                model.merge_preview.push((c, "More".into()));
                check(&mut renderer, &model);
                model.merge_preview.clear();
            }
        }
    }
}

#[test]
fn tab_drag_preserves_the_neighbor_outside_the_soft_edge() {
    use crate::pane::tabs::{self, drag::Lift};
    use luciddesk_core::{PanelId, TextShadow};

    let _sta = crate::pane::test_support::apartment();
    let [first, current, last] = [1, 2, 3].map(PanelId::new);
    let mut model = sample_model();
    model.items.clear();
    model.tabs = vec![(first, "A".into()), (current, "项目资料与归档".repeat(4)), (last, "C".into())];
    model.active_tab = current;
    model.options.text_shadow = TextShadow::Off;
    model.options.text_protection = false;
    let mut renderer = Renderer::new().unwrap();
    let (width, scale) = (480.0, 1.5);
    let px = |x: f32| (x * scale).round() as usize;
    let (w, h) = (px(width) as u32, px(HEADER) as u32);
    for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
        model.tab_style = style;
        for left in [false, true] {
            model.tab_left_aligned = left;
            let strip = tabs::strip(&model, width);
            let neighbor = strip[1].1;
            renderer.lift_tab(None);
            let rest = renderer.pixels(w, h, scale, &model).unwrap();
            for at in [0, 2] {
                let (id, held) = strip[at];
                // A partial overlap from either side, then a narrow tab crossing
                // the middle of a wider title before the neighbor has moved.
                let edge = if at == 0 {
                    neighbor.x + neighbor.width * 0.25 - held.width
                } else {
                    neighbor.x + neighbor.width * 0.75
                };
                for x in [edge, neighbor.x + (neighbor.width - held.width) * 0.5] {
                    renderer.lift_tab(Some(Lift::new(id, at, x - held.x)));
                    let dragged = renderer.pixels(w, h, scale, &model).unwrap();
                    let mut other = model.clone();
                    other.tabs[1].1 = "W".repeat(48);
                    other.active_tab = strip[2 - at].0;
                    let changed = renderer.pixels(w, h, scale, &other).unwrap();
                    // The surface leaves a 2 DIP gutter. Only the next 8 DIP
                    // may change, including the rounded end and faded glyphs.
                    let cover = px(x - 2.0)..px(x + held.width + 2.0);
                    let edge = cover.start.saturating_sub(px(8.0))..cover.end + px(8.0);
                    let mut faded_ink = false;
                    for y in 0..h as usize {
                        for col in px(neighbor.x)..px(neighbor.x + neighbor.width) {
                            let offset = (y * w as usize + col) * 4;
                            if edge.contains(&col) && !cover.contains(&col) {
                                let alpha = dragged[offset + 3];
                                let original = rest[offset + 3];
                                assert!(alpha <= original.saturating_add(1));
                                faded_ink |= original > 160 && alpha > 0 && alpha < original - 8;
                                continue;
                            }
                            let expected = if cover.contains(&col) { &changed } else { &rest };
                            assert_eq!(&dragged[offset..][..4], &expected[offset..][..4],
                                "{style:?}, left={left}, at={at}, cover={cover:?}, ({col},{y})");
                        }
                    }
                    if style == PanelTabStyle::Tab && left {
                        assert!(faded_ink, "missing fade at {cover:?}, dragging from {at}");
                    }
                }
            }
        }
    }
}

#[test]
fn tab_drag_rounds_the_exposed_button_and_dissolves_thin_slivers() {
    use crate::pane::tabs::{self, drag::Lift};
    use luciddesk_core::{PanelId, TextShadow};

    let _sta = crate::pane::test_support::apartment();
    let [held, active] = [1, 2].map(PanelId::new);
    let mut model = sample_model();
    model.items.clear();
    model.tabs = vec![(held, "社交娱乐".into()), (active, "游戏".into())];
    model.active_tab = active;
    model.tab_left_aligned = false;
    model.tab_style = PanelTabStyle::Button;
    model.options.text_shadow = TextShadow::Off;
    model.options.text_protection = false;
    model.options.border = false;
    let mut renderer = Renderer::new().unwrap();
    let width = 464.0;
    let strip = tabs::strip(&model, width);
    let right = |index: usize| strip[index].1.x + strip[index].1.width;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let px = |x: f32| (x * scale).round() as usize;
        let (w, h) = (px(width) as u32, px(HEADER) as u32);
        let mut sample = |remaining: f32| {
            let edge = right(1) - remaining;
            let dx = edge - 2.0 - right(0);
            renderer.lift_tab(Some(Lift::new(held, 1, dx)));
            let pixels = renderer.pixels(w, h, scale, &model).unwrap();
            let alpha = |x: usize, y: usize| pixels[(y * w as usize + x) * 4 + 3];
            let mid = px(HEADER * 0.5);
            let top = px(strip[1].1.y + 2.0);
            // A clear gap, a transparent corner, then the full side of the button.
            assert_eq!(alpha(px(edge) - 1, mid), 0);
            assert_eq!(alpha(px(edge), top), 0);
            if remaining > 24.0 {
                assert!(alpha(px(edge), mid) > 0);
                assert!(alpha(px(edge + 6.0), top) > 0);
            }
            alpha(px(edge + 5.0), mid)
        };
        let full = sample(152.0);
        let partial = sample(18.0);
        assert!(partial > 0 && partial < full);
        assert_eq!(sample(9.0), 0);
    }
}

#[test]
fn tab_strip_renders_at_supported_dpi_and_widths() {
    let _shadow = PANEL_SHADOW_RENDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.tabs = ["工作", "项目资料", "下载与归档"].into_iter().enumerate()
        .map(|(at, title)| (luciddesk_core::PanelId::new(at as u64 + 1), title.into())).collect();
    model.active_tab = luciddesk_core::PanelId::new(2);
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.5, 2.0] {
        for width in [260, 420, 800] {
            for dark in [false, true] {
                model.dark = dark;
                let w = (width as f32 * scale) as u32;
                let h = (300.0 * scale) as u32;
                let pixels = renderer.pixels(w, h, scale, &model).unwrap();
                assert_eq!(pixels.len(), (w * h * 4) as usize);
                if let Some((id, _)) = super::super::tabs::strip(&model, width as f32).into_iter().find(|(id, _)| *id != model.active_tab) {
                    let mut hovered = model.clone();
                    hovered.hovered_tab = Some(id);
                    let hover_pixels = renderer.pixels(w, h, scale, &hovered).unwrap();
                    assert_ne!(pixels, hover_pixels);
                    let body = ((HEADER * scale).ceil() as u32 * w * 4) as usize;
                    assert_eq!(&pixels[body..], &hover_pixels[body..], "tab hover must not change the material or pane body");
                }
                let mut title_changed = model.clone();
                title_changed.title = "这个旧标题不应绘制".into();
                assert_eq!(pixels, renderer.pixels(w, h, scale, &title_changed).unwrap());
                let mut blank = model.clone();
                for (_, title) in &mut blank.tabs { title.clear(); }
                assert_ne!(pixels, renderer.pixels(w, h, scale, &blank).unwrap());
            }
        }
    }
}

#[test]
fn placeholders_render_without_textures_then_yield_to_loaded_icons() {
    let _apartment = crate::pane::test_support::apartment();
    for dark in [false, true] {
        let mut model = sample_model();
        model.dark = dark;
        model.native_material = false;
        model.title = "Placeholder preview".into();
        let loaded = model.items[0].image.take();
        model.items[0].label = "Document".into();
        let mut folder = model.items[0].clone();
        folder.identity = ShellIdentity::Namespace { parsing_name: "test:folder".into() };
        folder.label = "Folder".into();
        folder.details.folder = true;
        model.items.push(folder);
        let mut renderer = Renderer::new().unwrap();
        for scale in [1.0, 1.5, 2.0] {
            renderer.pixels((320.0 * scale) as u32, (180.0 * scale) as u32, scale, &model).unwrap();
            assert!(renderer.viewport.images.is_empty(), "placeholders must not upload textures");
        }
        let placeholder = renderer.pixels(320, 180, 1.0, &model).unwrap();
        model.items[0].details.defer_placeholder = true;
        let pending_drop = renderer.pixels(320, 180, 1.0, &model).unwrap();
        assert_ne!(pending_drop, placeholder);
        assert!(renderer.viewport.images.is_empty());
        model.items[0].details.defer_placeholder = false;
        assert_eq!(renderer.pixels(320, 180, 1.0, &model).unwrap(), placeholder);
        model.items[0].details.defer_placeholder = true;
        model.items[0].image = loaded;
        assert_ne!(renderer.pixels(320, 180, 1.0, &model).unwrap(), pending_drop);
        assert_eq!(renderer.viewport.images.len(), 1);
    }
}

fn sample_model() -> GroupModel {
    GroupModel {
        monitor: None,
        focused: true,
        backdrop: luciddesk_core::Backdrop::Acrylic,
        native_material: true,
        presented_light: None,
        material_preview: None,
        items: vec![Item {
            details: Default::default(),
            identity: ShellIdentity::Namespace {
                parsing_name: "test:opaque-icon".into(),
            },
            label: "Test".into(),
            image: Some(Arc::new(Pixels {
                width: 16,
                height: 16,
                data: [80, 100, 200, 255].repeat(16 * 16),
            })),
        }],
        ..super::super::tests::test_model("透明度验证")
    }
}

#[test]
fn classic_menu_settles_previous_item_before_popup_then_resumes_animation() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (520, 260);
    let bitmap = canvas::Offscreen::new(&device, w, h).unwrap();
    let mut model = sample_model();
    model.options.text_protection = false;
    model.items.push(Item {
        identity: ShellIdentity::Namespace { parsing_name: "test:second".into() },
        ..model.items[0].clone()
    });
    for list in [false, true] {
        model.list_view = list;
        let mut renderer = Renderer::new().unwrap();
        let mut paint = |model: &GroupModel, animate| {
            renderer.paint_window(&bitmap.target, w, h, 1.0, model, animate, false, None).unwrap();
            bitmap.pixels().unwrap()
        };
        model.select_item(0, false, false);
        model.hovered_item = Some(0);
        let first = paint(&model, false);
        model.select_item(1, false, false);
        model.hovered_item = Some(1);
        let before_popup = crate::pane::shell_menu::with_settled_item_highlights(|| paint(&model, true));
        let settled = paint(&model, false);
        assert!(first != settled);
        assert!(before_popup == settled, "old highlight remained in list mode {list}");
        model.select_item(0, false, false);
        model.hovered_item = Some(0);
        assert!(paint(&model, true) == settled, "ordinary selection must still animate");
    }
}

#[test]
fn item_menu_keeps_selection_color_across_focus_changes_and_restores_inactive_color() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (520, 260);
    let bitmap = canvas::Offscreen::new(&device, w, h).unwrap();
    let mut model = sample_model();
    model.options.text_protection = false;
    model.items.push(Item {
        identity: ShellIdentity::Namespace { parsing_name: "test:second".into() },
        ..model.items[0].clone()
    });
    model.select_all();
    for list in [false, true] {
        model.list_view = list;
        let mut renderer = Renderer::new().unwrap();
        let mut paint = |focused, hover, menu| {
            model.focused = focused;
            model.hovered_item = hover;
            renderer.item_menu_active = menu;
            renderer.paint_window(&bitmap.target, w, h, 1.0, &model, false, false, None).unwrap();
            bitmap.pixels().unwrap()
        };
        let active = paint(true, None, false);
        let inactive = paint(false, None, false);
        assert!(active != inactive);
        assert!(paint(true, Some(0), false) != active);
        for (focus, hover) in [(true, Some(0)), (false, None), (true, Some(1)), (false, Some(1))] {
            assert!(paint(focus, hover, true) == active, "list={list} focus={focus} hover={hover:?}");
        }
        assert!(paint(false, None, false) == inactive);
    }
}

#[test]
fn item_redraw_matches_full_frames_at_fractional_dpi() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (777, 481);
    let bitmap = canvas::Offscreen::new(&device, w, h).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.options.text_protection = false;
    let template = model.items[0].clone();
    model.items = (0..120).map(|i| Item {
        identity: ShellIdentity::Namespace { parsing_name: format!("hover:{i}") },
        label: format!("Project {i} · 文件名测试"),
        ..template.clone()
    }).collect();
    model.selection.insert(1);
    for (list, scale, clipped, free) in [
        (false, 1.0, false, false), (false, 1.25, true, false),
        (true, 1.5, false, false), (true, 1.25, true, false),
        (false, 1.75, true, true),
    ] {
        model.list_view = list;
        model.free_layout = free;
        model.fixed_grid = free;
        if free {
            // Partially overlapping cells must keep their normal draw order.
            for (i, item) in model.items.iter_mut().enumerate() {
                item.details.free_position = Some(luciddesk_core::PointDip::new(
                    (i % 5) as f32 * 56.25, (i / 5) as f32 * 84.5,
                ));
            }
            model.items_revision += 1;
        }
        model.scroll = 0;
        model.hovered_item = None;
        let grid = model.grid(w as f32 / scale, h as f32 / scale);
        renderer.paint_window(&bitmap.target, w, h, scale, &model, false, clipped, None).unwrap();
        for hover in [Some(0), Some(1), Some(6), None] {
            let damage = Redraw::hover(&model, grid, scale, hover);
            let update = Redraw::Idle.update(*damage.region().unwrap(), w as i32, h as i32);
            model.hovered_item = hover;
            let (_, dirty) = renderer.paint_window(&bitmap.target, w, h, scale, &model, false, clipped, update).unwrap();
            assert!(dirty.is_some());
            let partial = bitmap.pixels().unwrap();
            renderer.paint_window(&bitmap.target, w, h, scale, &model, false, clipped, None).unwrap();
            let full = bitmap.pixels().unwrap();
            if let Some(i) = partial.iter().zip(&full).position(|(a, b)| a != b) {
                let p = i as u32 / 4;
                panic!("list={list} scale={scale} hover={hover:?} pixel=({}, {}) partial={} full={}",
                    p % w, p / w, partial[i], full[i]);
            }
        }
        model.hovered_item = Some(1);
        let (next, _) = renderer.paint_window(&bitmap.target, w, h, scale, &model, true, clipped, None).unwrap();
        let pending = *next.region().expect("only the hovered cell should animate");
        let (x, y) = model.cell(grid, 1);
        assert_eq!((pending.left, pending.top), ((x * scale).floor() as i32, (y * scale).floor() as i32));
        model.scroll = 1;
        let update = RECT { left: 12, top: 120, right: 140, bottom: 220 };
        let (_, dirty) = renderer.paint_window(&bitmap.target, w, h, scale, &model, false, clipped, Some(update)).unwrap();
        assert!(dirty.is_none(), "scrolling must invalidate the entire viewport");
    }
}

#[test]
fn folder_hidden_items_have_fainter_icons_placeholders_and_names() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.options.text_protection = false;
    let image = model.items[0].image.clone();
    let (width, height) = (420, 220);
    let ink = |pixels: &[u8], x: std::ops::Range<usize>, y: std::ops::Range<usize>| -> usize {
        y.flat_map(|row| x.clone().map(move |col| (row * width as usize + col) * 4 + 3))
            .map(|alpha| usize::from(pixels[alpha]))
            .sum()
    };
    for list in [false, true] {
        model.list_view = list;
        let grid = model.grid(width as f32, height as f32);
        let (x, y) = model.cell(grid, 0);
        let (icon_x, icon_y, text_x, text_y) = if list {
            let columns = super::super::layout::list_columns(grid.cell_width);
            (
                x + super::super::layout::LIST_ICON_INSET,
                y + (grid.cell_height - grid.icon_size) / 2.0,
                x + columns[0],
                y,
            )
        } else {
            (
                x + (grid.cell_width - grid.icon_size) / 2.0,
                y + grid.icon_top(),
                x,
                y + grid.icon_size + super::super::layout::LABEL_OFFSET,
            )
        };
        let icon_cols = icon_x as usize..(icon_x + grid.icon_size) as usize;
        let icon_rows = icon_y as usize..(icon_y + grid.icon_size) as usize;
        let name_cols = text_x as usize..(text_x + 80.0) as usize;
        let name_rows = text_y as usize..(text_y + if list { grid.cell_height } else { 24.0 }) as usize;
        for loaded in [false, true] {
            model.items[0].image = if loaded { image.clone() } else { None };
            model.items[0].details.hidden = false;
            let normal = renderer.pixels(width, height, 1.0, &model).unwrap();
            model.items[0].details.hidden = true;
            let hidden = renderer.pixels(width, height, 1.0, &model).unwrap();
            assert!(
                ink(&hidden, icon_cols.clone(), icon_rows.clone())
                    < ink(&normal, icon_cols.clone(), icon_rows.clone()),
                "icon opacity, list={list}, loaded={loaded}",
            );
            assert!(
                ink(&hidden, name_cols.clone(), name_rows.clone())
                    < ink(&normal, name_cols.clone(), name_rows.clone()),
                "text opacity, list={list}, loaded={loaded}",
            );
        }
    }
}

#[test]
fn pane_rim_is_one_pixel_and_even_across_stacked_edges() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.options.border = true;
    model.options.text_protection = false;
    for dark in [true, false] {
        model.dark = dark;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let w = (320.0 * scale) as usize;
            let h = (160.0 * scale) as usize;
            let pixels = renderer.pixels(w as u32, h as u32, scale, &model).unwrap();
            let pixel = |x: usize, y: usize| {
                let i = (y * w + x) * 4;
                &pixels[i..i + 4]
            };
            let (top, bottom) = if dark { (36, 23) } else { (33, 46) };
            for (edge, inside, alpha) in [(0, 1, top), (h - 1, h - 2, bottom)] {
                for x in [w / 8, w / 2, w * 7 / 8] {
                    let bgra = pixel(x, edge);
                    assert_eq!(bgra, pixel(w / 2, edge));
                    assert!(bgra[3].abs_diff(alpha) <= 1, "dark={dark} scale={scale} edge={edge} {bgra:?}");
                    assert_eq!(&bgra[..3], &[if dark { bgra[3] } else { 0 }; 3]);
                    assert_eq!(pixel(x, inside)[3], 0, "border must stay one physical pixel");
                }
            }
        }
    }
}

#[test]
fn pane_border_and_corners_can_be_disabled_independently() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.items.clear();
    model.title.clear();
    model.native_material = true;
    let bordered = renderer.pixels(320, 200, 1.0, &model).unwrap();
    model.options.border = false;
    let borderless = renderer.pixels(320, 200, 1.0, &model).unwrap();
    assert!(bordered[160 * 4 + 3] > borderless[160 * 4 + 3]);
    model.native_material = false;
    let rounded = renderer.pixels(320, 200, 1.0, &model).unwrap();
    model.options.corner_radius = 0.0;
    let square = renderer.pixels(320, 200, 1.0, &model).unwrap();
    let corner = (320 + 1) * 4 + 3;
    assert!(square[corner] > rounded[corner]);
}

#[test]
fn item_hit_stops_at_visible_highlight_across_dpi_and_scroll() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();

    model.items.push(sample_model().items.remove(0));
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for scroll in [0, 1] {
            model.scroll = scroll;
            for text in ["Termius", "A longer name that wraps onto two lines"] {
                model.items[scroll].label = text.into();
                let grid = model.grid(112.0, 250.0);
                let (x, y) = model.cell(grid, scroll);
                let label = super::super::label::raster(
                    text,
                    (grid.cell_width * scale).round() as u32,
                    (96.0 * scale).round() as u32,
                    2,
                )
                .unwrap();
                let bottom = y
                    + (grid.icon_size
                        + crate::pane::layout::LABEL_OFFSET
                        + 1.0
                        + label.text_height as f32 / scale)
                        .min(grid.cell_height - 2.0);
                let center = x + grid.cell_width / 2.0;
                assert_eq!(
                    model.hit(grid, center, bottom - 1.0 / scale, scale),
                    Some(scroll)
                );
                assert_eq!(model.hit(grid, center, bottom, scale), None);
                assert_eq!(
                    model.hit(grid, center, y + grid.cell_height - 1.0, scale),
                    None
                );
                assert_eq!(model.hit(grid, x - 1.0, y + 10.0, scale), None);
                assert_eq!(model.hit(grid, x + grid.cell_width, y + 10.0, scale), None);
            }
        }
    }
}

#[test]
fn light_and_dark_text_contrast_without_changing_icon_pixels() {
    let _apartment = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.native_material = false;
    let mut renderer = Renderer::new().unwrap();
    for dark in [true, false] {
        model.dark = dark;
        let pixels = renderer.pixels(400, 240, 1.0, &model).unwrap();
        let at = |x: usize, y: usize| &pixels[(y * 400 + x) * 4..][..4];
        assert_eq!(at(59, 78), [80, 100, 200, 255]);
        assert_eq!(at(380, 200)[0] < 128, dark);
        let ink_present = (5..32).any(|y| {
            (106..294).any(|x| {
                let p = at(x, y)[0];
                if dark { p > 180 } else { p < 100 }
            })
        });
        assert!(ink_present, "Title must contrast with its background");
    }
}

#[test]
fn transparent_panel_protection_preserves_icons_and_rounded_edges() {
    let _apartment = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.options.text_protection = true;
    model.backdrop = luciddesk_core::Backdrop::Solid {
        color: 0xffffff,
        opacity: 0.0,
    };
    let mut renderer = Renderer::new().unwrap();
    for mode in [
        luciddesk_core::PanelText::Light,
        luciddesk_core::PanelText::Dark,
    ] {
        model.options.text = mode;
        let pixels = renderer.pixels(400, 240, 1.0, &model).unwrap();
        let at = |x: usize, y: usize| &pixels[(y * 400 + x) * 4..][..4];
        assert_eq!(at(59, 78), [80, 100, 200, 255]);
        assert!(at(380, 200)[3] > 0 && at(380, 200)[3] < 255);
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(380, 200)[0] == 0, mode == luciddesk_core::PanelText::Light);
        model.options.text_protection = false;
        let unprotected = renderer.pixels(400, 240, 1.0, &model).unwrap();
        assert_eq!(unprotected[(200 * 400 + 380) * 4 + 3], 0);
        assert_eq!(
            &unprotected[(78 * 400 + 59) * 4..][..4],
            [80, 100, 200, 255]
        );
        model.options.text_protection = true;
    }
}

#[test]
fn background_alpha_does_not_dim_icons_at_multiple_scales() {
    let _apartment = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.5, 2.0] {
        let width = (400.0 * scale) as u32;
        let pixels = renderer
            .pixels(width, (240.0 * scale) as u32, scale, &model)
            .unwrap();
        let at = |x: f32, y: f32| -> &[u8] {
            let index = (((y * scale) as u32 * width + (x * scale) as u32) * 4) as usize;
            &pixels[index..index + 4]
        };
        assert_eq!(
            at(59.0, 78.0),
            [80, 100, 200, 255],
            "icon retains its original opaque colors"
        );
        assert!(
            at(380.0, 200.0)[3] == 0,
            "content leaves the native backdrop unobstructed"
        );
        assert_eq!(at(0.0, 0.0)[3], 0, "outside rounded corner is transparent");
        model.native_material = false;
        let fallback = renderer
            .pixels(width, (240.0 * scale) as u32, scale, &model)
            .unwrap();
        let background =
            (((200.0 * scale) as u32 * width + (380.0 * scale) as u32) * 4) as usize;
        assert_eq!(
            fallback[background + 3],
            255,
            "unsupported materials have an opaque fallback"
        );
        model.native_material = true;
    }
}

#[test]
fn viewport_layout_matches_full_measurement_across_sizes_and_scroll_positions() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let template = model.items[0].clone();
    for count in [1, 37, 257] {
        model.items = (0..count).map(|index| Item {
            label: ["short", "long filename with wrapping content", "项目文件名称与测试资料"][index % 3].into(),
            ..template.clone()
        }).collect();
        for percent in [50.0, 100.0, 200.0] {
            model.options.grid_scale = percent;
            for width in [180.0, 420.0] {
                for height in [44.0, 80.0, 240.0, 600.0] {
                    for scroll in [0, 2, count - 1] {
                        model.scroll = scroll;
                        let grid = model.grid(width, height);
                        let rows = model.row_contents(grid);
                        let available = height - super::super::layout::HEADER - super::super::layout::PADDING;
                        let old_visible = super::super::layout::fitting_rows(&rows[scroll.min(rows.len()-1)..], grid.cell_height, available);
                        let old_limit = (0..rows.len()).find(|start| super::super::layout::fitting_rows(&rows[*start..], grid.cell_height, available) >= rows.len()-start).unwrap_or(rows.len()-1);
                        assert_eq!(grid.visible_rows, old_visible);
                        assert_eq!(grid.scroll_limit, Some(old_limit));
                        let expected: Vec<_> = (0..count).filter(|index| {
                            let (_, y) = model.cell(grid, *index);
                            y + grid.cell_height > HEADER && y < height
                        }).collect();
                        let actual: Vec<_> = grid.visible_indices(scroll, HEADER, height, count).filter(|index| {
                            let (_, y) = model.cell(grid, *index);
                            y + grid.cell_height > HEADER && y < height
                        }).collect();
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }
}

#[test]
fn light_icon_selection_stays_distinct_from_hover_when_unfocused() {
    use luciddesk_core::{Backdrop, PanelText};
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.options.text_protection = false;
    let glass = Backdrop::LiquidGlass;
    let solid = Backdrop::Solid { color: 0x00f5_f6f8, opacity: 1.0 };
    for (material, dark, text, list) in [
        (solid, false, PanelText::Auto, false),
        (Backdrop::Acrylic, false, PanelText::Auto, false),
        (Backdrop::MicaAlt, false, PanelText::Auto, false),
        (glass, false, PanelText::Auto, false),
        (glass.with_strength(0), false, PanelText::Dark, false),
        (Backdrop::Acrylic, false, PanelText::Auto, true),
        (glass, false, PanelText::Auto, true),
        (glass, true, PanelText::Auto, false),
        (glass, true, PanelText::Dark, false),
        (solid, false, PanelText::Light, false),
    ] {
        model.backdrop = material;
        model.dark = dark;
        model.options.text = text;
        model.list_view = list;
        let light_text = super::super::theme::text_polarity(material, dark, text, true);
        let expected = super::super::theme::item_selection(
            material,
            dark,
            light_text,
            list,
            model.show_background && model.native_material,
        );
        for (scale, icons_only) in [(1.0, false), (1.5, true)] {
            model.icon_display.icon_only = icons_only && !list;
            let grid = model.grid(480.0 / scale, 240.0 / scale);
            let bounds = model.selection_bounds(grid, 0, scale);
            // Read the overlay away from the glyphs, before desktop composition.
            let x = bounds.x + if list { bounds.width * 0.75 } else { 8.0 };
            let y = bounds.y + 16.0;
            let at = ((y * scale) as usize * 480 + (x * scale) as usize) * 4;
            let mut prev_alpha = 0u8;
            for (focus, select, over, color) in [
                (true, false, true, expected.hover),
                (false, true, false, expected.inactive),
                (true, true, false, expected.selected),
                (true, true, true, expected.hot_selected),
            ] {
                model.focused = focus;
                model.hovered_item = over.then_some(0);
                model.selection.clear();
                if select { model.selection.insert(0); }
                let pixels = renderer.pixels(480, 240, scale, &model).unwrap();
                let alpha = (color.a * 255.0).round() as u8;
                let premul = (color.r * color.a * 255.0).round() as u8;
                let actual = &pixels[at..at + 4];
                assert!(
                    actual[0] == actual[1] && actual[1] == actual[2],
                    "selection must stay neutral: {actual:?} for {material:?}"
                );
                assert!(
                    actual[0].abs_diff(premul) <= 1 && actual[3].abs_diff(alpha) <= 1,
                    "{material:?}, dark={dark}, list={list}, scale={scale}, text={text:?}: got {actual:?}, expected [{premul}, {premul}, {premul}, {alpha}]"
                );
                assert!(
                    actual[3] > prev_alpha,
                    "state alpha must step up monotonically for {material:?}, dark={dark}, list={list}: {actual:?} vs prev {prev_alpha}"
                );
                prev_alpha = actual[3];
            }
        }
    }
}

#[test]
fn vector_selection_keeps_neutral_state_colors_through_resize_and_dpi_changes() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.list_view = true;
    let light_text = super::super::theme::text_polarity(
        model.backdrop,
        model.dark,
        model.options.text,
        model.native_material,
    );
    let expected_sel = super::super::theme::item_selection(
        model.backdrop,
        model.dark,
        light_text,
        true,
        model.show_background && model.native_material,
    );
    let device = GpuDevice::new_warp().unwrap();
    let mut renderer = Renderer::new().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 960, 480).unwrap();
    for (width, scale) in [(320, 1.0), (480, 1.25), (960, 2.0), (400, 1.0)] {
        let grid = model.grid(width as f32 / scale, 480.0 / scale);
        let bounds = model.selection_bounds(grid, 0, scale);
        let x = ((bounds.x + bounds.width * 0.75) * scale) as usize;
        let y = ((bounds.y + bounds.height * 0.5) * scale) as usize;
        let at = (y * 960 + x) * 4;
        let mut draw = |model: &GroupModel| {
            renderer.paint(&bitmap.target, width, 480, scale, model).unwrap();
            let pixel: [u8; 4] = bitmap.pixels().unwrap()[at..at + 4].try_into().unwrap();
            pixel
        };
        model.selection.clear();
        model.hovered_item = None;
        model.focused = false;
        let background = draw(&model);
        for (focused, selected, hovered, color) in [
            (false, false, true, expected_sel.hover),
            (false, true, false, expected_sel.inactive),
            (true, true, false, expected_sel.selected),
            (true, true, true, expected_sel.hot_selected),
        ] {
            model.focused = focused;
            model.hovered_item = hovered.then_some(0);
            if selected { model.selection.insert(0); }
            let actual = draw(&model);
            for (idx, (got, base)) in actual.into_iter().zip(background).enumerate() {
                let src = if idx == 3 { 255.0 } else { color.r * 255.0 };
                let expected = (f32::from(base) * (1.0 - color.a) + src * color.a).round() as u8;
                assert!(
                    got.abs_diff(expected) <= 1,
                    "width={width} scale={scale} ch={idx} a={}: {got} vs {expected}",
                    color.a
                );
            }
        }
        model.selection.clear();
        model.hovered_item = None;
        model.focused = false;
        assert_eq!(draw(&model), background);
    }
}

#[test]
fn same_size_upload_borrows_original_pixel_buffer() {
    let source = assets::Pixels { width: 32, height: 32, data: vec![255; 32 * 32 * 4] };
    let pixels = crate::pane::scaled_icons::Scaler::default().resample(&source, 32, 32).unwrap();
    assert!(std::ptr::eq(pixels.data.as_ptr(), source.data.as_ptr()));
}

#[test]
fn replacing_the_context_or_image_rebuilds_a_partial_frame() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let first = canvas::Offscreen::new(&device, 360, 240).unwrap();
    let second = canvas::Offscreen::new(&device, 360, 240).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    let draw = |renderer: &mut Renderer, surface: &canvas::Offscreen, model: &GroupModel| {
        let region = RECT { left: 280, top: 160, right: 320, bottom: 180 };
        renderer.paint_window(
            &surface.target, 360, 240, 1.0, model, false, false, Some(region),
        ).unwrap().1
    };
    assert!(draw(&mut renderer, &first, &model).is_none());
    assert!(draw(&mut renderer, &first, &model).is_some());
    assert_eq!(renderer.viewport.image_uploads, 1);
    assert!(draw(&mut renderer, &second, &model).is_none());
    assert_eq!(renderer.viewport.image_uploads, 2);
    let expected = first.pixels().unwrap();
    assert!(second.pixels().unwrap() == expected);

    let old = model.items[0].image.as_mut().unwrap();
    Arc::make_mut(old).data.fill(0);
    model.image_revision += 1;
    assert!(draw(&mut renderer, &second, &model).is_none());
    assert_eq!(renderer.viewport.image_uploads, 3);
    assert!(second.pixels().unwrap() != expected);

    renderer.release_device_resources();
    assert!(!renderer.frame_cache.borrow().matches_context(&second.target));
    assert!(renderer.viewport.images.is_empty());
    assert!(renderer.frame_scroll().is_none());
    assert!(draw(&mut renderer, &second, &model).is_none());
    assert_eq!(renderer.viewport.image_uploads, 4);
}

#[test]
fn appearance_updates_preserve_uploaded_icons_and_refresh_text() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 600, 400).unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.paint(&bitmap.target, 600, 400, 1.0, &model).unwrap();
    let original = bitmap.pixels().unwrap();
    let uploads = renderer.viewport.image_uploads;
    assert!(uploads > 0);
    let original_dark = model.dark;
    for dark in [!original_dark, original_dark] {
        model.dark = dark;
        assets::invalidate_font();
        renderer.paint(&bitmap.target, 600, 400, 1.0, &model).unwrap();
        assert_eq!(renderer.formats.key.size, assets::font_revision());
        assert_eq!(renderer.viewport.image_uploads, uploads, "appearance changes must reuse icon textures");
        if dark != original_dark {
            assert_ne!(bitmap.pixels().unwrap(), original, "theme colors must still update");
        } else {
            assert_eq!(bitmap.pixels().unwrap(), original);
        }
    }
}

#[test]
fn identical_visible_icons_share_one_gpu_upload_and_changed_pixels_replace_it() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let template = model.items[0].clone();
    model.items = (0..8).map(|index| Item {
        identity: ShellIdentity::Namespace { parsing_name: format!("shared:{index}") },
        ..template.clone()
    }).collect();
    let device = GpuDevice::new_warp().unwrap();
    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0, 1.5, 2.0] {
        let bitmap = canvas::Offscreen::new(&device, (600.0 * scale) as u32, (400.0 * scale) as u32).unwrap();
        renderer.paint(&bitmap.target, (600.0 * scale) as u32, (400.0 * scale) as u32, scale, &model).unwrap();
        assert_eq!(renderer.viewport.images.len(), 1, "shared pixels should upload only once");
    }
    let bitmap = canvas::Offscreen::new(&device, 600, 400).unwrap();
    Arc::make_mut(model.items[0].image.as_mut().unwrap()).data[0] ^= 1;
    renderer.paint(&bitmap.target, 600, 400, 1.0, &model).unwrap();
    assert_eq!(renderer.viewport.images.len(), 2);
    model.items.remove(0);
    renderer.paint(&bitmap.target, 600, 400, 1.0, &model).unwrap();
    assert_eq!(renderer.viewport.images.len(), 1);
}

#[test]
fn animated_jump_limits_uploads_and_hits_the_presented_row() {
    use crate::pane::scrollbar::Bar;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 600, 240).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.list_view = true;
    let template = model.items[0].clone();
    model.items = (0..200).map(|i| Item {
        identity: ShellIdentity::Namespace { parsing_name: format!("jump:{i}") },
        image: template.image.as_ref().map(|image| Arc::new((**image).clone())),
        ..template.clone()
    }).collect();
    let grid = model.grid(600.0, 240.0);
    let last = model.items.len() - 1;
    renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap();
    let page = renderer.viewport.visible_items.len();
    model.ensure_visible(grid, last, 1.0);
    assert!(renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap());
    assert_eq!(renderer.frame_scroll(), Some(0.0));
    assert_eq!(renderer.viewport.visible_items.len(), page);
    assert_eq!(renderer.viewport.image_uploads, page);

    // Sample deterministic intermediate frames, including the partial row at the end.
    let end = model.scroll as f32;
    for visual in [0.0, 71.25, end - 0.5, end] {
        let now = Instant::now();
        renderer.viewport.motion.sample(visual, now, false);
        let frame = renderer.viewport.sync(ViewportKey::new(600, 240, 1.0, &model), &model, now, true);
        let (grid, dy) = (frame.grid, frame.content_dy);
        assert_eq!(frame.scroll, visual);
        model.scrollbar.presented = renderer.frame_scroll();
        assert!(renderer.viewport.visible_items.len() <= page + 1);
        let bar = Bar::for_grid(&model, grid, 600.0, 240.0).unwrap();
        let drawn = Bar::for_grid_at(&model, grid, 600.0, 240.0, visual).unwrap();
        assert_eq!(bar.thumb_top, drawn.thumb_top);
        for &(index, x, y) in &renderer.viewport.visible_items {
            let top = (y + dy).max(grid.content_top);
            let bottom = (y + dy + grid.cell_height).min(234.0);
            if bottom <= top { continue; }
            let point = (x + 20.0, (top + bottom) * 0.5);
            assert_eq!(model.hit(grid, point.0, point.1, 1.0), Some(index));
            assert_eq!(model.drop_destination(grid, point.0, point.1, luciddesk_core::PointDip::new(0.0, 0.0)).0, index);
        }
    }
    renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, false, false).unwrap();
    let image = model.items[last].image.as_ref().unwrap();
    assert!(renderer.viewport.images.contains_key(&(Arc::as_ptr(image) as usize)));
    assert!(renderer.viewport.image_uploads <= 2 * page + 1);
}

#[test]
fn budgeted_icon_uploads_finish_when_scrolling_stops_and_refresh_replaced_pixels() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 720, 520).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    let template = model.items[0].clone();
    model.items = (0..200).map(|i| Item {
        identity: ShellIdentity::Namespace { parsing_name: format!("upload:{i}") },
        image: template.image.as_ref().map(|image| Arc::new((**image).clone())),
        ..template.clone()
    }).collect();

    let pending = renderer.paint_animated(&bitmap.target, 720, 520, 1.0, &model, false, false).unwrap();
    assert!(pending);
    assert_eq!(renderer.viewport.image_uploads, super::IMAGE_UPLOADS_PER_FRAME);
    model.scroll = 6;
    let (index, initial_uploads) = loop {
        let before = renderer.viewport.image_uploads;
        let pending = renderer.paint_animated(&bitmap.target, 720, 520, 1.0, &model, false, false).unwrap();
        assert!(renderer.viewport.image_uploads - before <= super::IMAGE_UPLOADS_PER_FRAME);
        if !pending {
            assert!(renderer.viewport.visible_items.iter().all(|(index, _, _)| {
                let image = model.items[*index].image.as_ref().unwrap();
                renderer.viewport.images.contains_key(&(Arc::as_ptr(image) as usize))
            }));
            break (renderer.viewport.visible_items[0].0, renderer.viewport.image_uploads);
        }
        assert!(renderer.viewport.image_uploads > before && renderer.viewport.image_uploads <= model.items.len());
    };
    let old = model.items[index].image.replace(Arc::new((**template.image.as_ref().unwrap()).clone())).unwrap();
    model.image_revision = model.image_revision.wrapping_add(1);
    assert!(!renderer.paint_animated(&bitmap.target, 720, 520, 1.0, &model, false, false).unwrap());
    assert!(!renderer.viewport.images.contains_key(&(Arc::as_ptr(&old) as usize)));
    assert_eq!(renderer.viewport.image_uploads, initial_uploads + 1);
}

#[test]
fn scrolling_releases_offscreen_icon_textures() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    let image = model.items[0].image.clone();
    model.items = (0..1000)
        .map(|index| Item {
            identity: ShellIdentity::Namespace {
                parsing_name: format!("test:icon-{index}"),
            },
            label: format!("Icon {index}"),
            image: image.as_ref().map(|image| Arc::new((**image).clone())),
            details: Default::default(),
        })
        .collect();
    let device = GpuDevice::new().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 400, 240).unwrap();
    let mut renderer = Renderer::new().unwrap();
    for row in (0..150).step_by(5) {
        model.scroll = row;
        renderer
            .paint(&bitmap.target, 400, 240, 1.0, &model)
            .unwrap();
        assert!(!renderer.viewport.images.is_empty());
        assert!(
            renderer.viewport.images.len() <= 32,
            "offscreen uploads accumulated: {}",
            renderer.viewport.images.len()
        );
    }
    model.scroll = 0;
    renderer
        .paint(&bitmap.target, 400, 240, 1.0, &model)
        .unwrap();
    assert!(
        renderer
            .viewport.images
            .contains_key(&(Arc::as_ptr(model.items[0].image.as_ref().unwrap()) as usize))
    );
}

fn horizontal_icon_fixture(free: bool, column: u32) -> GroupModel {
    let mut model = sample_model();
    model.fixed_grid = true;
    model.free_layout = free;
    model.items.truncate(1);
    model.items[0].details.grid_position = Some(luciddesk_core::GridPosition::new(column, 0));
    model.items[0].details.free_position = Some(luciddesk_core::PointDip::new(column as f32 * 100.0, 0.0));
    model
}

#[test]
fn horizontal_texture_lifecycle_preserves_pixels_and_bounds_uploads() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    for free in [false, true] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut model = horizontal_icon_fixture(free, 0);
            let mut tail = model.items[0].clone();
            tail.image = None;
            tail.details.grid_position = Some(luciddesk_core::GridPosition::new(20, 0));
            tail.details.free_position = Some(luciddesk_core::PointDip::new(2000.0, 0.0));
            model.items.push(tail);
            let cell = model.grid(240.0, 240.0).cell_width;
            let (width, height) = ((240.0 * scale) as u32, (240.0 * scale) as u32);
            let bitmap = canvas::Offscreen::new(&device, width, height).unwrap();
            let mut renderer = Renderer::new().unwrap();
            for x in [0.0, cell + 12.0, 0.0, cell + 12.0, 0.0] {
                model.scroll_x = x;
                renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
                assert_eq!(renderer.viewport.images.len(), 1);
                assert_eq!(renderer.viewport.image_uploads, 1, "edge round trips must reuse the same upload");
            }
            model.scroll_x = cell * 3.0;
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            assert!(renderer.viewport.images.is_empty(), "distant textures must be released");
            model.scroll_x = 0.0;
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            assert_eq!(renderer.viewport.image_uploads, 2);

            // Fresh renderer: an initially hidden icon must not upload until visible.
            let mut model = horizontal_icon_fixture(free, 8);
            let image = model.items[0].image.as_ref().unwrap();
            let key = Arc::as_ptr(image) as usize;
            let mut renderer = Renderer::new().unwrap();
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            let hidden = bitmap.pixels().unwrap();
            assert!(renderer.viewport.images.is_empty(), "offscreen icons must not be uploaded");
            assert_eq!(renderer.viewport.image_uploads, 0);
            let mut placeholder = model.clone();
            placeholder.items[0].image = None;
            let mut reference = Renderer::new().unwrap();
            reference.paint(&bitmap.target, width, height, scale, &placeholder).unwrap();
            assert_eq!(hidden, bitmap.pixels().unwrap(), "hidden image must not affect pixels");
            model.scroll_x = model.horizontal_max(240.0);
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            let visible = bitmap.pixels().unwrap();
            assert_eq!(renderer.viewport.image_uploads, 1, "entering the viewport uploads once");
            assert!(renderer.viewport.images.contains_key(&key));
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            assert_eq!(renderer.viewport.image_uploads, 1, "unchanged visible frame reuses texture");
            placeholder.scroll_x = model.scroll_x;
            reference.paint(&bitmap.target, width, height, scale, &placeholder).unwrap();
            assert_ne!(visible, bitmap.pixels().unwrap(), "loaded icon must appear after scrolling");
            model.scroll_x = 0.0;
            renderer.paint(&bitmap.target, width, height, scale, &model).unwrap();
            assert_eq!(renderer.viewport.image_uploads, 1);
            assert!(renderer.viewport.images.is_empty(), "leaving the viewport releases texture");
            assert_eq!(hidden, bitmap.pixels().unwrap(), "round-trip scrolling must restore the original frame");
        }
    }
}

#[test]
fn overlapping_icons_cannot_exceed_spare_cache_limit() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let mut model = sample_model();
    model.fixed_grid = true;
    model.free_layout = true;
    let template = model.items[0].clone();
    model.items = (0..200).map(|_| {
        let mut item = template.clone();
        item.image = template.image.as_ref().map(|image| Arc::new((**image).clone()));
        item.details.free_position = Some(luciddesk_core::PointDip::new(0.0, 0.0));
        item
    }).collect();
    // The same two textures also occur in the visible area. Exercise both
    // scan orders relative to their offscreen occurrences.
    let mut first = model.items[0].clone();
    let mut last = model.items[199].clone();
    let shared = [&first, &last].map(|item| Arc::as_ptr(item.image.as_ref().unwrap()) as usize);
    first.details.free_position = Some(luciddesk_core::PointDip::new(120.0, 0.0));
    last.details.free_position = first.details.free_position;
    model.items.insert(0, first);
    model.items.push(last);
    let mut tail = template.clone();
    tail.image = None;
    tail.details.free_position = Some(luciddesk_core::PointDip::new(2000.0, 0.0));
    model.items.push(tail);
    let bitmap = canvas::Offscreen::new(&device, 240, 240).unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.paint(&bitmap.target, 240, 240, 1.0, &model).unwrap();
    assert_eq!(renderer.viewport.images.len(), 200, "visible icons must not evict each other");
    model.scroll_x = model.grid(240.0, 240.0).cell_width + 12.0;
    renderer.paint(&bitmap.target, 240, 240, 1.0, &model).unwrap();
    assert!(shared.iter().all(|key| renderer.viewport.images.contains_key(key)));
    assert_eq!(renderer.viewport.images.len(), 64 + shared.len());
    assert_eq!(renderer.viewport.image_uploads, 200);
    let retained: std::collections::HashSet<_> = renderer.viewport.images.keys().copied().collect();
    renderer.paint(&bitmap.target, 240, 240, 1.0, &model).unwrap();
    assert_eq!(retained, renderer.viewport.images.keys().copied().collect(), "buffer selection must remain stable");
}

#[test]
fn horizontal_scroll_bounds_gpu_cache_for_wide_rows() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    for free in [false, true] {
        let mut model = sample_model();
        model.fixed_grid = true;
        model.free_layout = free;
        let template = model.items[0].clone();
        model.items = (0..1000).map(|index| {
            let mut item = template.clone();
            item.identity = ShellIdentity::Namespace { parsing_name: format!("wide:{index}") };
            item.image = template.image.as_ref().map(|image| Arc::new((**image).clone()));
            item.details.grid_position = Some(luciddesk_core::GridPosition::new(index, 0));
            item.details.free_position = Some(luciddesk_core::PointDip::new(index as f32 * 100.0, 0.0));
            item
        }).collect();
        let bitmap = canvas::Offscreen::new(&device, 240, 240).unwrap();
        let mut renderer = Renderer::new().unwrap();
        for x in [0.0, 50.0, 1000.0, 5000.0, 0.0] {
            model.scroll_x = x;
            let previous: std::collections::HashSet<_> = renderer.viewport.images.keys().copied().collect();
            let before = renderer.viewport.image_uploads;
            renderer.paint(&bitmap.target, 240, 240, 1.0, &model).unwrap();
            assert!(!renderer.viewport.images.is_empty());
            assert!(renderer.viewport.images.len() <= 6, "viewport plus one column on each side stays cached");
            assert!(renderer.viewport.image_uploads - before <= 4, "hidden columns must not upload");
            let grid = model.grid(240.0, 240.0);
            for (index, item) in model.items.iter().enumerate() {
                let (x, _) = model.cell(grid, index);
                let key = Arc::as_ptr(item.image.as_ref().unwrap()) as usize;
                let visible = x + grid.cell_width > 6.0 && x < 234.0;
                let buffered = previous.contains(&key) && x + grid.cell_width > 6.0 - grid.cell_width
                    && x < 234.0 + grid.cell_width;
                assert_eq!(renderer.viewport.images.contains_key(&key), visible || buffered,
                    "retain only visible or previously uploaded neighboring icons");
            }
        }
    }
}

#[test]
fn gpu_frames_preserve_colors_alpha_and_cached_images_across_resize() {
    let _apartment = crate::pane::test_support::apartment();
    let model = sample_model();
    // Exercise the actual swap-chain path, including buffer rotation and resize.
    // The test window stays hidden and never takes over Explorer.
    let window = windows_window::Window::new("LucidDesk GPU regression")
        .size(400, 240)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    {
        let mut surface = super::super::composition::Surface::new(
            windows::Win32::Foundation::HWND(window.hwnd().cast()),
        )
        .unwrap();
        let mut gpu = Renderer::new().unwrap();
        for (width, height) in [(400, 240), (400, 240), (500, 300), (400, 240)] {
            let target = surface.begin_frame(width, height).unwrap();
            gpu.paint(&target, width, height, 1.0, &model).unwrap();
            assert!(
                gpu.offscreen.is_none(),
                "live rendering has no CPU frame bitmap"
            );
            assert_eq!(gpu.viewport.images.len(), 1);
            let pixels = surface.readback().unwrap();
            let grid = model.grid(width as f32, height as f32);
            let (x, y) = model.cell(grid, 0);
            let at =
                (((y + 20.0) as u32 * width + (x + grid.cell_width / 2.0) as u32) * 4) as usize;
            assert_eq!(&pixels[at..at + 4], &[80, 100, 200, 255]);
            assert_eq!(
                pixels[((height - 20) * width * 4 + (width - 20) * 4 + 3) as usize],
                0
            );
            surface.end_frame().unwrap();
        }
        // A Shell item can keep its identity while its artwork changes, e.g.
        // the Recycle Bin. Verify replacement reaches the real GPU texture.
        let mut updated = sample_model();
        for color in [[25, 180, 70, 255], [80, 100, 200, 255]] {
            let mut items = updated.items.clone();
            let old = items[0].image.as_ref().unwrap();
            items[0].image = Some(Arc::new(assets::Pixels {
                width: old.width,
                height: old.height,
                data: color.repeat((old.width * old.height) as usize),
            }));
            updated.replace_items(items);
            let target = surface.begin_frame(400, 240).unwrap();
            gpu.paint(&target, 400, 240, 1.0, &updated).unwrap();
            let pixels = surface.readback().unwrap();
            let grid = updated.grid(400.0, 240.0);
            let (x, y) = updated.cell(grid, 0);
            let at =
                (((y + 20.0) as u32 * 400 + (x + grid.cell_width / 2.0) as u32) * 4) as usize;
            assert_eq!(&pixels[at..at + 4], &color);
            assert_eq!(gpu.viewport.images.len(), 1);
            surface.end_frame().unwrap();
        }
        // An inventory or another pane can still own the pixels after this
        // pane loses the item. Its GPU upload must nevertheless be released.
        let retained_source = updated.items[0].image.clone().unwrap();
        updated.items.clear();
        let target = surface.begin_frame(400, 240).unwrap();
        gpu.paint(&target, 400, 240, 1.0, &updated).unwrap();
        assert!(gpu.viewport.images.is_empty());
        assert!(!retained_source.data.is_empty());
        surface.end_frame().unwrap();
        // Alternate the test-only CPU upload path with native drawing to catch lingering buffer
        // references and context state that would make ResizeBuffers fail.
        for (width, height) in [(160, 120), (400, 240)] {
            assert!(surface.present(width, height, &[0; 4]).is_err());
            let pixels = [32, 64, 128, 128].repeat((width * height) as usize);
            surface.present(width, height, &pixels).unwrap();
            let target = surface.begin_frame(width, height).unwrap();
            gpu.paint(&target, width, height, 1.5, &model).unwrap();
            let pixels = surface.readback().unwrap();
            assert_eq!(pixels.len(), (width * height * 4) as usize);
            assert_eq!(
                pixels[((height - 1) * width * 4 + (width - 1) * 4 + 3) as usize],
                0
            );
            surface.end_frame().unwrap();
        }
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(window.hwnd().cast());
    }
}

#[test]
fn system_shadow_content_has_no_custom_corner_holes_or_duplicate_border() {
    let _shadow = PANEL_SHADOW_RENDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    use crate::pane::interface_flags::PANEL_SHADOW;
    let _sta = crate::pane::test_support::apartment();
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PANEL_SHADOW.save(&luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(), self.0).unwrap();
        }
    }
    let _restore = Restore(PANEL_SHADOW.get());
    let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.items.clear();
    model.title.clear();
    model.options.corner_radius = 24.0;
    model.native_material = false;
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let width = (320.0 * scale) as u32;
        let height = (200.0 * scale) as u32;
        model.options.border = true;
        PANEL_SHADOW.save(&store, false).unwrap();
        let rounded = renderer.pixels(width, height, scale, &model).unwrap();
        PANEL_SHADOW.save(&store, true).unwrap();
        let system = renderer.pixels(width, height, scale, &model).unwrap();
        let near_corner = ((width as f32 * (2.0 * scale).ceil() + (2.0 * scale).ceil()) as usize) * 4 + 3;
        model.options.border = false;
        let borderless = renderer.pixels(width, height, scale, &model).unwrap();
        if luciddesk_window::composition::windows_before_11() {
            assert_eq!(system[near_corner], 0);
            assert!(system == rounded, "Windows 10 must preserve the custom corner mask");
            assert!(system != borderless, "Windows 10 must draw its own border");
        } else {
            assert!(system[near_corner] > rounded[near_corner], "DWM must receive filled pixels beneath its own corner mask");
            assert!(system == borderless, "DWM alone draws the border in shadow mode");
        }
    }
    assert_eq!(model.options.corner_radius, 24.0);
    // Exercise text and icon pixels with the system rendering preference on.
    light_and_dark_text_contrast_without_changing_icon_pixels();
    background_alpha_does_not_dim_icons_at_multiple_scales();
    grid_scale_changes_icon_and_text_size_together();
}

#[test]
fn selection_uses_a_flat_fill_and_unselected_keyboard_focus_stays_visible() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.dark = false;
    model.native_material = false;
    model.clear_selection();
    model.hovered_item = None;
    model.focused = true;
    let mut renderer = Renderer::new().unwrap();
    for list_view in [false, true] {
        model.list_view = list_view;
        let baseline = renderer.pixels(360, 220, 1.0, &model).unwrap();
        let grid = model.grid(360.0, 220.0);
        let bounds = model.selection_bounds(grid, 0, 1.0);
        let edge = (((bounds.y + bounds.height * 0.5) as usize) * 360 + bounds.x as usize) * 4;
        let interior = edge + 8;

        let mut hovered = model.clone();
        hovered.hovered_item = Some(0);
        let hover_pixels = renderer.pixels(360, 220, 1.0, &hovered).unwrap();
        assert!(hover_pixels[interior] < baseline[interior], "hover should darken the fill");

        let mut selected = model.clone();
        selected.selection.insert(0);
        let selected_pixels = renderer.pixels(360, 220, 1.0, &selected).unwrap();
        assert!(selected_pixels[interior] < hover_pixels[interior], "selection should darken the fill further");
        assert_eq!(
            selected_pixels[edge..edge + 4], selected_pixels[interior..interior + 4],
            "selection must use the same fill at the edge and inside (list view: {list_view})",
        );

        selected.selected = Some(0);
        assert_eq!(renderer.pixels(360, 220, 1.0, &selected).unwrap(), selected_pixels);

        let mut focused_only = model.clone();
        focused_only.selected = Some(0);
        let focus_pixels = renderer.pixels(360, 220, 1.0, &focused_only).unwrap();
        assert_ne!(focus_pixels[edge..edge + 4], baseline[edge..edge + 4]);
        assert_eq!(focus_pixels[interior..interior + 4], baseline[interior..interior + 4]);
    }
}

#[test]
fn header_press_list_column_hover_and_tab_overflow_render_cleanly() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();

    // Header button pressed feedback differs from hover-only state.
    let mut model = sample_model();
    model.hovered_button = Some(0);
    let hover_btn = renderer.pixels(320, 200, 1.0, &model).unwrap();
    model.pressed_button = Some(0);
    let press_btn = renderer.pixels(320, 200, 1.0, &model).unwrap();
    assert_ne!(hover_btn, press_btn, "pressed header button must differ from hover state");

    // List header column hover highlights the column header band.
    let mut list_model = sample_model();
    list_model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    list_model.list_view = true;
    list_model.folder_sort = (3, true);
    let plain_header = renderer.pixels(420, 240, 1.0, &list_model).unwrap();
    list_model.hovered_column = Some(3);
    let hovered_header = renderer.pixels(420, 240, 1.0, &list_model).unwrap();
    assert_ne!(plain_header, hovered_header, "hovered list column header must highlight");

    // Overflowing tab strip reports overflow and renders indicators inside the header.
    let mut tab_model = sample_model();
    tab_model.tabs = (1..=8)
        .map(|i| (luciddesk_core::PanelId::new(i), format!("标签 {i}")))
        .collect();
    tab_model.active_tab = luciddesk_core::PanelId::new(4);
    assert_eq!(super::super::tabs::visible_strip(&tab_model, 260.0, tab_model.tab_left_aligned).overflow, (true, true));
    let pixels = renderer.pixels(260, 200, 1.0, &tab_model).unwrap();
    assert_eq!(pixels.len(), 260 * 200 * 4);
}

#[test]
fn panel_shadow_follows_material_threshold_without_tinting_the_panel() {
    use luciddesk_core::{Backdrop, TextShadow};
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.dark = true;
    model.show_background = true;
    model.options.text = luciddesk_core::PanelText::Auto;
    let mut renderer = Renderer::new().unwrap();
    for (material, auto) in [
        (Backdrop::Mica.with_strength(19), true),
        (Backdrop::Mica.with_strength(20), true),
        (Backdrop::Mica.with_strength(32), false),
        (Backdrop::Acrylic.with_strength(0), true),
        (Backdrop::Acrylic.with_strength(20), true),
        (Backdrop::Acrylic.with_strength(36), false),
        (Backdrop::MicaAlt, false),
        (Backdrop::Solid { color: 0xffffff, opacity: 0.1 }, false),
        (Backdrop::Solid { color: 0x202020, opacity: 0.1 }, true),
        (Backdrop::LiquidGlass, true),
        (Backdrop::Solid { color: 0xffffff, opacity: 0.5 }, false),
    ] {
        model.backdrop = material;
        for list in [false, true] {
            model.list_view = list;
            let mut render = |mode| {
                model.options.text_shadow = mode;
                renderer.pixels(400, 240, 1.0, &model).unwrap()
            };
            let off = render(TextShadow::Off);
            let automatic = render(TextShadow::Auto);
            let on = render(TextShadow::On);
            assert_eq!(automatic != off, auto, "{material:?}");
            let header = (HEADER as usize) * 400 * 4;
            assert!(on[..header] != off[..header], "title shadow");
            assert!(on[header..] != off[header..], "content shadow");
            assert_eq!(on[(200 * 400 + 380) * 4 + 3], 0);
            if !list {
                assert_eq!(&on[(78 * 400 + 59) * 4..][..4], [80, 100, 200, 255]);
            }
        }
    }
}

#[test]
fn auto_shadow_leaves_dark_glass_text_clean_even_without_a_wallpaper_sample() {
    use luciddesk_core::{Backdrop, PanelText, TextShadow};
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.show_background = true;
    model.backdrop = Backdrop::LiquidGlass;
    for (dark, text) in [(false, PanelText::Auto), (true, PanelText::Dark)] {
        model.dark = dark;
        model.options.text = text;
        let mut render = |mode| {
            model.options.text_shadow = mode;
            renderer.pixels(400, 240, 1.0, &model).unwrap()
        };
        let off = render(TextShadow::Off);
        assert!(render(TextShadow::Auto) == off);
        assert!(render(TextShadow::On) != off);
    }
}

#[test]
fn uniform_ink_updates_chrome_and_reverts_when_the_wallpaper_disappears() {
    use crate::pane::acrylic::refraction::Sample;
    use luciddesk_core::{AdaptiveText, Backdrop, PanelText};
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.dark = true;
    model.backdrop = Backdrop::LiquidGlass;
    model.options.text_protection = false;
    model.options.text = PanelText::Auto;
    model.options.adaptive_text = AdaptiveText::Panel;
    let mut renderer = Renderer::new().unwrap();
    for (value, expected) in [(Some(255), false), (Some(0), true), (Some(255), false), (None, true)] {
        let sample = value.map(|v| Sample::uniform([v; 3]).through(model.backdrop, model.dark));
        assert!(renderer.ink.sync(sample));
        assert!(matches!(renderer.ink_redraw(), Redraw::Full));
        renderer.pixels(400, 240, 1., &model).unwrap();
        assert_eq!(renderer.frame_light, Some(expected));
    }
}

#[test]
fn switching_to_auto_shadow_matches_a_fresh_panel_on_static_wallpaper() {
    use crate::pane::acrylic::refraction::Sample;
    use luciddesk_core::{AdaptiveText, Backdrop, TextShadow};

    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.items.clear();
    model.backdrop = Backdrop::LiquidGlass;
    model.dark = true;
    model.options.adaptive_text = AdaptiveText::Panel;
    model.options.text_protection = false;
    // The panel uses white ink, but the right-hand buttons are over a bright strip.
    let sample = Sample::split_at(300.).through(model.backdrop, model.dark);
    let mut draw = |renderer: &mut Renderer, mode| {
        model.options.text_shadow = mode;
        renderer.ink.sync(Some(sample.clone()));
        renderer.pixels(400, 240, 1., &model).unwrap()
    };
    let expected = draw(&mut Renderer::new().unwrap(), TextShadow::Auto);
    for mode in [TextShadow::Off, TextShadow::On] {
        let mut renderer = Renderer::new().unwrap();
        assert!(draw(&mut renderer, mode) != expected);
        assert!(draw(&mut renderer, TextShadow::Auto) == expected, "switching from {mode:?}");
    }
}

#[test]
fn live_ink_reuses_content_and_rebuilds_after_resize_or_source_loss() {
    use crate::pane::{acrylic::refraction::Sample, composition::Surface};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Text composition regression")
        .size(480, 252)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_pane(hwnd).unwrap();
    surface.auto_ink = true;
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    // A panel-wide polarity change also invalidates chrome. Exercise the
    // isolated text-layer path with a moving local boundary here.
    model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
    let mut draw = |renderer: &mut Renderer, model: &GroupModel, width, sample, partial| {
        renderer.ink.sync(Some(sample));
        let target = surface.begin_frame(width, 252).unwrap();
        let update = if partial { renderer.ink_redraw().region().copied() } else { None };
        let previous = if partial { Redraw::Idle } else { Redraw::Full };
        let paint = Paint {
            target: &target, width, height: 252, scale: 1.0, model,
            animate: false, composition_clip: surface.has_composition_clip(),
        };
        renderer.paint_surface(&mut surface, paint, false, previous, update).unwrap()
    };
    let (_, accepted) = draw(&mut renderer, &model, 480, Sample::live_split_at(500.), false);
    if !accepted || renderer.text_scene.is_none() {
        // A split composition tree or busy queue must still have a single-pass path.
        draw(&mut renderer, &model, 480, Sample::split_at(20.), false);
        assert!(renderer.text_scene.is_none());
        return;
    }
    draw(&mut renderer, &model, 480, Sample::live_split_at(230.), true);
    assert_eq!(renderer.layer_only_frames, 1);
    // A late image arrival must not be hidden by a smaller ink-only update.
    let uploaded = renderer.viewport.image_uploads;
    Arc::make_mut(model.items[0].image.as_mut().unwrap()).data.fill(0);
    model.image_revision += 1;
    draw(&mut renderer, &model, 480, Sample::live_split_at(10.), true);
    assert_eq!(renderer.layer_only_frames, 1);
    assert_eq!(renderer.viewport.image_uploads, uploaded + 1);
    draw(&mut renderer, &model, 560, Sample::live_split_at(320.), true);
    assert_eq!(renderer.layer_only_frames, 1);
    draw(&mut renderer, &model, 560, Sample::split_at(0.), true);
    assert!(renderer.text_scene.is_none());
}

#[test]
fn wallpaper_regions_match_full_frames_at_fractional_dpi() {
    check_wallpaper_regions(false, false);
}

#[test]
fn retained_text_over_unchanged_content_matches_full_frames() {
    check_wallpaper_regions(true, false);
}

#[test]
fn gpu_shadow_tracks_ink_at_fractional_dpi() {
    check_wallpaper_regions(true, true);
}

fn check_wallpaper_regions(layered: bool, shader: bool) {
    use crate::pane::acrylic::refraction::Sample;
    use luciddesk_core::{Backdrop, TextShadowStyle};
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (731, 359);
    let partial = canvas::Offscreen::new(&device, w, h).unwrap();
    let full = canvas::Offscreen::new(&device, w, h).unwrap();
    let overlay = layered.then(|| canvas::Offscreen::new(&device, w, h).unwrap());
    let mut local = Renderer::new().unwrap();
    let mut reference = Renderer::new().unwrap();
    for (scale, list, tab, empty, shadow_style, material) in [
        (1.5, false, None, false, TextShadowStyle::Windows, Backdrop::LiquidGlass),
        (1.25, true, None, false, TextShadowStyle::Soft, Backdrop::LiquidGlass),
        (1.75, false, Some((0.0, false)), false, TextShadowStyle::Windows, Backdrop::LiquidGlass),
        (1.5, false, Some((0.0, false)), false, TextShadowStyle::Soft, Backdrop::Acrylic.with_strength(0)),
        (1.5, false, Some((-126.0, false)), false, TextShadowStyle::Soft, Backdrop::LiquidGlass),
        (1.5, false, Some((-126.0, true)), false, TextShadowStyle::Soft, Backdrop::LiquidGlass),
        (1.75, false, Some((0.0, true)), false, TextShadowStyle::Windows, Backdrop::LiquidGlass),
        (1.25, false, Some((0.0, false)), true, TextShadowStyle::Windows, Backdrop::Acrylic),
        (1.25, false, Some((0.0, true)), true, TextShadowStyle::Windows, Backdrop::Acrylic),
        // Exercise the second line of grid filenames as the wallpaper edge
        // crosses them, including when the tab underline is on the color layer.
        (1.25, false, Some((0.0, false)), false, TextShadowStyle::Windows, Backdrop::Acrylic),
        (1.25, false, Some((0.0, true)), false, TextShadowStyle::Windows, Backdrop::Acrylic),
        (1.25, false, None, false, TextShadowStyle::Soft, Backdrop::Acrylic),
        (1.25, false, None, true, TextShadowStyle::Soft, Backdrop::LiquidGlass),
    ] {
        let tabs = tab.is_some();
        let mut model = sample_model();
        model.title = "设计资源 Design resources".into();
        model.backdrop = material;
        model.options.text_protection = false;
        model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
        model.options.text_shadow = luciddesk_core::TextShadow::Auto;
        model.options.text_shadow_style = shadow_style;
        // A concurrent settings test toggles the process-wide DWM border.
        // Keep that decoration identical across the two render targets.
        model.options.border = false;
        model.options.corner_radius = 0.0;
        model.list_view = list;
        if list {
            model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
        }
        if let Some((_, accent)) = tab {
            model.tab_style = PanelTabStyle::Tab;
            model.tab_underline_accent = accent;
            model.tab_left_aligned = false;
            model.tabs = vec![(luciddesk_core::PanelId::new(1), "工作".into()),
                (luciddesk_core::PanelId::new(2), "Design resources".into())];
            model.active_tab = luciddesk_core::PanelId::new(1);
        }
        // The floating tab cuts across the active title and its underline.
        let lift = tab.filter(|&(dx, _)| dx != 0.0).map(|(dx, _)| {
            crate::pane::tabs::drag::Lift::new(model.tabs[1].0, 1, dx)
        });
        local.lift_tab(lift);
        reference.lift_tab(lift);
        if empty {
            model.items.clear();
        } else {
            let template = model.items[0].clone();
            model.items = (0..7).map(|i| Item {
                identity: ShellIdentity::Namespace { parsing_name: format!("ink:{i}") },
                label: format!("Project {i} · 很长的文件名超过采样宽度.txt"),
                ..template.clone()
            }).collect();
            model.selection.insert(1);
        }
        local.text_scene = overlay.as_ref().map(|layer| {
            let mut scene = text_layer::Scene::new(layer.target.clone(), scale);
            if !shader { scene.use_d2d_fallback(); }
            scene
        });
        let mut background = None;
        let mut regions = 0;
        for (step, edge) in [0., 47., 81., 154., 230., 262., 347., 411., 475., 550., 610., 230., 0.]
            .into_iter().enumerate()
        {
            let changed = local.ink.sync(Some(Sample::split_at(edge)));
            reference.ink.sync(Some(Sample::split_at(edge)));
            let clip = layered || tabs || list;
            if step == 0 || changed {
                let region = if step == 0 { None } else { local.ink_redraw().region().copied() };
                let (mut next, dirty) = if layered && step > 0 {
                    (Redraw::Idle, region.and_then(|r| local.ink_redraw().update(r, w as i32, h as i32)))
                } else {
                    local.paint_window(&partial.target, w, h, scale, &model, false, clip, region).unwrap()
                };
                if let Some(scene) = &local.text_scene {
                    scene
                        .paint(
                            &mut local.ink,
                            &model,
                            (w as f32 / scale, h as f32 / scale),
                            false,
                            dirty,
                            &mut next,
                        )
                        .unwrap();
                }
                assert!(matches!(next, Redraw::Idle));
                regions += usize::from(dirty.is_some());
            }
            reference.paint_window(&full.target, w, h, scale, &model, false, clip, None).unwrap();
            let (mut a, b) = (partial.pixels().unwrap(), full.pixels().unwrap());
            if let Some(layer) = &overlay {
                assert!(background.get_or_insert_with(|| a.clone()) == &a);
                // Source-over on premultiplied BGRA, with one extra rounding step.
                for (dst, src) in a.chunks_exact_mut(4).zip(layer.pixels().unwrap().chunks_exact(4)) {
                    let remaining = 255 - u16::from(src[3]);
                    for (d, s) in dst.iter_mut().zip(src) {
                        *d = s.saturating_add(((remaining * u16::from(*d) + 127) / 255) as u8);
                    }
                }
            }
            if shader {
                // The shader filters a rasterized glyph. DirectWrite rasterizes
                // each shifted tap separately, so the soft edge can differ.
                let mut max = 0;
                let mut sum = 0_u64;
                for (x, y) in a.iter().zip(&b) {
                    let d = x.abs_diff(*y);
                    max = max.max(d);
                    sum += u64::from(d);
                }
                assert!(max <= 40 && sum * 4 < a.len() as u64,
                    "scale={scale} edge={edge} list={list} tab={tab:?} max={max} sum={sum}");
                continue;
            }
            // The 16 shadow taps round individually on the selection highlight
            // in the single-pass path. Require exact coverage elsewhere.
            if let Some(i) = (0..a.len()).find(|&i| {
                let overlap = background.as_ref().is_some_and(|base| base[i | 3] != 0);
                a[i].abs_diff(b[i]) > if overlap { 4 } else { 0 }
            }) {
                let pixel = i as u32 / 4;
                panic!("scale={scale} list={list} tabs={tabs} empty={empty} edge={edge} at ({}, {}) {} != {}",
                    pixel % w, pixel / w, a[i], b[i]);
            }
        }
        if shader {
            assert_eq!(local.text_scene.as_ref().unwrap().shader_draws(), regions);
        }
        assert!(regions >= 3, "expected partial wallpaper updates, saw {regions}");
    }
}

#[test]
fn text_protection_toggle_animates_background_scrim_smoothly() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 120, 80).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.items.clear();
    model.backdrop = luciddesk_core::Backdrop::LiquidGlass;
    model.native_material = true;
    model.options.border = false;
    model.options.text_protection = false;
    // Initial frame settles at 0 scrim without playing.
    let (next, _) = renderer
        .paint_window(&bitmap.target, 120, 80, 1.0, &model, true, false, None)
        .unwrap();
    assert!(matches!(next, Redraw::Idle));
    let sample_alpha = || bitmap.pixels().unwrap()[(60 * 120 + 8) * 4 + 3];
    assert_eq!(sample_alpha(), 0);

    // Toggling text_protection ON starts a smooth fade returning Redraw::Full.
    model.options.text_protection = true;
    let (next, _) = renderer
        .paint_window(&bitmap.target, 120, 80, 1.0, &model, true, false, None)
        .unwrap();
    assert!(matches!(next, Redraw::Full));
    std::thread::sleep(std::time::Duration::from_millis(80));
    let (mid_next, _) = renderer
        .paint_window(&bitmap.target, 120, 80, 1.0, &model, true, false, None)
        .unwrap();
    let mid = sample_alpha();
    assert!(mid > 0, "expected animated intermediate scrim alpha, got {mid}");
    assert!(matches!(mid_next, Redraw::Full));

    // Disabling animation settles immediately to full target scrim.
    let (settled, _) = renderer
        .paint_window(&bitmap.target, 120, 80, 1.0, &model, false, false, None)
        .unwrap();
    let end = sample_alpha();
    assert!(end > mid, "expected settled scrim ({end}) > mid ({mid})");
    assert!(matches!(settled, Redraw::Idle));
}

#[test]
fn pointer_animation_keeps_its_clock_when_ink_also_changes() {
    let hover = RECT { left: 10, top: 60, right: 120, bottom: 200 };
    let caption = RECT { left: 60, top: 0, right: 240, bottom: 40 };
    let mut next = Redraw::Items(hover);
    next.merge_ink(Redraw::Items(caption));
    let Redraw::Items(combined) = next else { panic!("hover must keep compositor cadence"); };
    assert_eq!((combined.left, combined.top, combined.right, combined.bottom), (10, 0, 240, 200));
    let mut full = Redraw::Full;
    full.merge_ink(Redraw::Items(caption));
    assert!(matches!(full, Redraw::Full));
}

#[test]
fn ink_animation_preserves_damage_across_partial_frames_and_merges_new_samples() {
    use crate::pane::acrylic::refraction::Sample;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (600, 300);
    let bitmap = canvas::Offscreen::new(&device, w, h).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.items.clear();
    model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
    model.options.text_shadow = luciddesk_core::TextShadow::Off;
    model.backdrop = luciddesk_core::Backdrop::LiquidGlass;
    renderer.ink.sync(Some(Sample::split_at(620.)));
    renderer.paint_window(&bitmap.target, w, h, 1., &model, false, true, None).unwrap();
    let x = model.header_button_x(w as f32, 1);
    assert!(renderer.ink.sync(Some(Sample::split_at(x - 1.))));
    let initial = *renderer.ink_redraw().region().unwrap();
    assert!(initial.left > 500 && initial.bottom < 50);
    let (next, dirty) = renderer.paint_window(&bitmap.target, w, h, 1., &model, true, true, Some(initial)).unwrap();
    assert!(dirty.is_some());
    assert!(matches!(next, Redraw::Ink(_)));
    let pending = *next.region().expect("button fade needs a local animation tick");
    assert!(pending.left > 500 && pending.bottom < 50);
    // BeginPaint may have validated only this button before a new frame arrived.
    assert!(renderer.ink.sync(Some(Sample::split_at(280.))));
    let (next, dirty) = renderer.paint_window(&bitmap.target, w, h, 1., &model, false, true, Some(pending)).unwrap();
    let merged = dirty.unwrap();
    assert!(merged.left < 300 && merged.right >= pending.right && merged.bottom > 100);
    assert!(matches!(next, Redraw::Idle));
    assert!(matches!(renderer.ink_redraw(), Redraw::Idle));
    assert!(renderer.ink.sync(None));
    let (_, dirty) = renderer.paint_window(&bitmap.target, w, h, 1., &model, false, true, Some(pending)).unwrap();
    assert!(dirty.is_none(), "lost brightness source requires full repaint");
}

#[test]
fn glass_title_uses_two_inks_without_changing_glyph_coverage() {
    use crate::pane::acrylic::refraction::Sample;
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.title = "设计资源 Design resources".into();
    model.backdrop = luciddesk_core::Backdrop::LiquidGlass;
    model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
    model.options.text_shadow = luciddesk_core::TextShadow::Off;
    model.options.text_protection = false;
    let scale = 1.5;
    let w = 630;
    renderer.ink.sync(Some(Sample::split_at(500.)));
    let white = renderer.pixels(w, 180, scale, &model).unwrap();
    renderer.ink.sync(Some(Sample::split_at(0.)));
    let black = renderer.pixels(w, 180, scale, &model).unwrap();
    renderer.ink.sync(Some(Sample::split_at(210.)));
    let split = renderer.pixels(w, 180, scale, &model).unwrap();
    let mut count = [0; 2];
    for y in 4..(HEADER * scale) as usize - 2 {
        for x in 225..405 {
            let i = (y * w as usize + x) * 4;
            let alpha = split[i + 3];
            // DirectWrite applies different antialiasing to dark and light ink.
            let reference = if x < 315 { &white } else { &black };
            assert_eq!(&split[i..i + 4], &reference[i..i + 4], "coverage at {x},{y}");
            if alpha > 100 {
                assert_eq!(split[i], if x < 315 { alpha } else { 0 });
                count[usize::from(x >= 315)] += 1;
            }
        }
    }
    assert!(count.into_iter().all(|n| n > 30), "{count:?}");
}

#[test]
fn glass_header_buttons_follow_local_contrast_and_repaint_independently() {
    use crate::pane::acrylic::refraction::Sample;
    use crate::pane::layout::{HEADER_BUTTON_SIZE, HEADER_INSET};

    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.backdrop = luciddesk_core::Backdrop::LiquidGlass;
    model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
    model.options.text_shadow = luciddesk_core::TextShadow::Off;
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.folder_navigation = [false, true];
    let width = 420.0;
    let scale = 1.5;
    let w = (width * scale) as u32;
    let split = model.header_button_x(width, 1) - 2.0;
    let glyph = |pixels: &[u8], left: f32| {
        let x = (left * scale) as usize;
        let y = (HEADER_INSET * scale) as usize;
        let size = (HEADER_BUTTON_SIZE * scale) as usize;
        // Compare premultiplied ink at the strongest pixel, ignoring the hover fill.
        (y..y + size).flat_map(|row| {
            let start = (row * w as usize + x) * 4;
            pixels[start..start + size * 4].chunks_exact(4)
        }).map(|p| (p[3], p[0])).max().unwrap()
    };

    assert!(renderer.ink.sync(Some(Sample::split_at(split))));
    for (hover, press) in [(None, None), (Some(1), None), (Some(1), Some(1))] {
        model.hovered_button = hover;
        model.pressed_button = press;
        let pixels = renderer.pixels(w, 180, scale, &model).unwrap();
        let (alpha, collapse) = glyph(&pixels, model.header_button_x(width, 0));
        assert!(alpha > 100 && collapse == alpha);
        let (alpha, menu) = glyph(&pixels, model.header_button_x(width, 1));
        assert!(alpha > 100 && menu == 0);
        assert!(!renderer.ink.sync(Some(Sample::split_at(split))));
    }

    // Only the menu crosses the boundary. No title or file name changes color.
    assert!(renderer.ink.sync(Some(Sample::split_at(width))));
    let pixels = renderer.pixels(w, 180, scale, &model).unwrap();
    assert!(glyph(&pixels, model.header_button_x(width, 1)).1 > 100);

    assert!(renderer.ink.sync(Some(Sample::split_at(0.0))));
    let pixels = renderer.pixels(w, 180, scale, &model).unwrap();
    let (disabled, back) = glyph(&pixels, model.header_button_x(width, 2));
    let (enabled, home) = glyph(&pixels, model.header_button_x(width, 3));
    assert!(disabled > 0 && disabled < enabled && back == 0 && home == 0);
}

#[test]
fn folder_header_navigation_icons_use_button_bounds_across_scales() {
    use crate::pane::layout::{HEADER_BUTTON_SIZE, HEADER_INSET};

    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.folder_navigation = [true, true];
    model.title.clear();
    model.items.clear();
    model.native_material = true;
    model.options.text_protection = false;
    model.options.border = false;

    // Multi-tab navigation buttons share the same 4-DIP inter-button gap as action buttons.
    let mut tabbed = model.clone();
    tabbed.tabs = vec![
        (luciddesk_core::PanelId::new(1), "A".into()),
        (luciddesk_core::PanelId::new(2), "B".into()),
    ];
    let width = 420.0;
    let nav_home_right = tabbed.header_button_x(width, 3) + HEADER_BUTTON_SIZE;
    if tabbed.show_header_actions() {
        assert_eq!(tabbed.header_button_x(width, 0) - nav_home_right, 4.0);
    } else {
        assert_eq!(width - nav_home_right, HEADER_INSET);
    }

    let mut renderer = Renderer::new().unwrap();
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let w = (width * scale) as u32;
        let h = (120.0 * scale) as u32;
        let pixels = renderer.pixels(w, h, scale, &model).unwrap();

        let buttons = [(2, "\u{e72b}"), (3, "\u{e80f}")];
        let (_, _, offscreen) = renderer.offscreen.as_ref().unwrap();
        let target = &offscreen.target;
        canvas::draw(target, scale, |target| {
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let brush = target.create_solid_brush(ColorF::new(1.0, 1.0, 1.0, 1.0))?;
            for (button, icon) in buttons {
                let bounds = Rect::from_xywh(
                    model.header_button_x(width, button),
                    HEADER_INSET,
                    HEADER_BUTTON_SIZE,
                    HEADER_BUTTON_SIZE,
                );
                target.clipped_icon(icon, &renderer.formats.icons, &bounds, &brush);
            }
            Ok(())
        })
        .unwrap();
        let expected = offscreen.pixels().unwrap();
        for (button, _) in buttons {
            let left = model.header_button_x(width, button);
            let x0 = (left * scale).floor() as u32;
            let x1 = ((left + HEADER_BUTTON_SIZE) * scale).ceil() as u32;
            let y0 = (HEADER_INSET * scale).floor() as u32;
            let y1 = ((HEADER - HEADER_INSET) * scale).ceil() as u32;
            let mut visible = false;
            for y in y0..y1 {
                let row = ((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize;
                let drawn_alpha = pixels[row.clone()].iter().skip(3).step_by(4);
                let expected_alpha = expected[row].iter().skip(3).step_by(4);
                visible |= expected_alpha.clone().any(|&alpha| alpha != 0);
                assert!(
                    drawn_alpha.eq(expected_alpha),
                    "button {button} shifted at scale {scale}, row {y}"
                );
            }
            assert!(visible, "button {button} produced no ink at scale {scale}");
        }

        // Divider lands on the bottom pixel row of the header band.
        if super::super::interface_flags::HEADER_DIVIDER.get() {
            let divider_row = ((HEADER * scale).round() as u32).saturating_sub(1);
            let sample_x = w / 2;
            let divider_alpha = pixels[((divider_row * w + sample_x) * 4 + 3) as usize];
            assert!(divider_alpha > 0, "header divider missing on bottom header row at scale {scale}");
            let above_alpha = pixels[(((divider_row - 1) * w + sample_x) * 4 + 3) as usize];
            assert_eq!(above_alpha, 0, "header divider should be a crisp 1px line at scale {scale}");
        }
    }
}

fn assert_field_outline(pixels: &[u8], width: u32, bounds: luciddesk_core::RectDip, scale: f32, rgb: u32) {
    let snap = |v: f32| (v * scale).round() as usize;
    let (left, right) = (snap(bounds.x), snap(bounds.x + bounds.width) - 1);
    let (top, bottom) = (snap(bounds.y), snap(bounds.y + bounds.height) - 1);
    let (x, y) = (left.midpoint(right), top.midpoint(bottom));
    let pixel = |x: usize, y: usize| {
        let at = (y * width as usize + x) * 4;
        &pixels[at..at + 4]
    };
    let [red, green, blue] = luciddesk_window::control_style::Palette::unpack_rgb(rgb);
    let expected = [blue, green, red, 1.0].map(|v| (v * 255.0).round() as u8);
    for (px, py) in [(x, top), (x, bottom), (left, y), (right, y)] {
        let actual = pixel(px, py);
        assert!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 12),
            "field border at {px},{py} scale={scale}: {actual:?} expected {expected:?}"
        );
    }
    // A second strip of accent color below the text would break this equality.
    assert_eq!(pixel(x, bottom - 1), pixel(x, y), "extra underline at scale {scale}");
}

#[test]
fn title_editor_uses_settings_outline_and_clears_folder_buttons() {
    let _sta = crate::pane::test_support::apartment();
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.folder_navigation = [true, true];
    model.title = "工作资料".into();

    // Even on narrow folder panes, the title editor stays strictly between nav and action buttons.
    for width in [190.0_f32, 260.0, 420.0] {
        let bounds = model.title_edit_bounds(width, None);
        let nav_end = model.header_button_x(width, 3) + super::super::layout::HEADER_BUTTON_SIZE;
        let action_start = model.header_button_x(width, 0);
        assert!(
            bounds.x >= nav_end + 4.0 - 0.01,
            "title editor overlapped folder nav buttons at width {width}: bounds={bounds:?}, nav_end={nav_end}"
        );
        assert!(
            bounds.x + bounds.width <= action_start - 4.0 + 0.01,
            "title editor overlapped header action buttons at width {width}: bounds={bounds:?}, action_start={action_start}"
        );
    }

    let mut renderer = Renderer::new().unwrap();
    for dark in [true, false] {
        model.dark = dark;
        model.title_editing = None;
        let idle = renderer.pixels(420, 120, 1.0, &model).unwrap();

        model.title_editing = Some(super::super::model::TitleEditing {
            target: None,
            invalid: false,
        });
        let editing = renderer.pixels(420, 120, 1.0, &model).unwrap();
        assert_ne!(idle, editing, "title editing must render Fluent 2 input chrome");

        let bounds = model.title_edit_bounds(420.0, None);
        let mid_x = (bounds.x + bounds.width * 0.5) as usize;
        let bottom = (bounds.y + bounds.height - 1.0) as usize;
        let palette = luciddesk_window::control_style::Palette::for_theme(dark);
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let w = (420.0 * scale) as u32;
            let h = (120.0 * scale) as u32;
            let pixels = renderer.pixels(w, h, scale, &model).unwrap();
            assert_field_outline(&pixels, w, bounds, scale, palette.accent);
        }

        // Panel outer corner radius setting only affects the pane itself, not the input control.
        let mut square_pane = model.clone();
        square_pane.options.corner_radius = 0.0;
        let square_editing = renderer.pixels(420, 120, 1.0, &square_pane).unwrap();
        let corner_left = (bottom * 420 + bounds.x as usize) * 4;
        let inner_fill = ((bounds.y as usize + 8) * 420 + mid_x) * 4;
        assert_ne!(
            &square_editing[corner_left..corner_left + 4],
            &square_editing[inner_fill..inner_fill + 4],
            "input chrome corners must remain rounded when panel corner radius is 0"
        );

        model.title_editing.as_mut().unwrap().invalid = true;
        let invalid = renderer.pixels(420, 120, 1.0, &model).unwrap();
        assert_field_outline(&invalid, 420, bounds, 1.0, palette.danger);
    }

    // List-row rename also renders the antialiased Fluent 2 input chrome with rounded corners.
    let mut list_model = sample_model();
    list_model.list_view = true;
    let rename_id = list_model.items[0].identity.clone();
    let list_idle = renderer.pixels(420, 160, 1.0, &list_model).unwrap();
    list_model.renaming = Some(rename_id);
    let list_renaming = renderer.pixels(420, 160, 1.0, &list_model).unwrap();
    assert_ne!(list_idle, list_renaming);
    let grid = list_model.grid(420.0, 160.0);
    let (x, y) = list_model.cell(grid, 0);
    let columns = list_model.list_columns(grid.cell_width);
    let name = luciddesk_core::RectDip::from_bounds(
        x + columns[0], y + 2.0, columns[1] - columns[0] - 8.0, super::super::layout::LIST_ROW - 4.0,
    );
    let palette = luciddesk_window::control_style::Palette::for_theme(list_model.dark);
    assert_field_outline(&list_renaming, 420, name, 1.0, palette.accent);

    // Multi-tab editing draws input chrome strictly inside the targeted tab bounds.
    model.tabs = vec![
        (luciddesk_core::PanelId::new(1), "工作".into()),
        (luciddesk_core::PanelId::new(2), "资料".into()),
    ];
    model.active_tab = luciddesk_core::PanelId::new(1);
    model.title_editing = None;
    let tabs_idle = renderer.pixels(420, 120, 1.0, &model).unwrap();
    model.title_editing = Some(super::super::model::TitleEditing {
        target: Some(luciddesk_core::PanelId::new(2)),
        invalid: false,
    });
    let tabs_editing = renderer.pixels(420, 120, 1.0, &model).unwrap();
    assert_ne!(tabs_idle, tabs_editing);
    let bounds = model.title_edit_bounds(420.0, Some(luciddesk_core::PanelId::new(2)));
    let palette = luciddesk_window::control_style::Palette::for_theme(model.dark);
    assert_field_outline(&tabs_editing, 420, bounds, 1.0, palette.accent);
}

#[test]
fn folder_list_visual_hierarchy_and_empty_state_clear_column_header() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();

    // Empty list-view folder must keep its empty state strictly below the column header.
    let mut empty = sample_model();
    empty.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    empty.folder_navigation = [true, true];
    empty.title = "Downloads".into();
    empty.list_view = true;
    empty.items.clear();
    empty.native_material = true;
    empty.options.text_protection = false;
    empty.options.border = false;

    let empty_short = renderer.pixels(440, 140, 1.0, &empty).unwrap();
    let header_only = {
        let mut loaded = empty.clone();
        loaded.items = vec![sample_model().items.remove(0)];
        loaded.items[0].label.clear();
        renderer.pixels(440, 140, 1.0, &loaded).unwrap()
    };
    let header_band = (HEADER + super::super::layout::LIST_HEADER) as usize * 440 * 4;
    assert_eq!(
        &empty_short[..header_band],
        &header_only[..header_band],
        "empty folder state must not paint into the list column header band"
    );

    // Column 0 hover covers the full Name column including the icon band above row icons.
    let mut model = sample_model();
    model.folder = Some(std::path::PathBuf::from(r"C:\Documents"));
    model.folder_navigation = [true, true];
    model.title = "Downloads".into();
    model.list_view = true;
    model.folder_sort = (0, false);
    model.items[0].label = "LucidPane-Release.zip".into();
    model.items[0].details = super::super::ItemDetails {
        kind: "压缩文件".into(),
        modified: "2026/11/30 14:20".into(),
        size: Some(12_582_912),
        ..Default::default()
    };
    let mut second = model.items[0].clone();
    second.identity = luciddesk_core::ShellIdentity::Namespace {
        parsing_name: "folder-item-2".into(),
    };
    second.label = "Design Notes".into();
    second.details = super::super::ItemDetails {
        folder: true,
        kind: "文件夹".into(),
        modified: "2026/11/29 18:05".into(),
        size: None,
        ..Default::default()
    };
    model.items = vec![second, model.items[0].clone()];
    model.selected = Some(0);
    model.selection = [0].into_iter().collect();

    let plain = renderer.pixels(480, 240, 1.0, &model).unwrap();
    model.hovered_column = Some(0);
    let hovered = renderer.pixels(480, 240, 1.0, &model).unwrap();
    let above_icon_slot = ((HEADER as usize + 14) * 480 + (super::super::layout::PADDING as usize + 8)) * 4;
    assert_ne!(
        &plain[above_icon_slot..above_icon_slot + 4],
        &hovered[above_icon_slot..above_icon_slot + 4],
        "hovering Name column should highlight across the icon band on the left"
    );
}

#[test]
fn tab_animations_schedule_only_the_strip_until_the_page_changes() {
    use crate::pane::tabs::drag::Lift;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 720, 360).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    let [one, two] = [1, 2].map(luciddesk_core::PanelId::new);
    model.tabs = vec![(one, "工作".into()), (two, "Notes".into())];
    model.active_tab = one;
    model.options.text_protection = false;
    let strip = Redraw::header_rect(720, 1.25);
    let draw = |renderer: &mut Renderer, model: &GroupModel, animate| {
        renderer.paint_window(&bitmap.target, 720, 360, 1.25, model, animate, true, Some(strip)).unwrap()
    };
    let check = |(next, dirty): (Redraw, Option<RECT>)| {
        for r in [next.region().unwrap(), &dirty.unwrap()] {
            assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 720, 50));
        }
    };
    assert!(draw(&mut renderer, &model, false).1.is_none());
    model.hovered_tab = Some(two);
    check(draw(&mut renderer, &model, true));
    model.hovered_tab = None;
    draw(&mut renderer, &model, false);
    // The active page stays put while its underline moves to the other slot.
    model.tabs.swap(0, 1);
    check(draw(&mut renderer, &model, true));
    draw(&mut renderer, &model, false);
    renderer.lift_tab(Some(Lift::new(one, 0, -120.)));
    check(draw(&mut renderer, &model, true));
    renderer.lift_tab(None);
    draw(&mut renderer, &model, false);
    model.image_revision += 1;
    assert!(draw(&mut renderer, &model, false).1.is_none());
    model.active_tab = two;
    assert!(matches!(draw(&mut renderer, &model, true), (Redraw::Full, None)));
}

#[test]
fn tab_strip_updates_match_complete_frames_with_and_without_retained_text() {
    use crate::pane::{acrylic::refraction::Sample, tabs::drag::Lift};
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let (w, h) = (731_u32, 340_u32);
    let [one, two] = [1, 2].map(luciddesk_core::PanelId::new);
    let mut model = sample_model();
    model.tabs = vec![(one, "工作工具 Work".into()), (two, "设计资源 Design".into())];
    model.active_tab = one;
    model.options.border = true;
    model.options.text_protection = false;
    model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
    model.options.text_shadow = luciddesk_core::TextShadow::Auto;
    model.folder = Some("C:\\Documents".into());
    for (scale, style, layered) in [
        (1.25, PanelTabStyle::Tab, false),
        (1.25, PanelTabStyle::Button, true),
        (1.5, PanelTabStyle::Tab, true),
        (1.5, PanelTabStyle::Button, false),
        (1.75, PanelTabStyle::Tab, true),
        (1.75, PanelTabStyle::Button, false),
        (109. / 96., PanelTabStyle::Button, true),
        (110. / 96., PanelTabStyle::Tab, false),
    ] {
        model.tab_style = style;
        model.list_view = style == PanelTabStyle::Tab;
        model.tab_left_aligned = scale > 1.6;
        model.backdrop = if model.list_view {
            luciddesk_core::Backdrop::Acrylic
        } else {
            luciddesk_core::Backdrop::LiquidGlass
        };
        let size = (w as f32 / scale, h as f32 / scale);
        let grid = model.grid(size.0, size.1);
        let strip = Redraw::header_rect(w.cast_signed(), scale);
        let split = strip.bottom as usize * w as usize * 4;
        let mut local = Renderer::new().unwrap();
        let mut full = Renderer::new().unwrap();
        let sample = Sample::live_split_at(230.);
        local.ink.sync(Some(sample.clone()));
        full.ink.sync(Some(sample));
        let bitmap = || canvas::Offscreen::new(&device, w, h).unwrap();
        let (partial_target, full_target) = (bitmap(), bitmap());
        let overlays = layered.then(|| (bitmap(), bitmap()));
        if let Some((left, right)) = &overlays {
            local.text_scene = Some(text_layer::Scene::new(left.target.clone(), scale));
            full.text_scene = Some(text_layer::Scene::new(right.target.clone(), scale));
        }
        let mut before = None;
        for (i, dx) in [None, Some(-56.), Some(-148.), None, None].into_iter().enumerate() {
            let lift = dx.map(|d| Lift::new(two, 1, d));
            model.hovered_tab = (i == 3).then_some(one);
            // The last frame combines leaving the tab with entering a file.
            model.hovered_item = (i == 4).then_some(0);
            let mut damage = Redraw::Items(strip);
            if let Some(index) = model.hovered_item {
                let (x, y) = model.visual_cell(grid, index);
                damage.include(grid, x, y, scale);
            }
            let draw = |renderer: &mut Renderer, bitmap: &canvas::Offscreen, partial: bool| {
                renderer.lift_tab(lift);
                let update = if partial { damage.region().copied() } else { None };
                let (mut next, dirty) = renderer.paint_window(
                    &bitmap.target, w, h, scale, &model, false, layered, update,
                ).unwrap();
                assert_eq!(dirty.is_some(), partial);
                if let Some(scene) = &renderer.text_scene {
                    scene.paint(&mut renderer.ink, &model, size, false, dirty, &mut next).unwrap();
                    assert_eq!(scene.shader_draws(), 0, "a tab update rebuilt the full text masks");
                }
            };
            draw(&mut local, &partial_target, i > 0);
            draw(&mut full, &full_target, false);
            let actual = partial_target.pixels().unwrap();
            assert!(actual == full_target.pixels().unwrap(), "content at {scale}, step {i}");
            let unchanged = before.get_or_insert_with(|| actual[split..].to_vec())[..] == actual[split..];
            assert_eq!(unchanged, i < 4);
            if let Some((left, right)) = &overlays {
                assert!(left.pixels().unwrap() == right.pixels().unwrap(), "text at {scale}, step {i}");
            }
        }
    }
}

#[test]
fn tab_switch_slides_and_fades_content_then_settles() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let bitmap = canvas::Offscreen::new(&device, 600, 240).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = sample_model();
    model.dark = true;
    model.tabs = vec![(luciddesk_core::PanelId::new(1), "工作".into()), (luciddesk_core::PanelId::new(2), "Notes".into())];
    model.active_tab = luciddesk_core::PanelId::new(1);
    renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap();
    renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap();
    model.active_tab = luciddesk_core::PanelId::new(2);
    assert!(renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap());
    let begin = bitmap.pixels().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!renderer.paint_animated(&bitmap.target, 600, 240, 1.0, &model, true, false).unwrap());
    let end = bitmap.pixels().unwrap();
    let top = (HEADER.ceil() as usize + 2) * 600 * 4;
    let diff = begin[top..].iter().zip(&end[top..]).filter(|(x, y)| x != y).count();
    assert!(diff > 2000, "entering content differs from settled by {diff} bytes");
}
