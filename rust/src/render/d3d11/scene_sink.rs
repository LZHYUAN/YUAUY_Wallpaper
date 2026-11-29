//! AppRuntime adapter for private, hidden D3D11 surfaces.
use std::{
    collections::{HashMap, hash_map::Entry},
    path::{Path, PathBuf},
    ptr,
};

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY};

use crate::{
    app_state::scene_model::{BindReason, SceneFrame, SceneLayer, SceneSink},
    error::{AppError, NativeOperation},
    image_queue::ImageClaim,
    monitor::{MonitorId, MonitorRecord, MonitorTopology, SurfaceChange},
    render::image_decode::{DecodedImage, ImageDecodeError},
};

use super::{OwnedRenderer, Presentation, RenderBackend, RenderError, Scene, Texture};

/// Each output owns its HWND, device and textures. A renderer with a reported
/// lost device is discarded and recreated on the next runtime submission.
/// Use one queue per startup bind. Within that queue a claim's image is
/// immutable for its generation and path.
pub struct OwnedSceneSink {
    backend: RenderBackend,
    outputs: HashMap<MonitorId, Output>,
}

struct Output {
    monitor: MonitorRecord,
    surface: Option<Surface>,
}

struct Surface {
    textures: HashMap<(u64, PathBuf), Texture>,
    renderer: OwnedRenderer,
}

impl OwnedSceneSink {
    pub fn new(backend: RenderBackend) -> Self {
        Self {
            backend,
            outputs: HashMap::new(),
        }
    }

    fn bind_hidden(
        &mut self,
        reason: BindReason,
        monitors: &[MonitorRecord],
    ) -> Result<(), RenderError> {
        if !monitors.is_empty() && MonitorTopology::new(monitors.to_vec()).is_err() {
            return Err(RenderError::InvalidSurfaceSize);
        }
        // Stage replacements before dropping any last-successful surfaces.
        let mut replacements = HashMap::new();
        for monitor in monitors {
            if reason == BindReason::DisplayChanged
                && self.outputs.get(&monitor.id).is_some_and(|existing| {
                    existing.monitor == *monitor && existing.surface.is_some()
                })
            {
                continue;
            }
            let surface = Surface::new(monitor, self.backend)?;
            replacements.insert(
                monitor.id.clone(),
                Output {
                    monitor: monitor.clone(),
                    surface: Some(surface),
                },
            );
        }
        self.outputs
            .retain(|id, _| monitors.iter().any(|monitor| monitor.id == *id));
        self.outputs.extend(replacements);
        Ok(())
    }

    /// Submit on the caller's deadline and report DXGI's disposition. A
    /// successful DXGI status indicates a call completed, including occlusion
    /// if DXGI reports it.
    pub fn submit_frame(
        &mut self,
        monitor: &MonitorRecord,
        frame: SceneFrame<'_, DecodedImage>,
    ) -> Result<Presentation, RenderError> {
        let output = self
            .outputs
            .get_mut(&monitor.id)
            .filter(|output| output.monitor == *monitor)
            .ok_or(RenderError::InvalidSurfaceSize)?;

        // A queue generation advances on every scan, including reload. The
        // same path in a new generation can contain completely different bytes.
        // Validate even off-screen and cached claims before touching GPU state.
        let mut seen = HashMap::<(u64, &Path), &ImageClaim<DecodedImage>>::new();
        for layer in &frame.layers {
            let image = match layer {
                SceneLayer::Tile { image, .. } | SceneLayer::Framed { image, .. } => *image,
                SceneLayer::White { .. } => continue,
            };
            if image.generation == 0 || image.path.as_os_str().is_empty() {
                return Err(RenderError::InvalidClaimIdentity);
            }
            match seen.entry((image.generation, &image.path)) {
                Entry::Vacant(entry) => {
                    image.image.validated_layout().map_err(RenderError::Image)?;
                    entry.insert(image);
                }
                Entry::Occupied(entry) if !ptr::eq(*entry.get(), image) => {
                    return Err(RenderError::InvalidClaimIdentity);
                }
                Entry::Occupied(_) => {}
            }
        }
        let scene = Scene::from_frame(monitor.bounds, frame).map_err(RenderError::Scene)?;
        if output.surface.is_none() {
            output.surface = Some(Surface::new(monitor, self.backend)?);
        }
        let result = output.surface.as_mut().unwrap().submit(scene);
        output.handle_result(result)
    }
}

