//! Interactive, repeatable measurements; no timing thresholds in CI.
use super::Renderer;
use std::time::{Duration, Instant};

#[test]
#[ignore = "Manual hot-path benchmark; run alone on an interactive desktop"]
fn paint_hot_path_latency() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let device = crate::pane::native_graphics::gpu_device().unwrap();
    let offscreen = crate::pane::canvas::Offscreen::new(&device, 1000, 680).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = crate::pane::tests::test_model("Paint benchmark");
    model.folder = Some(std::path::PathBuf::from(r"C:\Benchmark"));
    model.items = (0..1200)
        .map(|i| crate::pane::Item {
            identity: luciddesk_core::ShellIdentity::Namespace {
                parsing_name: format!("hot:{i}"),
            },
            label: format!("Document {i} · 项目资料"),
            details: crate::pane::ItemDetails {
                size: Some(131_072 + i * 1_048_576),
                ..Default::default()
            },
            image: Some(std::sync::Arc::new(crate::pane::assets::Pixels {
                width: 128,
                height: 128,
                data: [60, 100, i as u8, 255].repeat(128 * 128),
            })),
        })
        .collect();
    for (scenario, count) in [
        ("cold_scroll", 24),
        ("grid_hover", 240),
        ("grid_partial", 240),
        ("details_hover", 240),
        ("details_partial", 240),
    ] {
        model.list_view = scenario.starts_with("details");
        model.scroll = 0;
        model.hovered_item = None;
        let grid = model.grid(800.0, 544.0);
        renderer.release_device_resources();
        if scenario != "cold_scroll" {
            for _ in 0..32 {
                renderer
                    .paint_animated(&offscreen.target, 1000, 680, 1.25, &model, false, false)
                    .unwrap();
            }
        }
        let mut times = Vec::with_capacity(count);
        let mut uploads = 0;
        for frame in 0..count {
            if scenario == "cold_scroll" {
                model.scroll = 6 * frame;
            }
            let hover = Some(frame % 12);
            let damage = if scenario.ends_with("_partial") {
                super::Redraw::hover(&model, grid, 1.25, hover)
            } else {
                super::Redraw::Full
            };
            model.hovered_item = hover;
            let before = renderer.viewport.image_uploads;
            let start = Instant::now();
            let (_, dirty) = renderer
                .paint_window(
                    &offscreen.target,
                    1000,
                    680,
                    1.25,
                    &model,
                    false,
                    false,
                    damage.region().copied(),
                )
                .unwrap();
            times.push(start.elapsed());
            assert_eq!(dirty.is_some(), scenario.ends_with("_partial"));
            uploads = uploads.max(renderer.viewport.image_uploads - before);
        }
        println!("{scenario} max_uploads_per_frame={uploads}");
        report(scenario, &mut times);
    }
}

fn report(name: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    println!(
        "{name} n={} p50_us={} p95_us={}",
        samples.len(),
        samples[samples.len() / 2].as_micros(),
        samples[samples.len() * 95 / 100].as_micros()
    );
}

#[test]
#[ignore = "Manual GPU benchmark; timings are not CI assertions"]
fn warm_pane_draw_latency() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let device = crate::pane::native_graphics::gpu_device().unwrap();
    let surface = crate::pane::canvas::Offscreen::new(&device, 640, 480).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let mut model = crate::pane::tests::test_model("Desktop resources");
    let image = std::sync::Arc::new(crate::pane::assets::Pixels {
        width: 32,
        height: 32,
        data: [60, 100, 180, 255].repeat(32 * 32),
    });
    model.items = (0..48)
        .map(|i| crate::pane::Item {
            details: crate::pane::ItemDetails::default(),
            identity: luciddesk_core::ShellIdentity::Namespace {
                parsing_name: format!("test:{i}"),
            },
            label: format!("Document {i}"),
            image: Some(image.clone()),
        })
        .collect();
    for list in [false, true] {
        model.list_view = list;
        for _ in 0..20 {
            renderer
                .paint(&surface.target, 640, 480, 1.0, &model)
                .unwrap();
        }
        let mut times = Vec::new();
        for frame in 0..300 {
            model.hovered_item = Some(frame % 12);
            let start = Instant::now();
            renderer
                .paint(&surface.target, 640, 480, 1.0, &model)
                .unwrap();
            times.push(start.elapsed().as_micros());
        }
        times.sort_unstable();
        println!(
            "list={list} draw_p50_us={} draw_p95_us={}",
            times[150], times[285]
        );
    }
}
