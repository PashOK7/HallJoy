//! GPU submission for the shared Rust scene. One device and one atlas pool
//! for the main window and editor. No per-control Windows drawing.
use super::present::{BACKGROUND, SAMPLES};
#[path = "blur.rs"]
mod strip;
use super::super::blur::{Blur, Constants, Pass};
use egui::{
    ColorImage, TextureFilter, TextureId, TexturesDelta,
    epaint::{ClippedPrimitive, ImageData, Primitive, Vertex},
};
use std::{collections::HashMap, sync::Arc};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, HMODULE, RECT},
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    },
    core::{Result, s},
};

const VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/window.vs"));
const PS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/window.ps"));

struct Buffer {
    object: Option<ID3D11Buffer>,
    capacity: u32,
    flags: D3D11_BIND_FLAG,
}
impl Buffer {
    fn new(flags: D3D11_BIND_FLAG) -> Self {
        Self {
            object: None,
            capacity: 0,
            flags,
        }
    }
    fn upload<'a>(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        parts: impl Iterator<Item = &'a [u8]> + Clone,
    ) -> Result<()> {
        let bytes = parts
            .clone()
            .try_fold(0usize, |n, v| n.checked_add(v.len()))
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(E_INVALIDARG)?;
        if bytes == 0 {
            return Ok(());
        }
        if self.capacity < bytes {
            let capacity = bytes.checked_next_power_of_two().ok_or(E_INVALIDARG)?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: capacity,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: self.flags.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut buffer = None;
            // SAFETY: the device owns the storage, released by its COM handle.
            unsafe {
                device.CreateBuffer(&desc, None, Some(&mut buffer))?;
            }
            self.object = buffer;
            self.capacity = capacity;
        }
        let buffer = self.object.as_ref().unwrap();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: this is a write-only mapping of at least 'bytes' bytes.
        // Copy straight from the UI's disjoint stable CPU slices. No read
        // from write-combined memory, no second vertex/index scratch copy.
        unsafe {
            context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            let mut offset = 0usize;
            for part in parts {
                if part.len() > self.capacity as usize - offset {
                    context.Unmap(buffer, 0);
                    return Err(E_INVALIDARG.into());
                }
                std::ptr::copy_nonoverlapping(
                    part.as_ptr(),
                    mapped.pData.cast::<u8>().add(offset),
                    part.len(),
                );
                offset += part.len();
            }
            context.Unmap(buffer, 0);
        }
        Ok(())
    }
}

struct Sampled {
    view: Option<ID3D11ShaderResourceView>,
    texture: ID3D11Texture2D,
}

impl Sampled {
    fn new(device: &ID3D11Device, image: &ColorImage) -> Result<Self> {
        let [w, h] = image.size;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || w * h != image.pixels.len() {
            return Err(E_INVALIDARG.into());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: SAMPLES,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let pixels = bytemuck::cast_slice::<_, u8>(&image.pixels);
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast(),
            SysMemPitch: 4 * w as u32,
            ..Default::default()
        };
        let mut texture = None;
        let mut view = None;
        // SAFETY: the image has w*h premultiplied RGBA pixels and is held alive
        // until CreateTexture2D has copied the data into its own storage.
        unsafe {
            device.CreateTexture2D(&desc, Some(&data), Some(&mut texture))?;
            let texture = texture.unwrap();
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            Ok(Self { texture, view })
        }
    }
}

struct Texture {
    image: Arc<ColorImage>,
    nearest: bool,
    gpu: Option<Sampled>,
}

