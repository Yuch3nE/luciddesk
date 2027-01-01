//! WIC conversion and resampling. The application owns all cache policy.
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapInterpolationModeFant, WICBitmapInterpolationModeHighQualityCubic,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use windows::Win32::Graphics::Imaging::IWICBitmapSource;

/// Tightly packed premultiplied BGRA pixels in physical units.
#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Pixels {
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "Round the requested visual size to at least one physical pixel per axis."
    )]
    pub fn icon_dimensions(&self, extent: f32) -> (u32, u32) {
        let ratio = extent / self.width.max(self.height).max(1) as f32;
        let scaled = |side: u32| (side as f32 * ratio).round().max(1.0) as u32;
        (scaled(self.width), scaled(self.height))
    }
}

/// Convert an HICON to premultiplied BGRA without taking ownership of the handle.
///
/// # Errors
/// Returns a Windows error if WIC cannot convert the icon or copy the pixels.
#[allow(clippy::wildcard_imports)]
pub fn icon_pixels(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> windows::core::Result<Pixels> {
    use windows::Win32::Graphics::Imaging::*;
    unsafe {
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = imaging.CreateBitmapFromHICON(icon)?;
        let converter = imaging.CreateFormatConverter()?;
        converter.Initialize(
            &bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&raw mut width, &raw mut height)?;
        let data = copy_pixels(&converter, width, height)?;
        Ok(Pixels {
            width,
            height,
            data,
        })
    }
}

/// Copy a 32-bit BGRA bitmap with a tightly packed stride.
///
/// # Errors
/// Returns a Windows error for invalid dimensions or an incompatible WIC source.
pub fn copy_pixels(
    source: &IWICBitmapSource,
    width: u32,
    height: u32,
) -> windows::core::Result<Vec<u8>> {
    let (stride, size) = buffer_layout(width, height)?;
    let mut data = vec![0; size as usize];
    // Every caller supplies a 32-bit BGRA source and space for all its rows.
    unsafe { source.CopyPixels(std::ptr::null(), stride, &mut data)? };
    Ok(data)
}

fn buffer_layout(width: u32, height: u32) -> windows::core::Result<(u32, u32)> {
    let stride = width.checked_mul(4).ok_or(E_INVALIDARG)?;
    let size = stride
        .checked_mul(height)
        .filter(|&size| size != 0)
        .ok_or(E_INVALIDARG)?;
    Ok((stride, size))
}

/// Reuses a WIC factory within the caller's COM apartment.
#[derive(Default)]
pub struct PixelScaler {
    factory: Option<IWICImagingFactory>,
}

impl PixelScaler {
    /// Scale premultiplied BGRA, borrowing unchanged images without copying.
    ///
    /// # Errors
    /// Returns a Windows error for invalid dimensions, incomplete input or WIC failure.
    pub fn resample<'a>(
        &mut self,
        source: &'a Pixels,
        width: u32,
        height: u32,
    ) -> windows::core::Result<std::borrow::Cow<'a, Pixels>> {
        let (stride, size) = buffer_layout(source.width, source.height)?;
        if source.data.len() != size as usize {
            return Err(E_INVALIDARG.into());
        }
        if (source.width, source.height) == (width, height) {
            return Ok(std::borrow::Cow::Borrowed(source));
        }
        buffer_layout(width, height)?;
        unsafe {
            let factory = match &self.factory {
                Some(factory) => factory,
                None => self.factory.insert(CoCreateInstance(
                    &CLSID_WICImagingFactory,
                    None,
                    CLSCTX_INPROC_SERVER,
                )?),
            };
            let image = factory.CreateBitmapFromMemory(
                source.width,
                source.height,
                &GUID_WICPixelFormat32bppPBGRA,
                stride,
                &source.data,
            )?;
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(
                &image,
                width,
                height,
                if width < source.width || height < source.height {
                    WICBitmapInterpolationModeFant
                } else {
                    WICBitmapInterpolationModeHighQualityCubic
                },
            )?;
            let mut data = copy_pixels(&scaler, width, height)?;
            // Cubic kernels can overshoot. Enforce the premultiplied contract at edges.
            for [blue, green, red, alpha] in data.as_chunks_mut::<4>().0 {
                *blue = (*blue).min(*alpha);
                *green = (*green).min(*alpha);
                *red = (*red).min(*alpha);
            }
            Ok(std::borrow::Cow::Owned(Pixels {
                width,
                height,
                data,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wic_resample_fills_every_pixel_in_the_output_buffer() {
        let _apartment = crate::ShellApartment::initialize_sta().unwrap();
        let pixel = [17, 34, 51, 255];
        let source = Pixels {
            width: 2,
            height: 2,
            data: pixel.repeat(4),
        };
        let resized = PixelScaler::default().resample(&source, 3, 3).unwrap();
        assert_eq!((resized.width, resized.height), (3, 3));
        assert_eq!(resized.data, pixel.repeat(9));
    }

    #[test]
    fn unchanged_images_borrow_the_buffer_and_scaled_images_reuse_the_factory() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let source = Pixels {
            width: 4,
            height: 2,
            data: [15, 20, 33, 128].repeat(8),
        };
        assert_eq!(source.icon_dimensions(6.0), (6, 3));
        let mut scaler = PixelScaler::default();
        assert!(matches!(
            scaler.resample(&source, 4, 2).unwrap(),
            std::borrow::Cow::Borrowed(_)
        ));
        assert!(scaler.factory.is_none());
        scaler.resample(&source, 2, 1).unwrap();
        let factory = scaler.factory.clone().unwrap();
        let enlarged = scaler.resample(&source, 8, 4).unwrap();
        assert_eq!(scaler.factory.as_ref(), Some(&factory));
        assert_eq!(enlarged.data.len(), 8 * 4 * 4);
        assert!(
            enlarged
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3].iter().all(|&c| c <= pixel[3]))
        );
    }

    #[test]
    fn invalid_pixel_layouts_fail_before_entering_wic() {
        let mut scaler = PixelScaler::default();
        let mut source = Pixels {
            width: 4,
            height: 2,
            data: vec![0; 12],
        };
        assert!(scaler.resample(&source, 4, 2).is_err());
        source.data.resize(32, 0);
        for (width, height) in [(0, 1), (1, 0), (u32::MAX, 1), (2, u32::MAX)] {
            assert!(scaler.resample(&source, width, height).is_err());
        }
        assert!(scaler.factory.is_none());
    }
}
