//! Windows command submission for the shared horizontal page filter.
//! Both images are private GPU resources. The CPU never reads window pixels.
use super::{Blur, Constants, Pass, SAMPLES};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D11::*, Dxgi::Common::*},
    },
    core::Result,
};
const VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/strip.vs"));
const PS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/strip.ps"));

struct Image {
    texture: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    target: Option<ID3D11RenderTargetView>,
    size: [u32; 2],
}
impl Image {
    fn new(device: &ID3D11Device, [width, height]: [u32; 2]) -> Result<Self> {
        let w = width.next_multiple_of(64);
        let h = height.next_multiple_of(64);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: SAMPLES,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let (mut object, mut view, mut target) = (None, None, None);
        // SAFETY: descriptors contain no caller data. The views hold a COM
        // reference to their single-sample, single-level color texture.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut object))?;
            let texture = object.unwrap();
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            Ok(Self {
                texture,
                view,
                target,
                size: [w, h],
            })
        }
    }

    fn reserve(slot: &mut Option<Self>, device: &ID3D11Device, size: [u32; 2]) -> Result<()> {
        if slot
            .as_ref()
            .is_none_or(|s| s.size[0] < size[0] || s.size[1] < size[1])
        {
            *slot = Some(Self::new(device, size)?);
        }
        Ok(())
    }
}

pub(super) struct Strip {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    constants: Option<ID3D11Buffer>,
    full: Option<Image>,
    small: Option<Image>,
    used: std::time::Instant,
}

impl Strip {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut vs, mut ps, mut constants) = (None, None, None);
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<Constants>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        // SAFETY: precompiled bytecode is static. Whole uniform buffer updates
        // always supply exactly the size allocated here.
        unsafe {
            device.CreateVertexShader(VS, None, Some(&mut vs))?;
            device.CreatePixelShader(PS, None, Some(&mut ps))?;
            device.CreateBuffer(&desc, None, Some(&mut constants))?;
        }
        Ok(Self {
            vs: vs.unwrap(),
            ps: ps.unwrap(),
            constants,
            full: None,
            small: None,
            used: std::time::Instant::now(),
        })
    }

    pub(super) fn trim(&mut self) {
        if self.full.is_some() && self.used.elapsed() >= std::time::Duration::from_secs(2) {
            self.full = None;
            self.small = None;
        }
    }

    pub(super) fn paint(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        frame: &ID3D11RenderTargetView,
        sampler: &Option<ID3D11SamplerState>,
        area: RECT,
        blur: Blur,
    ) -> Result<()> {
        let w = (area.right - area.left) as u32;
        let h = (area.bottom - area.top) as u32;
        let small = blur.reduced_width(w);
        self.used = std::time::Instant::now();
        Image::reserve(&mut self.full, device, [w, h])?;
        if blur.passes().len() > 1 {
            Image::reserve(&mut self.small, device, [small, h])?;
        }
        let big = self.full.as_ref().unwrap();
        let region = D3D11_BOX {
            left: area.left as u32,
            top: area.top as u32,
            front: 0,
            right: area.right as u32,
            bottom: area.bottom as u32,
            back: 1,
        };
        // SAFETY: area is intersected with the current client. The target and
        // intermediate images have identical color format. Unbind each view
        // before switching its texture between source and destination.
        unsafe {
            let original = frame.GetResource()?;
            ctx.OMSetRenderTargets(None, None);
            ctx.CopySubresourceRegion(&big.texture, 0, 0, 0, 0, &original, 0, Some(&region));
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetSamplers(0, Some(std::slice::from_ref(sampler)));
            ctx.PSSetConstantBuffers(1, Some(std::slice::from_ref(&self.constants)));
            let target = Some(frame.clone());
            let reduced = RECT {
                left: 0,
                top: 0,
                right: small as i32,
                bottom: h as i32,
            };
            for &pass in blur.passes() {
                let (src, dst, rect) = match pass {
                    Pass::Reduce => (big, &self.small.as_ref().unwrap().target, reduced),
                    Pass::Filter if blur.passes().len() > 1 => {
                        (self.small.as_ref().unwrap(), &big.target, reduced)
                    }
                    Pass::Filter | Pass::Resolve => (big, &target, area),
                };
                let params = blur.constants(pass, [w, h], src.size);
                ctx.UpdateSubresource(
                    self.constants.as_ref().unwrap(),
                    0,
                    None,
                    params.as_ptr().cast(),
                    0,
                    0,
                );
                ctx.OMSetRenderTargets(Some(std::slice::from_ref(dst)), None);
                ctx.PSSetShaderResources(0, Some(std::slice::from_ref(&src.view)));
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    TopLeftX: rect.left as f32,
                    TopLeftY: rect.top as f32,
                    Width: (rect.right - rect.left) as f32,
                    Height: h as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                ctx.RSSetScissorRects(Some(&[rect]));
                ctx.Draw(3, 0);
                ctx.PSSetShaderResources(0, Some(&[None]));
            }
        }
        Ok(())
    }
}
