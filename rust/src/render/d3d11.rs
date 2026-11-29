//! Textured D3D11 renderer for explicitly created, hidden test surfaces.

use std::{
    fmt,
    mem::offset_of,
    ptr, slice,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{HMODULE, RECT},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile, ID3DBlob, ID3DInclude,
            },
            Direct3D11::*,
            Dxgi::{
                Common::{
                    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32G32_FLOAT,
                    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_SAMPLE_DESC,
                },
                DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
                DXGI_ERROR_DRIVER_INTERNAL_ERROR, IDXGIAdapter,
            },
        },
        UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_POPUP},
    },
    core::{Error, PCSTR, s, w},
};

use crate::{
    animation::AnimationFrame,
    pacing::{DEFAULT_MAX_FPS, FramePacer, PacingError},
};

mod scene_sink;
pub use scene_sink::OwnedSceneSink;

pub use super::swapchain::Presentation;
use super::{
    RenderBackend,
    image_decode::{DecodedImage, ImageDecodeError},
    native::OwnedWin32Window,
    scene::{Picture, Scene, SceneError, Vertex},
    swapchain::SwapChain,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderError {
    InvalidSurfaceSize,
    Image(ImageDecodeError),
    Scene(SceneError),
    ForeignTexture,
    InvalidClaimIdentity,
    VertexBufferTooLarge,
    Pacing(PacingError),
    MissingOutput(&'static str),
    Native {
        operation: &'static str,
        code: i32,
    },
    DeviceLost {
        operation: &'static str,
        code: i32,
        reason: i32,
    },
}

impl RenderError {
    pub(super) fn native(
        operation: &'static str,
        error: Error,
        device: Option<&ID3D11Device>,
    ) -> Self {
        let code = error.code();
        // SAFETY: a live COM reference is enough even if the device was removed.
        let reason = device.and_then(|device| unsafe { device.GetDeviceRemovedReason() }.err());
        if reason.is_some()
            || matches!(
                code,
                DXGI_ERROR_DEVICE_REMOVED
                    | DXGI_ERROR_DEVICE_RESET
                    | DXGI_ERROR_DEVICE_HUNG
                    | DXGI_ERROR_DRIVER_INTERNAL_ERROR
            )
        {
            return Self::DeviceLost {
                operation,
                code: code.0,
                reason: reason.map_or(code.0, |error| error.code().0),
            };
        }
        Self::Native {
            operation,
            code: code.0,
        }
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for RenderError {}

pub struct Texture {
    view: ID3D11ShaderResourceView,
    device: ID3D11Device,
    size: [u32; 2],
}

/// One fixed-size, thread-affine test output. Drop GPU bindings and the swap
/// chain before destroying its HWND. Recreate the renderer and re-upload
/// pictures from decoded data after a device-loss error.
pub struct OwnedRenderer {
    pipeline: Pipeline,
    target: ID3D11RenderTargetView,
    swap: SwapChain,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    _window: OwnedWin32Window,
    size: [u32; 2],
    backend: RenderBackend,
}

impl OwnedRenderer {
    pub fn hidden(
        size: [u32; 2],
        backend: RenderBackend,
        refresh_hz: f64,
    ) -> Result<Self, RenderError> {
        Self::hidden_with_cap(size, backend, refresh_hz, DEFAULT_MAX_FPS)
    }

    pub fn hidden_with_cap(
        size: [u32; 2],
        backend: RenderBackend,
        refresh_hz: f64,
        max_fps: u32,
    ) -> Result<Self, RenderError> {
        let pacer = FramePacer::new(refresh_hz, max_fps).map_err(RenderError::Pacing)?;
        Self::create_hidden(size, backend, Some(pacer))
    }

    fn create_hidden(
        size: [u32; 2],
        backend: RenderBackend,
        pacer: Option<FramePacer>,
    ) -> Result<Self, RenderError> {
        Self::validate_surface_size(size)?;
        // SAFETY: create a top-level HWND on this thread with no visibility,
        // parent or external handle. STATIC is a predefined Win32 class.
        let window = unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("YUAUY owned render surface"),
                WS_POPUP,
                0,
                0,
                size[0] as i32,
                size[1] as i32,
                None,
                None,
                None,
                None,
            )
            .map_err(|e| RenderError::native("CreateWindowExW", e, None))?;
            OwnedWin32Window::from_new_owned_hwnd(hwnd)
                .map_err(|_| RenderError::MissingOutput("owned HWND"))?
        };
        let (device, context) = create_device(backend)?;
        let swap = SwapChain::new(&device, window.hwnd(), size, pacer)?;
        // SAFETY: buffer 0 is the private swap chain's renderable texture.
        let back_buffer: ID3D11Texture2D = unsafe { swap.chain.GetBuffer(0) }
            .map_err(|e| RenderError::native("get back buffer", e, Some(&device)))?;
        let target = output("create render target", &device, |out| unsafe {
            device.CreateRenderTargetView(&back_buffer, None, Some(out))
        })?;
        let pipeline = Pipeline::new(&device)?;
        Ok(Self {
            pipeline,
            target,
            swap,
            context,
            device,
            _window: window,
            size,
            backend,
        })
    }

    fn validate_surface_size(size: [u32; 2]) -> Result<(), RenderError> {
        if size
            .into_iter()
            .any(|axis| !(1..=D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION).contains(&axis))
        {
            return Err(RenderError::InvalidSurfaceSize);
        }
        Ok(())
    }

    pub fn backend(&self) -> RenderBackend {
        self.backend
    }

    pub fn upload(&self, image: &DecodedImage) -> Result<Picture<Texture>, RenderError> {
        let texture = self.upload_texture(image)?;
        Ok(Picture::new(texture, [image.width, image.height]))
    }

    fn upload_texture(&self, image: &DecodedImage) -> Result<Texture, RenderError> {
        let (bytes, pitch) = image.premultiplied_rgba().map_err(RenderError::Image)?;
        let size = [image.width, image.height];
        let view = texture_view(&self.device, size, pitch, &bytes)?;
        Ok(Texture {
            view,
            device: self.device.clone(),
            size,
        })
    }

    pub fn reconfigure_pacing(&mut self, refresh_hz: f64, max_fps: u32) -> Result<(), PacingError> {
        self.swap.reconfigure(refresh_hz, max_fps)
    }

    /// Request one animation or a one-shot static scene (zero duration).
    /// A pending request owns the deadline until its final frame is presented.
    pub fn schedule(&mut self, start: Instant, duration: Duration) -> bool {
        self.swap.schedule(start, duration)
    }

    /// Sleep or arm the owner's event-loop timer for this deadline. None
    /// means idle, with no frame callback or present until the next request.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.swap.next_deadline()
    }

    /// Build and draw a scene only at an eligible deadline. The callback can
    /// use legacy elapsed time or the existing startup layer iterator.
    pub fn present_if_due<'a>(
        &mut self,
        build: impl FnOnce(AnimationFrame) -> Result<Scene<'a, Texture>, SceneError>,
    ) -> Result<Option<Presentation>, RenderError> {
        let Some(frame) = self.swap.frame_if_due() else {
            return Ok(None);
        };
        let scene = build(frame).map_err(RenderError::Scene)?;
        self.draw(&scene)?;
        self.swap.present(&self.device, frame).map(Some)
    }

    /// Submit a scene directly using Present(1, 0). The caller owns the deadline.
    pub fn submit(&mut self, scene: &Scene<'_, Texture>) -> Result<Presentation, RenderError> {
        self.draw(scene)?;
        self.swap.submit(&self.device)
    }

    fn draw(&mut self, scene: &Scene<'_, Texture>) -> Result<(), RenderError> {
        let bounds = scene.output();
        if [bounds.width, bounds.height] != self.size {
            return Err(RenderError::InvalidSurfaceSize);
        }
        for texture in scene.quads().iter().filter_map(|quad| quad.image()) {
            if texture.device != self.device {
                return Err(RenderError::ForeignTexture);
            }
        }
        self.pipeline
            .write_vertices(&self.device, &self.context, scene)?;
        let context = &self.context;
        // SAFETY: all state, buffers and texture views belong to this device.
        // The viewport and scissor are exactly the swap-chain target size.
        unsafe {
            context.ClearRenderTargetView(&self.target, &[0.0, 0.0, 0.0, 1.0]);
            context.OMSetRenderTargets(
                Some(&[Some(self.target.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            context.OMSetBlendState(&self.pipeline.blend, None, u32::MAX);
            context.RSSetState(&self.pipeline.rasterizer);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: self.size[0] as f32,
                Height: self.size[1] as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.RSSetScissorRects(Some(&[RECT {
                left: 0,
                top: 0,
                right: self.size[0] as i32,
                bottom: self.size[1] as i32,
            }]));
            context.IASetInputLayout(&self.pipeline.layout);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetVertexBuffers(
                0,
                1,
                Some(&Some(self.pipeline.vertices.clone())),
                Some(&(size_of::<Vertex>() as u32)),
                Some(&0),
            );
            context.VSSetShader(&self.pipeline.vertex_shader, None);
            context.PSSetShader(&self.pipeline.pixel_shader, None);
            context.PSSetSamplers(0, Some(&[Some(self.pipeline.sampler.clone())]));
            for (index, quad) in scene.quads().iter().enumerate() {
                let view = quad
                    .image()
                    .map_or(&self.pipeline.white, |texture| &texture.view);
                context.PSSetShaderResources(0, Some(&[Some(view.clone())]));
                context.Draw(6, index as u32 * 6);
            }
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
        }
        Ok(())
    }
}

impl Drop for OwnedRenderer {
    fn drop(&mut self) {
        // SAFETY: clear context-held references before fields release COM
        // resources. The window owner still lives on this thread.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

fn create_device(
    backend: RenderBackend,
) -> Result<(ID3D11Device, ID3D11DeviceContext), RenderError> {
    let driver = match backend {
        RenderBackend::Hardware => D3D_DRIVER_TYPE_HARDWARE,
        RenderBackend::Warp => D3D_DRIVER_TYPE_WARP,
    };
    let mut device = None;
    let mut context = None;
    // SAFETY: select the driver without an adapter override. Outputs are
    // managed COM pointers and the feature-level slice lives across the call.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|e| RenderError::native("D3D11CreateDevice", e, None))?;
    Ok((
        device.ok_or(RenderError::MissingOutput("D3D11 device"))?,
        context.ok_or(RenderError::MissingOutput("D3D11 immediate context"))?,
    ))
}

fn output<T>(
    operation: &'static str,
    device: &ID3D11Device,
    create: impl FnOnce(&mut Option<T>) -> windows::core::Result<()>,
) -> Result<T, RenderError> {
    let mut value = None;
    create(&mut value).map_err(|e| RenderError::native(operation, e, Some(device)))?;
    value.ok_or(RenderError::MissingOutput(operation))
}

fn texture_view(
    device: &ID3D11Device,
    [width, height]: [u32; 2],
    pitch: u32,
    bytes: &[u8],
) -> Result<ID3D11ShaderResourceView, RenderError> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: bytes.as_ptr().cast(),
        SysMemPitch: pitch,
        SysMemSlicePitch: 0,
    };
    // SAFETY: inputs are a verified decoded layout or one tightly packed
    // white pixel. D3D copies the borrowed initial data during creation.
    let texture: ID3D11Texture2D = output("create texture", device, |out| unsafe {
        device.CreateTexture2D(&desc, Some(&data), Some(out))
    })?;
    output("create texture view", device, |out| unsafe {
        device.CreateShaderResourceView(&texture, None, Some(out))
    })
}

struct Pipeline {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    vertices: ID3D11Buffer,
    vertex_bytes: u32,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    white: ID3D11ShaderResourceView,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> Result<Self, RenderError> {
        let vs = compile(device, s!("vs_main"), s!("vs_5_0"))?;
        let ps = compile(device, s!("ps_main"), s!("ps_5_0"))?;
        // SAFETY: the bytecode slices borrow the blobs; the input declaration
        // matches the repr(C) vertex uploaded to the input assembler.
        let (vertex_shader, pixel_shader, layout) = unsafe {
            let vs_bytes = slice::from_raw_parts(vs.GetBufferPointer().cast(), vs.GetBufferSize());
            let ps_bytes = slice::from_raw_parts(ps.GetBufferPointer().cast(), ps.GetBufferSize());
            let vertex_shader = output("create vertex shader", device, |out| {
                device.CreateVertexShader(vs_bytes, None::<&ID3D11ClassLinkage>, Some(out))
            })?;
            let pixel_shader = output("create pixel shader", device, |out| {
                device.CreatePixelShader(ps_bytes, None::<&ID3D11ClassLinkage>, Some(out))
            })?;
            let elements = [
                (
                    s!("POSITION"),
                    DXGI_FORMAT_R32G32_FLOAT,
                    offset_of!(Vertex, position),
                ),
                (
                    s!("TEXCOORD"),
                    DXGI_FORMAT_R32G32_FLOAT,
                    offset_of!(Vertex, uv),
                ),
                (
                    s!("COLOR"),
                    DXGI_FORMAT_R32G32B32A32_FLOAT,
                    offset_of!(Vertex, color),
                ),
            ]
            .map(|(semantic_name, format, offset)| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: semantic_name,
                Format: format,
                AlignedByteOffset: offset as u32,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            });
            let layout = output("create vertex input layout", device, |out| {
                device.CreateInputLayout(&elements, vs_bytes, Some(out))
            })?;
            (vertex_shader, pixel_shader, layout)
        };
        let sampler = output("create sampler", device, |out| unsafe {
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxAnisotropy: 1,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: D3D11_FLOAT32_MAX,
                    ..Default::default()
                },
                Some(out),
            )
        })?;
        let blend = output("create blend state", device, |out| unsafe {
            let mut desc = D3D11_BLEND_DESC::default();
            desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            device.CreateBlendState(&desc, Some(out))
        })?;
        let rasterizer = output("create rasterizer", device, |out| unsafe {
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ScissorEnable: true.into(),
                    ..Default::default()
                },
                Some(out),
            )
        })?;
        let vertex_bytes = (size_of::<[Vertex; 6]>() * 32) as u32;
        Ok(Self {
            vertex_shader,
            pixel_shader,
            layout,
            sampler,
            blend,
            rasterizer,
            vertex_bytes,
            vertices: vertex_buffer(device, vertex_bytes)?,
            white: texture_view(device, [1, 1], 4, &[255; 4])?,
        })
    }

    fn write_vertices(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        scene: &Scene<'_, Texture>,
    ) -> Result<(), RenderError> {
        let count = scene.quads().len();
        if count == 0 {
            return Ok(());
        }
        let bytes = count
            .checked_mul(size_of::<[Vertex; 6]>())
            .and_then(|size| u32::try_from(size).ok())
            .ok_or(RenderError::VertexBufferTooLarge)?;
        if bytes > self.vertex_bytes {
            let capacity = bytes
                .checked_next_power_of_two()
                .ok_or(RenderError::VertexBufferTooLarge)?;
            self.vertices = vertex_buffer(device, capacity)?;
            self.vertex_bytes = capacity;
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: WRITE_DISCARD gives exclusive writable storage for this
        // frame. Each copy stays within the allocated vertex buffer.
        unsafe {
            context
                .Map(
                    &self.vertices,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .map_err(|e| RenderError::native("map vertex buffer", e, Some(device)))?;
            let dest = mapped.pData.cast::<[Vertex; 6]>();
            for (index, quad) in scene.quads().iter().enumerate() {
                ptr::copy_nonoverlapping(quad.vertices(), dest.add(index), 1);
            }
            context.Unmap(&self.vertices, 0);
        }
        Ok(())
    }
}

fn vertex_buffer(device: &ID3D11Device, bytes: u32) -> Result<ID3D11Buffer, RenderError> {
    output("create vertex buffer", device, |out| unsafe {
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: bytes,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            },
            None,
            Some(out),
        )
    })
}

fn compile(device: &ID3D11Device, entry: PCSTR, profile: PCSTR) -> Result<ID3DBlob, RenderError> {
    const HLSL: &[u8] = include_bytes!("owned_quad.hlsl");
    output("D3DCompile", device, |out| unsafe {
        D3DCompile(
            HLSL.as_ptr().cast(),
            HLSL.len(),
            s!("owned_quad.hlsl"),
            None,
            None::<&ID3DInclude>,
            entry,
            profile,
            0,
            0,
            out,
            None,
        )
    })
}

#[cfg(test)]
#[path = "d3d11/owned_tests.rs"]
mod owned_tests;
