//! Live text-layer renderer. DirectWrite shapes and rasterizes each layout at
//! its two endpoint colors once. Subsequent ink frames only update constants.
use super::{ColorF, Glyphs, Ink, RECT, Scene, canvas};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::OnceLock,
};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct2D::{
                Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_OPTIONS, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1DeviceContext,
                ID2D1Image,
            },
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile},
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
                ID3D11DeviceContext, ID3D11PixelShader, ID3D11SamplerState,
                ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGISurface},
        },
    },
    core::{Interface, PCSTR, Result, s},
};

const LIMIT: usize = 128;
type Quad = [f32; 4];
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Params {
    bounds: Quad,
    ink: Quad,
    shadow: Quad,
}
#[repr(C)]
struct Frame {
    extent: Quad,
    dirty: Quad,
    runs: [Params; LIMIT],
}

fn compile(entry: PCSTR, profile: PCSTR) -> Result<Vec<u8>> {
    let src = include_bytes!("shadow.hlsl");
    let (mut code, mut diagnostics) = (None, None);
    unsafe {
        // D3DCOMPILE_OPTIMIZATION_LEVEL3 = (1 << 15): emit tighter GPU instructions.
        let result = D3DCompile(
            src.as_ptr().cast(),
            src.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            profile,
            1 << 15,
            0,
            &raw mut code,
            Some(&raw mut diagnostics),
        );
        if let Some(info) = diagnostics {
            let message = String::from_utf8_lossy(std::slice::from_raw_parts(
                info.GetBufferPointer().cast(),
                info.GetBufferSize(),
            ));
            crate::pane::render_trace(format_args!("text shader: {message}"));
        }
        result?;
        let blob = code.ok_or(E_FAIL)?;
        Ok(
            std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize())
                .to_vec(),
        )
    }
}

struct RestoreTarget<'a>(&'a ID2D1DeviceContext, ID2D1Image);
impl Drop for RestoreTarget<'_> {
    fn drop(&mut self) {
        unsafe { self.0.SetTarget(&self.1) }
    }
}

struct Masks {
    views: [Option<ID3D11ShaderResourceView>; 2],
    bounds: Vec<Quad>,
}

struct SharedPipeline {
    device: ID3D11Device,
    immediate: ID3D11DeviceContext,
    deferred: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    constants: ID3D11Buffer,
}

