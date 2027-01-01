use super::*;

fn patch(rgb: [f32; 3]) -> Patch {
    Patch {
        sums: rgb.map(|channel| (channel * f32::from(Patch::MAX)).round() as u16),
        detail: false,
        band: LumaBand::Mid,
    }
}

#[test]
fn compact_grid_preserves_every_channel_and_live_threshold() {
    assert_eq!(size_of::<Patch>(), 8);
    assert_eq!(Patch::OFFSETS.len().pow(2), usize::from(Patch::TAPS));
    for sum in 0..=Patch::MAX {
        let stored = Patch {
            sums: [sum; 3],
            detail: false,
            band: LumaBand::Mid,
        };
        assert_eq!(
            stored.rgb()[0].to_bits(),
            (f32::from(sum) / (16. * 255.)).to_bits()
        );
    }
    for level in 0..=u8::MAX {
        let stored = Patch::live([level; 3]);
        let previous = f32::from(level) / 255.;
        assert_eq!(stored.rgb()[0].to_bits(), previous.to_bits());
        for current in 0..=u8::MAX {
            assert_eq!(
                stored.matches_live([level, current, level]),
                (f32::from(current) - previous * 255.).abs() <= 3.
            );
        }
    }
}

#[test]
fn live_bands_match_the_original_contrast_test_in_both_axes() {
    for level in 0..=u8::MAX {
        let gray = f32::from(level) / 255.;
        let luma = 0.2126 * gray + 0.7152 * gray + 0.0722 * gray;
        for (outer, expected) in [(0, luma > 0.63), (255, luma < 0.37)] {
            for width in [1, 3] {
                let mut row = [outer, level, outer].map(|v| Patch::live([v; 3]));
                mark_live_detail(&mut row, width);
                assert_eq!(row[1].detail, expected);
                assert!(!row[0].detail && !row[2].detail);
            }
        }
    }
}

fn halves(left: u8, right: u8) -> Arc<Grid> {
    let pixels = crate::pane::assets::Pixels {
        width: 32,
        height: 16,
        data: (0..32 * 16)
            .flat_map(|i| {
                let c = if i % 32 < 16 { left } else { right };
                [c, c, c, 255]
            })
            .collect(),
    };
    Grid::still(&pixels)
}

impl Sample {
    pub(in crate::pane) fn uniform([r, g, b]: [u8; 3]) -> Self {
        let patch = Patch::live([r, g, b]);
        Self::new(
            Arc::new(Grid {
                width: 1,
                height: 1,
                values: vec![patch],
            }),
            &GlassFrame::new([512, 256], 0., 1., [64., 64., 640., 384.]),
        )
    }

    pub(in crate::pane) fn live_split_at(x: f32) -> Self {
        let mut sample = Self::split_at(x);
        sample.activity = Some(Rc::default());
        sample
    }

    /// Dark on the left and bright on the right, in client DIPs.
    pub(in crate::pane) fn split_at(x: f32) -> Self {
        let params = GlassFrame {
            outside: [1.; 3],
            ..GlassFrame::new([1024, 512], 0., 1., [512. - x, 0., 1024., 512.])
        };
        Self::new(halves(0, 255), &params)
    }
}

#[test]
fn thin_materials_preserve_detail_and_glass_reserves_edge_contrast() {
    use luciddesk_core::Backdrop;
    let mut patches = [0, 255, 0, 255, 255].map(|v| Patch::live([v; 3]));
    mark_live_detail(&mut patches, 5);
    assert!(patches[1].detail && patches[2].detail && !patches[3].detail);
    let mut sample = Sample::uniform([118; 3]);
    Arc::get_mut(&mut sample.grid).unwrap().values[0].detail = true;
    for base in [Backdrop::Acrylic, Backdrop::LiquidGlass] {
        let clear = sample.clone().through(base.with_strength(0), true);
        let dense = sample.clone().through(base.with_strength(100), true);
        assert!(clear.background_rgb(64., 40.).1);
        assert!(!dense.background_rgb(64., 40.).1);
    }
    let glass = sample.through(Backdrop::LiquidGlass, true);
    assert!(glass.rim_margin(80., 2.) > 0.05);
    assert_eq!(glass.rim_margin(80., 64.), 0.);
    assert!(glass.rim_margin(2., 80.) > glass.rim_margin(6., 80.));
}

