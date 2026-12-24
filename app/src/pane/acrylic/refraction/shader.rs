//! D3D11 wallpaper pass. Keep the application's Canvas context state intact.
use crate::pane::{
    assets::Pixels,
    native_graphics::{canvas_result, gpu_device},
};
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile, ID3DBlob},
            Direct3D11::*,
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGISwapChain1},
        },
        System::WinRT::Composition::ICompositorInterop,
    },
    core::{Interface, PCSTR, Result, s},
};

fn compile(entry: PCSTR, profile: PCSTR) -> Result<ID3DBlob> {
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
            0,
            0,
            &raw mut code,
            Some(&raw mut diagnostics),
        )
    };
    if let Some(text) = diagnostics {
        crate::pane::render_debug::render_trace(format_args!(
            "glass shader: {}",
            String::from_utf8_lossy(bytes(&text))
        ));
        #[cfg(test)]
        eprintln!("{}", String::from_utf8_lossy(bytes(&text)));
    }
    status?;
    code.ok_or_else(|| E_FAIL.into())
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

impl Pipeline {
    pub(super) fn new() -> Result<Self> {
        let device: ID3D11Device = gpu_device()?.d3d_device().cast()?;
        let vertex = compile(s!("vertex"), s!("vs_4_0"))?;
        let pixel = compile(s!("pixel"), s!("ps_4_0"))?;
        let (mut vs, mut ps, mut deferred, mut constants, mut sampler) = Default::default();
        unsafe {
            device.CreateDeferredContext(0, Some(&raw mut deferred))?;
            device.CreateVertexShader(bytes(&vertex), None, Some(&raw mut vs))?;
            device.CreatePixelShader(bytes(&pixel), None, Some(&raw mut ps))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Params>() as u32,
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
        let (texture, view) = self.texture(w, h, 0)?;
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

    fn draw(
        &self,
        swap: &IDXGISwapChain1,
        image: &ID3D11ShaderResourceView,
        params: &Params,
    ) -> Result<ID3D11CommandList> {
        let ctx = &self.deferred;
        let (mut rtv, mut commands) = (None, None);
        unsafe {
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            self.device
                .CreateRenderTargetView(&buffer, None, Some(&raw mut rtv))?;
            ctx.UpdateSubresource(&self.constants, 0, None, params.as_ptr().cast(), 0, 0);
            ctx.OMSetRenderTargets(Some(&[rtv]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: params[0][0],
                Height: params[0][1],
                MaxDepth: 1.,
                ..Default::default()
            }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(image.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.Draw(3, 0);
            ctx.FinishCommandList(false, Some(&raw mut commands))?;
            let commands = commands.ok_or(E_FAIL)?;
            self.immediate.ExecuteCommandList(&commands, true);
            Ok(commands)
        }
    }
}

#[test]
fn replay_samples_new_frames_and_matches_the_full_mip_chain() {
    use crate::pane::composition::Surface;

    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let device = gpu_device().unwrap();
    let mut swap = device.create_swap_chain(128, 128).unwrap();
    let native: IDXGISwapChain1 = swap.to_interface().unwrap();
    let reference = device.create_swap_chain(128, 128).unwrap();
    let full: IDXGISwapChain1 = reference.to_interface().unwrap();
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
    swap.resize(144, 96).unwrap();
}

#[test]
fn grayscale_stripes_bend_and_split_only_in_the_bevel() {
    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let pixels = Pixels {
        width: 128,
        height: 128,
        data: (0..128 * 128)
            .flat_map(|i| {
                let value = if (i / 128) % 9 < 4 { 255 } else { 0 };
                [value, value, value, 255]
            })
            .collect(),
    };
    let view = pipeline.upload(&pixels).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let native: IDXGISwapChain1 = swap.to_interface().unwrap();
    let params = [
        [128., 128., 16., 1.],
        [0., 0., 128., 128.],
        [0.; 4],
        [0.; 4],
    ];
    pipeline.draw(&native, &view, &params).unwrap();
    let output =
        crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
    let sample = |y: usize| {
        let i = 4 * (y * 128 + 64);
        (output[i], output[i + 1], output[i + 2], pixels.data[i])
    };
    let mut displaced = 0;
    let mut separated = 0;
    for y in 0..26 {
        let (blue, green, red, original) = sample(y);
        displaced += usize::from(green.abs_diff(original) > 64);
        separated += usize::from(blue.abs_diff(red) > 40);
    }
    eprintln!("bevel scan: {displaced} displaced, {separated} dispersed");
    assert!(displaced >= 4 && separated >= 2);
    for y in 26..102 {
        let (blue, green, red, original) = sample(y);
        assert_eq!((blue, green, red), (original, original, original));
    }
}

#[test]
fn bevel_preserves_order_along_straight_edges_and_across_corners() {
    let _sta = crate::pane::test_support::apartment();
    let pipeline = Pipeline::new().unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(128, 128).unwrap();
    let native: IDXGISwapChain1 = swap.to_interface().unwrap();

    // Green increases with depth below the top edge. Blue increases across
    // the top-left diagonal, where the shortest-wavelength rays bend most.
    let input = Pixels {
        width: 128,
        height: 128,
        data: (0..128 * 128)
            .flat_map(|i: i32| {
                let (x, y) = (i % 128, i / 128);
                [
                    (128 + (x - y) * 12).clamp(0, 255) as u8,
                    (y * 6).min(255) as u8,
                    0,
                    255,
                ]
            })
            .collect(),
    };
    let image = pipeline.upload(&input).unwrap();
    for radius in [0., 6., 12., 22.] {
        let params = [
            [128., 128., radius, 1.],
            [0., 0., 128., 128.],
            [0.; 4],
            [0.; 4],
        ];
        pipeline.draw(&native, &image, &params).unwrap();
        let out =
            crate::pane::composition::Surface::read_swap(&pipeline.immediate, &native).unwrap();
        let channel = |x: usize, y: usize, c: usize| out[4 * (128 * y + x) + c];
        for d in 1..32 {
            assert!(
                channel(64, d, 1) >= channel(64, d - 1, 1),
                "edge {radius} at {d}"
            );
            if d as f32 >= radius * 0.3 {
                assert!(
                    channel(d + 1, d, 0) > channel(d, d + 1, 0),
                    "corner {radius} at {d}"
                );
            }
        }
    }
}

// A panel owns only its output. All inputs and shaders are shared.
pub(super) struct Output {
    pub brush: CompositionBrush,
    swap: windows_canvas::SwapChain,
    last: Option<(usize, Params)>,
    recorded: Option<(ID3D11ShaderResourceView, ID3D11CommandList)>,
}

impl Output {
    pub(super) fn new(compositor: &Compositor, w: u32, h: u32) -> Result<Self> {
        let swap = canvas_result(gpu_device()?.create_swap_chain(w, h))?;
        let native: IDXGISwapChain1 = swap.to_interface()?;
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&native)? };
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?.cast()?;
        Ok(Self {
            brush,
            swap,
            last: None,
            recorded: None,
        })
    }

    pub(super) fn update(
        &mut self,
        renderer: &Pipeline,
        index: usize,
        image: &ID3D11ShaderResourceView,
        params: Params,
    ) -> Result<()> {
        if self.last == Some((index, params)) {
            return Ok(());
        }
        let (w, h) = (params[0][0] as u32, params[0][1] as u32);
        // A live stream replaces the contents of one texture. Reuse the draw
        // only while its source, mapping and target buffer remain the same.
        let repeat = self.last.is_some_and(|(_, previous)| previous == params);
        if !repeat
            || self
                .recorded
                .as_ref()
                .is_some_and(|(view, _)| view != image)
        {
            self.recorded = None;
        }
        if (self.swap.width(), self.swap.height()) != (w, h) {
            // Recorded commands retain the render target view of buffer zero.
            self.recorded = None;
            canvas_result(self.swap.resize(w, h))?;
        }
        let swap = self.swap.as_interface::<IDXGISwapChain1>();
        if let Some((_, commands)) = &self.recorded {
            unsafe { renderer.immediate.ExecuteCommandList(commands, true) };
        } else {
            let commands = renderer.draw(swap, image, &params)?;
            // A still wallpaper or a moving window needs no retained list.
            if repeat {
                self.recorded = Some((image.clone(), commands));
            }
        }
        unsafe {
            swap.Present(0, Default::default()).ok()?;
        }
        self.last = Some((index, params));
        Ok(())
    }
}
