use super::*;

#[test]
fn slider_keeps_rails_and_center_tick_out_of_the_translucent_thumb() {
    let bounds = Bounds::new(0.0, 0.0, 196.0, 32.0);
    let state = State {
        enabled: true,
        active: false,
        focused: false,
    };
    for (centered, channel) in [(true, None), (false, Some(0))] {
        for value in [0.0, 25.0, 45.5, 49.0, 50.0, 51.0, 54.5, 75.0, 100.0] {
            let mut canvas = RecordingCanvas::default();
            let thumb = motion::SliderThumb::default();
            SliderControl {
                value,
                max: 100.0,
                centered,
                channel,
                inset: 8.0,
            }
            .paint(&mut canvas, bounds, state, thumb, 0.0, 0.0);
            let cx = canvas.circles.last().unwrap().0;
            assert_eq!(cx, 8.0 + 180.0 * (value / 100.0));
            let clear = thumb.outer - 1.0;
            assert!(canvas.colors.iter().all(|(b, _)| {
                b.width > 0.0 && (b.x + b.width <= cx - clear || b.x >= cx + clear)
            }));
            let tick = canvas.colors.iter().find(|(b, _)| b.height == 10.0);
            if centered && (value - 50.0).abs() == 4.5 {
                let alpha = tick.unwrap().1[3];
                assert!(alpha > 0.0 && alpha < 1.0);
            } else {
                assert_eq!(tick.is_some(), centered && (cx - 98.0).abs() > thumb.outer);
            }
            let active = canvas
                .colors
                .iter()
                .find(|(b, c)| b.height == 4.0 && c[3] == 1.0);
            let origin = if centered { 98.0 } else { 8.0 };
            assert_eq!(active.is_some(), (cx - origin).abs() > thumb.outer);
        }
    }
}

#[test]
fn slider_feathers_the_rim_but_keeps_the_value_dot_opaque() {
    let bounds = Bounds::new(0.0, 0.0, 196.0, 32.0);
    let slider = SliderControl {
        value: 1.0,
        max: 4.0,
        centered: false,
        channel: None,
        inset: 8.0,
    };
    for dark in [false, true] {
        for (enabled, hover, press) in [(true, 0.0, 0.0), (true, 1.0, 1.0), (false, 1.0, 1.0)] {
            let mut canvas = RecordingCanvas {
                dark,
                ..Default::default()
            };
            let state = State {
                enabled,
                active: false,
                focused: true,
            };
            let thumb = if enabled && press > 0.0 {
                motion::SliderThumb {
                    outer: 9.5,
                    inner: 4.0,
                }
            } else {
                motion::SliderThumb::default()
            };
            slider.paint(&mut canvas, bounds, state, thumb, hover, press);
            let (_, radius, dot) = canvas.circles.pop().unwrap();
            assert_eq!(radius, thumb.inner);
            assert_eq!(dot, Palette::rgba(canvas.palette().accent, 1.0));
            assert!(
                canvas
                    .circles
                    .iter()
                    .all(|(_, _, c)| c[3] > 0.0 && c[3] < 1.0)
            );
            assert!(
                canvas
                    .circles
                    .iter()
                    .filter(|(_, r, _)| *r > thumb.outer)
                    .count()
                    >= 2
            );
            let halo = canvas.circles.iter().any(|(_, _, c)| c[..3] == dot[..3]);
            assert_eq!(halo, enabled && hover > 0.0);
            assert_eq!(!canvas.strokes.is_empty(), enabled);
        }
    }
}

#[test]
fn slider_input_matches_the_rail_and_keeps_keyboard_endpoints() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_TAB,
    };
    let bounds = Bounds::new(9.0, 0.0, 110.0, 32.0);
    for (x, expected) in [
        (12.0, 0.0),
        (19.0, 0.0),
        (64.0, 0.5),
        (109.0, 1.0),
        (120.0, 1.0),
    ] {
        assert_eq!(SliderControl::fraction_at(bounds, x, 10.0), expected);
    }
    assert_eq!(SliderControl::fraction_at(bounds, 64.0, 70.0), 0.0);
    let step = |key, value| SliderControl::key_step(key, value, (-2.0, 2.0), 0.5);
    assert_eq!(step(VK_LEFT, -1.75), Some(-2.0));
    assert_eq!(step(VK_RIGHT, 1.75), Some(2.0));
    assert_eq!(step(VK_HOME, 1.0), Some(-2.0));
    assert_eq!(step(VK_END, -1.0), Some(2.0));
    assert_eq!(step(VK_TAB, 1.0), None);
}
