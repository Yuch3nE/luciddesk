//! D3D11 wallpaper pass. Keep the application's Canvas context state intact.
use super::wallpaper::Region;
use crate::pane::{
    assets::Pixels,
    native_graphics::gpu_device,
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::OnceLock,
};
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, HWND},
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile, ID3DBlob},
            Direct3D11::*,
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN},
                DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT_DO_NOT_WAIT, DXGI_SWAP_CHAIN_FLAG,
                IDXGISwapChain1,
            },
        },
        System::WinRT::Composition::ICompositorInterop,
    },
    core::{Error, Interface, PCSTR, Result, s},
};

// D3DCOMPILE_OPTIMIZATION_LEVEL3 = (1 << 15): emit tighter GPU instructions.
const D3DCOMPILE_OPT_LEVEL3: u32 = 1 << 15;

fn compile(entry: PCSTR, profile: PCSTR) -> Result<Vec<u8>> {
    let src = include_bytes!("glass.hlsl");
    let (mut code, mut diagnostics) = (None, None);
    let status = unsafe {
        D3DCompile(
            src.as_ptr().cast(),
            src.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            profile,
            D3DCOMPILE_OPT_LEVEL3,
            0,
            &raw mut code,
            Some(&raw mut diagnostics),
        )
    };
    if let Some(text) = diagnostics {
        crate::pane::render_trace(format_args!(
            "glass shader: {}",
            String::from_utf8_lossy(bytes(&text))
        ));
    }
    status?;
    let blob = code.ok_or_else(|| Error::from(E_FAIL))?;
    Ok(bytes(&blob).to_vec())
}

// Compile the embedded HLSL once per process instead of repeating D3DCompile on
// every wallpaper reload or live-capture stream restart.
fn cached_bytecode() -> Result<&'static (Vec<u8>, Vec<u8>)> {
    static BYTECODE: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
    if let Some(cached) = BYTECODE.get() {
        return Ok(cached);
    }
    let compiled = (
        compile(s!("vertex"), s!("vs_4_0"))?,
        compile(s!("pixel"), s!("ps_4_0"))?,
    );
    Ok(BYTECODE.get_or_init(|| compiled))
}

