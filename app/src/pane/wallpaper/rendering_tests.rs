//! Integration checks for the shared GPU renderer and pane-specific ink sampling.
use crate::pane::{assets::Pixels, native_graphics::gpu_device};
use luciddesk_window::{
    composition::read_swap_bgra,
    materials::glass::{GlassFrame, shader::Pipeline},
};

#[test]
fn shared_wallpaper_matches_each_monitors_pixels_and_ink_across_the_seam() {
    use super::{
        Grid, Sample,
        desktop::{Monitor, layout},
    };
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    let monitor = |left, right| Monitor {
        bounds: RECT {
            left,
            top: 0,
            right,
            bottom: 128,
        },
        image: 0,
        placement: DWPOS_STRETCH,
    };
    let monitors = [monitor(-256, 0), monitor(0, 128)];
    let placement = layout(&monitors, [-64, 0], [128, 128], |_| [256., 128.]).unwrap();
    let regions = placement.regions.unwrap();
    let pixels = Pixels {
        width: 256,
        height: 128,
        data: (0..256 * 128)
            .flat_map(|i| {
                let v = if i % 256 >= 128 { 255 } else { 0 };
                [v, v, v, 255]
            })
            .collect(),
    };
    let view = pipeline
        .upload(pixels.width, pixels.height, &pixels.data)
        .unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let params = GlassFrame {
        optics: 1.,
        theme_tint: -1.,
        ..GlassFrame::new([128, 128], 8., 1.5, placement.mapping)
    };
    view.draw_to(&swap, &params, &regions).unwrap();
    let combined = read_swap_bgra(&swap).unwrap();
    // Compare both halves to independent full-panel renders, including the seam
    // and the outer rim. The smaller display needs a different texture LOD.
    for (start, mapping, lod) in [
        (0, [192., 0., 256., 128.], 0.),
        (64, [-64., 0., 128., 128.], 1.),
    ] {
        let mut reference = params;
        reference.mapping = mapping;
        reference.lod = lod;
        view.draw_to(&swap, &reference, &[]).unwrap();
        let expected = read_swap_bgra(&swap).unwrap();
        for y in 0..128 {
            let at = (y * 128 + start) * 4;
            assert!(
                combined[at..at + 256] == expected[at..at + 256],
                "x={start}, y={y}"
            );
        }
    }
    let mut sample = Sample::new(Grid::still(&pixels), &params);
    sample.regions = Some(regions);
    // At 150% DPI the monitor boundary falls at 42.67 DIP.
    assert!(!sample.evaluate_panel([30., 20., 12., 12.], None));
    assert!(sample.evaluate_panel([43., 20., 12., 12.], None));
}

#[test]
fn sampled_body_matches_glass_pixels_across_tints_strengths_and_heights() {
    use super::{Grid, Sample};
    use luciddesk_core::Backdrop;
    use luciddesk_window::materials::glass::optics_scale;

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    for [r, g, b] in [[0, 0, 0], [255; 3], [118; 3], [226, 51, 24], [13, 86, 209]] {
        let pixels = Pixels {
            width: 128,
            height: 128,
            data: [b, g, r, 255].repeat(128 * 128),
        };
        let grid = Grid::still(&pixels);
        let view = pipeline
            .upload(pixels.width, pixels.height, &pixels.data)
            .unwrap();
        for dark in [false, true] {
            for strength in [0, 25, 50, 75, 100] {
                let params = GlassFrame {
                    optics: optics_scale(strength),
                    theme_tint: if dark { -1. } else { 1. },
                    ..GlassFrame::new([128, 128], 8., 1., [0., 0., 128., 128.])
                };
                view.draw_to(&swap, &params, &[]).unwrap();
                let frame = read_swap_bgra(&swap).unwrap();
                let sample = Sample::new(grid.clone(), &params)
                    .through(Backdrop::LiquidGlass.with_strength(strength), dark);
                for y in [28, 64, 99] {
                    let bg = sample.panel_grid([64., y as f32 + 0.5, 0., 0.])[0];
                    let at = 4 * (y * 128 + 64);
                    let actual = [frame[at + 2], frame[at + 1], frame[at]];
                    for (v, byte) in bg.into_iter().zip(actual) {
                        assert!(
                            (v * 255. - f32::from(byte)).abs() <= 1.01,
                            "{r},{g},{b} dark={dark} strength={strength} y={y} {bg:?} vs {actual:?}"
                        );
                    }
                }
            }
        }
    }
}
