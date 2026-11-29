use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::Path,
};

use super::{ImageDecodeError, ImageFormat};

const MAX_ENCODED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DECODED_BYTES: u32 = 128 * 1024 * 1024;
const MAX_DIMENSION: u32 = 16_384;

pub(super) fn read_encoded(path: &Path) -> Result<(ImageFormat, Vec<u8>), ImageDecodeError> {
    check_file(&fs::metadata(path).map_err(filesystem_error)?)?;
    let mut file = File::open(path).map_err(filesystem_error)?;
    let length = check_file(&file.metadata().map_err(filesystem_error)?)?;
    let mut bytes = zeroed_buffer(length)?;
    file.read_exact(&mut bytes).map_err(filesystem_error)?;
    if file.read(&mut [0]).map_err(filesystem_error)? != 0 {
        // Reject a file that grew during the read without growing the buffer.
        return Err(ImageDecodeError::Filesystem(ErrorKind::InvalidData));
    }

    let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ImageFormat::Png
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        ImageFormat::Jpeg
    } else {
        return Err(ImageDecodeError::UnsupportedFormat);
    };
    Ok((format, bytes))
}

fn check_file(metadata: &fs::Metadata) -> Result<usize, ImageDecodeError> {
    if !metadata.is_file() {
        return Err(ImageDecodeError::Filesystem(ErrorKind::InvalidInput));
    }
    if metadata.len() > MAX_ENCODED_BYTES {
        return Err(ImageDecodeError::LimitsExceeded);
    }
    Ok(metadata.len() as usize)
}

pub(super) fn rgba_layout(width: u32, height: u32) -> Result<(u32, usize), ImageDecodeError> {
    if !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height) {
        return Err(ImageDecodeError::LimitsExceeded);
    }
    let stride = width * 4;
    let size = stride
        .checked_mul(height)
        .filter(|&size| size <= MAX_DECODED_BYTES)
        .ok_or(ImageDecodeError::LimitsExceeded)?;
    Ok((stride, size as usize))
}

pub(super) fn zeroed_buffer(length: usize) -> Result<Vec<u8>, ImageDecodeError> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| ImageDecodeError::Allocation)?;
    bytes.resize(length, 0);
    Ok(bytes)
}

fn filesystem_error(error: io::Error) -> ImageDecodeError {
    ImageDecodeError::Filesystem(error.kind())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::ErrorKind};

    #[test]
    fn encoded_input_requires_a_bounded_regular_jpeg_or_png_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("фото.jfif");
        assert_eq!(
            read_encoded(&path).unwrap_err(),
            ImageDecodeError::Filesystem(ErrorKind::NotFound)
        );
        assert!(matches!(
            read_encoded(dir.path()),
            Err(ImageDecodeError::Filesystem(_))
        ));
        let jpeg = include_bytes!("../../../tests/fixtures/us5/color.jpg");
        fs::write(&path, jpeg).unwrap();
        assert_eq!(
            read_encoded(&path).unwrap(),
            (ImageFormat::Jpeg, jpeg.to_vec())
        );
        fs::write(&path, b"GIF89a").unwrap();
        assert_eq!(
            read_encoded(&path).unwrap_err(),
            ImageDecodeError::UnsupportedFormat
        );
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_ENCODED_BYTES + 1)
            .unwrap();
        assert_eq!(
            read_encoded(&path).unwrap_err(),
            ImageDecodeError::LimitsExceeded
        );
    }

    #[test]
    fn dimensions_and_decoded_byte_count_are_checked_before_allocating() {
        assert_eq!(rgba_layout(3, 2), Ok((12, 24)));
        assert_eq!(rgba_layout(8192, 4096), Ok((32768, 128 * 1024 * 1024)));
        for (width, height) in [
            (0, 1),
            (1, 0),
            (16385, 1),
            (8192, 4097),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(
                rgba_layout(width, height),
                Err(ImageDecodeError::LimitsExceeded)
            );
        }
    }
}
