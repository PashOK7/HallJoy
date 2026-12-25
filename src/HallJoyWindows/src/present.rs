//! Windows presentation only. The shared UI produces premultiplied egui
//! triangles. A flip chain with scaling disabled keeps the last complete
//! image pixel-aligned until the next complete client is ready.
use super::graphics::Renderer;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};

const PANEL: [u8; 3] = halljoy_mapping::ui_palette::PANEL;
pub(super) const BACKGROUND: [f32; 4] = [
    PANEL[0] as f32 / 255.,
    PANEL[1] as f32 / 255.,
    PANEL[2] as f32 / 255.,
    1.,
];
pub(super) const SAMPLES: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};
type Size = [u32; 2];

fn dimensions(size: Size, old: Size, settled: bool) -> Size {
    // Don't recreate the flip chain for every pixel of a drag. Retain the
    // old frame during small changes. Trim a large surplus after the drag.
    std::array::from_fn(|i| {
        let needed = size[i].max(1);
        let rounded = needed.saturating_add(127) & !127;
        if old[i] < needed || (settled && old[i].saturating_sub(rounded) >= 256) {
            rounded.max(needed)
        } else {
            old[i]
        }
    })
}

pub(super) struct Surface {
    target: Option<ID3D11RenderTargetView>,
    chain: IDXGISwapChain1,
    capacity: Size,
    client: Size,
    changed: Instant,
}

impl Surface {
    pub(super) fn new(renderer: &Renderer, hwnd: HWND, client: Size) -> Result<Self> {
        let capacity = dimensions(client, [0; 2], true);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: capacity[0],
            Height: capacity[1],
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            BufferCount: 2,
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            SampleDesc: SAMPLES,
            Scaling: DXGI_SCALING_NONE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        // SAFETY: the host keeps the HWND alive longer than the chain.
        // Query the factory from this exact device (also valid for WARP).
        let chain = unsafe {
            let dx: IDXGIDevice1 = renderer.device.cast()?;
            dx.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dx.GetAdapter()?.GetParent()?;
            let chain =
                factory.CreateSwapChainForHwnd(&renderer.device, hwnd, &desc, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let [r, g, b, a] = BACKGROUND;
            chain.SetBackgroundColor(&DXGI_RGBA { r, g, b, a })?;
            chain
        };
        Ok(Self {
            chain,
            target: None,
            capacity,
            client,
            changed: Instant::now(),
        })
    }

    pub(super) fn prepare(
        &mut self,
        renderer: &Renderer,
        size: Size,
    ) -> Result<&ID3D11RenderTargetView> {
        if self.client != size {
            self.client = size;
            self.changed = Instant::now();
        }
        let next = dimensions(
            size,
            self.capacity,
            self.changed.elapsed() >= Duration::from_millis(450),
        );
        // SAFETY: the context is confined to the event thread. Remove
        // both possible references to buffer zero before ResizeBuffers.
        unsafe {
            if next != self.capacity {
                renderer.context.OMSetRenderTargets(None, None);
                self.target = None;
                self.chain.ResizeBuffers(
                    0,
                    next[0],
                    next[1],
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.capacity = next;
            }
            if self.target.is_none() {
                let buffer: ID3D11Texture2D = self.chain.GetBuffer(0)?;
                renderer
                    .device
                    .CreateRenderTargetView(&buffer, None, Some(&mut self.target))?;
            }
        }
        Ok(self
            .target
            .as_ref()
            .expect("successful render target creation"))
    }

    pub(super) fn present(&self) -> Result<bool> {
        // Never block the window procedure on a full presentation queue.
        // If a frame was not accepted, keep the old one and schedule a retry.
        let result = unsafe { self.chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
        if result == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(false);
        }
        result.ok()?;
        Ok(true)
    }

    #[cfg(test)]
    pub(super) fn inspect(&self) -> Result<(ID3D11Texture2D, DXGI_SWAP_CHAIN_DESC1)> {
        unsafe { Ok((self.chain.GetBuffer(0)?, self.chain.GetDesc1()?)) }
    }
}

#[test]
fn capacity_grows_in_blocks_and_trims_only_when_idle() {
    assert_eq!(dimensions([945, 904], [0; 2], true), [1024, 1024]);
    assert_eq!(dimensions([946, 905], [1024; 2], false), [1024, 1024]);
    assert_eq!(dimensions([400, 345], [1024; 2], false), [1024, 1024]);
    assert_eq!(dimensions([400, 345], [1024; 2], true), [512, 384]);
    assert_eq!(dimensions([1025, 700], [1024; 2], false), [1152, 1024]);
}
