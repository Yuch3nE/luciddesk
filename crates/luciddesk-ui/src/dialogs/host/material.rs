use crate::control_style::ElevationGradient;
pub(super) use luciddesk_window::interop::{
    bitmap::{Dib, with_dib},
    region::{apply_rounded_region, rounded_sdf},
};
use std::mem::size_of;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
};

fn set_window_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        );
    }
}

pub(super) fn configure_frame(hwnd: HWND, dark: bool) {
    luciddesk_window::composition::disable_window_transitions(hwnd);
    set_window_attribute(hwnd, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED as u32);
    set_window_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set_window_attribute(hwnd, DWMWA_BORDER_COLOR, 0xffff_fffe);
    set_window_attribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND as u32,
    );
    // A system backdrop can fill the rectangle outside an applied HWND region.
    set_window_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE as u32);
}

pub(super) fn opaque_surface(rgb: u32) -> [f32; 4] {
    let [b, g, r, _] = rgb.to_le_bytes();
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        1.0,
    ]
}

/// `RichEdit` fills its own solid background even in `WM_PRINTCLIENT`. Replace that
/// matte in the existing buffer, keeping ink opaque and softening glyph edges.
pub(super) fn paint_notes_control(
    dc: HDC,
    rect: RECT,
    matte: u32,
    surface: [f32; 4],
    draw: impl Fn(HDC, RECT),
) -> bool {
    const FRINGE: u8 = 64;
    paint_dib(dc, rect, |dib, width, height| {
        dib.draw(|memory| {
            draw(
                memory,
                RECT {
                    right: width,
                    bottom: height,
                    ..RECT::default()
                },
            )
        });
        let bgra = encode_bgra(surface);
        let fill = u32::from_le_bytes(bgra);
        let [mb, mg, mr, _] = matte.to_le_bytes();
        let transparent = u16::from(255 - bgra[3]);
        for pixel in dib.pixels() {
            let rgb = *pixel & 0x00ff_ffff;
            if rgb == matte {
                *pixel = fill;
                continue;
            }
            let [b, g, r, _] = rgb.to_le_bytes();
            let delta = b.abs_diff(mb).max(g.abs_diff(mg)).max(r.abs_diff(mr));
            // Fade only the low-contrast fringe. Subtract the matte's contribution
            // so DWM receives premultiplied color, even for ClearType.
            if delta >= FRINGE {
                *pixel = rgb | 0xff00_0000;
                continue;
            }
            let missing = transparent * u16::from(FRINGE - delta) / u16::from(FRINGE);
            let removed =
                |base: u8| u8::try_from((u16::from(base) * missing + 127) / 255).unwrap_or(255);
            let alpha = 255 - removed(255);
            let channel = |c: u8, base| c.saturating_sub(removed(base)).min(alpha);
            *pixel = u32::from_le_bytes([channel(b, mb), channel(g, mg), channel(r, mr), alpha]);
        }
    })
}

pub(super) fn source_over(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let a = src[3].clamp(0.0, 1.0);
    let inv = 1.0 - a;
    [
        src[0] * a + dst[0] * inv,
        src[1] * a + dst[1] * inv,
        src[2] * a + dst[2] * inv,
        a + dst[3] * inv,
    ]
}

pub(super) fn encode_bgra(premul: [f32; 4]) -> [u8; 4] {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_u8(premul[2]),
        to_u8(premul[1]),
        to_u8(premul[0]),
        to_u8(premul[3]),
    ]
}

pub(super) fn sample_gradient(gradient: ElevationGradient, t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let stop = gradient.stop.clamp(0.01, 0.99);
    let (a, b, local) = if t <= stop {
        (gradient.top, gradient.mid, t / stop)
    } else {
        (gradient.mid, gradient.bottom, (t - stop) / (1.0 - stop))
    };
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * local)
}

/// GDI controls leave zero alpha in a DIB. Force opaque pixels before DWM
/// composites the control over the extended frame.
pub(super) fn paint_opaque_buffered(dc: HDC, rect: RECT, paint: impl Fn(HDC, RECT)) {
    if !paint_dib(dc, rect, |dib, width, height| {
        let local = RECT {
            right: width,
            bottom: height,
            ..RECT::default()
        };
        dib.draw(|memory| paint(memory, local));
        for pixel in dib.pixels() {
            *pixel |= 0xff00_0000;
        }
    }) {
        paint(dc, rect);
    }
}

