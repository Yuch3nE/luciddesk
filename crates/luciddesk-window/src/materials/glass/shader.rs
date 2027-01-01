//! Device-local D3D11 glass refraction. Recording on a deferred context
//! keeps the caller's immediate drawing state intact.
use super::{GlassFrame, Region, frame::valid_size};
use crate::composition::{BgraReadback, GpuDevice};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer,
                ID3D11CommandList, ID3D11DeviceContext, ID3D11PixelShader, ID3D11SamplerState,
                ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGISwapChain1},
        },
    },
    core::Result,
};

/// Shader objects and deferred context shared by images on one device.
pub struct Pipeline {
    gpu: GpuDevice,
    immediate: ID3D11DeviceContext,
    deferred: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    constants: ID3D11Buffer,
}

// Precomputed frame-uniform constant buffer matching `cbuffer Glass` in glass.hlsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct GlassConstants([[f32; 4]; 8]);

impl GlassConstants {
    fn from_params(params: &GlassFrame) -> Self {
        let [size_x, size_y] = params.dimensions();
        let [origin_x, origin_y, ..] = params.mapping;
        let [lb_r, lb_g, lb_b] = params.outside;
        let tile = f32::from(params.tile);
        let (radius, dpi) = (params.radius, params.scale);
        let (blur_level, optics, theme_tint) = (params.lod, params.optics, params.theme_tint);

        let half_x = size_x * 0.5;
        let half_y = size_y * 0.5;
        let inv_height = 1.0 / size_y.max(1.0);
        let [inv_image_w, inv_image_h] = params.inverse_image_size();

        let bevel = params.bevel_width();
        let inv_bevel = 1.0 / bevel.max(1.0);
        let grad_radius = (radius * 1.5).max(10.0 * dpi).min(half_x.min(half_y));

        let optics_on = optics > 0.0;
        let strength = if optics_on { optics } else { 1.0 };
        let sat_strength = strength.clamp(0.0, 1.0);
        let refraction_amount = bevel * 1.38 * strength.clamp(0.28, 1.32);

        let body = super::GlassBody::new(optics, theme_tint);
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
    /// Weakly cache one pipeline for static and live sources on this thread.
    ///
    /// # Errors
    /// Returns the driver error if shader resources cannot be created.
    pub fn shared(gpu: GpuDevice) -> Result<Rc<Self>> {
        thread_local! {
            static SHARED: RefCell<Weak<Pipeline>> = const { RefCell::new(Weak::new()) };
        }
        if let Some(cached) = SHARED.with_borrow(Weak::upgrade)
            && cached.gpu.d3d_device() == gpu.d3d_device()
        {
            return Ok(cached);
        }
        let pipeline = Rc::new(Self::new_for(gpu)?);
        SHARED.with_borrow_mut(|slot| *slot = Rc::downgrade(&pipeline));
        Ok(pipeline)
    }

    fn new_for(gpu: GpuDevice) -> Result<Self> {
        let device = gpu.d3d_device();
        let vertex = include_bytes!(concat!(env!("OUT_DIR"), "/glass.vertex.cso"));
        let pixel = include_bytes!(concat!(env!("OUT_DIR"), "/glass.pixel.cso"));
        let (mut vs, mut ps, mut deferred, mut constants, mut sampler) = Default::default();
        unsafe {
            device.CreateDeferredContext(0, Some(&raw mut deferred))?;
            device.CreateVertexShader(vertex, None, Some(&raw mut vs))?;
            device.CreatePixelShader(pixel, None, Some(&raw mut ps))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: u32::try_from(size_of::<GlassConstants>())
                        .map_err(|_| E_INVALIDARG)?,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0.cast_unsigned(),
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
            gpu,
            deferred: deferred.ok_or(E_FAIL)?,
            vs: vs.ok_or(E_FAIL)?,
            ps: ps.ok_or(E_FAIL)?,
            sampler: sampler.ok_or(E_FAIL)?,
            constants: constants.ok_or(E_FAIL)?,
        })
    }

    /// Upload a tightly packed BGRA8 image. The shader samples only the
    /// first five mip levels, even for a high-resolution desktop.
    ///
    /// # Errors
    /// Returns an error on invalid input size or failed resource creation.
    pub fn upload(self: &Rc<Self>, w: u32, h: u32, pixels: &[u8]) -> Result<Image> {
        if !valid_size([w, h]) || pixels.len() != (w * h * 4) as usize {
            return Err(E_INVALIDARG.into());
        }
        let image = self.live_image(w, h)?;
        unsafe {
            self.immediate.UpdateSubresource(
                &image.texture,
                0,
                None,
                pixels.as_ptr().cast(),
                w * 4,
                0,
            );
            self.immediate.GenerateMips(&image.view);
        }
        Ok(image)
    }