impl Output {
    fn handle_result(
        &mut self,
        result: Result<Presentation, RenderError>,
    ) -> Result<Presentation, RenderError> {
        if matches!(result, Err(RenderError::DeviceLost { .. })) {
            self.surface = None;
        }
        result
    }
}

impl Surface {
    fn new(monitor: &MonitorRecord, backend: RenderBackend) -> Result<Self, RenderError> {
        Ok(Self {
            textures: HashMap::new(),
            renderer: OwnedRenderer::create_hidden(
                [monitor.bounds.width, monitor.bounds.height],
                backend,
                None,
            )?,
        })
    }

    fn submit(
        &mut self,
        scene: Scene<'_, ImageClaim<DecodedImage>>,
    ) -> Result<Presentation, RenderError> {
        let mut used = HashMap::new();
        let mut staged = HashMap::new();
        for image in scene.quads().iter().filter_map(|quad| quad.image()) {
            if let Entry::Vacant(entry) = used.entry((image.generation, image.path.as_path())) {
                let key = (image.generation, image.path.clone());
                if let Some(cached) = self.textures.get(&key) {
                    if cached.size != [image.image.width, image.image.height] {
                        return Err(RenderError::InvalidClaimIdentity);
                    }
                } else {
                    staged.insert(key.clone(), self.renderer.upload_texture(&image.image)?);
                }
                entry.insert(key);
            }
        }
        let scene = scene.map_images(|image| {
            let key = &used[&(image.generation, image.path.as_path())];
            self.textures.get(key).unwrap_or_else(|| &staged[key])
        });
        let status = self.renderer.submit(&scene)?;
        // A failed geometry conversion, upload or Present never replaces the
        // last successful texture set. Staged resources drop on error.
        self.textures
            .retain(|(generation, path), _| used.contains_key(&(*generation, path.as_path())));
        self.textures.extend(staged);
        Ok(status)
    }
}

impl SceneSink<DecodedImage> for OwnedSceneSink {
    fn bind(
        &mut self,
        reason: BindReason,
        monitors: &[MonitorRecord],
        _changes: &[SurfaceChange],
    ) -> Result<(), AppError> {
        self.bind_hidden(reason, monitors)
            .map_err(|error| app_error(NativeOperation::D3d11CreateDevice, error))
    }

    fn present(
        &mut self,
        monitor: &MonitorRecord,
        frame: SceneFrame<'_, DecodedImage>,
    ) -> Result<(), AppError> {
        self.submit_frame(monitor, frame)
            .map(|_| ())
            .map_err(|error| app_error(NativeOperation::DxgiPresent, error))
    }

    fn shutdown(&mut self) {
        self.outputs.clear();
    }
}

fn app_error(operation: NativeOperation, error: RenderError) -> AppError {
    let hresult = match error {
        RenderError::Native { code, .. }
        | RenderError::DeviceLost { code, .. }
        | RenderError::Image(ImageDecodeError::Native(code)) => code,
        RenderError::Image(ImageDecodeError::Allocation) => E_OUTOFMEMORY.0,
        RenderError::MissingOutput(_) => E_FAIL.0,
        _ => E_INVALIDARG.0,
    };
    AppError::Native { operation, hresult }
}

#[cfg(test)]
mod tests {
    use windows::Win32::{
        Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED, UI::WindowsAndMessaging::IsWindow,
    };

    use crate::monitor::MonitorBounds;
    use crate::render::image_decode::ImageFormat;

    use super::*;

    fn output(id: &str, left: i32) -> MonitorRecord {
        MonitorRecord::new(
            MonitorId::new(id).unwrap(),
            MonitorBounds {
                left,
                top: 0,
                width: 100,
                height: 80,
            },
        )
    }

    fn claim(generation: u64, rgba: Vec<u8>) -> ImageClaim<DecodedImage> {
        ImageClaim {
            generation,
            path: "reload.png".into(),
            image: DecodedImage {
                format: ImageFormat::Png,
                width: 1,
                height: 1,
                stride: 4,
                rgba,
            },
        }
    }

