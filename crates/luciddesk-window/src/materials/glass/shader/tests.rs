use super::*;
use crate::composition::{ComApartment, gpu_device, read_swap_bgra};
use windows::Win32::Graphics::Dxgi::{
    Common::DXGI_FORMAT_UNKNOWN, DXGI_PRESENT, DXGI_SWAP_CHAIN_FLAG,
};

struct Pixels {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

#[test]
fn pipeline_tracks_the_device_and_drops_with_the_last_image() {
    let _sta = ComApartment::enter();
    let gpu = gpu_device().unwrap();
    let pipeline = Pipeline::shared(gpu.clone()).unwrap();
    assert!(Rc::ptr_eq(&pipeline, &Pipeline::shared(gpu).unwrap()));
    assert!(pipeline.upload(0, 1, &[]).is_err());
    assert!(pipeline.upload(2, 1, &[0; 4]).is_err());
    assert!(pipeline.live_image(u32::MAX, 1).is_err());
    let image = pipeline.upload(3, 1, &[255; 12]).unwrap();
    let weak = Rc::downgrade(&pipeline);
    drop(pipeline);
    assert!(weak.upgrade().is_some());
    drop(image);
    assert!(weak.upgrade().is_none());
}

#[test]
fn foreign_or_mismatched_textures_never_replace_a_live_frame() {
    let _sta = ComApartment::enter();
    let gpu = gpu_device().unwrap();
    let pipeline = Pipeline::shared(gpu.clone()).unwrap();
    let live = pipeline.live_image(32, 32).unwrap();
    let frame = pipeline.upload(32, 32, &[255; 32 * 32 * 4]).unwrap();
    live.copy_frame(&frame.texture).unwrap();
    assert!(live.copy_frame(&live.texture).is_err());
    let smaller = pipeline.live_image(16, 16).unwrap();
    assert!(live.copy_frame(&smaller.texture).is_err());

    let foreign = Pipeline::shared(GpuDevice::new_warp().unwrap()).unwrap();
    assert!(!Rc::ptr_eq(&pipeline, &foreign));
    let other = foreign.live_image(32, 32).unwrap();
    assert!(live.copy_frame(&other.texture).is_err());
    let params = GlassFrame::new([32, 32], 0., 1., [0., 0., 32., 32.]);
    let swap = gpu.create_swap_chain(32, 32).unwrap();
    assert!(other.draw_to(&swap, &params, &[]).is_err());
    let wrong = GlassFrame {
        size: [16, 32],
        ..params
    };
    assert!(live.draw_to(&swap, &wrong, &[]).is_err());
    live.draw_to(&swap, &params, &[]).unwrap();
    let pixels = read_swap_bgra(&swap).unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] > 200 && p[3] == 255)
    );
}

#[test]
fn nonblocking_readback_preserves_bgra_rows_with_driver_padding() {
    let _sta = ComApartment::enter();
    let gpu = GpuDevice::new_warp().unwrap();
    let pipeline = Pipeline::shared(gpu).unwrap();
    let image = pipeline
        .upload(48, 32, &[17, 61, 213, 255].repeat(48 * 32))
        .unwrap();
    let mut reader = image.readback().unwrap();
    assert!(reader.poll().unwrap().is_none());
    for _ in 0..2 {
        reader.request();
        assert!(reader.pending());
        unsafe {
            pipeline.immediate.Flush();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(rows) = reader.poll().unwrap() {
                assert_eq!(rows.size(), [3, 2]);
                assert_eq!(rows.rows().len(), 2);
                for row in rows.rows() {
                    assert_eq!(row, &[[17, 61, 213, 255]; 3]);
                }
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "staging texture did not become available"
            );
            std::thread::yield_now();
        }
        assert!(!reader.pending());
    }
}