    /// Allocate a reusable texture for same-sized capture frames.
    ///
    /// # Errors
    /// Returns an error for unsupported dimensions or a failed allocation.
    pub fn live_image(self: &Rc<Self>, w: u32, h: u32) -> Result<Image> {
        if !valid_size([w, h]) {
            return Err(E_INVALIDARG.into());
        }
        let levels = (w.max(h).ilog2() + 1).min(5);
        let (texture, view) = self.texture(w, h, levels)?;
        Ok(Image {
            pipeline: Rc::clone(self),
            texture,
            view,
            size: [w, h],
            sample_level: levels - 1,
        })
    }

    fn texture(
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
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET)
                .0
                .cast_unsigned(),
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0.cast_unsigned(),
            ..Default::default()
        };
        desc.SampleDesc.Count = 1;
        let (mut texture, mut view) = (None, None);
        unsafe {
            self.gpu
                .d3d_device()
                .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))?;
            let texture = texture.ok_or(E_FAIL)?;
            self.gpu
                .d3d_device()
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
            Ok((texture, view.ok_or(E_FAIL)?))
        }
    }

    // CopySubresourceRegion does not return a status. Validate external
    // textures before recording commands or advancing the captured frame.
    fn validate_texture(&self, texture: &ID3D11Texture2D, size: [u32; 2]) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&raw mut desc) };
        if [desc.Width, desc.Height] != size
            || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            || desc.SampleDesc.Count != 1
            || &unsafe { texture.GetDevice()? } != self.gpu.d3d_device()
        {
            return Err(E_INVALIDARG.into());
        }
        Ok(())
    }

    fn draw_regions(
        &self,
        swap: &IDXGISwapChain1,
        image: &ID3D11ShaderResourceView,
        params: &GlassFrame,
        regions: &[Region],
    ) -> Result<ID3D11CommandList> {
        let ctx = &self.deferred;
        let (mut rtv, mut commands) = (None, None);
        unsafe {
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            self.validate_texture(&buffer, params.size)?;
            self.gpu
                .d3d_device()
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
            let draw = |[left, top, right, bottom]: [f32; 4], constants: &GlassFrame| {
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
                let [width, height] = params.dimensions();
                draw([0., 0., width, height], params);
            } else {
                for region in regions {
                    let mut local = *params;
                    local.mapping = region.mapping;
                    local.lod += (params.mapping[2] / region.mapping[2]).log2();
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

/// A still image or a live texture and all the GPU state needed to draw it.
pub struct Image {
    pipeline: Rc<Pipeline>,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    size: [u32; 2],
    sample_level: u32,
}

impl Image {
    /// Copy one same-sized BGRA8 frame from the same device, rebuilding the mip chain.
    ///
    /// # Errors
    /// Rejects incompatible dimensions, formats, multisampling, devices and self-copies.
    pub fn copy_frame(&self, src: &ID3D11Texture2D) -> Result<()> {
        if src == &self.texture {
            return Err(E_INVALIDARG.into());
        }
        self.pipeline.validate_texture(src, self.size)?;
        let ctx = &self.pipeline.immediate;
        unsafe {
            ctx.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, src, 0, None);
            ctx.GenerateMips(&self.view);
        }
        Ok(())
    }

    /// Read the coarsest mip generated by this shader for contrast sampling.
    ///
    /// # Errors
    /// Returns a driver error if a staging texture cannot be allocated.
    pub fn readback(&self) -> Result<BgraReadback> {
        BgraReadback::new(&self.texture, self.sample_level)
    }

    /// Draw to buffer zero without presenting. An empty region list covers the
    /// viewport. The resulting command list can be replayed until the target changes.
    ///
    /// # Errors
    /// Returns an error for an incompatible target or if command recording fails.
    pub fn draw_to(
        &self,
        swap: &IDXGISwapChain1,
        params: &GlassFrame,
        regions: &[Region],
    ) -> Result<ID3D11CommandList> {
        if !params.drawable(regions) {
            return Err(E_INVALIDARG.into());
        }
        self.pipeline
            .draw_regions(swap, &self.view, params, regions)
    }
}

mod output;
pub use output::Output;

#[cfg(test)]
mod tests;