    fn tile<'a>(
        monitor: &MonitorRecord,
        image: &'a ImageClaim<DecodedImage>,
    ) -> SceneLayer<'a, DecodedImage> {
        let bounds = monitor.bounds;
        SceneLayer::Tile {
            image,
            rect: [f64::from(bounds.left), f64::from(bounds.top), 20.0, 20.0],
        }
    }

    #[test]
    #[ignore = "requires native Windows WARP on private hidden HWNDs"]
    fn cache_is_per_output_and_recovers_after_injected_loss_report() {
        let first = output("first", -100);
        let second = output("second", 0);
        let original = claim(1, vec![255, 0, 0, 255]);
        let reloaded = claim(2, vec![0, 255, 0, 255]);
        let invalid = claim(1, vec![]);
        let mut sink = OwnedSceneSink::new(RenderBackend::Warp);
        sink.bind(BindReason::Startup, &[first.clone(), second.clone()], &[])
            .unwrap();
        for monitor in [&first, &second, &first] {
            sink.present(
                monitor,
                SceneFrame {
                    layers: vec![tile(monitor, &original)],
                },
            )
            .unwrap();
        }
        let surface = |sink: &OwnedSceneSink, id: &MonitorId| {
            let surface = sink.outputs[id].surface.as_ref().unwrap();
            let key = (original.generation, original.path.clone());
            assert!(surface.renderer.next_deadline().is_none());
            (
                surface.renderer.device.clone(),
                surface.textures[&key].view.clone(),
            )
        };
        let (device, original_view) = surface(&sink, &first.id);
        let (other_device, other_view) = surface(&sink, &second.id);
        assert!(device != other_device && original_view != other_view);

        // A malformed cache hit and a failed replacement bind leave live state intact.
        assert!(
            sink.present(
                &first,
                SceneFrame {
                    layers: vec![tile(&first, &invalid)]
                }
            )
            .is_err()
        );
        let mut invalid_output = second.clone();
        invalid_output.bounds.width = 0;
        assert!(
            sink.bind(
                BindReason::DisplayChanged,
                &[first.clone(), invalid_output],
                &[]
            )
            .is_err()
        );
        assert!(surface(&sink, &first.id).1 == original_view);
        assert!(surface(&sink, &second.id).1 == other_view);

        // The same path can be visible in two generations. Both textures
        // survive while used. Superseded textures are dropped after success.
        sink.present(
            &first,
            SceneFrame {
                layers: vec![tile(&first, &original), tile(&first, &reloaded)],
            },
        )
        .unwrap();
        assert!(surface(&sink, &first.id).1 == original_view);
        let textures = &sink.outputs[&first.id].surface.as_ref().unwrap().textures;
        assert_eq!(textures.len(), 2);
        assert!(textures[&(2, reloaded.path.clone())].view != original_view);

        sink.present(
            &first,
            SceneFrame {
                layers: vec![tile(&first, &reloaded)],
            },
        )
        .unwrap();
        let output = sink.outputs.get_mut(&first.id).unwrap();
        let surface_before_loss = output.surface.as_ref().unwrap();
        assert_eq!(surface_before_loss.textures.len(), 1);
        assert!(
            !surface_before_loss
                .textures
                .contains_key(&(1, original.path.clone()))
        );
        let hwnd = surface_before_loss.renderer._window.hwnd();
        let error = RenderError::DeviceLost {
            operation: "injected test report",
            code: DXGI_ERROR_DEVICE_REMOVED.0,
            reason: DXGI_ERROR_DEVICE_REMOVED.0,
        };
        assert_eq!(output.handle_result(Err(error)), Err(error));
        assert!(output.surface.is_none());
        // SAFETY: read-only check of the test's own previously created HWND.
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());

        sink.present(
            &first,
            SceneFrame {
                layers: vec![tile(&first, &reloaded)],
            },
        )
        .unwrap();
        let recreated = sink.outputs[&first.id].surface.as_ref().unwrap();
        assert!(recreated.renderer.device != device);
        assert_eq!(recreated.textures.len(), 1);
        assert!(surface(&sink, &second.id).1 == other_view);
        sink.bind(BindReason::DisplayChanged, &[first], &[])
            .unwrap();
        assert!(!sink.outputs.contains_key(&second.id));
        sink.shutdown();
        assert!(sink.outputs.is_empty());
    }
}
