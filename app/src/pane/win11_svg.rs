//! Dynamic discovery and caching of Windows 11's official dual-tone Fluent context menu SVGs
//! from `%SystemRoot%\SystemApps\MicrosoftWindows.Client.FileExp_*\FileExplorerExtensions\Assets\images\contrast-standard\`.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

static FILEEXP_CONTRAST_ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
static SVG_CACHE: OnceLock<Mutex<HashMap<(bool, &'static str), Option<Arc<[u8]>>>>> =
    OnceLock::new();

fn contrast_standard_root() -> Option<&'static Path> {
    FILEEXP_CONTRAST_ROOT
        .get_or_init(|| {
            let system_root = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            let system_apps = system_root.join("SystemApps");
            let entries = std::fs::read_dir(&system_apps).ok()?;
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name
                    .to_ascii_lowercase()
                    .starts_with("microsoftwindows.client.fileexp_")
                {
                    let candidate = entry
                        .path()
                        .join(r"FileExplorerExtensions\Assets\images\contrast-standard");
                    if candidate.is_dir() {
                        return Some(candidate);
                    }
                }
            }
            None
        })
        .as_deref()
}

// File Explorer's light icons put a #FAFAFA backing under the outlines.
// Leave strokes and the white (#fff) symbols on blue badges intact.
fn menu_svg(source: &[u8], dark: bool) -> Arc<[u8]> {
    const BACKING: &str = " fill=\"#FAFAFA\"";
    if !dark
        && let Ok(svg) = str::from_utf8(source)
        && svg.contains(BACKING)
    {
        return Arc::from(svg.replace(BACKING, " fill=\"none\"").as_bytes());
    }
    Arc::from(source)
}

/// Loads and caches the menu-ready SVG bytes for a native Win11 File Explorer icon.
/// Returns `None` on Windows 10 or if the asset is not present.
pub(super) fn load_svg_bytes(filename: &'static str, dark: bool) -> Option<Arc<[u8]>> {
    let cache = SVG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(entry) = guard.get(&(dark, filename))
    {
        return entry.clone();
    }

    let bytes = contrast_standard_root().and_then(|root| {
        let theme_dir = if dark { "theme-dark" } else { "theme-light" };
        let path = root.join(theme_dir).join(filename);
        std::fs::read(&path)
            .ok()
            .map(|bytes| menu_svg(&bytes, dark))
    });

    if let Ok(mut guard) = cache.lock() {
        guard.insert((dark, filename), bytes.clone());
    }
    bytes
}

/// Returns true if the given native Win11 SVG asset exists in at least the active dark/light sets.
pub(super) fn has_svg(filename: &'static str) -> bool {
    load_svg_bytes(filename, true).is_some() || load_svg_bytes(filename, false).is_some()
}

const ALL_MAPPED_SVGS: &[&str] = &[
    "windows.cut.svg",
    "windows.copy.svg",
    "windows.rename.svg",
    "Windows.ModernShare.svg",
    "windows.recycle.svg",
    "windows.sendtomyphone.svg",
    "RunAsAdmin.svg",
    "windows.openwith.svg",
    "windows.shortcut.opencontaining.svg",
    "windows.opennewwindow.svg",
    "PinToStartScreen.svg",
    "windows.unpinfromstartscreen.svg",
    "windows.pintohome.svg",
    "windows.unpinfromhome.svg",
    "windows.pintohomefile.svg",
    "Windows.Zip.Action.svg",
    "windows.compressedfile.extract.svg",
    "windows.copyaspath.svg",
    "windows.properties.svg",
    "print.svg",
    "windows.mount.svg",
    "windows.eject.svg",
    "windows.recyclebin.empty.svg",
    "expandtoclassic.svg",
];

