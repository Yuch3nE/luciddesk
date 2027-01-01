//! Exercise real control paint paths through a software Direct2D target.
//! Compare flat interiors and changes between frames, not machine-specific glyph bitmaps.
use super::{Frame, Palette, Renderer};
use crate::controls::{
    Bounds, ButtonKind, ProgressBar, Segment, SegmentLayout, SegmentedTrack, State, TextField,
    Toggle, Tone, motion::ControlMotion,
};
use luciddesk_window::interop::bitmap::with_dib;
use windows::canvas::Rect;
use windows_sys::Win32::Foundation::RECT;

const REST: State = State {
    enabled: true,
    active: false,
    focused: false,
};
const FOCUS: State = State {
    focused: true,
    ..REST
};

struct Target {
    renderer: Renderer,
    palette: Palette,
    scale: f32,
}

struct Image {
    pixels: Vec<u32>,
    width: usize,
}

impl Image {
    fn rgb(&self, x: usize, y: usize) -> u32 {
        self.pixels[y * self.width + x] & 0x00ff_ffff
    }

    fn changed(&self, other: &Self) -> impl Iterator<Item = (usize, usize)> {
        self.pixels
            .iter()
            .zip(&other.pixels)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some((i % self.width, i / self.width)))
    }
}

impl Target {
    fn px(&self, dip: f32) -> usize {
        let value = (dip * self.scale).round();
        assert!((0.0..=448.0).contains(&value));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Rounded and checked against the maximum test bitmap size above"
        )]
        let pixel = value as usize;
        pixel
    }

    fn paint(&self, draw: impl Fn(&mut Frame<'_>)) -> Image {
        let width = self.px(224.0);
        let height = self.px(48.0);
        let rect = RECT {
            right: i32::try_from(width).unwrap(),
            bottom: i32::try_from(height).unwrap(),
            ..Default::default()
        };
        let mut pixels = Vec::new();
        assert!(with_dib(
            std::ptr::null_mut(),
            rect.right,
            rect.bottom,
            |dib| {
                self.renderer
                    .draw(
                        dib.dc(),
                        rect,
                        self.scale,
                        &self.palette,
                        Palette::rgba(self.palette.card, 1.0),
                        &|frame, _| draw(frame),
                    )
                    .unwrap();
                pixels.extend_from_slice(dib.pixels());
                true
            }
        ));
        assert_eq!(pixels.len(), width * height);
        Image { pixels, width }
    }
}

fn themes_and_scales(check: impl Fn(&Target)) {
    for dark in [false, true] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let target = Target {
                renderer: Renderer::new(super::super::wide("Segoe UI")).unwrap(),
                palette: Palette::defaults(dark),
                scale,
            };
            check(&target);
        }
    }
}

#[test]
fn segmented_selection_has_balanced_pixel_insets_at_both_ends() {
    themes_and_scales(|target| {
        let layout = SegmentLayout::fit([70.5, 50.0], 208.0, 208.0).unwrap();
        let track = Rect::from_xywh(8.3, 8.6, layout.width(), 32.0);
        let cells: Vec<_> = layout.items(track).collect();
        let draw = |selected| {
            target.paint(|frame| {
                let items = cells
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(i, bounds)| Segment {
                        bounds,
                        selected: selected == Some(i),
                        state: REST,
                        motion: ControlMotion::default(),
                    });
                SegmentedTrack::paint(frame, track, target.scale, items, None);
            })
        };
        let base = draw(None);
        let inset = target.px(3.0);
        let top = target.px(track.top);
        let bottom = target.px(track.bottom);
        for (i, x) in [60.0, 160.0].into_iter().enumerate() {
            let selected = draw(Some(i));
            let x = target.px(x);
            let changed: Vec<_> = (top..bottom)
                .filter(|&y| base.rgb(x, y) != selected.rgb(x, y))
                .collect();
            assert_eq!(
                changed.first(),
                Some(&(top + inset)),
                "scale {}",
                target.scale
            );
            assert_eq!(
                changed.last(),
                Some(&(bottom - inset - 1)),
                "scale {}",
                target.scale
            );
            let y = target.px(24.0);
            assert_eq!(selected.rgb(x, y), target.palette.segment_active);
            let edge = if i == 0 {
                target.px(track.left) + inset
            } else {
                target.px(track.right) - inset - 1
            };
            let outside = if i == 0 { edge - 1 } else { edge + 1 };
            assert_ne!(base.rgb(edge, y), selected.rgb(edge, y));
            assert_eq!(base.rgb(outside, y), selected.rgb(outside, y));
        }
    });
}

