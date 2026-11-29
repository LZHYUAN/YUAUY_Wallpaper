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

#[cfg(any(windows, test))]
impl DecodedImage {
    pub(super) fn validated_layout(&self) -> Result<(u32, usize), ImageDecodeError> {
        let (pitch, len) = input::rgba_layout(self.width, self.height)?;
        let required = u64::from(self.stride) * u64::from(self.height - 1) + u64::from(pitch);
        if self.stride < pitch || required > self.rgba.len() as u64 {
            return Err(ImageDecodeError::LimitsExceeded);
        }
        Ok((pitch, len))
    }

    /// Repack the straight RGBA rows and premultiply before GPU filtering.
    pub(super) fn premultiplied_rgba(&self) -> Result<(Vec<u8>, u32), ImageDecodeError> {
        let (pitch, len) = self.validated_layout()?;
        let mut bytes = input::zeroed_buffer(len)?;
        for (row, output) in bytes.chunks_exact_mut(pitch as usize).enumerate() {
            let start = row * self.stride as usize;
            let source = &self.rgba[start..start + pitch as usize];
            let (output, _) = output.as_chunks_mut::<4>();
            let (source, _) = source.as_chunks::<4>();
            for (output, pixel) in output.iter_mut().zip(source) {
                let alpha = u16::from(pixel[3]);
                for channel in 0..3 {
                    output[channel] = ((u16::from(pixel[channel]) * alpha + 127) / 255) as u8;
                }
                output[3] = pixel[3];
            }
        }
        Ok((bytes, pitch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_repacks_padded_rgba_and_premultiplies_before_filtering() {
        let mut image = DecodedImage {
            format: ImageFormat::Png,
            width: 2,
            height: 2,
            stride: 10,
            rgba: vec![
                255, 101, 10, 128, 12, 13, 14, 255, 99, 99, 255, 255, 255, 0, 20, 40, 60, 64,
            ],
        };
        assert_eq!(
            image.premultiplied_rgba(),
            Ok((
                vec![128, 51, 5, 128, 12, 13, 14, 255, 0, 0, 0, 0, 5, 10, 15, 64],
                8
            ))
        );
        image.rgba.pop();
        assert!(image.premultiplied_rgba().is_err());
        image.stride = 7;
        assert!(image.premultiplied_rgba().is_err());
    }
}