#[test]
fn live_sampling_slows_only_when_all_subscribers_are_quiet() {
    let ms = Duration::from_millis;
    assert_eq!(sample_period(ms(499)), ms(60));
    assert_eq!(sample_period(ms(500)), ms(100));
    assert_eq!(sample_period(ms(2000)), ms(160));
    assert_eq!(sample_period(ms(5000)), ms(250));
    let host = Readback::default();
    let mut a = Sample::split_at(100.);
    a.activity = Some(host.activity.clone());
    let b = a.clone();
    let old = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
    host.activity.set(Some(old));
    b.ink_changed();
    assert!(host.activity.get().unwrap() > old);
    assert_eq!(host.activity.get(), a.activity.as_ref().unwrap().get());
}

#[test]
fn local_ink_tracks_origin_dpi_tile_and_letterbox() {
    let grid = halves(0, 255);
    let mut params = GlassFrame {
        outside: [1.; 3],
        ..GlassFrame::new([48, 16], 0., 2., [0., 0., 64., 32.])
    };
    let sample = Sample::new(grid.clone(), &params);
    let area = [0., 0., 16., 16.];
    assert!(sample.light(area, None));
    assert!(!sample.light([16., 0., 16., 16.], None));
    assert!(sample.same(&Sample::new(grid.clone(), &params)));
    params.mapping[0] = 32.;
    let shifted = Sample::new(grid.clone(), &params);
    assert!(!sample.same(&shifted));
    assert!(!shifted.light(area, Some(true)));
    params.mapping[0] = -64.;
    assert!(!Sample::new(grid.clone(), &params).light(area, None));
    params.tile = true;
    assert!(Sample::new(grid, &params).light(area, None));
}

#[test]
fn text_split_resolves_mixed_tiles_and_rejects_alternating_stripes() {
    let sample = |values: &[u8]| {
        let width = values.len() as f32 * 16.;
        let grid = Grid {
            width: values.len(),
            height: 1,
            values: values.iter().map(|&v| Patch::live([v; 3])).collect(),
        };
        let params = GlassFrame::new([width as u32, 16], 0., 1., [0., 0., width, 16.]);
        Sample::new(Arc::new(grid), &params)
    };
    let area = [0., 0., 80., 16.];
    for (gray, x) in [(0, 32.), (128, 40.), (255, 48.)] {
        let bright_left = sample(&[255, 255, gray, 0, 0]);
        let (edge, light) = bright_left.evaluate(area, None, true).2.unwrap();
        assert!(!light && (edge - x).abs() <= 1., "{edge}");
        assert_eq!(bright_left.evaluate(area, None, false).2, None);
    }
    let stripes = sample(&[255, 0, 255, 0, 255]);
    assert_eq!(stripes.evaluate(area, None, true).2, None);
    assert_eq!(
        sample(&[100, 100, 118, 130, 130])
            .evaluate(area, None, true)
            .2,
        None
    );
}

#[test]
fn shadows_are_local_and_busy_texture_gets_more_support_than_one_edge() {
    let split = Sample::split_at(48.);
    assert_eq!(split.assess([0., 0., 32., 24.], None), (true, 0.));
    assert_eq!(split.assess([60., 0., 32., 24.], None), (false, 0.));
    let edge = split.evaluate_shadow_for_ink([0., 0., 96., 24.], true);
    let pixels = crate::pane::assets::Pixels {
        width: 32,
        height: 16,
        data: (0..512)
            .flat_map(|i| {
                let c = if i % 2 == 0 { 0 } else { 255 };
                [c, c, c, 255]
            })
            .collect(),
    };
    let params = GlassFrame::new([32, 16], 0., 1., [0., 0., 32., 16.]);
    let busy = Sample::new(Grid::still(&pixels), &params)
        .evaluate_shadow_for_ink([0., 0., 32., 16.], true);
    assert!(0. < edge && edge < busy);
}

#[test]
fn translucent_tint_and_material_strength_affect_ink() {
    use luciddesk_core::Backdrop;
    let area = [0., 0., 100., 24.];
    let black = Sample::split_at(200.);
    let white = Sample::split_at(-100.);
    assert!(
        !black
            .clone()
            .through(
                Backdrop::Solid {
                    color: 0xff_ff_ff,
                    opacity: 0.8
                },
                false
            )
            .light(area, None)
    );
    assert!(
        white
            .clone()
            .through(
                Backdrop::Solid {
                    color: 0,
                    opacity: 0.8
                },
                false
            )
            .light(area, None)
    );
    for material in [Backdrop::Acrylic, Backdrop::Mica] {
        assert!(
            white
                .clone()
                .through(material.with_strength(45), true)
                .light(area, None)
        );
        assert!(
            !white
                .clone()
                .through(material.with_strength(2), true)
                .light(area, None)
        );
        assert!(
            !black
                .clone()
                .through(material.with_strength(45), false)
                .light(area, None)
        );
    }
}