#[test]
fn primary_button_focus_preserves_fill_and_text_stays_inside_content() {
    themes_and_scales(|target| {
        let bounds = Bounds::new(8.0, 8.0, 120.0, 32.0);
        let draw = |state, label| {
            target.paint(|frame| {
                ButtonKind::Primary.paint(frame, bounds, label, state);
            })
        };
        let base = draw(REST, "");
        let focused = draw(FOCUS, "");
        let disabled = draw(
            State {
                enabled: false,
                ..FOCUS
            },
            "",
        );
        let x = target.px(68.0);
        let y = target.px(24.0);
        assert_eq!(base.rgb(x, y), target.palette.accent);
        assert_eq!(focused.rgb(x, y), target.palette.accent);
        assert_eq!(disabled.rgb(x, y), target.palette.disabled_surface);
        assert_eq!(focused.rgb(x, target.px(11.0)), target.palette.on_accent);
        assert_eq!(base.rgb(x, target.px(11.0)), target.palette.accent);
        let text = draw(REST, "Apply");
        assert!(base.changed(&text).count() > 10);
        for (x, y) in base.changed(&text) {
            assert!((target.px(16.0)..target.px(120.0)).contains(&x));
            assert!((target.px(8.0)..target.px(40.0)).contains(&y));
        }
    });
}

#[test]
fn toggle_thumb_travels_and_focus_stays_outside_the_track() {
    themes_and_scales(|target| {
        let slot = Rect::from_xywh(8.0, 8.0, Toggle::WIDTH, 32.0);
        let bounds = Toggle::hit_bounds(slot).into();
        let draw = |selected, state| {
            target.paint(|frame| {
                Toggle {
                    selected,
                    progress: f32::from(u8::from(selected)),
                }
                .paint_animated(frame, bounds, state, 0.0, 0.0)
                .unwrap();
            })
        };
        let off = draw(false, REST);
        let on = draw(true, REST);
        let focus = draw(true, FOCUS);
        let left = target.px(21.0);
        let right = target.px(41.0);
        let y = target.px(24.0);
        assert_eq!(off.rgb(left, y), target.palette.toggle_off_thumb);
        assert_eq!(on.rgb(right, y), target.palette.on_accent);
        // A white thumb can match the uncovered light card. Compare each
        // thumb with its own track, keeping the sampled row constant.
        assert_eq!(off.rgb(right, y), target.palette.card);
        assert_ne!(off.rgb(left, y), off.rgb(right, y));
        assert_ne!(on.rgb(right, y), on.rgb(left, y));
        assert_eq!(focus.rgb(right, y), on.rgb(right, y));
        assert!(focus.changed(&on).any(|(_, y)| y < target.px(14.0)));
    });
}

#[test]
fn progress_fill_tracks_fraction_and_clamps_at_both_edges() {
    themes_and_scales(|target| {
        let draw = |fraction| {
            target.paint(|frame| {
                ProgressBar::paint_fraction_with_tone(
                    frame,
                    Bounds::new(8.0, 20.0, 200.0, 8.0),
                    fraction,
                    Tone::Success,
                );
            })
        };
        let empty = draw(0.0);
        assert_eq!(empty.changed(&draw(-0.3)).count(), 0);
        assert_eq!(draw(1.0).changed(&draw(1.3)).count(), 0);
        let y = target.px(24.0);
        for (fraction, end) in [(0.001, 16.0), (0.25, 58.0), (0.5, 108.0), (1.0, 208.0)] {
            let image = draw(fraction);
            let end = target.px(end);
            assert_eq!(image.rgb(end - 2, y), target.palette.success);
            assert_eq!(image.rgb(end, y), empty.rgb(end, y));
            assert!(
                !image
                    .changed(&empty)
                    .any(|(x, _)| x < target.px(8.0) || x >= end)
            );
        }
    });
}

#[test]
fn text_field_keeps_its_fill_when_focused_and_drops_focus_when_disabled() {
    themes_and_scales(|target| {
        let draw = |state| {
            target.paint(|frame| {
                TextField::paint(frame, Bounds::new(8.0, 8.0, 200.0, 32.0), state);
            })
        };
        let idle = draw(REST);
        let focus = draw(FOCUS);
        let disabled = draw(State {
            enabled: false,
            ..FOCUS
        });
        let x = target.px(108.0);
        let y = target.px(24.0);
        assert_eq!(idle.rgb(x, y), target.palette.button);
        assert_eq!(focus.rgb(x, y), idle.rgb(x, y));
        assert_eq!(disabled.rgb(x, y), target.palette.disabled_surface);
        let top = target.px(8.0);
        assert_eq!(focus.rgb(x, top), target.palette.accent);
        assert_ne!(disabled.rgb(x, top), target.palette.accent);
        assert!(idle.changed(&focus).all(|(x, y)| {
            (target.px(8.0)..target.px(208.0)).contains(&x) && (top..target.px(40.0)).contains(&y)
        }));
    });
}
