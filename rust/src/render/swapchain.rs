//! DXGI presentation for the renderer's own HWND.

use std::time::{Duration, Instant};

use windows::{
    Win32::{
        Foundation::{DXGI_STATUS_OCCLUDED, HWND},
        Graphics::{
            Direct3D11::ID3D11Device,
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
                DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain1,
            },
        },
    },
    core::Interface,
};

use crate::{
    animation::AnimationFrame,
    pacing::{FramePacer, PacingError},
};

use super::d3d11::RenderError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    Submitted,
    Occluded,
}

pub(super) struct SwapChain {
    pub(super) chain: IDXGISwapChain1,
    epoch: Instant,
    pacer: FramePacer,
    request: Option<(Duration, Duration)>,
}

impl SwapChain {
    pub(super) fn new(
        device: &ID3D11Device,
        hwnd: HWND,
        [width, height]: [u32; 2],
        pacer: FramePacer,
    ) -> Result<Self, RenderError> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        // SAFETY: hwnd is the renderer's new top-level WS_POPUP. The factory
        // belongs to the selected D3D11 device's adapter.
        let chain = (|| unsafe {
            let dxgi = device.cast::<IDXGIDevice>()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            Ok(chain)
        })()
        .map_err(|e| RenderError::native("create HWND swap chain", e, Some(device)))?;
        Ok(Self {
            chain,
            epoch: Instant::now(),
            pacer,
            request: None,
        })
    }

    pub(super) fn reconfigure(&mut self, refresh_hz: f64, max_fps: u32) -> Result<(), PacingError> {
        self.pacer.reconfigure(refresh_hz, max_fps)
    }

    pub(super) fn schedule(&mut self, start: Instant, duration: Duration) -> bool {
        if self.request.is_some() {
            return false;
        }
        self.request = Some((start.saturating_duration_since(self.epoch), duration));
        true
    }

    fn deadline(&self) -> Option<Duration> {
        let (start, _) = self.request?;
        Some(self.pacer.next_deadline().unwrap_or(start).max(start))
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.epoch.checked_add(self.deadline()?)
    }

    pub(super) fn frame_if_due(&self) -> Option<AnimationFrame> {
        let now = self.epoch.elapsed();
        if now < self.deadline()? {
            return None;
        }
        let (start, duration) = self.request?;
        let elapsed = now - start;
        Some(if elapsed >= duration {
            AnimationFrame::Final
        } else {
            AnimationFrame::Active { elapsed }
        })
    }

    pub(super) fn present(
        &mut self,
        device: &ID3D11Device,
        frame: AnimationFrame,
    ) -> Result<Presentation, RenderError> {
        // Measure actual calls to Present, after scene construction and draw.
        let submit_at = self.epoch.elapsed();
        // SAFETY: only the owner thread presents to this private window.
        let hr = unsafe { self.chain.Present(1, DXGI_PRESENT(0)) };
        hr.ok()
            .map_err(|e| RenderError::native("Present(1, 0)", e, Some(device)))?;
        self.pacer.record_submit(submit_at);
        if frame == AnimationFrame::Final {
            self.request = None;
        }
        Ok(if hr == DXGI_STATUS_OCCLUDED {
            Presentation::Occluded
        } else {
            Presentation::Submitted
        })
    }
}
