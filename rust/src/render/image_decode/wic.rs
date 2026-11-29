use std::{marker::PhantomData, path::Path, ptr, rc::Rc};

use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, CLSID_WICJpegDecoder, CLSID_WICPngDecoder,
            GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder, IWICImagingFactory, IWICPalette,
            WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
            CoInitializeEx, CoUninitialize,
        },
    },
    core::{Error, Interface},
};

use super::{
    DecodedImage, ImageDecodeError, ImageDecoder, ImageFormat,
    input::{read_encoded, rgba_layout, zeroed_buffer},
};

/// Read-only decoder for the built-in Windows JPEG and PNG codecs. Create, use
/// and drop it on the same thread. It holds its own balanced COM initialization.
pub struct WicDecoder {
    factory: IWICImagingFactory,
    // Drop the factory before balancing CoInitializeEx.
    _apartment: Apartment,
}

impl WicDecoder {
    pub fn new() -> Result<Self, ImageDecodeError> {
        let apartment = Apartment::initialize()?;
        // SAFETY: COM is initialized on this thread and the CLSID is built in.
        let factory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .map_err(native_error)?;
        Ok(Self {
            factory,
            _apartment: apartment,
        })
    }
}

impl ImageDecoder for WicDecoder {
    type Image = DecodedImage;

    fn decode(&mut self, path: &Path) -> Result<DecodedImage, ImageDecodeError> {
        let (format, mut encoded) = read_encoded(path)?;
        let codec = match format {
            ImageFormat::Jpeg => CLSID_WICJpegDecoder,
            ImageFormat::Png => CLSID_WICPngDecoder,
        };

        // SAFETY: the factory and built-in codec are used in their originating
        // apartment. The stream points to mutable owned storage (at most 64 MiB)
        // until the converter, frame, decoder and stream are released, in that
        // order. CopyPixels receives checked dimensions, stride and buffer size.
        unsafe {
            let stream = self.factory.CreateStream().map_err(native_error)?;
            // The generated wrapper takes a shared slice, but the native API
            // expects writable memory for its IStream implementation.
            (stream.vtable().InitializeFromMemory)(
                stream.as_raw(),
                encoded.as_mut_ptr(),
                encoded.len() as u32,
            )
            .ok()
            .map_err(native_error)?;

            let decoder: IWICBitmapDecoder =
                CoCreateInstance(&codec, None, CLSCTX_INPROC_SERVER).map_err(native_error)?;
            decoder
                .Initialize(&stream, WICDecodeMetadataCacheOnDemand)
                .map_err(native_error)?;
            let frame = decoder.GetFrame(0).map_err(native_error)?;
            let (mut width, mut height) = (0, 0);
            frame
                .GetSize(&mut width, &mut height)
                .map_err(native_error)?;
            let (stride, size) = rgba_layout(width, height)?;

            let converter = self.factory.CreateFormatConverter().map_err(native_error)?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None::<&IWICPalette>,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(native_error)?;
            let mut rgba = zeroed_buffer(size)?;
            converter
                .CopyPixels(ptr::null(), stride, &mut rgba)
                .map_err(native_error)?;
            Ok(DecodedImage {
                format,
                width,
                height,
                stride,
                rgba,
            })
        }
    }
}

struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn initialize() -> Result<Self, ImageDecodeError> {
        // SAFETY: use this thread only. Each successful call (including S_FALSE)
        // gets exactly one CoUninitialize, even when factory creation fails.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = if result == RPC_E_CHANGED_MODE {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        } else {
            result
        };
        result.ok().map_err(native_error)?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard is created after successful initialization and
        // cannot be moved to another thread.
        unsafe { CoUninitialize() };
    }
}

fn native_error(error: Error) -> ImageDecodeError {
    ImageDecodeError::Native(error.code().0)
}