#[test]
fn glass_ink_invalidates_on_resize_theme_and_strength_even_with_the_same_grid() {
    use luciddesk_core::Backdrop;
    let source = Sample::uniform([118; 3]);
    let glass = Backdrop::LiquidGlass;
    let base = source.clone().through(glass, false);
    assert!(base.same(&source.clone().through(glass, false)));
    assert!(!base.same(&source.clone().through(glass, true)));
    assert!(!base.same(&source.through(glass.with_strength(75), false)));
    let mut taller = base.clone();
    taller.inv_height *= 0.5;
    assert!(!base.same(&taller));
    assert_ne!(
        base.background_rgb(60., 225.).0,
        taller.background_rgb(60., 225.).0
    );
}

#[test]
fn near_equal_contrast_keeps_previous_ink() {
    let params = GlassFrame::new([32, 16], 0., 1., [0., 0., 32., 16.]);
    let sample = Sample::new(halves(117, 118), &params);
    for (x, initial) in [(0., true), (16., false)] {
        let area = [x, 0., 16., 16.];
        assert_eq!(sample.light(area, None), initial);
        assert!(sample.light(area, Some(true)));
        assert!(!sample.light(area, Some(false)));
        assert_eq!(sample.evaluate_panel(area, None), initial);
        assert!(sample.evaluate_panel(area, Some(true)));
        assert!(!sample.evaluate_panel(area, Some(false)));
    }
    // Only one color passes at #747474 and #777777. The previous
    // color must yield even inside the usual hysteresis band.
    let sample = Sample::new(halves(116, 119), &params);
    assert!(sample.light([0., 0., 16., 16.], Some(false)));
    assert!(!sample.light([16., 0., 16., 16.], Some(true)));
    assert!(sample.evaluate_panel([0., 0., 16., 16.], Some(false)));
    assert!(!sample.evaluate_panel([16., 0., 16., 16.], Some(true)));
}

#[test]
fn vivid_green_uses_dark_ink_but_mixed_labels_keep_shadow_support() {
    let grid = Grid {
        width: 4,
        height: 1,
        values: vec![
            patch([0.08, 0.84, 0.37]),
            patch([0.08, 0.84, 0.37]),
            patch([0.04, 0.12, 0.36]),
            patch([0.04, 0.12, 0.36]),
        ],
    };
    let params = GlassFrame::new([64, 16], 0., 1., [0., 0., 64., 16.]);
    let sample = Sample::new(Arc::new(grid), &params);
    let green = [0., 0., 32., 16.];
    assert_eq!(sample.evaluate(green, Some(true), true), (false, 0., None));
    assert!(!sample.evaluate_panel(green, Some(true)));
    let (light, shadow, split) = sample.evaluate([0., 0., 64., 16.], None, true);
    assert!(light, "the navy side would be unreadable with dark ink");
    assert!(
        shadow >= 0.45,
        "vivid green ribbon should get shadow support, got {shadow}"
    );
    assert_eq!(
        split, None,
        "vivid green ribbon must not slice a filename in half"
    );
}

#[test]
fn panel_mode_unifies_polarity_and_protects_local_bright_bands() {
    // Predominantly dark panel with a bright white band in one row.
    let mut values = vec![patch([0.05, 0.08, 0.16]); 16];
    for col in 0..4 {
        values[4 + col] = patch([0.95, 0.95, 0.95]);
    }
    let grid = Grid {
        width: 4,
        height: 4,
        values,
    };
    let params = GlassFrame::new([64, 64], 0., 1., [0., 0., 64., 64.]);
    let sample = Sample::new(Arc::new(grid), &params);
    let light = sample.evaluate_panel([0., 0., 64., 64.], None);
    assert!(
        light,
        "predominantly dark panel should use unified white ink"
    );
    let clean_shadow = sample.evaluate_shadow_for_ink([0., 0., 64., 16.], light);
    let band_shadow = sample.evaluate_shadow_for_ink([0., 16., 64., 16.], light);
    assert_eq!(clean_shadow, 0.0, "clean dark row needs no shadow");
    assert!(
        band_shadow >= 0.65,
        "row over bright band needs protective shadow, got {band_shadow}"
    );
}

