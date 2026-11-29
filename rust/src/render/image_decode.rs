//! Image decoding boundary shared by the queue and Windows renderer.
use std::{io::ErrorKind, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDecodeError {
    Filesystem(ErrorKind),
    UnsupportedFormat,
    LimitsExceeded,
    Allocation,
    Native(i32),
}

pub trait ImageDecoder {
    type Image;

    fn decode(&mut self, path: &Path) -> Result<Self::Image, ImageDecodeError>;
}

impl<F, T> ImageDecoder for F
where
    F: FnMut(&Path) -> Result<T, ImageDecodeError>,
{
    type Image = T;

    fn decode(&mut self, path: &Path) -> Result<Self::Image, ImageDecodeError> {
        self(path)
    }
}

/// Original container format. JFIF files are JPEG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
}

/// First frame, in original pixel dimensions, with straight alpha.
pub struct DecodedImage {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub rgba: Vec<u8>,
}

#[cfg(any(windows, test))]
mod input;
#[cfg(windows)]
mod wic;
#[cfg(windows)]
pub use wic::WicDecoder;