/// Pre-compile the embedded glass HLSL on a worker thread so the first switch
/// into Liquid Glass never stalls the UI thread.
pub(super) fn warm_bytecode() {
    let _ = cached_bytecode();
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // The compiler owns this buffer for the lifetime of the blob.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

pub(super) struct Pipeline {
    pub(super) device: ID3D11Device,
    pub(super) immediate: ID3D11DeviceContext,
    deferred: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    constants: ID3D11Buffer,
}

pub(super) type Params = [[f32; 4]; 4];

pub(super) fn bevel_width(params: &Params) -> f32 {
    let [w, h, radius, dpi] = params[0];
    (radius * 2.1).clamp(14.0 * dpi, 22.0 * dpi).min(w.min(h) * 0.36)
}

// Precomputed frame-uniform constant buffer matching `cbuffer Glass` in glass.hlsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct GlassConstants([[f32; 4]; 8]);

impl GlassConstants {
    fn from_params(params: &Params) -> Self {
        let [size_x, size_y, radius, dpi] = params[0];
        let [origin_x, origin_y, image_w, image_h] = params[1];
        let [lb_r, lb_g, lb_b, tile] = params[2];
        let [blur_level, optics, theme_tint, _] = params[3];

        let half_x = size_x * 0.5;
        let half_y = size_y * 0.5;
        let inv_height = 1.0 / size_y.max(1.0);
        let inv_image_w = if image_w != 0.0 { 1.0 / image_w } else { 0.0 };
        let inv_image_h = if image_h != 0.0 { 1.0 / image_h } else { 0.0 };

        let bevel = bevel_width(params);
        let inv_bevel = 1.0 / bevel.max(1.0);
        let grad_radius = (radius * 1.5).max(10.0 * dpi).min(half_x.min(half_y));

        let optics_on = optics > 0.0;
        let strength = if optics_on { optics } else { 1.0 };
        let sat_strength = strength.clamp(0.0, 1.0);
        let refraction_amount = bevel * 1.38 * strength.clamp(0.28, 1.32);

        let body = super::super::tone::GlassBody::new(optics, theme_tint);
        let glass_blur = body.blur * dpi;
        let base_lod = blur_level.max(0.0);
        let soft_lod = if glass_blur > 0.35 {
            base_lod + (glass_blur * 0.55).max(1.0).log2().clamp(0.0, 1.35)
        } else {
            base_lod
        };
        let [red, green, blue] = body.tint;

        let inv_half_area = 1.0 / (half_x * half_y).max(1.0);
        let glare_factor = (if theme_tint < 0.0 { 0.28 } else { 0.36 }) * sat_strength;
        let dark_rim_factor = (if theme_tint > 0.0 { 0.10 } else { 0.05 }) * sat_strength;

        Self([
            [half_x, half_y, radius, inv_height],
            [origin_x, origin_y, inv_image_w, inv_image_h],
            [lb_r, lb_g, lb_b, tile],
            [bevel, inv_bevel, grad_radius, refraction_amount],
            [glass_blur, soft_lod, base_lod, body.saturation],
            [red, green, blue, body.opacity],
            [body.gradient, body.sheen, body.ambient, sat_strength],
            [
                if optics_on { 1.0 } else { 0.0 },
                inv_half_area,
                glare_factor,
                dark_rim_factor,
            ],
        ])
    }
}

impl Pipeline {
    /// Share one D3D11 deferred context, shaders, sampler and constant buffer
    /// across static refraction and all live wallpaper streams on this thread.
    pub(super) fn shared() -> Result<Rc<Self>> {
        thread_local! {
            static SHARED: RefCell<Option<(usize, Weak<Pipeline>)>> = const { RefCell::new(None) };
        }
        let device = gpu_device()?.d3d_device().clone();
        let key = device.as_raw() as usize;
        if let Some(cached) = SHARED.with_borrow(|slot| {
            slot.as_ref()
                .filter(|(id, _)| *id == key)
                .and_then(|(_, weak)| weak.upgrade())
        }) {
            return Ok(cached);
        }
        let pipeline = Rc::new(Self::new_for(device)?);
        SHARED.with_borrow_mut(|slot| *slot = Some((key, Rc::downgrade(&pipeline))));
        Ok(pipeline)
    }

    #[cfg(test)]
    pub(super) fn new() -> Result<Self> {
        Self::new_for(gpu_device()?.d3d_device().clone())
    }

    fn new_for(device: ID3D11Device) -> Result<Self> {
        let (vertex, pixel) = cached_bytecode()?;
        let (mut vs, mut ps, mut deferred, mut constants, mut sampler) = Default::default();
        unsafe {
            device.CreateDeferredContext(0, Some(&raw mut deferred))?;
            device.CreateVertexShader(vertex, None, Some(&raw mut vs))?;
            device.CreatePixelShader(pixel, None, Some(&raw mut ps))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<GlassConstants>() as u32,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    ..Default::default()
                },
                None,
                Some(&raw mut constants),
            )?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxAnisotropy: 1,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&raw mut sampler),
            )?;
        }
        Ok(Self {
            immediate: unsafe { device.GetImmediateContext()? },
            device,
            deferred: deferred.ok_or(E_FAIL)?,
            vs: vs.ok_or(E_FAIL)?,
            ps: ps.ok_or(E_FAIL)?,
            sampler: sampler.ok_or(E_FAIL)?,
            constants: constants.ok_or(E_FAIL)?,
        })
    }

    pub(super) fn upload(&self, pixels: &Pixels) -> Result<ID3D11ShaderResourceView> {
        let (w, h) = (pixels.width, pixels.height);
        if w == 0 || h == 0 || w > 16384 || h > 16384 || pixels.data.len() != (w * h * 4) as usize {
            return Err(E_INVALIDARG.into());
        }
        // glass.hlsl only samples LOD <= ~3.5 (mips 0..=4); capping the mip chain
        // avoids allocating & generating 7-8 unused deep mip levels on 4K wallpapers.
        let levels = (w.max(h).ilog2() + 1).min(5);
        let (texture, view) = self.texture(w, h, levels)?;
        unsafe {
            self.immediate.UpdateSubresource(
                &texture,
                0,
                None,
                pixels.data.as_ptr().cast(),
                w * 4,
                0,
            );
            self.immediate.GenerateMips(&view);
        }
        Ok(view)
    }

    pub(super) fn copy_frame(
        &self,
        dest: &ID3D11Texture2D,
        view: &ID3D11ShaderResourceView,
        src: &ID3D11Texture2D,
    ) {
        unsafe {
            self.immediate
                .CopySubresourceRegion(dest, 0, 0, 0, 0, src, 0, None);
            self.immediate.GenerateMips(view);
        }
    }

    pub(super) fn texture(
        &self,
        w: u32,
        h: u32,
        levels: u32,
    ) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: levels,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            ..Default::default()
        };
        desc.SampleDesc.Count = 1;
        let (mut texture, mut view) = (None, None);
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&raw mut texture))?;
            let texture = texture.ok_or(E_FAIL)?;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
            Ok((texture, view.ok_or(E_FAIL)?))
        }
    }

    #[cfg(test)]
    fn draw(
        &self,
        swap: &IDXGISwapChain1,
        image: &ID3D11ShaderResourceView,
        params: &Params,
    ) -> Result<ID3D11CommandList> {
        self.draw_regions(swap, image, params, &[])
    }

    fn draw_regions(
        &self,
        swap: &IDXGISwapChain1,
        image: &ID3D11ShaderResourceView,
        params: &Params,
        regions: &[Region],
    ) -> Result<ID3D11CommandList> {
        let ctx = &self.deferred;
        let (mut rtv, mut commands) = (None, None);
        unsafe {
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            self.device
                .CreateRenderTargetView(&buffer, None, Some(&raw mut rtv))?;
            if !regions.is_empty() {
                // Staggered displays can leave gaps in the panel's bounding box.
                ctx.ClearRenderTargetView(rtv.as_ref().ok_or(E_FAIL)?, &[0.; 4]);
            }
            ctx.OMSetRenderTargets(Some(&[rtv]), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(image.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            // SV_Position stays panel-relative, so the seam never becomes a glass edge.
            let draw = |[left, top, right, bottom]: [f32; 4], constants: &Params| {
                let packed = GlassConstants::from_params(constants);
                ctx.UpdateSubresource(&self.constants, 0, None, packed.0.as_ptr().cast(), 0, 0);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    TopLeftX: left,
                    TopLeftY: top,
                    Width: right - left,
                    Height: bottom - top,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                ctx.Draw(3, 0);
            };
            if regions.is_empty() {
                draw([0., 0., params[0][0], params[0][1]], params);
            } else {
                for region in regions {
                    let mut local = *params;
                    local[1] = region.mapping;
                    local[3][0] += (params[1][2] / region.mapping[2]).log2();
                    draw(region.bounds, &local);
                }
            }
            ctx.FinishCommandList(false, Some(&raw mut commands))?;
            let commands = commands.ok_or(E_FAIL)?;
            self.immediate.ExecuteCommandList(&commands, true);
            Ok(commands)
        }
    }
}

#[test]
fn shared_wallpaper_matches_each_monitors_pixels_and_ink_across_the_seam() {
    use super::{Sample, brightness::Grid, wallpaper::{Monitor, layout}};
    use crate::pane::composition::Surface;
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let monitor = |left, right| Monitor {
        bounds: RECT { left, top: 0, right, bottom: 128 },
        image: 0,
        placement: DWPOS_STRETCH,
    };
    let monitors = [monitor(-256, 0), monitor(0, 128)];
    let placement = layout(&monitors, [-64, 0], [128, 128], |_| [256., 128.]).unwrap();
    let regions = placement.regions.unwrap();
    let pixels = Pixels {
        width: 256,
        height: 128,
        data: (0..256 * 128).flat_map(|i| {
            let v = if i % 256 >= 128 { 255 } else { 0 };
            [v, v, v, 255]
        }).collect(),
    };
    let view = pipeline.upload(&pixels).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let params = [
        [128., 128., 8., 1.5],
        placement.mapping,
        [0.; 4],
        [0., 1., -1., 0.],
    ];
    pipeline.draw_regions(&swap, &view, &params, &regions).unwrap();
    let combined = Surface::read_swap(&pipeline.immediate, &swap).unwrap();
    // Compare both halves to independent full-panel renders, including the seam
    // and the outer rim. The smaller display needs a different texture LOD.
    for (start, mapping, lod) in [
        (0, [192., 0., 256., 128.], 0.),
        (64, [-64., 0., 128., 128.], 1.),
    ] {
        let mut reference = params;
        reference[1] = mapping;
        reference[3][0] = lod;
        pipeline.draw(&swap, &view, &reference).unwrap();
        let expected = Surface::read_swap(&pipeline.immediate, &swap).unwrap();
        for y in 0..128 {
            let at = (y * 128 + start) * 4;
            assert!(combined[at..at + 256] == expected[at..at + 256], "x={start}, y={y}");
        }
    }
    let mut sample = Sample::new(Grid::still(&pixels), &params);
    sample.regions = Some(regions);
    // At 150% DPI the monitor boundary falls at 42.67 DIP.
    assert!(!sample.evaluate_panel([30., 20., 12., 12.], None));
    assert!(sample.evaluate_panel([43., 20., 12., 12.], None));
}

#[test]
fn replay_samples_new_frames_and_matches_the_full_mip_chain() {
    use crate::pane::composition::Surface;

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let device = gpu_device().unwrap();
    let native = device.create_swap_chain(128, 128).unwrap();
    let full = device.create_swap_chain(128, 128).unwrap();
    let levels = super::brightness::grid_level(128, 128) + 1;
    let (texture, image) = pipeline.texture(128, 128, levels).unwrap();
    let params = [
        [128., 128., 16., 1.5],
        [0., 0., 128., 128.],
        [0.; 4],
        [2.25_f32.log2(), 0., 0., 0.],
    ];
    let mut recorded = None;
    for value in [0, 255, 64] {
        let pixels = Pixels {
            width: 128,
            height: 128,
            data: (0..128 * 128)
                .flat_map(|i| [value, (i / 128 * 2) as u8, (i % 128 * 2) as u8, 255])
                .collect(),
        };
        let source = pipeline.upload(&pixels).unwrap();
        pipeline.draw(&full, &source, &params).unwrap();
        unsafe {
            pipeline.immediate.UpdateSubresource(
                &texture,
                0,
                None,
                pixels.data.as_ptr().cast(),
                128 * 4,
                0,
            );
            pipeline.immediate.GenerateMips(&image);
        }
        if let Some(commands) = &recorded {
            unsafe { pipeline.immediate.ExecuteCommandList(commands, true) };
        } else {
            recorded = Some(pipeline.draw(&native, &image, &params).unwrap());
        }
        let actual = Surface::read_swap(&pipeline.immediate, &native).unwrap();
        let expected = Surface::read_swap(&pipeline.immediate, &full).unwrap();
        assert_eq!(actual[4 * (64 * 128 + 64)], value);
        assert!(actual == expected);
        unsafe { native.Present(0, Default::default()).ok().unwrap() };
    }
    drop(recorded);
    unsafe {
        native.ResizeBuffers(0, 144, 96, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG::default()).unwrap();
    }
}

#[test]
fn grayscale_stripes_bend_and_split_only_in_the_bevel() {
    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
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
    let view = pipeline.upload(&pixels).unwrap();
    let native = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let params = [
        [128., 128., 16., 1.],
        [32., 32., 192., 192.],
        [0.; 4],
        [0.; 4],
    ];
    pipeline.draw(&native, &view, &params).unwrap();
    let output =
        crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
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
    assert!(displaced >= 6 && separated >= 3, "{displaced} displaced, {separated} dispersed");
    for y in 42..86 {
        let (blue, green, red, original) = sample(64, y);
        assert_eq!((blue, green, red), (original, original, original));
    }
}

#[test]
fn bevel_preserves_order_along_straight_edges_and_across_corners() {
    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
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
                    (128 + (x - y) * 12).clamp(0, 255) as u8,
                    (y * 2).min(255) as u8,
                    0,
                    255,
                ]
            })
            .collect(),
    };
    let image = pipeline.upload(&input).unwrap();
    for optics in [0., 0.30, 1.0, 1.32] {
        for radius in [0., 6., 12., 22.] {
            let params = [
                [128., 128., radius, 1.],
                [64., 64., 256., 256.],
                [0.; 4],
                [0., optics, 0., 0.],
            ];
            pipeline.draw(&native, &image, &params).unwrap();
            let out =
                crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
            let channel = |x: usize, y: usize, c: usize| out[4 * (128 * y + x) + c];
            for d in 1..48 {
                if optics == 0.0 {
                    assert!(
                        channel(64, d, 1) >= channel(64, d - 1, 1),
                        "edge optics={optics} radius={radius} at {d}"
                    );
                }
                if d as f32 >= radius * 0.3 {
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
fn sampled_body_matches_glass_pixels_across_tints_strengths_and_heights() {
    use super::{Sample, brightness::Grid};
    use crate::pane::{acrylic::glass_optics_scale, composition::Surface};
    use luciddesk_core::Backdrop;

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    for [r, g, b] in [[0, 0, 0], [255; 3], [118; 3], [226, 51, 24], [13, 86, 209]] {
        let pixels = Pixels {
            width: 128,
            height: 128,
            data: [b, g, r, 255].repeat(128 * 128),
        };
        let grid = Grid::still(&pixels);
        let view = pipeline.upload(&pixels).unwrap();
        for dark in [false, true] {
            for strength in [0, 25, 50, 75, 100] {
                let params = [
                    [128., 128., 8., 1.],
                    [0., 0., 128., 128.],
                    [0.; 4],
                    [0., glass_optics_scale(strength), if dark { -1. } else { 1. }, 0.],
                ];
                pipeline.draw(&swap, &view, &params).unwrap();
                let frame = Surface::read_swap(&pipeline.immediate, &swap).unwrap();
                let sample = Sample::new(grid.clone(), &params)
                    .through(Backdrop::LiquidGlass.with_strength(strength), dark);
                for y in [28, 64, 99] {
                    let bg = sample.panel_grid([64., y as f32 + 0.5, 0., 0.])[0];
                    let at = 4 * (y * 128 + 64);
                    let actual = [frame[at + 2], frame[at + 1], frame[at]];
                    for (v, byte) in bg.into_iter().zip(actual) {
                        assert!((v * 255. - f32::from(byte)).abs() <= 1.01,
                            "{r},{g},{b} dark={dark} strength={strength} y={y} {bg:?} vs {actual:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn strength_scales_refraction_and_keeps_uniform_neutrals_balanced() {
    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let native = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();

    // Uniform neutral gray must keep balanced R == G == B across the entire
    // bevel under 5-tap dispersion (no chromatic cast).
    let neutral = Pixels {
        width: 128,
        height: 128,
        data: vec![128, 128, 128, 255].repeat(128 * 128),
    };
    let view = pipeline.upload(&neutral).unwrap();
    let params = [
        [128., 128., 16., 1.],
        [0., 0., 128., 128.],
        [0.; 4],
        [0., 1.0, 0., 0.],
    ];
    pipeline.draw(&native, &view, &params).unwrap();
    let out = crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
    for pixel in out.chunks_exact(4) {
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
                let v = ((i / 192) * 2).min(255) as u8;
                [v, v, v, 255]
            })
            .collect(),
    };
    let view = pipeline.upload(&gradient).unwrap();
    let measure = |optics: f32| -> u32 {
        let params = [
            [128., 128., 16., 1.],
            [32., 32., 192., 192.],
            [0.; 4],
            [0., optics, 0., 0.],
        ];
        pipeline.draw(&native, &view, &params).unwrap();
        let out =
            crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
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
    assert!(low > 0 && low < mid && mid < high, "low={low} mid={mid} high={high}");

    // Dark theme tint (-1) darkens a neutral gray backdrop while Light (+1) brightens it.
    let view = pipeline.upload(&neutral).unwrap();
    let sample_center = |theme_tint: f32| -> u8 {
        let params = [
            [128., 128., 16., 1.],
            [0., 0., 128., 128.],
            [0.; 4],
            [0., 1.0, theme_tint, 0.],
        ];
        pipeline.draw(&native, &view, &params).unwrap();
        let out =
            crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
        out[4 * (64 * 128 + 64) + 1]
    };
    let dark_center = sample_center(-1.0);
    let light_center = sample_center(1.0);
    assert!(
        dark_center < 128 && light_center > 128,
        "dark={dark_center} light={light_center}"
    );
}

#[cfg(test)]
thread_local! {
    pub(super) static BUSY_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// A panel owns only its output. All inputs and shaders are shared.
pub(super) struct Output {
    hwnd: HWND,
    brush: CompositionBrush,
    swap: IDXGISwapChain1,
    size: (u32, u32),
    last: Option<(usize, Params)>,
    regions: Option<Rc<[Region]>>,
    recorded: Option<(ID3D11ShaderResourceView, ID3D11CommandList)>,
}

impl Output {
    pub(super) fn new(compositor: &Compositor, hwnd: HWND, w: u32, h: u32) -> Result<Self> {
        let swap = gpu_device()?.create_swap_chain(w, h)?;
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&swap)? };
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?.cast()?;
        Ok(Self {
            hwnd,
            brush,
            swap,
            size: (w, h),
            last: None,
            regions: None,
            recorded: None,
        })
    }

    pub(super) fn presented_brush(&self) -> Option<CompositionBrush> {
        self.last.map(|_| self.brush.clone())
    }

    pub(super) fn update(
        &mut self,
        renderer: &Pipeline,
        index: usize,
        image: &ID3D11ShaderResourceView,
        params: Params,
        regions: Option<Rc<[Region]>>,
    ) -> Result<Option<CompositionBrush>> {
        let same_layout = self.regions == regions;
        if same_layout && self.last == Some((index, params)) {
            return Ok(self.presented_brush());
        }
        let (w, h) = (params[0][0] as u32, params[0][1] as u32);
        // A live stream replaces the contents of one texture. Reuse the draw
        // only while its source, mapping and target buffer remain the same.
        let repeat = same_layout && self.last.is_some_and(|(_, previous)| previous == params);
        if !repeat
            || self
                .recorded
                .as_ref()
                .is_some_and(|(view, _)| view != image)
        {
            self.recorded = None;
        }
        if self.size != (w, h) {
            // Recorded commands retain the render target view of buffer zero.
            self.recorded = None;
            unsafe {
                self.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG::default())?;
            }
            // ResizeBuffers discards the previously presented buffers, even
            // if the next request happens to return to the old dimensions.
            self.last = None;
            self.regions = None;
            self.size = (w, h);
        }
        let swap = &self.swap;
        if let Some((_, commands)) = &self.recorded {
            unsafe { renderer.immediate.ExecuteCommandList(commands, true) };
        } else {
            let commands = renderer.draw_regions(swap, image, &params, regions.as_deref().unwrap_or_default())?;
            // A still wallpaper or a moving window needs no retained list.
            if repeat {
                self.recorded = Some((image.clone(), commands));
            }
        }
        let present = || unsafe { swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
        #[cfg(test)]
        let result = if BUSY_ONCE.replace(false) { DXGI_ERROR_WAS_STILL_DRAWING } else { present() };
        #[cfg(not(test))]
        let result = present();
        if result == DXGI_ERROR_WAS_STILL_DRAWING {
            // Static wallpapers and the last frame of a move may never get
            // another notification. Keep the installed image until retry.
            crate::pane::composition::retry_glass(self.hwnd)?;
            return Ok(None);
        }
        result.ok()?;
        self.last = Some((index, params));
        self.regions = regions;
        Ok(self.presented_brush())
    }
}