#[test]
fn calm_pastel_sky_stays_subtle_and_smooth_without_binary_cliff() {
    let uniform = |rgb: [f32; 3]| {
        let grid = Grid {
            width: 2,
            height: 2,
            values: vec![patch(rgb); 4],
        };
        let params = GlassFrame::new([64, 16], 0., 1., [0., 0., 64., 16.]);
        Sample::new(Arc::new(grid), &params)
    };
    let dark = uniform([0.08, 0.10, 0.16]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
    let sky_a = uniform([0.50, 0.54, 0.60]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
    let sky_b = uniform([0.55, 0.59, 0.66]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
    let sun = uniform([0.94, 0.91, 0.78]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
    assert_eq!(dark, 0.0, "clean dark background needs no shadow");
    assert!(
        sky_a <= 0.10 && sky_b <= 0.15,
        "hazy sky should stay subtle: {sky_a}, {sky_b}"
    );
    assert!(
        (sky_b - sky_a).abs() <= 0.10,
        "adjacent sky shades must not cliff: {sky_a} vs {sky_b}"
    );
    assert!(
        sun >= 0.55,
        "bright sun still gets protective shadow: {sun}"
    );
}

#[test]
fn wcag_contrast_deficit_is_zero_above_aa_and_avoids_halo_on_light_gray() {
    assert_eq!(contrast_deficit(4.5), 0.0);
    assert_eq!(contrast_deficit(7.8), 0.0);
    assert!(contrast_deficit(3.0) > 0.0 && contrast_deficit(3.0) < 0.2);
    assert!(contrast_deficit(1.5) > 0.7);
    assert_eq!(contrast_deficit(1.0), 1.0);

    // Dark ink over a light-gray backdrop (sRGB ~0.62, L ~0.34, WCAG 7.8:1)
    // has ample contrast and must not receive a white halo shadow.
    let grid = Grid {
        width: 2,
        height: 2,
        values: vec![patch([0.62, 0.62, 0.62]); 4],
    };
    let params = GlassFrame::new([64, 16], 0., 1., [0., 0., 64., 16.]);
    let sample = Sample::new(Arc::new(grid), &params);
    assert_eq!(
        sample.evaluate_shadow_for_ink([0., 0., 64., 16.], false),
        0.0,
        "high-contrast light gray needs no dark-ink halo"
    );
}

#[test]
fn uniform_backgrounds_choose_the_higher_contrast_ink_in_both_modes() {
    use luciddesk_ui::control_style::contrast_ratio;
    let params = GlassFrame::new([32, 16], 0., 1., [0., 0., 32., 16.]);
    let area = [0., 0., 32., 16.];
    for gray in 0..=255u8 {
        let sample = Sample::new(halves(gray, gray), &params);
        let bg = u32::from(gray) * 0x0001_0101;
        let white = contrast_ratio(bg, 0x00ff_ffff);
        let black = contrast_ratio(bg, 0);
        assert_eq!(sample.light(area, None), white > black, "local gray {gray}");
        assert_eq!(
            sample.evaluate_panel(area, None),
            white > black,
            "panel gray {gray}"
        );
    }
}

#[test]
fn glass_tint_changes_ink_on_the_same_wallpaper() {
    use luciddesk_core::Backdrop;
    let params = GlassFrame::new([32, 16], 0., 1., [0., 0., 32., 16.]);
    let area = [4., 4., 24., 8.];
    let wallpaper = Sample::new(halves(96, 96), &params);
    for dark in [false, true] {
        let glass = wallpaper.clone().through(Backdrop::LiquidGlass, dark);
        assert_eq!(glass.evaluate_panel(area, Some(!dark)), dark);
        assert_eq!(glass.light(area, Some(!dark)), dark);
    }
}

#[test]
fn repeated_poor_contrast_outweighs_marginal_gains_but_a_speck_does_not() {
    // Each gray mildly favors one ink, but the spots would bring that ink
    // below 2:1. The other ink clears 3:1 across the entire area.
    for (base, spot, initial) in [(0.42, 0.80, true), (0.50, 0.15, false)] {
        for rows in [3, 5] {
            let h = rows as f32 * 16.;
            let params = GlassFrame::new([112, h as u32], 0., 1., [0., 0., 112., h]);
            let area = [0., 0., 112., h];
            for spots in 1..=2 {
                let mut values = vec![patch([base; 3]); 7 * rows];
                values[..spots].fill(patch([spot; 3]));
                let grid = Grid {
                    width: 7,
                    height: rows,
                    values,
                };
                let sample = Sample::new(Arc::new(grid), &params);
                for previous in [None, Some(initial)] {
                    let light = if rows == 3 {
                        sample.light(area, previous)
                    } else {
                        sample.evaluate_panel(area, previous)
                    };
                    assert_eq!(light, if spots == 1 { initial } else { !initial });
                }
            }
        }
    }
}