#[test]
fn replay_samples_new_frames_and_matches_the_full_mip_chain() {
    let _sta = ComApartment::enter();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    let device = gpu_device().unwrap();
    let native = device.create_swap_chain(128, 128).unwrap();
    let full = device.create_swap_chain(128, 128).unwrap();
    let levels = 128_u32.ilog2() + 1;
    let (texture, view) = pipeline.texture(128, 128, levels).unwrap();
    let params = GlassFrame {
        lod: 2.25_f32.log2(),
        ..GlassFrame::new([128, 128], 16., 1.5, [0., 0., 128., 128.])
    };
    let mut recorded = None;
    for value in [0, 255, 64] {
        let pixels = Pixels {
            width: 128,
            height: 128,
            data: (0..128_u8)
                .flat_map(|y| (0..128_u8).flat_map(move |x| [value, y * 2, x * 2, 255]))
                .collect(),
        };
        let source = pipeline
            .upload(pixels.width, pixels.height, &pixels.data)
            .unwrap();
        source.draw_to(&full, &params, &[]).unwrap();
        unsafe {
            pipeline.immediate.UpdateSubresource(
                &texture,
                0,
                None,
                pixels.data.as_ptr().cast(),
                128 * 4,
                0,
            );
            pipeline.immediate.GenerateMips(&view);
        }
        if let Some(commands) = &recorded {
            unsafe { pipeline.immediate.ExecuteCommandList(commands, true) };
        } else {
            recorded = Some(pipeline.draw_regions(&native, &view, &params, &[]).unwrap());
        }
        let actual = read_swap_bgra(&native).unwrap();
        let expected = read_swap_bgra(&full).unwrap();
        assert_eq!(actual[4 * (64 * 128 + 64)], value);
        assert!(actual == expected);
        unsafe { native.Present(0, DXGI_PRESENT::default()).ok().unwrap() };
    }
    drop(recorded);
    unsafe {
        native
            .ResizeBuffers(
                0,
                144,
                96,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG::default(),
            )
            .unwrap();
    }
}

#[test]
fn grayscale_stripes_bend_and_split_only_in_the_bevel() {
    let _sta = ComApartment::enter();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    // Place the panel inside a larger striped wallpaper so outward convex
    // refraction pulls real stripes across the rim just like on the desktop.
    let pixels = Pixels {
        width: 192,
        height: 192,
        data: (0..192 * 192)
            .flat_map(|i| {
                let value = if (i / 192) % 9 < 4 { 255 } else { 0 };
                [value, value, value, 255]
            })
            .collect(),
    };
    let view = pipeline
        .upload(pixels.width, pixels.height, &pixels.data)
        .unwrap();
    let native = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let params = GlassFrame::new([128, 128], 16., 1., [32., 32., 192., 192.]);
    view.draw_to(&native, &params, &[]).unwrap();
    let output = read_swap_bgra(&native).unwrap();
    let sample = |x: usize, y: usize| {
        let i = 4 * (y * 128 + x);
        let src = 4 * ((y + 32) * 192 + (x + 32));
        (output[i], output[i + 1], output[i + 2], pixels.data[src])
    };
    let mut displaced = 0;
    let mut separated = 0;
    for y in 0..38 {
        let (_, green, _, original) = sample(64, y);
        displaced += usize::from(green.abs_diff(original) > 64);
        // Check corner-focused 7-band dispersion near the curved top-left quadrant.
        let (blue, _, red, _) = sample(24, y);
        separated += usize::from(blue.abs_diff(red) > 32);
    }
    assert!(
        displaced >= 6 && separated >= 3,
        "{displaced} displaced, {separated} dispersed"
    );
    for y in 42..86 {
        let (blue, green, red, original) = sample(64, y);
        assert_eq!((blue, green, red), (original, original, original));
    }
}