/// Retain texture references across a display device reset. The color data
/// is shared with the existing UI cache until a partial atlas update occurs.
#[derive(Default)]
pub(super) struct Images(HashMap<TextureId, Texture>);
impl Images {
    pub(super) fn set(&mut self, renderer: &Renderer, delta: &TexturesDelta) -> Result<()> {
        for (id, update) in &delta.set {
            let ImageData::Color(image) = &update.image;
            let nearest = update.options.magnification == TextureFilter::Nearest;
            if let Some([x, y]) = update.pos {
                let t = self.0.get_mut(id).ok_or(E_INVALIDARG)?;
                let [w, h] = image.size;
                let [tw, th] = t.image.size;
                if w == 0
                    || h == 0
                    || x > tw
                    || y > th
                    || w > tw - x
                    || h > th - y
                    || image.pixels.len() != w * h
                {
                    return Err(E_INVALIDARG.into());
                }
                t.nearest = nearest;
                let dest = Arc::make_mut(&mut t.image);
                for (i, row) in image.pixels.chunks_exact(w).enumerate() {
                    let offset = (y + i) * tw + x;
                    dest.pixels[offset..offset + w].copy_from_slice(row);
                }
                if let Some(gpu) = &t.gpu {
                    let region = D3D11_BOX {
                        left: x as u32,
                        top: y as u32,
                        front: 0,
                        right: (x + w) as u32,
                        bottom: (y + h) as u32,
                        back: 1,
                    };
                    // SAFETY: both bounds are checked above. The driver copies
                    // the rows before returning, preserving the rest of the atlas.
                    unsafe {
                        renderer.context.UpdateSubresource(
                            &gpu.texture,
                            0,
                            Some(&region),
                            image.pixels.as_ptr().cast(),
                            (w * 4) as u32,
                            0,
                        );
                    }
                }
            } else {
                self.0.insert(
                    *id,
                    Texture {
                        image: image.clone(),
                        nearest,
                        gpu: None,
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn release(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.0.remove(id);
        }
    }

    pub(super) fn reset(&mut self) {
        for t in self.0.values_mut() {
            t.gpu = None;
        }
    }
}

pub(super) struct Renderer {
    strip: strip::Strip,
    pub(super) device: ID3D11Device,
    pub(super) context: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    raster: ID3D11RasterizerState,
    blend: ID3D11BlendState,
    samplers: [Option<ID3D11SamplerState>; 2],
    vertices: Buffer,
    indices: Buffer,
    screen: Buffer,
    last_scale: [f32; 2],
}

impl Renderer {
    pub(super) fn new() -> Result<Self> {
        Self::create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Self::create(D3D_DRIVER_TYPE_WARP))
    }
    pub(super) fn create(driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: all declarations and shader bytecode remain live through
        // their creation calls. The event loop is the only context owner.
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[
                    D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_10_1,
                    D3D_FEATURE_LEVEL_10_0,
                ]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let (device, context) = (device.unwrap(), context.unwrap());
            let (mut vs, mut ps, mut layout, mut raster, mut blend) =
                (None, None, None, None, None);
            device.CreateVertexShader(VS, None, Some(&mut vs))?;
            device.CreatePixelShader(PS, None, Some(&mut ps))?;
            let input = |semantic, format, offset| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: semantic,
                Format: format,
                AlignedByteOffset: offset,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            };
            device.CreateInputLayout(
                &[
                    input(
                        s!("POSITION"),
                        DXGI_FORMAT_R32G32_FLOAT,
                        std::mem::offset_of!(Vertex, pos) as u32,
                    ),
                    input(
                        s!("TEXCOORD"),
                        DXGI_FORMAT_R32G32_FLOAT,
                        std::mem::offset_of!(Vertex, uv) as u32,
                    ),
                    input(
                        s!("COLOR"),
                        DXGI_FORMAT_R8G8B8A8_UNORM,
                        std::mem::offset_of!(Vertex, color) as u32,
                    ),
                ],
                VS,
                Some(&mut layout),
            )?;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ScissorEnable: true.into(),
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
            let mut b = D3D11_BLEND_DESC::default();
            b.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            device.CreateBlendState(&b, Some(&mut blend))?;
            let mut samplers = [None, None];
            for (slot, filter) in samplers.iter_mut().zip([
                D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                D3D11_FILTER_MIN_MAG_MIP_POINT,
            ]) {
                device.CreateSamplerState(
                    &D3D11_SAMPLER_DESC {
                        Filter: filter,
                        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                        ComparisonFunc: D3D11_COMPARISON_NEVER,
                        MaxAnisotropy: 1,
                        ..Default::default()
                    },
                    Some(slot),
                )?;
            }
            Ok(Self {
                strip: strip::Strip::new(&device)?,
                device,
                context,
                vs: vs.unwrap(),
                ps: ps.unwrap(),
                layout: layout.unwrap(),
                raster: raster.unwrap(),
                blend: blend.unwrap(),
                samplers,
                vertices: Buffer::new(D3D11_BIND_VERTEX_BUFFER),
                indices: Buffer::new(D3D11_BIND_INDEX_BUFFER),
                screen: Buffer::new(D3D11_BIND_CONSTANT_BUFFER),
                last_scale: [0.; 2],
            })
        }
    }

    pub(super) fn draw(
        &mut self,
        images: &mut Images,
        target: &ID3D11RenderTargetView,
        [w, h]: [u32; 2],
        ppp: f32,
        jobs: &[ClippedPrimitive],
    ) -> Result<bool> {
        if jobs.is_empty() || w == 0 || h == 0 || !ppp.is_finite() || ppp <= 0. {
            return Ok(false);
        }
        self.strip.trim();
        let mut visible = false;
        for job in jobs {
            let Primitive::Mesh(mesh) = &job.primitive else {
                if let Primitive::Callback(c) = &job.primitive
                    && c.callback.is::<Blur>()
                {
                    continue;
                }
                return Err(E_INVALIDARG.into());
            };
            if mesh.indices.is_empty() {
                continue;
            }
            if scissor(job.clip_rect, ppp, w, h).is_none() {
                continue;
            }
            visible = true;
            let source = images.0.get_mut(&mesh.texture_id).ok_or(E_INVALIDARG)?;
            if source.gpu.is_none() {
                source.gpu = Some(Sampled::new(&self.device, &source.image)?);
            }
        }
        if !visible {
            return Ok(false);
        }
        let meshes = jobs.iter().filter_map(|j| match &j.primitive {
            Primitive::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        let (device, ctx) = (&self.device, &self.context);
        self.vertices.upload(
            device,
            ctx,
            meshes.clone().map(|m| bytemuck::cast_slice(&m.vertices)),
        )?;
        self.indices.upload(
            device,
            ctx,
            meshes.map(|m| bytemuck::cast_slice(&m.indices)),
        )?;
        let scale = [2. * ppp / w as f32, -2. * ppp / h as f32];
        if self.last_scale != scale {
            let constants = [scale[0], scale[1], 0., 0.];
            self.screen.upload(
                device,
                ctx,
                std::iter::once(bytemuck::cast_slice(&constants)),
            )?;
            self.last_scale = scale;
        }
        // SAFETY: all meshes have passed resource and extent checks. Dynamic
        // buffers above contain the concatenation of exactly these slices.
        // COM bindings are detached before resizing or destroying either HWND.
        unsafe {
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.ClearRenderTargetView(target, &BACKGROUND);
            ctx.OMSetBlendState(&self.blend, None, u32::MAX);
            ctx.RSSetState(&self.raster);
            let viewport = [D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }];
            ctx.RSSetViewports(Some(&viewport));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(&self.layout);
            let stride = std::mem::size_of::<Vertex>() as u32;
            ctx.IASetVertexBuffers(0, 1, Some(&self.vertices.object), Some(&stride), Some(&0));
            ctx.IASetIndexBuffer(
                self.indices.object.as_ref().unwrap(),
                DXGI_FORMAT_R32_UINT,
                0,
            );
            ctx.VSSetShader(&self.vs, None);
            ctx.VSSetConstantBuffers(0, Some(std::slice::from_ref(&self.screen.object)));
            ctx.PSSetShader(&self.ps, None);
            let (mut vertex, mut index) = (0, 0);
            let (mut last_texture, mut last_filter) = (None, None);
            for job in jobs {
                let Primitive::Mesh(m) = &job.primitive else {
                    if let Primitive::Callback(c) = &job.primitive
                        && let Some(&blur) = c.callback.downcast_ref::<Blur>()
                        && let Some(area) = scissor(job.clip_rect.intersect(c.rect), ppp, w, h)
                    {
                        self.strip
                            .paint(device, ctx, target, &self.samplers[0], area, blur)?;
                        // A popup can follow the page pass. Restore the scene
                        // pipeline even when the next mesh uses the same atlas.
                        ctx.IASetInputLayout(&self.layout);
                        ctx.VSSetShader(&self.vs, None);
                        ctx.PSSetShader(&self.ps, None);
                        ctx.RSSetViewports(Some(&viewport));
                        last_filter = None;
                        last_texture = None;
                    }
                    continue;
                };
                let count = m.indices.len() as u32;
                if count != 0
                    && let Some(rect) = scissor(job.clip_rect, ppp, w, h)
                {
                    if last_texture != Some(m.texture_id) {
                        let source = &images.0[&m.texture_id];
                        let view = &source.gpu.as_ref().unwrap().view;
                        if last_filter != Some(source.nearest) {
                            let sampler = &self.samplers[source.nearest as usize];
                            ctx.PSSetSamplers(0, Some(std::slice::from_ref(sampler)));
                            last_filter = Some(source.nearest);
                        }
                        ctx.PSSetShaderResources(0, Some(std::slice::from_ref(view)));
                        last_texture = Some(m.texture_id);
                    }
                    ctx.RSSetScissorRects(Some(&[rect]));
                    ctx.DrawIndexed(count, index, vertex);
                }
                index += count;
                vertex += m.vertices.len() as i32;
            }
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
        Ok(true)
    }
}

fn scissor(r: egui::Rect, ppp: f32, w: u32, h: u32) -> Option<RECT> {
    let px = |v: f32, max: u32| (v * ppp).round().clamp(0., max as f32) as i32;
    let rect = RECT {
        left: px(r.left(), w),
        top: px(r.top(), h),
        right: px(r.right(), w),
        bottom: px(r.bottom(), h),
    };
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: no other thread can submit commands to this context.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}