fn paint_dib(dc: HDC, rect: RECT, fill: impl FnOnce(&mut Dib, i32, i32)) -> bool {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return true;
    }
    with_dib(dc, width, height, |dib| {
        fill(dib, width, height);
        unsafe {
            BitBlt(
                dc,
                rect.left,
                rect.top,
                width,
                height,
                dib.dc(),
                0,
                0,
                SRCCOPY,
            ) != 0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::{
        Icon, Palette, Text,
        render::{CaptionIcon, Renderer},
        wide,
    };
    use super::*;
    use std::ptr::null_mut;
    use windows::core::Owned;

    #[test]
    fn opaque_controls_only_replace_pixels_inside_their_bounds() {
        assert!(with_dib(null_mut(), 4, 2, |dib| {
            dib.pixels().fill(0);
            let bounds = RECT {
                left: 1,
                top: 1,
                right: 3,
                bottom: 2,
            };
            paint_opaque_buffered(dib.dc(), bounds, |dc, local| unsafe {
                let brush = CreateSolidBrush(0x0056_3412);
                FillRect(dc, &local, brush);
                DeleteObject(brush);
            });
            unsafe {
                GdiFlush();
            }
            assert_eq!(dib.pixels(), &[0, 0, 0, 0, 0, 0xff12_3456, 0xff12_3456, 0]);
            true
        }));
    }

    #[test]
    fn icon_badge_paints_antialiased_circle_with_transparent_corners() {
        let renderer = Renderer::new(wide("Segoe UI")).unwrap();
        let palette = Palette::for_theme(true);
        assert!(with_dib(null_mut(), 24, 24, |dib| {
            let rect = RECT {
                right: 24,
                bottom: 24,
                ..RECT::default()
            };
            renderer
                .draw(dib.dc(), rect, 1.0, &palette, [0.0; 4], &|canvas, local| {
                    canvas.badge(local, crate::control_style::INFO, 0x4f_b3_f6, true);
                })
                .unwrap();
            let pixels = dib.pixels();
            assert_eq!(pixels[0], 0);
            assert!((10..120).contains(&(pixels[12 * 24 + 3] >> 24)));
            assert!(pixels.iter().any(|px| px >> 24 > 200));
            true
        }));
    }

    #[test]
    fn text_and_clipped_footer_preserve_premultiplied_alpha() {
        let renderer = Renderer::new(wide("Segoe UI")).unwrap();
        let palette = Palette::for_theme(true);
        assert!(with_dib(null_mut(), 80, 40, |dib| {
            let rect = RECT {
                right: 80,
                bottom: 40,
                ..RECT::default()
            };
            for rgb in [0x00_00_00, 0xff_ff_ff] {
                renderer
                    .draw(dib.dc(), rect, 1.0, &palette, [0.0; 4], &|canvas, local| {
                        canvas.label(local, &wide("Ink"), Text::Body, rgb);
                        canvas.background(RECT { top: 30, ..local }, [0.25, 0.0, 0.0, 0.5]);
                    })
                    .unwrap();
                let (body, footer) = dib.pixels().split_at(80 * 30);
                assert_eq!(body[79], 0);
                assert!(body.iter().any(|px| px >> 24 > 200));
                for px in body {
                    let [b, g, r, a] = px.to_le_bytes();
                    assert_eq!([b, g, r], [if rgb == 0 { 0 } else { a }; 3]);
                }
                assert!(footer.iter().all(|px| *px == 0x8040_0000));
            }
            true
        }));
    }

    #[test]
    fn notes_veil_keeps_ink_opaque_and_edges_premultiplied() {
        assert!(with_dib(null_mut(), 3, 1, |dib| {
            let bounds = RECT {
                right: 3,
                bottom: 1,
                ..RECT::default()
            };
            for (matte, edge, ink) in [
                (0x0020_2020, 0x0040_4040, 0x00ff_ffff),
                (0x00ff_ffff, 0x00df_dfdf, 0),
            ] {
                let surface = opaque_surface(matte).map(|channel| channel * 0.5);
                assert!(paint_notes_control(
                    dib.dc(),
                    bounds,
                    matte,
                    surface,
                    |dc, _| unsafe {
                        for (left, color) in [(0, matte), (1, edge), (2, ink)] {
                            let brush = CreateSolidBrush(color);
                            let rect = RECT {
                                left,
                                right: left + 1,
                                ..bounds
                            };
                            FillRect(dc, &raw const rect, brush);
                            DeleteObject(brush);
                        }
                    }
                ));
                unsafe {
                    GdiFlush();
                }
                let pixels = dib.pixels();
                assert_eq!(pixels[0].to_le_bytes(), encode_bgra(surface));
                let [b, g, r, a] = pixels[1].to_le_bytes();
                assert!(a > 128 && a < 255 && b.max(g).max(r) <= a);
                assert_eq!(pixels[2], ink | 0xff00_0000);
            }
            true
        }));
    }

    #[test]
    fn native_caption_icon_preserves_alpha_with_direct2d() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IMAGE_ICON, LR_LOADFROMFILE, LoadImageW,
        };

        let _apartment = luciddesk_window::composition::ComApartment::enter();
        let renderer = Renderer::new(wide("Segoe UI")).unwrap();
        for name in ["luciddesk.ico", "updater.ico"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/assets")
                .join(name);
            let file = wide(path);
            let handle = unsafe {
                LoadImageW(
                    null_mut(),
                    file.as_ptr(),
                    IMAGE_ICON,
                    16,
                    16,
                    LR_LOADFROMFILE,
                )
            };
            assert!(!handle.is_null(), "{name}");
            let icon = CaptionIcon::new(unsafe { Owned::new(Icon(handle)) });
            assert!(with_dib(null_mut(), 24, 24, |dib| {
                let frame = RECT {
                    right: 24,
                    bottom: 24,
                    ..RECT::default()
                };
                renderer
                    .draw(
                        dib.dc(),
                        frame,
                        1.0,
                        &Palette::for_theme(true),
                        [0.0; 4],
                        &|canvas, _| {
                            canvas.caption_icon(
                                RECT {
                                    left: 4,
                                    top: 4,
                                    right: 20,
                                    bottom: 20,
                                },
                                icon.bitmap.as_ref().unwrap(),
                            );
                        },
                    )
                    .unwrap();
                let pixels = dib.pixels();
                assert_eq!(pixels[0], 0);
                assert!(pixels.iter().any(|px| px >> 24 == 255), "{name}");
                true
            }));
        }
    }

    #[test]
    fn premultiplied_frame_rim_and_card_keep_one_pixel_edges_and_antialiased_corners() {
        let (width, height) = (48, 36);
        let renderer = Renderer::new(wide("Segoe UI")).unwrap();
        let palette = Palette::for_theme(true);
        assert!(with_dib(null_mut(), width, height, |dib| {
            let frame = RECT {
                right: width,
                bottom: height,
                ..RECT::default()
            };
            let grad = crate::control_style::panel_border_gradient(true, 1.0);
            renderer
                .draw(
                    dib.dc(),
                    frame,
                    1.0,
                    &palette,
                    [0.0; 4],
                    &|canvas, local| {
                        canvas.rim(local, 8.0, grad);
                    },
                )
                .unwrap();
            let pixels = dib.pixels();
            let px = |x: i32, y: i32| pixels[(y * width + x) as usize].to_le_bytes();
            assert_eq!(px(0, 0), [0, 0, 0, 0]);
            let top_edge = px(width / 2, 0);
            assert!(top_edge[3] > 0 && top_edge[0] <= top_edge[3]);
            assert_eq!(px(width / 2, 1), [0, 0, 0, 0]);
            assert_ne!(top_edge, px(width / 2, height - 1));

            renderer
                .draw(
                    dib.dc(),
                    frame,
                    1.0,
                    &palette,
                    [0.0; 4],
                    &|canvas, local| {
                        canvas.fill_px(local, 8.0, [0.18, 0.18, 0.18, 1.0]);
                        canvas.stroke_px(local, 8.0, 1.0, [1.0, 1.0, 1.0, 0.08]);
                    },
                )
                .unwrap();
            let card = dib.pixels();
            let alpha = |x: i32, y: i32| card[(y * width + x) as usize] >> 24;
            assert_eq!(alpha(0, 0), 0);
            assert_eq!(alpha(width / 2, height / 2), 255);
            assert!((0..8).any(|y| (0..8).any(|x| (1..255).contains(&alpha(x, y)))));
            true
        }));
    }
}