impl SharedPipeline {
    /// Share one D3D11 deferred context, shaders, sampler and constant buffer
    /// across all live-wallpaper text layers on this device (~1-4 MB driver RAM
    /// saved per additional desktop panel).
    fn for_device(device: ID3D11Device) -> Result<Rc<Self>> {
        thread_local! {
            static SHARED: RefCell<Option<(usize, Weak<SharedPipeline>)>> =
                const { RefCell::new(None) };
        }
        let key = device.as_raw() as usize;
        if let Some(cached) = SHARED.with_borrow(|slot| {
            slot.as_ref()
                .filter(|(id, _)| *id == key)
                .and_then(|(_, weak)| weak.upgrade())
        }) {
            return Ok(cached);
        }
        static SHADERS: OnceLock<Result<(Vec<u8>, Vec<u8>)>> = OnceLock::new();
        let (vertex, pixel) = SHADERS
            .get_or_init(|| {
                Ok((
                    compile(s!("vertex"), s!("vs_4_0"))?,
                    compile(s!("pixel"), s!("ps_4_0"))?,
                ))
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let (mut vs, mut ps, mut deferred, mut constants, mut sampler) = Default::default();
        let shared = unsafe {
            device.CreateDeferredContext(0, Some(&raw mut deferred))?;
            device.CreateVertexShader(vertex, None, Some(&raw mut vs))?;
            device.CreatePixelShader(pixel, None, Some(&raw mut ps))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Frame>() as u32,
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
            Rc::new(Self {
                immediate: device.GetImmediateContext()?,
                device,
                deferred: deferred.ok_or(E_FAIL)?,
                vs: vs.ok_or(E_FAIL)?,
                ps: ps.ok_or(E_FAIL)?,
                sampler: sampler.ok_or(E_FAIL)?,
                constants: constants.ok_or(E_FAIL)?,
            })
        };
        SHARED.with_borrow_mut(|slot| *slot = Some((key, Rc::downgrade(&shared))));
        Ok(shared)
    }
}

struct Pipeline {
    shared: Rc<SharedPipeline>,
    frame: Box<Frame>,
}

impl Pipeline {
    fn new(texture: &ID3D11Texture2D, w: u32, h: u32, scale: f32) -> Result<Self> {
        let device = unsafe { texture.GetDevice()? };
        Ok(Self {
            shared: SharedPipeline::for_device(device)?,
            frame: Box::new(Frame {
                extent: [w as f32, h as f32, scale, 0.],
                dirty: [0.; 4],
                runs: [Params::default(); LIMIT],
            }),
        })
    }

    fn rasterize(&self, scene: &Scene, tone: f32) -> Result<ID3D11ShaderResourceView> {
        let [w, h, scale, _] = self.frame.extent;
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
            ..Default::default()
        };
        desc.SampleDesc.Count = 1;
        let (mut texture, mut view) = (None, None);
        let context = &scene.context;
        let _restore = unsafe {
            self.shared
                .device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))?;
            let texture = texture.ok_or(E_FAIL)?;
            self.shared
                .device
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
            let surface: IDXGISurface = texture.cast()?;
            let bitmap = context.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: desc.Format,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: scale * 96.,
                    dpiY: scale * 96.,
                    bitmapOptions: D2D1_BITMAP_OPTIONS(1),
                    ..Default::default()
                }),
            )?;
            let restore = RestoreTarget(context, context.GetTarget()?);
            context.SetTarget(&bitmap);
            restore
        };
        let mut flat = Ink::default();
        flat.begin(
            true,
            scale,
            tone,
            false,
            luciddesk_core::AdaptiveText::Off,
            (1.0, 1.0),
            None,
        );
        canvas::draw_cached(context, scale, &scene.cache, |target| {
            target.clear(ColorF::new(0., 0., 0., 0.));
            scene.draw_runs(target, &mut flat, None)
        })?;
        Ok(view.ok_or(E_FAIL)?)
    }

    fn submit(&self, texture: &ID3D11Texture2D, masks: &Masks, count: u32) -> Result<()> {
        let shared = &self.shared;
        let ctx = &shared.deferred;
        let (mut rtv, mut commands) = (None, None);
        let [width, height, _, _] = self.frame.extent;
        unsafe {
            shared
                .device
                .CreateRenderTargetView(texture, None, Some(&raw mut rtv))?;
            ctx.UpdateSubresource(
                &shared.constants,
                0,
                None,
                std::ptr::from_ref(&*self.frame).cast(),
                0,
                0,
            );
            ctx.OMSetRenderTargets(Some(&[rtv]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width,
                Height: height,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&shared.vs, None);
            ctx.PSSetShader(&shared.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(shared.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&masks.views));
            ctx.VSSetConstantBuffers(0, Some(&[Some(shared.constants.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(shared.constants.clone())]));
            ctx.DrawInstanced(6, count + 1, 0, 0);
            ctx.FinishCommandList(false, Some(&raw mut commands))?;
            shared
                .immediate
                .ExecuteCommandList(&commands.ok_or(E_FAIL)?, true);
        }
        Ok(())
    }
}

fn intersects(a: Quad, b: Quad) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn bounds(scene: &Scene, width_px: u32, height_px: u32) -> Option<Vec<Quad>> {
    let mut result: Vec<Quad> = Vec::with_capacity(scene.runs.len());
    for (index, (clip, run)) in scene.runs.iter().enumerate() {
        let rect = run.rect;
        if let Glyphs::Button { hover, pressed, .. } = &run.glyphs
            && (*hover != 0. || *pressed != 0.)
        {
            return None;
        }
        let px = |x: f32| (x * scene.scale - 0.5).ceil();
        let mut pixels = [
            px(rect.left).max(0.),
            px(rect.top).max(0.),
            px(rect.right).min(width_px as f32),
            px(rect.bottom).min(height_px as f32),
        ];
        if let Some(outer) = clip {
            pixels = [
                pixels[0].max(px(outer.left)),
                pixels[1].max(px(outer.top)),
                pixels[2].min(px(outer.right)),
                pixels[3].min(px(outer.bottom)),
            ];
        }
        if pixels[2] <= pixels[0] || pixels[3] <= pixels[1] {
            pixels = [0.; 4];
        }
        // A sort arrow lives in the trailing whitespace of the preceding
        // column caption. Its probe is tight even when the layout is wide.
        if matches!(run.glyphs, Glyphs::Button { .. })
            && let Some(prev) = result.last_mut()
            && (pixels[1], pixels[3]) == (prev[1], prev[3])
            && intersects(pixels, *prev)
        {
            let caption = &scene.runs[index - 1].1;
            if matches!(caption.glyphs, Glyphs::Label(_)) {
                let [x, _, width, _] = caption.probe;
                if px(x + width) <= pixels[0] {
                    prev[2] = pixels[0];
                } else if px(x) >= pixels[2] {
                    prev[0] = pixels[2];
                }
            }
        }
        // Each output pixel must have a single style owner. Preserve normal
        // Direct2D painter order for overlapping labels and pressed controls.
        if result.iter().any(|&other| intersects(pixels, other)) {
            return None;
        }
        result.push(pixels);
    }
    Some(result)
}

#[derive(Default)]
pub(super) struct State {
    pipeline: Option<Pipeline>,
    masks: Option<Masks>,
    unavailable: bool,
    skip_layout: bool,
    #[cfg(test)]
    pub(super) draws: usize,
}

impl State {
    pub fn invalidate(&mut self) {
        self.skip_layout = false;
        self.masks = None;
    }

    pub fn paint(
        &mut self,
        scene: &Scene,
        ink: &mut Ink,
        dirty: RECT,
        default_light: bool,
        opacity: f32,
        style: luciddesk_core::TextShadowStyle,
    ) -> bool {
        if self.unavailable || self.skip_layout || scene.runs.is_empty() || scene.runs.len() > LIMIT
        {
            return false;
        }
        match self.draw(scene, ink, dirty, default_light, opacity, style) {
            Ok(true) => {
                #[cfg(test)]
                {
                    self.draws += 1;
                }
                true
            }
            Ok(false) => {
                self.skip_layout = true;
                false
            }
            Err(error) => {
                crate::pane::render_trace(format_args!("text shader unavailable: {error}"));
                self.unavailable = true;
                self.masks = None;
                self.pipeline = None;
                false
            }
        }
    }

    fn draw(
        &mut self,
        scene: &Scene,
        ink: &mut Ink,
        dirty: RECT,
        default_light: bool,
        opacity: f32,
        style: luciddesk_core::TextShadowStyle,
    ) -> Result<bool> {
        let ctx = &scene.context;
        let size = unsafe { ctx.GetPixelSize() };
        let (w, h) = (size.width, size.height);
        if w == 0 || h == 0 || w.saturating_mul(h) > 1024 * 1024 {
            return Ok(false);
        }
        // Overlapping glyphs must use painter order. Reject that layout before
        // touching the swap-chain texture or compiling the shader on first use.
        let new_bounds = if self.masks.is_none() {
            let Some(bounds) = bounds(scene, w, h) else {
                return Ok(false);
            };
            Some(bounds)
        } else {
            None
        };
        let texture: ID3D11Texture2D = unsafe {
            ctx.GetTarget()?
                .cast::<ID2D1Bitmap1>()?
                .GetSurface()?
                .cast()?
        };
        let pipeline = match &mut self.pipeline {
            Some(pipeline) => pipeline,
            None => self
                .pipeline
                .insert(Pipeline::new(&texture, w, h, scene.scale)?),
        };
        if let Some(bounds) = new_bounds {
            let views = [
                Some(pipeline.rasterize(scene, 0.)?),
                Some(pipeline.rasterize(scene, 1.)?),
            ];
            self.masks = Some(Masks { views, bounds });
        }
        let masks = self.masks.as_ref().ok_or(E_FAIL)?;
        let damage = [
            dirty.left as f32,
            dirty.top as f32,
            dirty.right as f32,
            dirty.bottom as f32,
        ];
        pipeline.frame.extent[3] = match style {
            luciddesk_core::TextShadowStyle::Windows => 0.0,
            luciddesk_core::TextShadowStyle::Soft => 1.0,
        };
        pipeline.frame.dirty = damage;
        let base_opacity = if opacity <= 0.0 {
            0.0
        } else if default_light {
            opacity
        } else {
            opacity / crate::pane::theme::DARK_INK_SHADOW_SCALE
        };
        let mut count = 0;
        for ((_, run), &b) in scene.runs.iter().zip(&masks.bounds) {
            if !intersects(b, damage) {
                continue;
            }
            let layout = (!matches!(run.glyphs, Glyphs::Button { .. })).then_some(run.rect);
            let (tone, local, split) = ink.style(run.probe, layout);
            let (left, right, edge) = split.map_or((tone, tone, 0.), |(x, light)| {
                let left_ink = if light { 1. } else { 0. };
                (left_ink, 1. - left_ink, x * scene.scale)
            });
            let alpha_scale = canvas::shadow_alpha_scale(run.alpha);
            let op_for = |side_ink: f32| {
                let raw = match local {
                    Some(v) if split.is_some() => v * crate::pane::theme::shadow_ink_scale(side_ink),
                    Some(v) => v,
                    None => base_opacity * crate::pane::theme::shadow_ink_scale(side_ink),
                };
                raw * alpha_scale
            };
            pipeline.frame.runs[count] = Params {
                bounds: b,
                ink: [left, right, edge, 1. / run.alpha.max(0.001)],
                shadow: [op_for(left), op_for(right), 0., 0.],
            };
            count += 1;
        }
        pipeline.submit(&texture, masks, count as u32)?;
        Ok(true)
    }
}

#[cfg(test)]
impl Scene {
    pub(in crate::pane::render) fn use_d2d_fallback(&mut self) {
        self.gpu.get_mut().unavailable = true;
    }

    pub(in crate::pane::render) fn shader_draws(&self) -> usize {
        self.gpu.borrow().draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{
        acrylic::refraction::Sample,
        render::{Redraw, text_layer::Run},
    };
    use crate::pane::native_graphics::GpuDevice;
    use windows::canvas::{Rect, TextFormat, TextLayout};

    #[test]
    fn damage_stays_local_and_a_new_layout_discards_the_masks() {
        let _sta = crate::pane::test_support::apartment();
        let device = GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 320, 100).unwrap();
        let mut scene = Scene::new(surface.target.clone(), 1.);
        let format = TextFormat::new("Segoe UI", 18.).unwrap();
        let make_run = |x: f32| Run {
            rect: Rect::from_xywh(x, 8., 140., 58.),
            probe: [x, 8., 140., 58.],
            alpha: 1.,
            glyphs: Glyphs::Label(TextLayout::new("Projects 文件", &format, 140., 58.).unwrap()),
        };
        let mut model = crate::pane::tests::test_model("Manual shadows");
        model.options.text_shadow = luciddesk_core::TextShadow::On;
        model.options.adaptive_text = luciddesk_core::AdaptiveText::Local;
        let mut ink = Ink::default();
        let left = Some(RECT {
            left: 0,
            top: 0,
            right: 160,
            bottom: 100,
        });
        let render = |scene: &Scene, ink: &mut Ink, region| {
            scene
                .paint(ink, &model, (200.0, 100.0), false, region, &mut Redraw::Idle)
                .unwrap();
            surface.pixels().unwrap()
        };
        scene.begin(true, None);
        scene.add(make_run(6.));
        scene.add(make_run(30.));
        render(&scene, &mut ink, left);
        assert!(scene.gpu.borrow().pipeline.is_none());
        assert!(scene.gpu.borrow().skip_layout);

        scene.begin(true, None);
        scene.add(make_run(6.));
        scene.add(make_run(166.));
        ink.sync(Some(Sample::split_at(500.)));
        let original = render(&scene, &mut ink, None);
        ink.sync(Some(Sample::split_at(0.)));
        let changed = render(&scene, &mut ink, left);
        assert_eq!(scene.shader_draws(), 1);
        assert!(original != changed);
        for (before, after) in original
            .chunks_exact(320 * 4)
            .zip(changed.chunks_exact(320 * 4))
        {
            assert_eq!(&before[160 * 4..], &after[160 * 4..]);
        }
        scene.begin(true, None);
        scene.add(make_run(166.));
        let cleared = render(&scene, &mut ink, left);
        assert_eq!(scene.shader_draws(), 2);
        assert!(
            cleared
                .chunks_exact(320 * 4)
                .all(|row| row[..160 * 4].iter().all(|&c| c == 0))
        );
        // Overlapping runs must preserve the original painter order.
        scene.begin(true, None);
        scene.add(make_run(6.));
        scene.add(make_run(30.));
        let fallback = render(&scene, &mut ink, left);
        assert_eq!(scene.shader_draws(), 2);
        assert!(
            fallback
                .chunks_exact(320 * 4)
                .any(|row| row[..160 * 4].iter().any(|&c| c != 0))
        );
    }
}
