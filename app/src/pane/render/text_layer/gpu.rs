//! Live text-layer renderer. DirectWrite shapes and rasterizes each layout at
//! its two endpoint colors once. Subsequent ink frames only update constants.
use super::{ColorF, Glyphs, Ink, RECT, Run, Scene, canvas};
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
            DirectWrite::DWRITE_LINE_METRICS,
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
    baseline: Quad,
    backing: Quad,
    fill: Quad,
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
    geometry: Vec<Geometry>,
}

struct Geometry {
    bounds: Quad,
    baseline: Quad,
    pad: f32,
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

    fn rasterize(
        &self,
        scene: &Scene,
        geometry: &[Geometry],
        tone: f32,
    ) -> Result<ID3D11ShaderResourceView> {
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
            scene.draw_runs(target, &mut flat, None, |i| geometry[i].pad / scale)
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

// DirectWrite snaps the baseline after each shadow offset. Store the fractional
// position lost when drawing each line into the unshifted mask. Other glyphs
// and unsupported layouts keep the original linear sampling.
fn label_baselines(run: &Run, scale: f32, lines: &mut Vec<DWRITE_LINE_METRICS>) -> Quad {
    let Glyphs::Label(layout) = &run.glyphs else {
        return [0.; 4];
    };
    let metrics = layout.metrics();
    // Ellipsized lines still count toward the buffer size, with zero height.
    // Reuse this scratch space across labels only when building new masks.
    lines.resize(metrics.line_count as usize, DWRITE_LINE_METRICS::default());
    let mut count = 0;
    if lines.is_empty()
        || unsafe { layout.raw().GetLineMetrics(Some(lines), &raw mut count) }.is_err()
        || count != metrics.line_count
        || lines.get(2).is_some_and(|line| line.height > 0.)
    {
        return [0.; 4];
    }
    let top = run.rect.top + metrics.top;
    let next = top + lines[0].height;
    let phase = |y: f32| {
        let px = y * scale;
        px - px.round()
    };
    let first = phase(top + lines[0].baseline);
    let second = lines
        .get(1)
        .filter(|line| line.height > 0.)
        .map_or(first, |line| phase(next + line.baseline));
    // The last partially covered row can contain a first-line descender.
    [first, second, (next * scale - first).ceil(), 1.]
}

fn mask_geometry(scene: &Scene, width_px: u32, height_px: u32) -> Option<Vec<Geometry>> {
    let mut result: Vec<Geometry> = Vec::with_capacity(scene.runs.len());
    let mut lines = Vec::new();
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
            && let Some(Geometry { bounds: prev, .. }) = result.last_mut()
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
        // An accent above the clip may still cast a shadow inside it. Reserve
        // one source row only where it cannot sample or overwrite a neighbour.
        let mut pad: f32 = if matches!(run.glyphs, Glyphs::Label(_)) && pixels[1] > 0. {
            1.
        } else {
            0.
        };
        for other in &mut result {
            let b = other.bounds;
            if pixels[0] >= b[2] || pixels[2] <= b[0] {
                continue;
            }
            if pixels[1] >= b[3] {
                pad = pad.min(pixels[1] - b[3]);
            } else if pixels[3] <= b[1] {
                other.pad = other.pad.min(b[1] - pixels[3]);
            } else {
                // Overlapping output pixels require Direct2D painter order.
                return None;
            }
        }
        result.push(Geometry {
            bounds: pixels,
            baseline: label_baselines(run, scene.scale, &mut lines),
            pad,
        });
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
        let new_geometry = if self.masks.is_none() {
            let Some(geometry) = mask_geometry(scene, w, h) else {
                return Ok(false);
            };
            Some(geometry)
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
        if let Some(geometry) = new_geometry {
            let views = [
                Some(pipeline.rasterize(scene, &geometry, 0.)?),
                Some(pipeline.rasterize(scene, &geometry, 1.)?),
            ];
            self.masks = Some(Masks { views, geometry });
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
        let mut count = 0;
        for ((_, run), geometry) in scene.runs.iter().zip(&masks.geometry) {
            let b = geometry.bounds;
            if !intersects(b, damage) {
                continue;
            }
            let ((tone, local, split), alpha) = match run.glyphs {
                Glyphs::TabIndicator => ((ink.indicator_tone(run.probe, run.rect), Some(0.0), None), run.alpha),
                Glyphs::Button { .. } => (ink.style(run.probe, None), run.alpha),
                Glyphs::Color { .. } | Glyphs::Label(_) => ink.label_style(run.probe, Some(run.rect), run.alpha),
            };
            let mut backing = [0.; 4];
            let mut fill = [0.; 4];
            if matches!(run.glyphs, Glyphs::Label(_) | Glyphs::Color { .. }) && tone < 0.5 {
                let coverage = ink.backing(run.probe) * (1. - 2. * tone);
                if coverage > 0. {
                    let rect = Ink::backing_rect(run.probe, run.rect);
                    backing = [rect.left, rect.top, rect.right, rect.bottom].map(|v| v * scene.scale);
                    fill = [coverage; 4];
                }
            }
            let (left, right, edge) = split.map_or((tone, tone, 0.), |(x, light)| {
                let left_ink = if light { 1. } else { 0. };
                (left_ink, 1. - left_ink, x * scene.scale)
            });
            let alpha_scale = canvas::shadow_alpha_scale(alpha);
            let op_for = |side_ink: f32| {
                crate::pane::theme::glyph_shadow_opacity(default_light, opacity, side_ink, local)
                    * alpha_scale
            };
            pipeline.frame.runs[count] = Params {
                bounds: b,
                ink: [left, right, edge, 1. / run.alpha.max(0.001)],
                shadow: [op_for(left), op_for(right), alpha / run.alpha.max(0.001), geometry.pad],
                baseline: geometry.baseline,
                backing,
                fill,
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
    use crate::pane::{acrylic::refraction::Sample, native_graphics::GpuDevice, render::Redraw};
    use windows::canvas::{Rect, TextFormat, TextLayout};

    #[test]
    fn clipped_filenames_keep_their_shadow_when_switching_to_gpu_masks() {
        use luciddesk_core::{AdaptiveText, PanelText, TextShadow, TextShadowStyle};
        let _sta = crate::pane::test_support::apartment();
        let device = GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 240, 120).unwrap();
        let mut model = crate::pane::tests::test_model("Filename shadows");
        model.options.text_shadow = TextShadow::On;
        model.options.adaptive_text = AdaptiveText::Off;
        let dirty = Some(RECT { left: 0, top: 0, right: 240, bottom: 120 });
        let long = "Project 0 · 很长的文件名超过采样宽度.txt".repeat(5);
        // Ellipsis can leave many hidden lines. Accents and descenders exercise
        // the mask's top edge and the boundary between the two visible lines.
        for (dpi, size, name) in [
            (120, 12., long.as_str()),
            (120, 12., "ÉÀgj_tfjA字典文件名_yyyzz"),
            (168, 11., "ÉÀgj_tfjA字典文件名_yyyzz"),
        ] {
            let scale = dpi as f32 / 96.;
            let label = crate::pane::label::layout_with_font(
                name, (88. * scale).round() as u32, dpi, 2, 1., "Microsoft YaHei UI", size,
            )
            .unwrap();
            let x = (12. * scale).round() / scale + 2.;
            let y = 13. / scale;
            let rect = Rect::from_xywh(x, y, label.clip_size.0, label.clip_size.1);
            let mut scene = Scene::new(surface.target.clone(), scale);
            scene.add(Run {
                rect,
                probe: [x, y, rect.width(), rect.height()],
                alpha: 1.,
                glyphs: Glyphs::Label(label.layout),
            });
            for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
                model.options.text_shadow_style = style;
                for text in [PanelText::Light, PanelText::Dark] {
                    model.options.text = text;
                    let mut ink = Ink::default();
                    let mut render = |damage| {
                        scene
                            .paint(&mut ink, &model, (240. / scale, 120. / scale), false, damage, &mut Redraw::Idle)
                            .unwrap();
                        surface.pixels().unwrap()
                    };
                    let full = render(None);
                    let partial = render(dirty);
                    assert!(partial.iter().any(|&v| v != 0));
                    assert!(partial[..13 * 240 * 4].iter().all(|&v| v == 0));
                    if text == PanelText::Light {
                        // A black shadow can change alpha but cannot recolor the foreground.
                        assert!(full.iter().step_by(4).eq(partial.iter().step_by(4)));
                    }
                    let peak = full.iter().zip(&partial).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    assert!(peak <= 40, "dpi={dpi} {style:?} {text:?} {name} max={peak}");
                }
            }
            assert_eq!(scene.shader_draws(), 4);
        }
    }

    #[test]
    fn adjacent_label_masks_do_not_borrow_each_others_pixels() {
        let _sta = crate::pane::test_support::apartment();
        let device = GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 200, 80).unwrap();
        let format = TextFormat::new("Segoe UI", 14.).unwrap();
        let label = |y| Run {
            rect: Rect::from_xywh(8., y, 120., 20.),
            probe: [8., y, 120., 20.],
            alpha: 1.,
            glyphs: Glyphs::Label(TextLayout::new("Édit", &format, 120., 20.).unwrap()),
        };
        for order in [[8., 28.], [28., 8.]] {
            let mut scene = Scene::new(surface.target.clone(), 1.25);
            for y in order {
                scene.add(label(y));
            }
            let mut geometry = mask_geometry(&scene, 200, 80).unwrap();
            geometry.sort_by(|a, b| a.bounds[1].total_cmp(&b.bounds[1]));
            assert_eq!([geometry[0].pad, geometry[1].pad], [1., 0.]);
        }
    }

    #[test]
    fn dim_label_opacity_changes_reuse_masks_and_match_direct2d() {
        let _sta = crate::pane::test_support::apartment();
        let device = GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 200, 80).unwrap();
        let mut scene = Scene::new(surface.target.clone(), 1.);
        let format = TextFormat::new("Segoe UI", 28.).unwrap();
        scene.begin(true, None);
        scene.add(Run {
            rect: Rect::from_xywh(10., 10., 170., 54.),
            probe: [10., 10., 170., 54.],
            alpha: 0.64,
            glyphs: Glyphs::Label(TextLayout::new("Details", &format, 170., 54.).unwrap()),
        });
        let mut model = crate::pane::tests::test_model("Secondary text");
        model.options.text_shadow = luciddesk_core::TextShadow::Auto;
        model.options.adaptive_text = luciddesk_core::AdaptiveText::Panel;
        let mut ink = Ink::default();
        let dirty = Some(RECT { left: 0, top: 0, right: 200, bottom: 80 });
        let render = |ink: &mut Ink, area| {
            scene.paint(ink, &model, (200., 80.), false, area, &mut Redraw::Idle).unwrap();
            surface.pixels().unwrap().as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap()
        };
        ink.sync(Some(Sample::uniform([255; 3])));
        let initial = render(&mut ink, None);
        assert!((160..=165).contains(&initial), "expected a dim glyph, got {initial}");
        assert!(ink.sync(Some(Sample::uniform([118; 3]))));
        let enhanced = render(&mut ink, dirty);
        assert!(enhanced >= 253, "expected a solid glyph, got {enhanced}");
        assert!(render(&mut ink, None).abs_diff(enhanced) <= 1);
        assert!(ink.sync(Some(Sample::uniform([255; 3]))));
        assert!(render(&mut ink, dirty).abs_diff(initial) <= 1);
        assert_eq!(scene.shader_draws(), 2);
    }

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
