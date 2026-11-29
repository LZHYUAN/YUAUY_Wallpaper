//! Native WIC contract. Uses only synthetic photos in disposable directories.
#![cfg(windows)]

use std::fs;
use tempfile::tempdir;
use yuauy_wallpaper::{
    image_queue::{FilesystemCatalog, ImageQueue},
    render::image_decode::{ImageDecodeError, ImageDecoder, ImageFormat, WicDecoder},
};

const PNG: &[u8] = include_bytes!("fixtures/us5/alpha.png");
const JPEG: &[u8] = include_bytes!("fixtures/us5/color.jpg");
const TOO_WIDE: &[u8] = include_bytes!("fixtures/us5/too-wide.png");

#[test]
fn decodes_unicode_png_and_jpg_jpeg_jfif_files_to_original_size_rgba() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("透明.PNG"), PNG).unwrap();
    for extension in ["JPG", "jpeg", "JFIF"] {
        fs::write(dir.path().join(format!("照片.{extension}")), JPEG).unwrap();
    }
    let mut queue = ImageQueue::from_seed(
        vec![dir.path().into()],
        FilesystemCatalog,
        WicDecoder::new().unwrap(),
        42,
    );
    let mut counts = (0, 0);
    for _ in 0..4 {
        let claim = queue.claim().unwrap();
        assert_eq!(claim.generation, 1);
        let image = claim.image;
        match image.format {
            ImageFormat::Png => {
                counts.0 += 1;
                assert_eq!(
                    (image.width, image.height, image.stride, image.rgba.len()),
                    (3, 2, 12, 24)
                );
                assert_eq!(&image.rgba[..8], &[16, 32, 64, 128, 0, 255, 0, 255]);
                assert_eq!(image.rgba[11], 0);
                assert_eq!(&image.rgba[12..16], &[224, 100, 50, 64]);
            }
            ImageFormat::Jpeg => {
                counts.1 += 1;
                assert_eq!(
                    (image.width, image.height, image.stride, image.rgba.len()),
                    (5, 3, 20, 60)
                );
                for pixel in image.rgba.as_chunks::<4>().0 {
                    for (channel, target) in pixel[..3].iter().zip([210, 40, 80]) {
                        assert!(channel.abs_diff(target) <= 5);
                    }
                    assert_eq!(pixel[3], 255);
                }
            }
        }
    }
    assert_eq!(counts, (1, 3));
    assert_eq!(queue.skipped_count(), 0);
}

#[test]
fn rejects_unsupported_corrupt_missing_and_oversized_inputs_and_keeps_decoding() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("candidate.png");
    let mut decoder = WicDecoder::new().unwrap();
    assert!(matches!(
        decoder.decode(&path),
        Err(ImageDecodeError::Filesystem(_))
    ));
    fs::write(&path, b"GIF89a").unwrap();
    assert!(matches!(
        decoder.decode(&path),
        Err(ImageDecodeError::UnsupportedFormat)
    ));
    for truncated in [&PNG[..8], &JPEG[..8]] {
        fs::write(&path, truncated).unwrap();
        assert!(matches!(
            decoder.decode(&path),
            Err(ImageDecodeError::Native(_))
        ));
    }
    fs::write(&path, TOO_WIDE).unwrap();
    assert!(matches!(
        decoder.decode(&path),
        Err(ImageDecodeError::LimitsExceeded)
    ));
    fs::File::create(&path)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(matches!(
        decoder.decode(&path),
        Err(ImageDecodeError::LimitsExceeded)
    ));
    fs::write(&path, PNG).unwrap();
    assert_eq!(decoder.decode(&path).unwrap().format, ImageFormat::Png);
}