#[test]
fn bevel_preserves_order_along_straight_edges_and_across_corners() {
    let _sta = ComApartment::enter();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    let native = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();

    // Green increases with depth below the top edge. Blue increases across
    // the top-left diagonal, where the shortest-wavelength rays bend most.
    // Place the 128x128 panel inside a 256x256 wallpaper so outward convex
    // refraction samples real pixels around the edges without clamping to (0,0).
    let input = Pixels {
        width: 256,
        height: 256,
        data: (0..256 * 256)
            .flat_map(|i: i32| {
                let (x, y) = (i % 256, i / 256);
                [
                    u8::try_from((128 + (x - y) * 12).clamp(0, 255)).unwrap(),
                    u8::try_from(y * 2).unwrap_or(255),
                    0,
                    255,
                ]
            })
            .collect(),
    };
    let image = pipeline
        .upload(input.width, input.height, &input.data)
        .unwrap();
    for optics in [0., 0.30, 1.0, 1.32] {
        for radius in [0., 6., 12., 22.] {
            let params = GlassFrame {
                optics,
                ..GlassFrame::new([128, 128], radius, 1., [64., 64., 256., 256.])
            };
            image.draw_to(&native, &params, &[]).unwrap();
            let out = read_swap_bgra(&native).unwrap();
            let channel = |x: usize, y: usize, c: usize| out[4 * (128 * y + x) + c];
            for d in 1..48 {
                if optics == 0.0 {
                    assert!(
                        channel(64, d, 1) >= channel(64, d - 1, 1),
                        "edge optics={optics} radius={radius} at {d}"
                    );
                }
                if f32::from(u8::try_from(d).unwrap()) >= radius * 0.3 {
                    assert!(
                        channel(d + 1, d, 0) > channel(d, d + 1, 0),
                        "corner optics={optics} radius={radius} at {d}"
                    );
                }
            }
        }
    }
}

#[test]
fn strength_scales_refraction_and_keeps_uniform_neutrals_balanced() {
    let _sta = ComApartment::enter();
    let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
    let native = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();

    // Uniform neutral gray must keep balanced R == G == B across the entire
    // bevel under 5-tap dispersion (no chromatic cast).
    let neutral = Pixels {
        width: 128,
        height: 128,
        data: [128, 128, 128, 255].repeat(128 * 128),
    };
    let view = pipeline
        .upload(neutral.width, neutral.height, &neutral.data)
        .unwrap();
    let params = GlassFrame {
        optics: 1.0,
        ..GlassFrame::new([128, 128], 16., 1., [0., 0., 128., 128.])
    };
    view.draw_to(&native, &params, &[]).unwrap();
    let out = read_swap_bgra(&native).unwrap();
    for pixel in out.as_chunks::<4>().0 {
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
        assert_eq!(pixel[3], 255);
    }

    // Stronger optics must increase bevel displacement on a smooth gradient.
    let gradient = Pixels {
        width: 192,
        height: 192,
        data: (0..192 * 192)
            .flat_map(|i| {
                let v = u8::try_from((i / 192) * 2).unwrap_or(255);
                [v, v, v, 255]
            })
            .collect(),
    };
    let view = pipeline
        .upload(gradient.width, gradient.height, &gradient.data)
        .unwrap();
    let measure = |optics: f32| -> u32 {
        let params = GlassFrame {
            optics,
            ..GlassFrame::new([128, 128], 16., 1., [32., 32., 192., 192.])
        };
        view.draw_to(&native, &params, &[]).unwrap();
        let out = read_swap_bgra(&native).unwrap();
        (0..24)
            .map(|y| {
                u32::from(
                    out[4 * (y * 128 + 64) + 1]
                        .abs_diff(gradient.data[4 * ((y + 32) * 192 + 96) + 1]),
                )
            })
            .sum()
    };
    let low = measure(0.30);
    let mid = measure(1.0);
    let high = measure(1.32);
    assert!(
        low > 0 && low < mid && mid < high,
        "low={low} mid={mid} high={high}"
    );

    // Dark theme tint (-1) darkens a neutral gray backdrop while Light (+1) brightens it.
    let view = pipeline
        .upload(neutral.width, neutral.height, &neutral.data)
        .unwrap();
    let sample_center = |theme_tint: f32| -> u8 {
        let params = GlassFrame {
            optics: 1.0,
            theme_tint,
            ..GlassFrame::new([128, 128], 16., 1., [0., 0., 128., 128.])
        };
        view.draw_to(&native, &params, &[]).unwrap();
        let out = read_swap_bgra(&native).unwrap();
        out[4 * (64 * 128 + 64) + 1]
    };
    let dark_center = sample_center(-1.0);
    let light_center = sample_center(1.0);
    assert!(
        dark_center < 128 && light_center > 128,
        "dark={dark_center} light={light_center}"
    );
}