/// Warm both theme variants of the fixed icon set. No device-bound resources
/// or extension-supplied artwork are kept alive by this pass.
pub(super) fn prewarm() {
    for &name in ALL_MAPPED_SVGS {
        for dark in [true, false] {
            let _ = load_svg_bytes(name, dark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{menu, render::FlyoutRenderer};

    const DUAL_TONE_BLUE_ACCENT_SVGS: &[&str] = &[
        "windows.cut.svg",
        "windows.copy.svg",
        "windows.rename.svg",
        "Windows.ModernShare.svg",
        "RunAsAdmin.svg",
        "windows.openwith.svg",
        "PinToStartScreen.svg",
        "windows.pintohomefile.svg",
        "Windows.Zip.Action.svg",
        "windows.copyaspath.svg",
        "expandtoclassic.svg",
    ];

    #[test]
    fn only_light_icon_backings_become_transparent() {
        use crate::pane::{canvas, native_graphics::GpuDevice, test_support::apartment};
        use windows::{
            Win32::Graphics::Direct2D::ID2D1DeviceContext5,
            canvas::{ColorF, Rect},
            core::Interface,
        };

        let source = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
            <rect width="8" height="16" fill="#FAFAFA" stroke="#555"/>
            <rect x="8" width="8" height="16" fill="#FAFAFA"/>
            <rect x="8" y="4" width="8" height="8" fill="#0078D4"/>
            <rect x="10" y="6" width="4" height="4" fill="#fff"/>
        </svg>"##;
        assert_eq!(menu_svg(source, true).as_ref(), source);
        let light = menu_svg(source, false);
        assert!(!str::from_utf8(&light).unwrap().contains("#FAFAFA"));
        let _sta = apartment();
        let device = GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 16, 16).unwrap();
        if surface.target.cast::<ID2D1DeviceContext5>().is_err() {
            return;
        }
        canvas::draw(&surface.target, 1.0, |pass| {
            pass.clear(ColorF::new(0., 0., 0., 0.));
            let bounds = Rect::from_xywh(0., 0., 16., 16.);
            assert!(pass.draw_svg_bytes(&light, &bounds, 1.));
            Ok(())
        })
        .unwrap();
        let pixels = surface.pixels().unwrap();
        let pixel = |x: usize, y: usize| &pixels[(y * 16 + x) * 4..][..4];
        assert_eq!(pixel(4, 8)[3], 0);
        assert_eq!(pixel(12, 2)[3], 0);
        assert!(pixel(7, 8)[3] > 0);
        assert_eq!(pixel(9, 8), [0xd4, 0x78, 0, 255]);
        assert_eq!(pixel(12, 8), [255; 4]);
    }

    #[test]
    fn all_mapped_win11_svgs_load_and_render_with_d2d_dual_tone_accents() {
        let _sta = crate::pane::test_support::apartment();
        let Some(_) = contrast_standard_root() else {
            // Gracefully skip on downlevel Windows builds without FileExp SVG assets.
            return;
        };
        let renderer = FlyoutRenderer::new().unwrap();
        let bar = menu::ActionBar {
            bottom: false,
            buttons: vec![menu::ActionButton {
                id: 1,
                enabled: true,
                icon: "\u{e8c6}",
                svg_icon: Some("windows.cut.svg"),
                label: "Cut".into(),
                shortcut: "Ctrl+X",
            }],
        };

        for dark in [true, false] {
            for &svg_name in ALL_MAPPED_SVGS {
                assert!(
                    load_svg_bytes(svg_name, dark).is_some(),
                    "missing Win11 SVG {svg_name} for dark={dark}"
                );
                let mut row = menu::entry(10, svg_name, "", "");
                row.svg_icon = Some(svg_name);
                let rows = [row];
                let width = renderer.measure(&rows, Some(&bar), true).width.round() as u32;
                let height = menu::flyout_height(&rows, Some(&bar)).round() as u32;
                let pixels = renderer
                    .flyout_with_bar(width, height, 1.0, &rows, None, Some(&bar), None, false, dark)
                    .unwrap();

                let top = menu::row_top_with_bar(&rows, 0, Some(&bar)).round() as usize;
                let y0 = top + ((menu::WIN11_ROW_HEIGHT - 16.0) * 0.5).round() as usize;
                let y1 = (y0 + 16).min(height as usize);
                let x0 = 14usize;
                let x1 = (x0 + 16).min(width as usize);

                // Background color sampled just right of the icon slot (inside empty flyout margin)
                let bg_off = ((y0 + 1) * width as usize + (x0 - 6)) * 4;
                let bg = &pixels[bg_off..bg_off + 4];

                let mut visible_pixels = 0usize;
                let mut blue_accent_pixels = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let o = (y * width as usize + x) * 4;
                        let (b, g, r) = (pixels[o], pixels[o + 1], pixels[o + 2]);
                        if b.abs_diff(bg[0]) > 20
                            || g.abs_diff(bg[1]) > 20
                            || r.abs_diff(bg[2]) > 20
                        {
                            visible_pixels += 1;
                        }
                        if b > r.saturating_add(40) && b > 120 {
                            blue_accent_pixels += 1;
                        }
                    }
                }
                assert!(
                    visible_pixels >= 8,
                    "SVG {svg_name} (dark={dark}) rendered only {visible_pixels} visible pixels"
                );
                if DUAL_TONE_BLUE_ACCENT_SVGS.contains(&svg_name) {
                    assert!(
                        blue_accent_pixels >= 4,
                        "dual-tone SVG {svg_name} (dark={dark}) expected blue accent pixels, got {blue_accent_pixels}"
                    );
                }
            }
        }
    }
}
